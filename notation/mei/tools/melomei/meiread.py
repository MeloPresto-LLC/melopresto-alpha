"""Read a MeloPresto MEI file back into the neutral model plus the reconstructed
per-work review slice — using only the MEI file itself. This is the proof
side of the losslessness gate: everything the snapshot compares must be
recoverable from here.
"""

from .evidence import read_evidence
from fractions import Fraction
from lxml import etree

from . import MEI_NS, XML_NS, JM_NS, JX_NS
from .musicxml import frac_str, parse_staff_state, canonical_xml
from .meiwrite import DUR_INV, ACCID_INV, SYL_INV
from .reviewio import decode_value, set_field

M = "{%s}" % MEI_NS
XID = "{%s}id" % XML_NS
NS = {"m": MEI_NS, "jm": JM_NS, "jx": JX_NS}


def _dur_ql(dur, dots):
    base = {"long": Fraction(16), "breve": Fraction(8), "1": Fraction(4),
            "2": Fraction(2), "4": Fraction(1), "8": Fraction(1, 2),
            "16": Fraction(1, 4), "32": Fraction(1, 8), "64": Fraction(1, 16),
            "128": Fraction(1, 32), "256": Fraction(1, 64),
            "512": Fraction(1, 128), "1024": Fraction(1, 256)}[dur]
    total = base
    add = base
    for _ in range(dots):
        add /= 2
        total += add
    return total


def _txt(el):
    return el.text if el is not None and el.text else None


def read_mei(path):
    tree = etree.parse(str(path))
    root = tree.getroot()

    def one(xpath, ctx=root):
        r = ctx.xpath(xpath, namespaces=NS)
        return r[0] if r else None

    def many(xpath, ctx=root):
        return ctx.xpath(xpath, namespaces=NS)

    model = {"work": {}, "parts": [], "measures": [], "harmony": [],
             "tempo": [], "melody_part": None, "provenance": None}
    review = None

    # ---------- header ----------
    ft = one("m:meiHead/m:fileDesc/m:titleStmt/m:title")
    model["work"]["movement_title"] = None if ft is not None and ft.get("corresp") == "#work-title" else _txt(ft)
    wt = one("m:meiHead/m:workList/m:work/m:title")
    model["work"]["work_title"] = _txt(wt)
    comp = one("m:meiHead/m:fileDesc/m:titleStmt/m:composer/m:persName")
    if comp is None:
        comp = one("m:meiHead/m:fileDesc/m:titleStmt/m:respStmt/m:persName[@role='composer']")
    model["work"]["composer"] = _txt(comp)
    lyricist = _txt(one("m:meiHead/m:fileDesc/m:titleStmt/m:respStmt/m:persName[@role='lyricist']"))
    if lyricist:
        model["work"]["lyricist"] = lyricist

    reviewers = {}
    for pn in many("m:meiHead//m:respStmt/m:persName[@role='melo-reviewer']"):
        reviewers[pn.get(XID)] = pn.text
    review_agent = _txt(one("m:meiHead//m:respStmt/m:name[@role='melo-review-agent']"))

    sources = {}
    for s in many("m:meiHead//m:sourceDesc/m:source"):
        idents = {i.get("type"): i.text for i in many("m:bibl/m:identifier", s)}
        sources[s.get(XID)] = {"type": s.get("type"), **idents}

    software = []
    for app in many("m:meiHead//m:appInfo/m:application"):
        if (app.get(XID) or "").startswith("app-src-"):
            software.append(app.findtext(M + "name"))

    work_id = _txt(one("m:meiHead/m:workList/m:work/m:identifier[@type='melo-work-id']"))
    catalogue = _txt(one("m:meiHead/m:workList/m:work/m:identifier[@type='catalogue']"))

    changes = []
    for ch in many("m:meiHead/m:revisionDesc/m:change"):
        if ch.get("label") == "melo-mei-generation":
            continue
        changes.append({"id": ch.get(XID), "date": ch.get("isodate"),
                        "phase": ch.get("label"),
                        "reason": _txt(one("m:changeDesc/m:p", ch))})

    # ---------- extMeta ----------
    rec = one("m:meiHead/m:extMeta/jm:record")
    timelines = many("jm:musicxml/jx:reference-timeline", rec) if rec is not None else []
    if len(timelines) != 1:
        raise ValueError('MEI version 5 requires one spelled composition reference timeline')
    model['reference_timeline'] = canonical_xml(timelines[0]).decode()
    jm_parts = many("jm:musicxml/jm:part", rec) if rec is not None else []
    melo_by_note = {}
    states_by_part = {}
    part_meta = {}
    for pe in jm_parts:
        pid = pe.get("ref").lstrip("#")
        part_meta[pid] = {
            "id": pe.get("part-id"), "name": pe.get("name"), "abbrev": pe.get("abbrev")}
        if pe.get('min-pitch-a') is not None or pe.get('max-pitch-a') is not None:
            low, high = int(pe.get('min-pitch-a')), int(pe.get('max-pitch-a'))
            if not 0 <= low <= high <= 127:
                raise ValueError('invalid source range bounds')
            part_meta[pid]['source_range'] = dict(low_key=low, high_key=high)
        sts = []
        for se in many("jm:state", pe):
            ss = one("jx:staff-state", se)
            st = {"measure": int(se.get("measure")) - 1, "off": se.get("off"),
                  "verbatim": canonical_xml(ss).decode(),
                  "parsed": parse_staff_state(ss)}
            chg = one("jx:change", se)
            if chg is not None:
                st["change"] = canonical_xml(chg).decode()
            sts.append(st)
        states_by_part[pid] = sts
        trajs = []
        for te in many("jm:trajectory", pe):
            tt = one("jx:tuning-trajectory", te)
            trajs.append({"measure": int(te.get("measure")) - 1,
                          "off": te.get("off"),
                          "staff": int(te.get("staff") or 1),
                          "verbatim": canonical_xml(tt).decode()})
        part_meta[pid]["trajectories"] = trajs
        for ne in many("jm:notes/jm:note", pe):
            px = one("jx:pitch", ne)
            melo_by_note[ne.get("ref").lstrip("#")] = [int(px.get("n-per")),
                                                       int(px.get("n-gen"))]

    measure_lens = {}
    if rec is not None:
        for me in many("jm:musicxml/jm:measures/jm:measure", rec):
            measure_lens[me.get("ref").lstrip("#")] = me.get("len")
        harm_exact = {}
        harm_evidence = {}
        for ev in many("jm:musicxml/jm:harmony/jm:event", rec):
            hid = ev.get("harm").lstrip("#")
            proofs = many("jm:chord-evidence", ev)
            if hid in harm_exact or len(proofs) > 1:
                raise ValueError("duplicate harmony evidence carrier")
            harm_evidence[hid] = proofs[0] if proofs else None
            harm_exact[ev.get("harm").lstrip("#")] = (int(ev.get("measure")) - 1,
                                                      ev.get("off"))
        tempo_exact = []
        for ev in many("jm:musicxml/jm:tempo/jm:event", rec):
            tempo_exact.append({"m": int(ev.get("measure")) - 1,
                                "off": ev.get("off"),
                                "beat_unit": ev.get("beat-unit"),
                                "per_minute": ev.get("per-minute"),
                                "sound_tempo": ev.get("sound-tempo")})
        model["tempo"] = tempo_exact
        sup = one("jm:musicxml/jm:source-supplement", rec)
        if sup is not None:
            resources = []
            for se in many("jm:source", sup):
                ref = se.get("ref").lstrip("#")
                src = sources.get(ref, {})
                resources.append({"role": se.get("role"),
                                  "uri": src.get("uri"),
                                  "media_type": src.get("media-type"),
                                  "sha256": src.get("sha-256"),
                                  "text": se.text or None})
            model["provenance"] = {"strict": sup.get("strict") == "true",
                                   "resources": resources}
        ee = one("jm:musicxml/jm:encoding", rec)
        if ee is not None:
            model["encoding"] = {
                "software": software,
                "date": ee.get("date"),
                "supports": [
                    {"element": s.get("element"), "type": s.get("type"),
                     "attribute": s.get("attribute"), "value": s.get("value")}
                    for s in many("jm:supports", ee)],
            }
        model["misc"] = [{"name": me_.get("name"), "value": me_.text}
                         for me_ in many("jm:musicxml/jm:misc", rec)]

    # ---------- score-level annots ----------
    ambit = one("//m:score/m:annot[@type='melo-tonic-ambit']")
    model["tonic_ambit"] = _txt(ambit)
    mel = one("//m:score/m:annot[@type='melo-melody-part']")
    model["melody_part"] = _txt(mel)
    fr = one("//m:score/m:annot[@type='melo-focused-review']")
    fr_reasons = [p.text for p in many("m:p", fr)] if fr is not None else []

    # ---------- parts ----------
    init_sdef = one("//m:score/m:scoreDef")
    staffdefs = many(".//m:staffDef", init_sdef) if init_sdef is not None else []
    part_counts, part_seen = {}, {}
    for sd in staffdefs:
        source = part_meta.get(sd.get(XID), {}).get('id') or sd.get(XID)
        part_counts[source] = part_counts.get(source, 0) + 1
    for sd in staffdefs:
        sdid = sd.get(XID)
        meta = part_meta.get(sdid, {})
        meta["_sdid"] = sdid
        source_part = meta.get('id') or sdid
        source_staff = part_seen.get(source_part, 0) + 1
        part_seen[source_part] = source_staff
        key = None
        ks = one("m:keySig", sd)
        sig = None
        mode = None
        if ks is not None:
            sig = ks.get("sig")
            mode = ks.get("mode")
        elif sd.get("keysig"):
            sig = sd.get("keysig")
        if sig is not None:
            fifths = 0 if sig == "0" else (int(sig[:-1]) * (1 if sig.endswith("s") else -1))
            key = {"fifths": fifths, "mode": mode}
        clef = None
        shape = sd.get("clef.shape")
        line = sd.get("clef.line")
        dis = sd.get("clef.dis")
        dis_place = sd.get("clef.dis.place")
        cl = one("m:clef", sd)
        if cl is not None:
            shape = cl.get("shape")
            line = cl.get("line")
            dis = cl.get("dis")
            dis_place = cl.get("dis.place")
        if shape:
            oc = 0
            if dis:
                oc = {8: 1, 15: 2, 22: 3}.get(int(dis), 0)
                if dis_place == "below":
                    oc = -oc
            clef = {"sign": shape,
                    "line": int(line) if line else None,
                    "octave_change": oc}
        model["parts"].append({
            "id": source_part if part_counts[source_part] == 1 else f'{source_part}-s{source_staff}',
            "source_part": source_part,
            "source_staff": source_staff,
            "source_range": meta.get('source_range'),
            "name": _txt(one("m:label", sd)) or _txt(one("m:label", sd.getparent())),
            "abbrev": _txt(one("m:labelAbbr", sd)) or _txt(one("m:labelAbbr", sd.getparent())),
            "clef": clef, "key": key,
            "states": states_by_part.get(sdid, []),
            "notes": [],
            "trajectories": meta.get("trajectories", []),
        })

    # ---------- measures and layers ----------
    def meter_of(el):
        if el is None:
            return None
        ms_ = one("m:meterSig", el)
        if ms_ is not None:
            if ms_.get("count"):
                return {"beats": int(ms_.get("count")), "beat_type": int(ms_.get("unit"))}
            sym_ = ms_.get("sym")
            if sym_ == "common":
                return {"beats": 4, "beat_type": 4}
            if sym_ == "cut":
                return {"beats": 2, "beat_type": 2}
        if el.get("meter.count"):
            return {"beats": int(el.get("meter.count")),
                    "beat_type": int(el.get("meter.unit"))}
        sym_ = el.get("meter.sym")
        if sym_ == "common":
            return {"beats": 4, "beat_type": 4}
        if sym_ == "cut":
            return {"beats": 2, "beat_type": 2}
        return None

    init_meter = meter_of(one("//m:score/m:scoreDef"))
    if init_meter is None:
        for sd_ in many("//m:score/m:scoreDef//m:staffDef"):
            init_meter = meter_of(sd_)
            if init_meter:
                break
    section = one("//m:score/m:section")
    pending_time = init_meter
    fermata_ids = set()
    for f in many(".//m:fermata", section):
        fermata_ids.add((f.get("startid") or "").lstrip("#"))
    tie_start_ids = set()
    tie_stop_ids = set()
    for tie_el in many(".//m:tie", section):
        tie_start_ids.add((tie_el.get("startid") or "").lstrip("#"))
        tie_stop_ids.add((tie_el.get("endid") or "").lstrip("#"))

    note_by_id = {}
    harm_entries = []
    native_tempi = []
    last_meter = init_meter
    pending_keys = {}
    # Count written bars once, including score changes inside numbered endings.
    # Repeats are never expanded on the exact annotation timeline.
    def written_order(container):
        for child in container:
            if child.tag in (M + 'ending', M + 'section'):
                yield from written_order(child)
            elif isinstance(child.tag, str):
                yield child

    for el in written_order(section):
        tag = etree.QName(el).localname
        if tag == "scoreDef":
            mt = meter_of(el)
            if mt is None:
                for sd_ in many(".//m:staffDef", el):
                    mt = meter_of(sd_)
                    if mt:
                        break
            if mt is not None:
                pending_time = mt

            def key_of(node):
                ks_ = one("m:keySig", node)
                sig_ = mode_ = None
                if ks_ is not None:
                    sig_ = ks_.get("sig")
                    mode_ = ks_.get("mode")
                elif node.get("keysig"):
                    sig_ = node.get("keysig")
                if sig_ is None:
                    return None
                fifths_ = 0 if sig_ == "0" else (
                    int(sig_[:-1]) * (1 if sig_.endswith("s") else -1))
                return {"fifths": fifths_, "mode": mode_}

            uniform_key = key_of(el)
            if uniform_key is not None:
                for pi_ in range(len(model["parts"])):
                    pending_keys.setdefault(pi_, uniform_key)
            for sd_ in many("m:staffGrp/m:staffDef", el):
                k_ = key_of(sd_)
                if k_ is not None and sd_.get("n"):
                    pending_keys[int(sd_.get("n")) - 1] = k_
            continue
        if tag != "measure":
            continue
        midx = len(model["measures"])
        for pi_, k_ in pending_keys.items():
            model["parts"][pi_].setdefault("key_changes", []).append(
                {"measure": midx, "off": "0/1", **k_})
        pending_keys = {}
        mid = el.get(XID)
        barline = {}
        right = el.get("right")
        if right == "rptend":
            barline["right"] = {"style": "light-heavy", "repeat": "backward"}
        elif right == "end":
            barline["right"] = {"style": "light-heavy"}
        elif right == "dbl":
            barline["right"] = {"style": "light-light"}
        if el.get("left") == "rptstart":
            barline["left"] = {"style": "heavy-light", "repeat": "forward"}
        mlen = measure_lens.get(mid)
        minfo = {"number": el.get("n"),
                 "implicit": el.get("metcon") == "false",
                 "time": pending_time, "barline": barline,
                 "len": mlen}
        pending_time = None
        model["measures"].append(minfo)

        for staff in many("m:staff", el):
            pidx = int(staff.get("n")) - 1
            part = model["parts"][pidx]
            for layer in many("m:layer", staff):
                voice = layer.get("n")
                cursor = Fraction(0)

                def layer_events(node, in_grace=False, timing_ratio=Fraction(1)):
                    for child in node:
                        ctag = etree.QName(child).localname
                        if ctag == 'tuplet':
                            ratio = Fraction(int(child.get('numbase', '2')), int(child.get('num', '3')))
                            if ratio <= 0:
                                raise ValueError('tuplet timing ratio must be positive')
                            yield from layer_events(child, in_grace, timing_ratio * ratio)
                        elif ctag == "fTrem":
                            # Both alternating events display the full span.
                            # Share it equally, including inside a tuplet.
                            yield from layer_events(child, in_grace, timing_ratio / 2)
                        elif ctag in ("beam", "bTrem"):
                            yield from layer_events(child, in_grace, timing_ratio)
                        elif ctag == "graceGrp":
                            slashed = child.get("grace") == "unacc"
                            yield from layer_events(child, (True, slashed), timing_ratio)
                        else:
                            yield child, in_grace, timing_ratio

                for ev, in_grace_grp, timing_ratio in layer_events(layer):
                    etag = etree.QName(ev).localname
                    if etag == "keySig":
                        sig_ = ev.get("sig")
                        if sig_ is not None:
                            fifths_ = 0 if sig_ == "0" else (
                                int(sig_[:-1]) * (1 if sig_.endswith("s") else -1))
                            part.setdefault("key_changes", []).append(
                                {"measure": midx, "off": frac_str(cursor),
                                 "fifths": fifths_, "mode": ev.get("mode")})
                        continue
                    if etag == "clef":
                        oc_ = 0
                        if ev.get("dis"):
                            oc_ = {8: 1, 15: 2, 22: 3}.get(int(ev.get("dis")), 0)
                            if ev.get("dis.place") == "below":
                                oc_ = -oc_
                        part.setdefault("clef_changes", []).append(
                            {"measure": midx, "off": frac_str(cursor),
                             "sign": ev.get("shape"),
                             "line": int(ev.get("line")) if ev.get("line") else None,
                             "octave_change": oc_})
                        continue
                    if etag == "space":
                        cursor += _dur_ql(ev.get("dur"), int(ev.get("dots") or 0)) * timing_ratio
                        continue
                    if etag == "mRest":
                        nid = ev.get(XID)
                        note = {"m": midx, "off": frac_str(cursor),
                                "dur": mlen, "voice": voice, "rest": True,
                                "measure_rest": True, "grace": False,
                                "grace_slash": False, "chord": False,
                                "type": None, "dots": 0, "pitch": None,
                                "melo": None, "tie": [False, False],
                                "fermata": nid in fermata_ids, "lyrics": []}
                        target = model['parts'][int(ev.get('staff', str(pidx + 1))) - 1]
                        target["notes"].append(note)
                        note_by_id[nid] = note
                        cursor += Fraction(mlen)
                        continue
                    if etag == "rest":
                        nid = ev.get(XID)
                        d = _dur_ql(ev.get("dur"), int(ev.get("dots") or 0)) * timing_ratio
                        note = {"m": midx, "off": frac_str(cursor),
                                "dur": frac_str(d), "voice": voice, "rest": True,
                                "measure_rest": False, "grace": False,
                                "grace_slash": False, "chord": False,
                                "type": DUR_INV[ev.get("dur")],
                                "dots": int(ev.get("dots") or 0), "pitch": None,
                                "timing_ratio": frac_str(timing_ratio),
                                "melo": None, "tie": [False, False],
                                "fermata": nid in fermata_ids, "lyrics": []}
                        target = model['parts'][int(ev.get('staff', str(pidx + 1))) - 1]
                        target["notes"].append(note)
                        note_by_id[nid] = note
                        cursor += d
                        continue
                    if etag in ("note", "chord"):
                        if etag == "chord":
                            members = many("m:note", ev)
                            cdur = ev.get("dur")
                            cdots = int(ev.get("dots") or 0)
                        else:
                            members = [ev]
                            cdur = ev.get("dur")
                            cdots = int(ev.get("dots") or 0)
                        d = _dur_ql(cdur, cdots) * timing_ratio
                        grace = ev.get("grace") is not None or members[0].get("grace") is not None or bool(in_grace_grp)
                        grp_slash = isinstance(in_grace_grp, tuple) and in_grace_grp[1]
                        for i, ne in enumerate(members):
                            nid = ne.get(XID)
                            alter = None
                            if ne.get("accid.ges"):
                                alter = ACCID_INV[ne.get("accid.ges")]
                            elif ne.get("accid"):
                                alter = ACCID_INV[ne.get("accid")]
                            else:
                                acc = one("m:accid", ne)
                                if acc is not None:
                                    a_ = acc.get("accid.ges") or acc.get("accid")
                                    if a_ in ACCID_INV:
                                        alter = ACCID_INV[a_]
                                    elif a_ == "n":
                                        alter = None
                            tie = ne.get("tie")
                            lyr = []
                            for verse in many("m:verse", ne):
                                syl = one("m:syl", verse)
                                wp = syl.get("wordpos")
                                syllabic = SYL_INV.get(wp, "single") if wp else "single"
                                lyr.append({"number": verse.get("n") or "1",
                                            "syllabic": syllabic,
                                            "text": syl.text,
                                            "extend": syl.get("con") == "u"
                                            or verse.get("label") == "melo-extend"})
                            note = {"m": midx, "off": frac_str(cursor),
                                    "dur": frac_str(Fraction(0) if grace else d),
                                    "voice": voice, "rest": False,
                                    "measure_rest": False,
                                    "grace": grace,
                                    "grace_slash": ne.get("stem.mod") == "1slash"
                                    or ne.get("grace") == "unacc" or ev.get("grace") == "unacc" or grp_slash,
                                    "chord": i > 0,
                                    "type": DUR_INV[cdur],
                                    "dots": cdots,
                                    "timing_ratio": frac_str(timing_ratio),
                                    "pitch": [ne.get("pname").upper(), alter,
                                              int(ne.get("oct"))],
                                    "melo": melo_by_note.get(nid),
                                    "tie": [tie in ("i", "m") or nid in tie_start_ids,
                                            tie in ("t", "m") or nid in tie_stop_ids],
                                    "fermata": nid in fermata_ids, "lyrics": lyr}
                            target = model['parts'][int(ne.get('staff', ev.get('staff', str(pidx + 1)))) - 1]
                            target["notes"].append(note)
                            note_by_id[nid] = note
                        if not grace:
                            cursor += d

        for te_ in many("m:tempo", el):
            ts_ = te_.get("tstamp")
            if ts_ is None or te_.get("midi.bpm") is None:
                continue
            meter_ = minfo["time"] or last_meter or {"beats": 4, "beat_type": 4}
            off_ = (Fraction(ts_) - 1) * Fraction(4, meter_["beat_type"])
            native_tempi.append({"m": midx, "off": frac_str(off_),
                                 "beat_unit": None, "per_minute": None,
                                 "sound_tempo": te_.get("midi.bpm")})
        if minfo["time"]:
            last_meter = minfo["time"]

        for harm in many("m:harm[contains(concat(' ', normalize-space(@type), ' '), ' melo-chord-name ')]", el):
            hid = harm.get(XID)
            hm, hoff = harm_exact[hid]
            harm_entries.append({
                "m": hm, "off": hoff, "name": harm.text,
                "staff": int(harm.get("staff")),
                "part": model["parts"][int(harm.get("staff")) - 1]["id"],
            })
            proof = read_evidence(harm_evidence.get(hid), harm.text)
            if proof is not None:
                harm_entries[-1]["chord_evidence"] = proof

    # document order; jm:harmony carries the exact rational timing per id
    model["harmony"] = harm_entries
    if not model["tempo"]:
        model["tempo"] = native_tempi

    starts = []
    acc = Fraction(0)
    for mi in model["measures"]:
        starts.append(acc)
        acc += Fraction(mi["len"])
    model["_measure_starts"] = [frac_str(s) for s in starts]

    # ---------- review reconstruction ----------
    rv = one("jm:review", rec) if rec is not None else None
    if rv is not None:
        work = decode_value(one("jm:work/jm:o", rv))
        work["work_id"] = work_id
        work["catalogue"] = catalogue
        src = sources.get("src-score", {})
        set_field(work, "source.score_path", src.get("uri"))
        set_field(work, "source.score_sha256", src.get("sha-256"))
        set_field(work, "source.score_revision", src.get("revision"))
        src = sources.get("src-analysis", {})
        set_field(work, "source.analysis_path", src.get("uri"))
        set_field(work, "source.analysis_sha256", src.get("sha-256"))
        set_field(work, "source.analysis_revision", src.get("revision"))
        set_field(work, "focused_review.reasons", fr_reasons)
        audits = []
        audit_recs = {a.get("change").lstrip("#"): decode_value(one("jm:o", a))
                      for a in many("jm:audit", rv)}
        for ch in changes:
            extra = audit_recs.get(ch["id"], {})
            audits.append({"date": ch["date"], "phase": ch["phase"],
                           "field": extra.get("field"),
                           "prior_value": extra.get("prior_value"),
                           "new_value": extra.get("new_value"),
                           "reason": ch["reason"]})
        work["audit_history"] = audits

        from .meiwrite import unesc_target
        adj_annots = {a.get(XID): a for a in
                      many("//m:measure/m:annot[@type='melo-adjudication']")}
        transitions = []
        for te in many("jm:adjudication", rv):
            aid = te.get("annot").lstrip("#")
            t = decode_value(one("jm:o", te))
            a = adj_annots[aid]
            t["work_id"] = work_id
            cls = a.get("class")
            t["final_outcome"] = cls.rsplit(".", 1)[-1]
            notes = []
            evidence = []
            sa_path = None
            for p in many("m:p", a):
                ptrs = many("m:ptr", p)
                if ptrs:
                    for ptr in ptrs:
                        if ptr.get("type") == "melo-evidence":
                            evidence.append(unesc_target(ptr.get("target")))
                        elif ptr.get("type") == "melo-source-analysis":
                            sa_path = unesc_target(ptr.get("target"))
                else:
                    notes.append(p.text)
            set_field(t, "musical_review.notes", notes)
            set_field(t, "musical_review.reviewer", reviewers[a.get("resp").lstrip("#")])
            t["candidate_evidence"] = evidence
            set_field(t, "source_analysis.path", sa_path)
            transitions.append(t)
        # jm:adjudication document order is the register order
        review = {"work": work, "transitions": transitions,
                  "schema": rv.get("schema"), "review_agent": review_agent}

    for part in model['parts']:
        for field in ('clef_changes', 'key_changes'):
            if field in part:
                part[field].sort(key=lambda change: (change['measure'], Fraction(change['off'])))
    return model, review
