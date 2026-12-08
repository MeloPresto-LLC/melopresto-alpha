"""Parse a MeloPresto MusicXML version 5 file into the neutral semantic model.

The model is a plain-dict structure shared by the MEI writer, the MEI reader,
and the snapshot extractor, with exact score time kept as Fraction quarter-note
offsets. Visual-only content (print, defaults, credits, fonts, layout, stems,
beams) is deliberately not part of the model; spec/MAPPING.md declares it a
non-semantic layout difference.
"""

import re
from copy import deepcopy
from fractions import Fraction
from lxml import etree

from . import JX_NS
from .evidence import read_evidence


def _frac(n, d):
    """Exact rational n/d where n may be a decimal string (Pull Request 20
    preserves exact MeloPresto analysis timing as fractional division offsets)."""
    from decimal import Decimal
    return Fraction(Decimal(n)) / Fraction(int(d))


def frac_str(f):
    f = Fraction(f)
    return f"{f.numerator}/{f.denominator}"


def _norm_alter(text):
    """Alter normalized so that 0 and absent are one value (None), and
    integral values are ints."""
    if text is None:
        return None
    v = float(text)
    if v == int(v):
        v = int(v)
    return v if v != 0 else None


def _jx(tag):
    return f"{{{JX_NS}}}{tag}"


def parse_staff_state(el):
    """Parse a jx:staff-state element into a comparable dict (used for
    projection checks and snapshots; the verbatim XML remains the carrier)."""
    st = {
        "scale": [s.text for s in el.find(_jx("scale"))],
        "collection_rotation": int(el.findtext(_jx("collection-rotation"))),
        "mode_rotation": int(el.findtext(_jx("mode-rotation"))),
        "generator_cents": el.findtext(_jx("generator-cents")),
        "period_cents": el.findtext(_jx("period-cents")),
    }
    # The optional Tone Diamond point, carried verbatim and compared here.
    point = el.find(_jx("tone-diamond"))
    st["tone_diamond"] = None if point is None else {"x": point.get("x"), "y": point.get("y")}
    emb = el.find(_jx("embedding"))
    st["embedding"] = [int(emb.get("large-steps")), int(emb.get("small-steps"))]
    ext = el.find(_jx("extent"))
    st["extent"] = {
        "lower": [int(ext.get("lower-n-per")), int(ext.get("lower-n-gen"))],
        "upper": [int(ext.get("upper-n-per")), int(ext.get("upper-n-gen"))],
    }
    st["tonic_ambit"] = el.findtext(_jx("tonic-ambit"))
    if el.find(_jx('reference')) is not None:
        raise ValueError('version 5 stores the reference only in the composition timeline')
    return st


def canonical_xml(el):
    """Canonical serialization of a verbatim-embedded element: whitespace
    between elements dropped, attributes sorted by c14n, and the MeloPresto
    MusicXML namespace bound to the fixed prefix jx so that the string is
    identical no matter which prefix the source document used."""
    def norm_num(value):
        # The Kernel canonicalizes numeric spellings; a canonicalizing
        # reader equates 700 and 700.0 (musicxml-melo schema/melopresto-extension.md), so canonical
        # serialization strips insignificant trailing zeros.
        if re.fullmatch(r"-?[0-9]+\.[0-9]*", value):
            value = value.rstrip("0").rstrip(".")
            if value in ("", "-"):
                value += "0"
        return value

    def rebuild(src, parent=None):
        qn = etree.QName(src)
        if parent is None:
            dst = etree.Element(f"{{{qn.namespace}}}{qn.localname}",
                                nsmap={"jx": JX_NS})
        else:
            dst = etree.SubElement(parent, f"{{{qn.namespace}}}{qn.localname}")
        for k in sorted(src.keys()):
            if parent is None and qn.localname == 'staff-state' and k == 'number':
                continue  # The owning physical staff carries this identity.
            dst.set(k, norm_num(src.get(k)))
        text = (src.text or "").strip()
        if text and not len(src):
            dst.text = norm_num(text)
        for child in src:
            rebuild(child, dst)
        return dst

    clone = rebuild(el)
    return etree.tostring(clone, method="c14n2")


def parse_melo_musicxml(path):
    tree = etree.parse(str(path))
    root = tree.getroot()
    assert root.tag == "score-partwise", f"not score-partwise: {root.tag}"

    timelines = root.findall(_jx('reference-timeline'))
    if len(timelines) != 1 or any(isinstance(e.tag, str) and e.tag.startswith('{urn:melopresto:musicxml:4}') for e in root.iter()):
        raise ValueError('MEI conversion requires version 5 with one spelled composition reference timeline')
    model = {
        "reference_timeline": canonical_xml(timelines[0]).decode(),
        "work": {
            "work_title": root.findtext("work/work-title"),
            "movement_title": root.findtext("movement-title"),
            "composer": None,
        },
        "melody_part": None,
        "provenance": None,
        "parts": [],
        "measures": [],
        "harmony": [],
        "tempo": [],
    }

    ident = root.find("identification")
    if ident is not None:
        for cr in ident.findall("creator"):
            if cr.get("type") in ("composer", "lyricist") and cr.text:
                model["work"][cr.get("type")] = cr.text
        enc = ident.find("encoding")
        if enc is not None:
            model["encoding"] = {
                "software": [s.text for s in enc.findall("software")],
                "date": enc.findtext("encoding-date"),
                "supports": [
                    {"element": s.get("element"), "type": s.get("type"),
                     "attribute": s.get("attribute"), "value": s.get("value")}
                    for s in enc.findall("supports")
                ],
            }
        model["misc"] = [
            {"name": f.get("name"), "value": f.text}
            for f in ident.findall("miscellaneous/miscellaneous-field")
        ]
        mp = ident.find(_jx("melody-part"))
        model["melody_part"] = mp.text if mp is not None else None
        prov = ident.find(_jx("provenance"))
        if prov is not None:
            model["provenance"] = {
                "strict": prov.get("fallback-profile") == "strict",
                "resources": [
                    {
                        "role": r.get("role"),
                        "uri": r.get("uri"),
                        "media_type": r.get("media-type"),
                        "sha256": r.get("sha-256"),
                        "text": (r.text or None),
                    }
                    for r in prov.findall(_jx("resource"))
                ],
            }

    # Part list
    part_meta = {}
    order = []
    for sp in root.findall("part-list/score-part"):
        pid = sp.get("id")
        order.append(pid)
        part_meta[pid] = {
            "id": pid,
            "name": sp.findtext("part-name"),
            "abbrev": sp.findtext("part-abbreviation"),
        }

    measures_global = None

    for pidx, pel in enumerate(root.findall("part")):
        pid = pel.get("id")
        meta = part_meta[pid]
        part = {
            "id": pid,
            "name": meta["name"],
            "abbrev": meta["abbrev"],
            "clef": None,
            "key": None,
            "states": [],
            "notes": [],
            "trajectories": [],
            "staff_count": 1,
            "staff_keys": [],
            "staff_clefs": [],
        }
        divisions = None
        measures = []
        cur_time = None

        for midx, mel in enumerate(pel.findall("measure")):
            minfo = {
                "number": mel.get("number"),
                "implicit": mel.get("implicit") == "yes",
                "time": None,
                "barline": {},
                "len": Fraction(0),
            }
            cursor = Fraction(0)   # quarter notes from measure start
            max_cursor = Fraction(0)
            pending_chord_offset = None
            last_event_dur = Fraction(0)

            for el in mel:
                tag = el.tag
                if tag == "attributes":
                    part['staff_count'] = max(part['staff_count'], int(el.findtext('staves') or 1))
                    d = el.findtext("divisions")
                    if d is not None:
                        divisions = int(d)
                    for k in el.findall("key"):
                        key = {"fifths": int(k.findtext("fifths")),
                               "mode": k.findtext("mode")}
                        part['staff_keys'].append(dict(staff=int(k.get('number', '0')),
                            measure=midx, off=frac_str(cursor), **key))
                    t = el.find("time")
                    if t is not None:
                        cur_time = (int(t.findtext("beats")), int(t.findtext("beat-type")))
                        minfo["time"] = {"beats": cur_time[0], "beat_type": cur_time[1]}
                    for c in el.findall("clef"):
                        clef = {"sign": c.findtext("sign"),
                                "line": int(c.findtext("line")) if c.findtext("line") else None,
                                "octave_change": int(c.findtext("clef-octave-change") or 0)}
                        part['staff_clefs'].append(dict(staff=int(c.get('number', '1')),
                            measure=midx, off=frac_str(cursor), **clef))
                    for ss in el.findall(_jx("staff-state")):
                        part["states"].append({
                            "staff": int(ss.get('number', '1')),
                            "measure": midx,
                            "off": frac_str(cursor),
                            "verbatim": canonical_xml(ss).decode(),
                            "parsed": parse_staff_state(ss),
                        })
                        ch = None  # jx:change sits right after its staff-state
                        nxt = ss.getnext()
                        if nxt is not None and nxt.tag == _jx("change"):
                            ch = canonical_xml(nxt).decode()
                        if ch:
                            part["states"][-1]["change"] = ch
                elif tag == "note":
                    dur_t = el.findtext("duration")
                    dur = _frac(dur_t, divisions) if dur_t is not None else Fraction(0)
                    is_chord = el.find("chord") is not None
                    if is_chord:
                        off = pending_chord_offset
                    else:
                        off = cursor
                        pending_chord_offset = cursor
                    rest = el.find("rest")
                    pitch = el.find("pitch")
                    jp = el.find(_jx("pitch"))
                    tie_start = any(t.get("type") == "start" for t in el.findall("tie"))
                    tie_stop = any(t.get("type") == "stop" for t in el.findall("tie"))
                    lyr = []
                    for ly in el.findall("lyric"):
                        lyr.append({
                            "number": ly.get("number") or "1",
                            "syllabic": ly.findtext("syllabic"),
                            "text": ly.findtext("text"),
                            "extend": ly.find("extend") is not None,
                        })
                    grace = el.find("grace")
                    note = {
                        "staff": int(el.findtext('staff') or 1),
                        "m": midx,
                        "off": frac_str(off),
                        "dur": frac_str(dur),
                        "voice": el.findtext("voice") or "1",
                        "rest": rest is not None,
                        "measure_rest": rest is not None and rest.get("measure") == "yes",
                        "grace": grace is not None,
                        "grace_slash": grace is not None and grace.get("slash") == "yes",
                        "chord": is_chord,
                        "type": el.findtext("type"),
                        "dots": len(el.findall("dot")),
                        "timing_ratio": frac_str(Fraction(
                            int(el.findtext('time-modification/normal-notes') or 1),
                            int(el.findtext('time-modification/actual-notes') or 1))),
                        "tuplet_start": bool(el.findall("notations/tuplet[@type='start']")),
                        "tuplet_stop": bool(el.findall("notations/tuplet[@type='stop']")),
                        "pitch": None,
                        "melo": None,
                        "tie": [tie_start, tie_stop],
                        "fermata": el.find("notations/fermata") is not None,
                        "lyrics": lyr,
                    }
                    if pitch is not None:
                        note["pitch"] = [pitch.findtext("step"),
                                         _norm_alter(pitch.findtext("alter")),
                                         int(pitch.findtext("octave"))]
                    if jp is not None:
                        note["melo"] = [int(jp.get("n-per")), int(jp.get("n-gen"))]
                    part["notes"].append(note)
                    if not is_chord and grace is None:
                        cursor += dur
                        last_event_dur = dur
                    max_cursor = max(max_cursor, cursor)
                elif tag == "backup":
                    cursor -= _frac(el.findtext("duration"), divisions)
                    pending_chord_offset = None
                elif tag == "forward":
                    cursor += _frac(el.findtext("duration"), divisions)
                    pending_chord_offset = None
                    max_cursor = max(max_cursor, cursor)
                elif tag == "harmony":
                    name_el = el.find(_jx("chord-name"))
                    off_el = el.findtext("offset")
                    hoff = cursor - last_event_dur if False else cursor
                    # MusicXML: harmony applies at the current musical position;
                    # optional offset (divisions) shifts it.
                    if off_el is not None:
                        hoff = cursor + _frac(off_el, divisions)
                    if name_el is not None:
                        model["harmony"].append({
                            "m": midx,
                            "off": frac_str(hoff),
                            "name": name_el.text,
                            "staff": int(el.findtext("staff") or 1),
                            "part": pid,
                        })
                        proofs = el.findall(_jx("chord-evidence"))
                        if len(proofs) > 1:
                            raise ValueError("duplicate chord evidence carrier")
                        proof = read_evidence(proofs[0] if proofs else None, name_el.text)
                        if proof is not None:
                            model["harmony"][-1]["chord_evidence"] = proof
                elif tag == "direction":
                    traj = el.find(f"direction-type/{_jx('tuning-trajectory')}")
                    if traj is not None:
                        toff = cursor
                        d_off = el.findtext("offset")
                        if d_off is not None:
                            toff = cursor + _frac(d_off, divisions)
                        # canonical MeloPresto MEI basis: 960 divisions per quarter
                        clone = etree.fromstring(etree.tostring(traj))
                        for seg in clone.findall(_jx("segment")):
                            quarters = _frac(seg.get("duration-divisions"), divisions)
                            div = quarters * 960
                            if div.denominator != 1:
                                raise ValueError("trajectory duration does not fit the 960-division basis")
                            seg.set("duration-divisions", str(div.numerator))
                        part["trajectories"].append({
                            "measure": midx, "off": frac_str(toff),
                            "staff": int(el.findtext("staff") or 1),
                            "verbatim": canonical_xml(clone).decode(),
                        })
                    metro = el.find("direction-type/metronome")
                    snd = el.find("sound")
                    if metro is not None or (snd is not None and snd.get("tempo")):
                        model["tempo"].append({
                            "m": midx,
                            "off": frac_str(cursor),
                            "beat_unit": metro.findtext("beat-unit") if metro is not None else None,
                            "per_minute": metro.findtext("per-minute") if metro is not None else None,
                            "sound_tempo": snd.get("tempo") if snd is not None else None,
                        })
                elif tag == "sound":
                    if el.get("tempo"):
                        model["tempo"].append({
                            "m": midx, "off": frac_str(cursor),
                            "beat_unit": None, "per_minute": None,
                            "sound_tempo": el.get("tempo"),
                        })
                elif tag == "barline":
                    style = el.findtext("bar-style")
                    rep = el.find("repeat")
                    loc = el.get("location") or "right"
                    b = minfo["barline"].setdefault(loc, {})
                    if style:
                        b["style"] = style
                    if rep is not None:
                        b["repeat"] = rep.get("direction")

            minfo["len"] = max_cursor
            measures.append(minfo)

        if measures_global is None:
            measures_global = measures
            model["measures"] = [
                {"number": mi["number"], "implicit": mi["implicit"],
                 "time": mi["time"], "barline": mi["barline"],
                 "len": frac_str(mi["len"])}
                for mi in measures
            ]
        model["parts"].append(part)

    _split_staves(model)
    # Absolute-offset helper table (quarter notes at each measure start),
    # from the first part's measure lengths.
    starts = []
    acc = Fraction(0)
    for mi in model["measures"]:
        starts.append(acc)
        acc += Fraction(mi["len"])
    model["_measure_starts"] = [frac_str(s) for s in starts]
    return model


def _split_staves(model):
    """Use one model row per physical staff, retaining original part grouping."""
    physical, lookup = [], {}
    for part in model['parts']:
        numbers = {1, part['staff_count']}
        numbers.update(n['staff'] for n in part['notes'])
        numbers.update(s['staff'] for s in part['states'])
        count = max(numbers)
        for number in range(1, count + 1):
            staff = {k: deepcopy(v) for k, v in part.items()
                     if k not in ('notes', 'states', 'trajectories', 'staff_count', 'staff_keys', 'staff_clefs')}
            staff.update(source_part=part['id'], source_staff=number,
                         id=part['id'] if count == 1 else f"{part['id']}-s{number}")
            for key in ('notes', 'states'):
                staff[key] = [{k: deepcopy(v) for k, v in item.items() if k != 'staff'}
                              for item in part[key] if item['staff'] == number]
            for index, note in enumerate(staff['notes']):
                if note['chord'] and (index == 0 or any(note[k] != staff['notes'][index - 1][k] for k in ('m', 'off', 'voice'))):
                    note['chord'] = False
            for singular, plural in (('key', 'keys'), ('clef', 'clefs')):
                events = [{k: v for k, v in event.items() if k != 'staff'} for event in part['staff_' + plural]
                          if event['staff'] in (0, number)]
                opening = next((event for event in events if event['measure'] == 0 and Fraction(event['off']) == 0), None)
                staff[singular] = None if opening is None else {k: v for k, v in opening.items() if k not in ('measure', 'off')}
                staff[singular + '_changes'] = [event for event in events if event is not opening]
            ordinal = len(physical) + 1
            staff['trajectories'] = [dict(t, staff=ordinal) for t in part['trajectories'] if t['staff'] == number]
            lookup[part['id'], number] = (staff['id'], ordinal)
            physical.append(staff)
    for harmony in model['harmony']:
        harmony['part'], harmony['staff'] = lookup[harmony['part'], harmony['staff']]
    model['parts'] = physical
