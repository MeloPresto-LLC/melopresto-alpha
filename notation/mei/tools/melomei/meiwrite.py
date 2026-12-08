"""Emit a self-contained MeloPresto MEI file from the neutral model plus the
per-work review slice. See spec/MAPPING.md for the carrier table; identifier
scheme and timing rules are implemented exactly as specified there.
"""

import json
import urllib.parse
from datetime import date

from .extent import extent_hull
from fractions import Fraction
from lxml import etree

from . import MEI_NS, XML_NS, JM_NS, JX_NS, SCHEMA_URL, MEI_VERSION, TOOL_NAME, TOOL_VERSION
from .musicxml import frac_str
from .reviewio import (jm, encode_value, strip_fields,
                       WORK_NATIVE_FIELDS, TRANSITION_NATIVE_FIELDS)

M = "{%s}" % MEI_NS
XID = "{%s}id" % XML_NS

# MEI octave displacement vocabulary: one, two, or three octaves.
# A larger source clef-octave-change has no MEI carrier; the writer fails
# closed with a clear error rather than emitting invalid or lossy output.
DIS_MAP = {1: 8, 2: 15, 3: 22}
DIS_INV = {8: 1, 15: 2, 22: 3}


def dis_of(octave_change):
    if abs(octave_change) not in DIS_MAP:
        raise ValueError(
            f"clef-octave-change {octave_change} exceeds MEI's octave "
            "displacement vocabulary (one to three octaves); not representable")
    return DIS_MAP[abs(octave_change)]

DUR_MAP = {"long": "long", "breve": "breve", "whole": "1", "half": "2",
           "quarter": "4", "eighth": "8", "16th": "16", "32nd": "32",
           "64th": "64", "128th": "128", "256th": "256",
           "512th": "512", "1024th": "1024"}
DUR_INV = {v: k for k, v in DUR_MAP.items()}
# MEI 5.1 data.ACCIDENTAL.GESTURAL.basic: ss is double sharp;
# xs is a WRITTEN triple sharp and must never encode alteration +2.
ACCID_MAP = {3: "ts", 2: "ss", 1: "s", -1: "f", -2: "ff", -3: "tf"}
ACCID_INV = {v: k for k, v in ACCID_MAP.items()} | {"x": 2, "xs": 3, "sx": 3, "ns": 1, "nf": -1, "n": None}
SYL_WORDPOS = {"begin": "i", "middle": "m", "end": "t"}
SYL_INV = {v: k for k, v in SYL_WORDPOS.items()}

OUTCOMES = ["modulation", "tonicization", "ambiguous", "insufficient-evidence"]
AMBITS = ["tonic-bounded", "tonic-centered"]
MELODY = ["soprano", "alto", "tenor", "bass"]
AMBIGUITY = ["short-tonicization-vs-brief-modulation", "pivot-region",
             "conflicting-cadence-evidence", "insufficient-context"]


def esc_target(s):
    return urllib.parse.quote(s, safe="/#:._-~?=&%()")


def unesc_target(s):
    return urllib.parse.unquote(s)


def _el(parent, tag, **attrs):
    e = etree.SubElement(parent, M + tag)
    for k, v in attrs.items():
        if v is not None:
            e.set(k.replace("__", ":").replace("_", "."), str(v))
    return e


def _sid(e, xmlid):
    e.set(XID, xmlid)
    return e


def fmt_tstamp(off_quarters, meter):
    """MEI tstamp: 1 + offset in meter units."""
    beats, unit = meter
    ts = 1 + Fraction(off_quarters) * Fraction(unit, 4)
    if ts.denominator == 1:
        return str(ts.numerator)
    return repr(float(ts))


def parse_tstamp(ts, meter):
    beats, unit = meter
    return (Fraction(ts) - 1) * Fraction(4, unit)


def keysig_str(fifths):
    if fifths == 0:
        return "0"
    return f"{abs(fifths)}{'s' if fifths > 0 else 'f'}"


def dur_decompose(q):
    """Decompose a rational quarter-note length into (dur, dots) pairs for
    space filling. Greedy from largest."""
    q = Fraction(q)
    out = []
    units = [(Fraction(16), "long"), (Fraction(8), "breve"), (Fraction(4), "1"),
             (Fraction(2), "2"), (Fraction(1), "4"), (Fraction(1, 2), "8"),
             (Fraction(1, 4), "16"), (Fraction(1, 8), "32"), (Fraction(1, 16), "64"),
             (Fraction(1, 32), "128"), (Fraction(1, 64), "256"),
             (Fraction(1, 128), "512"), (Fraction(1, 256), "1024")]
    while q > 0:
        for base, name in units:
            if base <= q:
                if base * Fraction(3, 2) <= q:
                    out.append((name, 1))
                    q -= base * Fraction(3, 2)
                else:
                    out.append((name, 0))
                    q -= base
                break
        else:
            raise ValueError(f"cannot decompose duration {q}")
    return out


class MeiBuilder:
    def __init__(self, model, review, register_schema=None, generation_date=None):
        self.model = model
        self.review = review
        # MEI requires every revisionDesc/change to carry its date; the
        # generation entry is dated the day this file was written unless a
        # caller pins it (regenerated fixtures pin it for stable evidence).
        self.generation_date = generation_date or date.today().isoformat()
        self.work_id = review["work"]["work_id"] if review else None
        self.nsmap = {None: MEI_NS, "jm": JM_NS, "jx": JX_NS}
        self.meter_at = self._meter_table()
        self.measure_starts = [Fraction(s) for s in model["_measure_starts"]]

    def _meter_table(self):
        cur = None
        table = []
        for mi in self.model["measures"]:
            if mi["time"]:
                cur = (mi["time"]["beats"], mi["time"]["beat_type"])
            table.append(cur)
        return table

    # ---------- id helpers ----------
    def note_id(self, pidx, k):
        return f"n-{self.model['parts'][pidx]['id']}-{k}"

    def abs_to_measure(self, abs_q):
        abs_q = Fraction(abs_q)
        starts = self.measure_starts
        lens = [Fraction(mi["len"]) for mi in self.model["measures"]]
        for i in range(len(starts) - 1, -1, -1):
            if abs_q >= starts[i]:
                off = abs_q - starts[i]
                if off >= lens[i] and i + 1 < len(starts):
                    continue
                return i, off
        raise ValueError(f"offset {abs_q} outside score")

    # ---------- header ----------
    def build(self):
        mei = etree.Element(M + "mei", nsmap=self.nsmap)
        mei.set("meiversion", MEI_VERSION)
        head = _el(mei, "meiHead")
        self._file_desc(head)
        self._encoding_desc(head)
        self._work_list(head)
        self._ext_meta_placeholder = _el(head, "extMeta")
        self._revision_desc(head)
        music = _el(mei, "music")
        body = _el(music, "body")
        mdiv = _el(body, "mdiv")
        if self.model["work"]["movement_title"]:
            mdiv.set("label", self.model["work"]["movement_title"])
        score = _el(mdiv, "score")
        self._score_def(score)
        self._score_annots(score)
        self._section(score)
        self._ext_meta(self._ext_meta_placeholder)
        tree = etree.ElementTree(mei)
        pi = etree.ProcessingInstruction(
            "xml-model", f'href="{SCHEMA_URL}" type="application/xml" '
            'schematypens="http://relaxng.org/ns/structure/1.0"')
        mei.addprevious(pi)
        return tree

    def _reviewers(self):
        seen = []
        for t in (self.review["transitions"] if self.review else []):
            r = t["musical_review"]["reviewer"]
            if r not in seen:
                seen.append(r)
        return seen

    def _file_desc(self, head):
        fd = _el(head, "fileDesc")
        ts = _el(fd, "titleStmt")
        title = _el(ts, "title", type="main")
        movement_title = self.model["work"]["movement_title"]
        work_title = self.model["work"]["work_title"]
        title.text = movement_title or work_title or ""
        if not movement_title and work_title:
            # A usable display title must not invent a movement title on readback.
            title.set("corresp", "#work-title")
        credits = [(role, self.model["work"].get(role)) for role in ("composer", "lyricist")
                   if self.model["work"].get(role)]
        reviewers = self._reviewers()
        agent = self.review.get("review_agent") if self.review else None
        if reviewers or agent or credits:
            rs = _el(ts, "respStmt")
            for role, name in credits:
                _el(rs, "persName", role=role).text = name
            for i, r in enumerate(reviewers, 1):
                pn = _sid(_el(rs, "persName", role="melo-reviewer"), f"resp-r{i}")
                pn.text = r
            if agent:
                # the register plan's responsible review agent: the agent
                # every audit-history change entry names in @resp
                _sid(_el(rs, "name", role="melo-review-agent"), "resp-agent").text = agent
        pub = _el(fd, "pubStmt")
        _el(pub, "unpub")
        sd = _el(fd, "sourceDesc")
        w = self.review["work"] if self.review else None
        if w:
            self._source(sd, "src-score", "score", w["source"].get("score_path"),
                         w["source"].get("score_sha256"), w["source"].get("score_revision"))
            self._source(sd, "src-analysis", "analysis", w["source"].get("analysis_path"),
                         w["source"].get("analysis_sha256"), w["source"].get("analysis_revision"))
        prov = self.model.get("provenance")
        if prov:
            for i, r in enumerate(prov["resources"], 1):
                self._source(sd, f"src-prov-{i}", "melo-provenance", r["uri"],
                             r["sha256"], None, media_type=r["media_type"])
        if len(sd) == 0:
            s = _el(sd, "source")
            _el(_el(s, "bibl"), "title").text = "unrecorded"

    def _source(self, sd, xmlid, kind, uri, sha, revision, media_type=None):
        s = _sid(_el(sd, "source", type=kind), xmlid)
        bibl = _el(_el(s, "biblList") if False else s, "bibl")
        if uri is not None:
            _el(bibl, "identifier", type="uri").text = uri
        if sha:
            _el(bibl, "identifier", type="sha-256").text = sha
        if revision:
            _el(bibl, "identifier", type="revision").text = revision
        if media_type:
            _el(bibl, "identifier", type="media-type").text = media_type

    def _encoding_desc(self, head):
        ed = _el(head, "encodingDesc")
        ai = _el(ed, "appInfo")
        app = _sid(_el(ai, "application", version=TOOL_VERSION), "app-melo2mei")
        _el(app, "name").text = TOOL_NAME
        for i, sw in enumerate(self.model.get("encoding", {}).get("software", []), 1):
            app = _sid(_el(ai, "application"), f"app-src-{i}")
            _el(app, "name").text = sw
        cd = _el(ed, "classDecls")
        tax = _sid(_el(cd, "taxonomy"), "melo.taxonomy")
        _el(tax, "bibl").text = "MeloPresto analysis controlled vocabulary v1"
        groups = [("outcome", OUTCOMES), ("ambit", AMBITS),
                  ("melody", MELODY), ("ambiguity", AMBIGUITY)]
        for gname, values in groups:
            g = _sid(_el(tax, "category"), f"melo.{gname}")
            for v in values:
                c = _sid(_el(g, "category"), f"melo.{gname}.{v}")
                _el(c, "label").text = v

    def _work_list(self, head):
        wl = _el(head, "workList")
        w = _el(wl, "work")
        if self.work_id:
            _el(w, "identifier", type="melo-work-id").text = self.work_id
        cat = self.review["work"].get("catalogue") if self.review else None
        if cat is not None:
            _el(w, "identifier", type="catalogue").text = cat
        wt = _el(w, "title")
        if not self.model["work"]["movement_title"] and self.model["work"]["work_title"]:
            _sid(wt, "work-title")
        wt.text = self.model["work"]["work_title"] or ""

    def _revision_desc(self, head):
        rd = _el(head, "revisionDesc")
        audits = (self.review["work"].get("audit_history") or []) if self.review else []
        self._audit_ids = []
        agent = self.review.get("review_agent") if self.review else None
        for i, a in enumerate(audits, 1):
            ch = _sid(_el(rd, "change", isodate=a["date"], label=a["phase"]), f"change-{i}")
            if agent:
                ch.set("resp", "#resp-agent")
            cd = _el(ch, "changeDesc")
            _el(cd, "p").text = a["reason"]
            self._audit_ids.append(f"change-{i}")
        ch = _sid(_el(rd, "change", isodate=self.generation_date,
                      label="melo-mei-generation", resp="#app-melo2mei"), "change-gen")
        cd = _el(ch, "changeDesc")
        _el(cd, "p").text = (f"Generated by {TOOL_NAME} {TOOL_VERSION} from the "
                             "canonical MeloPresto MusicXML and structured review record.")

    # ---------- score ----------
    def _score_def(self, score):
        m0 = self.model["measures"][0]
        sdef = _el(score, "scoreDef")
        if m0["time"]:
            _el(sdef, "meterSig", count=m0["time"]["beats"], unit=m0["time"]["beat_type"])
        grp = _el(sdef, "staffGrp", symbol="bracket")
        grouped = {}
        for part in self.model['parts']:
            key = part.get('source_part', part['id'])
            grouped[key] = grouped.get(key, 0) + 1
        part_groups = {}
        for i, p in enumerate(self.model["parts"], 1):
            key = p.get('source_part', p['id'])
            parent = grp
            if grouped[key] > 1:
                if key not in part_groups:
                    part_groups[key] = _el(grp, 'staffGrp', symbol='brace', bar_thru='true')
                    if p['name']:
                        _el(part_groups[key], 'label').text = p['name']
                    if p['abbrev']:
                        _el(part_groups[key], 'labelAbbr').text = p['abbrev']
                parent = part_groups[key]
            sd = _sid(_el(parent, "staffDef", n=i, lines=5), f"sd-{i}")
            if p["clef"]:
                sd.set("clef.shape", p["clef"]["sign"])
                if p["clef"]["line"]:
                    sd.set("clef.line", str(p["clef"]["line"]))
                oc = p["clef"]["octave_change"]
                if oc:
                    sd.set("clef.dis", str(dis_of(oc)))
                    sd.set("clef.dis.place", "below" if oc < 0 else "above")
            if grouped[key] == 1:
                if p["name"]:
                    _el(sd, "label").text = p["name"]
                if p["abbrev"]:
                    _el(sd, "labelAbbr").text = p["abbrev"]
            if p["key"]:
                ks = _el(sd, "keySig", sig=keysig_str(p["key"]["fifths"]))
                if p["key"]["mode"]:
                    ks.set("mode", p["key"]["mode"])
            self._ambitus(sd, i - 1)

    def _extent_hull(self, pidx):
        """The part's extent hull across its timeline, projected to
        conventional pitches through the Kernel-written identities of the
        notes sounding inside each state's span (melomei.extent)."""
        return extent_hull(self.model, pidx, self.review)

    def _ambitus(self, sd, pidx):
        hull = self._extent_hull(pidx)
        if not hull:
            return
        amb = _el(sd, "ambitus")
        for p, which in [(hull[0], "lowest"), (hull[1], "highest")]:
            an = _el(amb, "ambNote", type=which, pname=p[0].lower(), oct=p[2])
            if p[1]:
                an.set("accid", ACCID_MAP[p[1]])

    def _score_annots(self, score):
        ambit = None
        for p in self.model["parts"]:
            if p["states"]:
                ambit = p["states"][0]["parsed"]["tonic_ambit"]
                break
        if ambit:
            a = _sid(_el(score, "annot", type="melo-tonic-ambit",
                         **{"class": f"#melo.ambit.{ambit}"}), "amb-1")
            a.text = ambit
        mp = self.model.get("melody_part")
        if mp:
            target = None
            for i, p in enumerate(self.model["parts"], 1):
                if (p["name"] or "").strip().lower() == mp:
                    target = f"#sd-{i}"
            a = _sid(_el(score, "annot", type="melo-melody-part",
                         **{"class": f"#melo.melody.{mp}"}), "mel-1")
            if target:
                a.set("plist", target)
            a.text = mp
        w = self.review["work"] if self.review else None
        if w and w.get("focused_review", {}).get("flag"):
            fr = _sid(_el(score, "annot", type="melo-focused-review"), "fr-1")
            for reason in w["focused_review"].get("reasons") or []:
                _el(fr, "p").text = reason

    # ---------- body ----------
    def _events_by_measure_voice(self, part):
        by = {}
        for k, n in enumerate(part["notes"], 1):
            by.setdefault(n["m"], {}).setdefault(n["voice"], []).append((k, n))
        return by

    def _section(self, score):
        section = _el(score, "section")
        self._tie_starts = []
        self._tie_stops = {}
        self._measure_nodes = []
        state_annot_at = {}
        # index states by (measure, off) for adjudication plist linking
        for pidx, part in enumerate(self.model["parts"]):
            for si, st in enumerate(part["states"], 1):
                state_annot_at.setdefault((st["measure"], st["off"]), []).append(
                    f"st-{part['id']}-{si}")
        self._state_annot_at = state_annot_at

        harm_by_measure = {}
        for hk, h in enumerate(self.model["harmony"], 1):
            harm_by_measure.setdefault(h["m"], []).append((hk, h))
        adj_by_measure = {}
        for ak, t in enumerate(self.review["transitions"] if self.review else [], 1):
            mi, off = self.abs_to_measure(Fraction(t["offset_quarter_notes"]))
            adj_by_measure.setdefault(mi, []).append((ak, t, off))
        self._adj_placement = {}

        # Keep each original part/voice in one layer even when notes move to
        # another physical staff. MEI @staff carries the displayed staff.
        homes, first_events = {}, {}
        parts_events = [{} for _ in self.model['parts']]
        for pidx, part in enumerate(self.model['parts']):
            for n in part['notes']:
                identity = (part.get('source_part', part['id']), n['voice'])
                start = (n['m'], Fraction(n['off']), pidx)
                if identity not in first_events or start < first_events[identity]:
                    first_events[identity] = start
                    homes[identity] = pidx
        for pidx, part in enumerate(self.model['parts']):
            for k, original in enumerate(part['notes'], 1):
                home = homes[part.get('source_part', part['id']), original['voice']]
                n = dict(original, _source_pidx=pidx, _display_staff=pidx + 1)
                parts_events[home].setdefault(n['m'], {}).setdefault(n['voice'], []).append((k, n))
        for measures in parts_events:
            for voices in measures.values():
                for events in voices.values():
                    events.sort(key=lambda event: (Fraction(event[1]['off']), not event[1]['grace'], event[1]['chord']))

        # mid-score conventional key/clef changes (Codex round-4 finding):
        # measure-boundary key changes ride an inter-measure scoreDef (the
        # MuseScore-interoperable shape); mid-measure key changes and all
        # clef changes ride in-layer keySig/clef events at their exact
        # position (native CMN event elements).
        key_changes = {}    # (midx) -> {pidx: change}   at off 0/1
        layer_events = {}   # (pidx, midx) -> [(off Fraction, element-kind, payload)]
        for pidx, part in enumerate(self.model["parts"]):
            for kc in part.get("key_changes") or []:
                if kc["off"] == "0/1":
                    key_changes.setdefault(kc["measure"], {})[pidx] = kc
                else:
                    layer_events.setdefault((pidx, kc["measure"]), []).append(
                        (Fraction(kc["off"]), "keySig", kc))
            for cc in part.get("clef_changes") or []:
                layer_events.setdefault((pidx, cc["measure"]), []).append(
                    (Fraction(cc["off"]), "clef", cc))
        self._layer_events = layer_events

        for midx, mi in enumerate(self.model["measures"]):
            boundary_keys = key_changes.get(midx, {}) if midx > 0 else {}
            if midx > 0 and (mi["time"] or boundary_keys):
                sdef = _el(section, "scoreDef")
                uniform = None
                if boundary_keys and len(boundary_keys) == len(self.model["parts"]):
                    values = {(kc["fifths"], kc.get("mode")) for kc in boundary_keys.values()}
                    if len(values) == 1:
                        uniform = next(iter(boundary_keys.values()))
                if uniform is not None:
                    ks = _el(sdef, "keySig", sig=keysig_str(uniform["fifths"]))
                    if uniform.get("mode"):
                        ks.set("mode", uniform["mode"])
                if mi["time"]:
                    _el(sdef, "meterSig", count=mi["time"]["beats"], unit=mi["time"]["beat_type"])
                if boundary_keys and uniform is None:
                    grp = _el(sdef, "staffGrp")
                    for pidx in sorted(boundary_keys):
                        kc = boundary_keys[pidx]
                        sd = _el(grp, "staffDef", n=pidx + 1)
                        ks = _el(sd, "keySig", sig=keysig_str(kc["fifths"]))
                        if kc.get("mode"):
                            ks.set("mode", kc["mode"])
            elif midx > 0 and mi["time"]:
                sdef = _el(section, "scoreDef")
                _el(sdef, "meterSig", count=mi["time"]["beats"], unit=mi["time"]["beat_type"])
            meas = _sid(_el(section, "measure", n=mi["number"]), f"m-{midx + 1}")
            self._measure_nodes.append(meas)
            if mi["implicit"]:
                meas.set("metcon", "false")
            right = mi["barline"].get("right", {})
            left = mi["barline"].get("left", {})
            if right.get("repeat") == "backward":
                meas.set("right", "rptend")
            elif right.get("style") == "light-heavy":
                meas.set("right", "end")
            elif right.get("style") == "light-light":
                meas.set("right", "dbl")
            if left.get("repeat") == "forward":
                meas.set("left", "rptstart")
            meter = self.meter_at[midx] or (4, 4)
            fermatas = []
            for pidx, part in enumerate(self.model["parts"]):
                staff = _el(meas, "staff", n=pidx + 1)
                voices = parts_events[pidx].get(midx, {}) or {"1": []}
                events = sorted(self._layer_events.get((pidx, midx), []),
                                key=lambda e: e[0])
                positioned = {voice: [] for voice in voices}
                for event in events:
                    off = event[0]
                    candidates = [voice for voice, notes in voices.items() if not any(
                        not n['grace'] and Fraction(n['off']) < off < Fraction(n['off']) + Fraction(n['dur'])
                        for _, n in notes)]
                    if not candidates:
                        raise ValueError('positioned clef/key change lies inside every voice; requires an explicit control layer')
                    def rank(voice):
                        boundaries = {Fraction(0)}
                        for _, n in voices[voice]:
                            boundaries.update((Fraction(n['off']), Fraction(n['off']) + Fraction(n['dur'])))
                        return (off not in boundaries, int(voice))
                    positioned[min(candidates, key=rank)].append(event)
                for voice in sorted(voices, key=int):
                    layer = _el(staff, "layer", n=voice)
                    self._layer(layer, pidx, voices[voice], mi, fermatas,
                                positioned=positioned[voice])
            # control events: fermatas, harm, tempo, state annots, adjudications
            for nid in fermatas:
                _el(meas, "fermata", startid=f"#{nid}")
            for hk, h in harm_by_measure.get(midx, []):
                harm = _sid(_el(meas, "harm", type="melo-chord-name"), f"h-{hk}")
                harm.set("staff", str(h["staff"]))
                sid = self._attack_at(h["part"], midx, h["off"])
                if sid:
                    harm.set("startid", f"#{sid}")
                else:
                    harm.set("tstamp", fmt_tstamp(h["off"], meter))
                harm.text = h["name"]
            for tk, t in enumerate(self.model["tempo"], 1):
                if t["m"] != midx:
                    continue
                te = _sid(_el(meas, "tempo", tstamp=fmt_tstamp(t["off"], meter)), f"tempo-{tk}")
                if t["per_minute"]:
                    te.text = f"{t['beat_unit']} = {t['per_minute']}"
                if t["sound_tempo"]:
                    te.set("midi.bpm", t["sound_tempo"])
            for pidx, part in enumerate(self.model["parts"]):
                for si, st in enumerate(part["states"], 1):
                    if st["measure"] != midx:
                        continue
                    a = _sid(_el(meas, "annot", type="melo-tonal-state",
                                 staff=pidx + 1), f"st-{part['id']}-{si}")
                    a.set("tstamp", fmt_tstamp(st["off"], meter))
                    # the state record links back with jm:state/@annot; the
                    # annot carries no @corresp because MEI's own linking check
                    # can only see MEI-namespace targets (audit 2026-09-14)
            for ak, t, off in adj_by_measure.get(midx, []):
                a = _sid(_el(meas, "annot", type="melo-adjudication"), f"adj-{ak}")
                a.set("class", f"#melo.outcome.{t['final_outcome']}")
                a.set("tstamp", fmt_tstamp(off, meter))
                reviewers = self._reviewers()
                a.set("resp", f"#resp-r{reviewers.index(t['musical_review']['reviewer']) + 1}")
                if t["emitted_marker"]:
                    ids = self._state_annot_at.get((midx, frac_str(off)))
                    if ids:
                        a.set("plist", " ".join(f"#{i}" for i in ids))
                for note in t["musical_review"]["notes"]:
                    _el(a, "p").text = note
                ptrp = _el(a, "p")
                for ev in t["candidate_evidence"]:
                    _el(ptrp, "ptr", type="melo-evidence", target=esc_target(ev))
                _el(ptrp, "ptr", type="melo-source-analysis",
                    target=esc_target(t["source_analysis"]["path"]))
                self._adj_placement[t["transition_id"]] = f"adj-{ak}"

        # A tie can change voice or staff within one original part. Require
        # an explicit stop at the exact end time, not any later matching pitch.
        consumed_stops = set()
        measure_starts = [Fraction(t) for t in self.model['_measure_starts']]
        for tk, (pidx, gk, gid) in enumerate(self._tie_starts, 1):
            part = self.model["parts"][pidx]
            start = part["notes"][gk - 1]
            end_time = measure_starts[start['m']] + Fraction(start['off']) + Fraction(start['dur'])
            candidates = []
            for (other_idx, note_idx), end_id in self._tie_stops.items():
                if (other_idx, note_idx) in consumed_stops:
                    continue
                other = self.model['parts'][other_idx]
                if other.get('source_part', other['id']) != part.get('source_part', part['id']):
                    continue
                cand = other['notes'][note_idx - 1]
                if (cand['pitch'] == start['pitch']
                        and measure_starts[cand['m']] + Fraction(cand['off']) == end_time):
                    rank = (cand['voice'] != start['voice'], other_idx != pidx)
                    candidates.append((rank, other_idx, note_idx, end_id))
            candidates.sort()
            if not candidates or (len(candidates) > 1 and candidates[0][0] == candidates[1][0]):
                raise ValueError(f'no unique time-adjacent tie endpoint for {gid}')
            _, other_idx, note_idx, end_id = candidates[0]
            consumed_stops.add((other_idx, note_idx))
            tie_el = _sid(_el(self._measure_nodes[start["m"]], "tie"), f"tie-{tk}")
            tie_el.set("startid", f"#{gid}")
            tie_el.set("endid", f"#{end_id}")
        if consumed_stops != set(self._tie_stops):
            raise ValueError('tie endpoint has no time-adjacent start')
        return section

    def _attack_at(self, part_id, midx, off):
        for pidx, part in enumerate(self.model["parts"]):
            if part["id"] != part_id:
                continue
            for k, n in enumerate(part["notes"], 1):
                if n["m"] == midx and n["off"] == off and not n["chord"] and not n["grace"]:
                    return self.note_id(pidx, k)
        return None

    def _emit_positioned(self, layer, pending, upto, cursor):
        """Emit every pending event positioned at or before `upto`, filling
        the silence gap WITH spaces up to each event's exact position first
        (a change after a forward gap must not ride before the gap).
        Returns the advanced cursor."""
        while pending and pending[0][0] <= upto:
            off, kind, payload = pending[0]
            if off < cursor:
                raise ValueError('positioned clef/key change would move past its source offset')
            if off > cursor:
                for dur, dots in dur_decompose(off - cursor):
                    sp = _el(layer, "space", dur=dur)
                    if dots:
                        sp.set("dots", str(dots))
                cursor = off
            pending.pop(0)
            if kind == "keySig":
                ks = _el(layer, "keySig", sig=keysig_str(payload["fifths"]))
                if payload.get("mode"):
                    ks.set("mode", payload["mode"])
            elif kind == "clef":
                cl = _el(layer, "clef", shape=payload["sign"])
                if payload.get("line"):
                    cl.set("line", str(payload["line"]))
                oc = payload.get("octave_change") or 0
                if oc:
                    cl.set("dis", str(dis_of(oc)))
                    cl.set("dis.place", "below" if oc < 0 else "above")
        return cursor

    def _layer(self, layer, pidx, events, minfo, fermatas, positioned=None):
        pending = list(positioned) if positioned else []
        cursor = Fraction(0)
        i = 0
        tuplet = None
        active_ratio = Fraction(1)
        while i < len(events):
            k, n = events[i]
            off = Fraction(n["off"])
            ratio = Fraction(n.get('timing_ratio', '1/1'))
            if ratio <= 0:
                raise ValueError('tuplet timing ratio must be positive')
            if ratio != active_ratio or n.get('tuplet_start') or off > cursor:
                tuplet = None
            cursor = self._emit_positioned(tuplet if tuplet is not None else layer, pending, off, cursor)
            if off > cursor:
                for dur, dots in dur_decompose(off - cursor):
                    sp = _el(layer, "space", dur=dur)
                    if dots:
                        sp.set("dots", str(dots))
                cursor = off
            if ratio != 1 and tuplet is None:
                tuplet = _el(layer, 'tuplet', num=ratio.denominator, numbase=ratio.numerator)
            active_ratio = ratio
            event_parent = tuplet if tuplet is not None else layer
            source_pidx = n.get('_source_pidx', pidx)
            display_staff = n.get('_display_staff', pidx + 1)
            nid = self.note_id(source_pidx, k)
            if n["rest"]:
                if n["measure_rest"]:
                    r = _sid(_el(event_parent, "mRest"), nid)
                else:
                    r = _sid(_el(event_parent, "rest", dur=DUR_MAP[n["type"]]), nid)
                    if n["dots"]:
                        r.set("dots", str(n["dots"]))
                if display_staff != pidx + 1:
                    r.set('staff', str(display_staff))
                if n["fermata"]:
                    fermatas.append(nid)
                cursor += Fraction(n["dur"])
                if n.get('tuplet_stop'):
                    tuplet = None
                i += 1
                continue
            # gather chord group
            group = [(k, n)]
            j = i + 1
            while j < len(events) and events[j][1]["chord"]:
                group.append(events[j])
                j += 1
            # Close grace timing explicitly before the following event. Otherwise
            # Score can interpret a following tuplet as part of the grace run.
            if n["grace"]:
                kind = "unacc" if n["grace_slash"] else "acc"
                last = event_parent[-1] if len(event_parent) else None
                if last is not None and etree.QName(last).localname == "graceGrp" and last.get("grace") == kind:
                    event_parent = last
                else:
                    event_parent = _el(event_parent, "graceGrp", grace=kind)
            container = event_parent
            if len(group) > 1:
                container = _sid(_el(event_parent, "chord", dur=DUR_MAP[n["type"]]),
                                 f"c-{self.model['parts'][source_pidx]['id']}-{k}")
                if n["dots"]:
                    container.set("dots", str(n["dots"]))
            if any(gn.get('_display_staff', pidx + 1) != display_staff for _, gn in group):
                raise ValueError('one chord spans physical staves; requires explicit per-note cross-staff support')
            if len(group) > 1 and display_staff != pidx + 1:
                container.set('staff', str(display_staff))
            for gk, gn in group:
                origin = gn.get('_source_pidx', pidx)
                gid = self.note_id(origin, gk)
                ne = _sid(_el(container, "note"), gid)
                if len(group) == 1 and display_staff != pidx + 1:
                    ne.set('staff', str(display_staff))
                ne.set("pname", gn["pitch"][0].lower())
                ne.set("oct", str(gn["pitch"][2]))
                if gn["pitch"][1]:
                    ne.set("accid.ges", ACCID_MAP[gn["pitch"][1]])
                if len(group) == 1:
                    ne.set("dur", DUR_MAP[gn["type"]])
                    if gn["dots"]:
                        ne.set("dots", str(gn["dots"]))
                if gn["tie"][0]:
                    self._tie_starts.append((origin, gk, gid))
                if gn["tie"][1]:
                    self._tie_stops[(origin, gk)] = gid
                for ly in gn["lyrics"]:
                    verse = _el(ne, "verse", n=ly["number"])
                    syl = _el(verse, "syl")
                    syl.text = ly["text"]
                    wp = SYL_WORDPOS.get(ly["syllabic"])
                    if wp:
                        syl.set("wordpos", wp)
                    if ly["syllabic"] in ("begin", "middle"):
                        syl.set("con", "d")
                        if ly["extend"]:
                            verse.set("label", "melo-extend")
                    elif ly["extend"]:
                        syl.set("con", "u")
                if gn["fermata"]:
                    fermatas.append(gid)
            if not n["grace"]:
                cursor += Fraction(n["dur"])
            if any(member.get('tuplet_stop') for _, member in group):
                tuplet = None
            i = j
        cursor = self._emit_positioned(layer, pending, Fraction(minfo["len"]), cursor)
        if not events and cursor < Fraction(minfo['len']):
            for dur, dots in dur_decompose(Fraction(minfo['len']) - cursor):
                space = _el(layer, 'space', dur=dur)
                if dots:
                    space.set('dots', str(dots))

    # ---------- extMeta ----------
    def _ext_meta(self, ext):
        rec = etree.SubElement(ext, jm("record"))
        rec.set("version", "1")
        mx = etree.SubElement(rec, jm("musicxml"))
        mx.append(etree.fromstring(self.model["reference_timeline"].encode()))
        if self.work_id:
            mx.set("work-id", self.work_id)
        for pidx, part in enumerate(self.model["parts"], 1):
            pe = etree.SubElement(mx, jm("part"))
            pe.set("ref", f"#sd-{pidx}")
            pe.set("part-id", part.get('source_part', part["id"]))
            if part["name"] is not None:
                pe.set("name", part["name"])
            if part["abbrev"] is not None:
                pe.set("abbrev", part["abbrev"])
            source_range = part.get('source_range')
            selected = (((self.review or {}).get('work') or {}).get('selected_analysis') or {}).get('manifest') or {}
            for staff in selected.get('configurations', []):
                if staff['part'] == part.get('source_part', part['id']) and staff['staff'] == part.get('source_staff', 1):
                    declared = staff.get('empty_span_range')
                    if declared:
                        candidate = {k: declared[k] for k in ('low_key', 'high_key')}
                        if source_range is not None and source_range != candidate:
                            raise ValueError('native and selected source ranges disagree')
                        source_range = candidate
            if source_range is not None:
                pe.set('min-pitch-a', str(source_range['low_key']))
                pe.set('max-pitch-a', str(source_range['high_key']))
            for si, st in enumerate(part["states"], 1):
                se = etree.SubElement(pe, jm("state"))
                se.set(XID, f"jmstate-{part['id']}-{si}")
                se.set("measure", str(st["measure"] + 1))
                se.set("off", st["off"])
                se.set("annot", f"#st-{part['id']}-{si}")
                se.append(etree.fromstring(st["verbatim"]))
                if st.get("change"):
                    se.append(etree.fromstring(st["change"]))
            ns = etree.SubElement(pe, jm("notes"))
            _trajs = part.get("trajectories") or []
            for k, n in enumerate(part["notes"], 1):
                if n["melo"] is None:
                    continue
                ne = etree.SubElement(ns, jm("note"))
                ne.set("ref", f"#{self.note_id(pidx - 1, k)}")
                px = etree.SubElement(ne, f"{{{JX_NS}}}pitch")
                px.set("n-per", str(n["melo"][0]))
                px.set("n-gen", str(n["melo"][1]))
            for tr in part.get("trajectories") or []:
                te_ = etree.SubElement(pe, jm("trajectory"))
                te_.set("measure", str(tr["measure"] + 1))
                te_.set("off", tr["off"])
                te_.set("staff", str(tr["staff"]))
                te_.append(etree.fromstring(tr["verbatim"]))
        me = etree.SubElement(mx, jm("measures"))
        for k, mi in enumerate(self.model["measures"], 1):
            ev = etree.SubElement(me, jm("measure"))
            ev.set("ref", f"#m-{k}")
            ev.set("len", mi["len"])
        he = etree.SubElement(mx, jm("harmony"))
        for hk, h in enumerate(self.model["harmony"], 1):
            ev = etree.SubElement(he, jm("event"))
            ev.set("harm", f"#h-{hk}")
            if h.get("chord_evidence") is not None:
                proof = h["chord_evidence"]
                carrier = etree.SubElement(ev, jm("chord-evidence"), origin=proof["origin"])
                carrier.text = json.dumps(proof["json"], ensure_ascii=False, sort_keys=True, separators=(",", ":"))
            ev.set("measure", str(h["m"] + 1))
            ev.set("off", h["off"])
        if self.model["tempo"]:
            te = etree.SubElement(mx, jm("tempo"))
            for tk, t in enumerate(self.model["tempo"], 1):
                ev = etree.SubElement(te, jm("event"))
                ev.set("ref", f"#tempo-{tk}")
                ev.set("measure", str(t["m"] + 1))
                ev.set("off", t["off"])
                for a, key in [("beat-unit", "beat_unit"), ("per-minute", "per_minute"),
                               ("sound-tempo", "sound_tempo")]:
                    if t[key] is not None:
                        ev.set(a, t[key])
        prov = self.model.get("provenance")
        if prov:
            ss = etree.SubElement(mx, jm("source-supplement"))
            ss.set("strict", "true" if prov["strict"] else "false")
            for i, r in enumerate(prov["resources"], 1):
                sup = etree.SubElement(ss, jm("source"))
                sup.set("ref", f"#src-prov-{i}")
                if r["role"] is not None:
                    sup.set("role", r["role"])
                if r["text"] is not None:
                    sup.text = r["text"]
        enc = self.model.get("encoding")
        if enc:
            ee = etree.SubElement(mx, jm("encoding"))
            if enc.get("date"):
                ee.set("date", enc["date"])
            for sw in enc.get("software", []):
                s = etree.SubElement(ee, jm("software"))
                s.text = sw
            for sup in enc.get("supports", []):
                s = etree.SubElement(ee, jm("supports"))
                for a, v in sup.items():
                    if v is not None:
                        s.set(a, v)
        for mf in self.model.get("misc", []):
            me = etree.SubElement(mx, jm("misc"))
            me.set("name", mf["name"])
            if mf["value"] is not None:
                me.text = mf["value"]
        # review
        if self.review:
            rv = etree.SubElement(rec, jm("review"))
            rv.set("schema", self.review["schema"])
            wrapped = etree.SubElement(rv, jm("work"))
            work_stripped = strip_fields(self.review["work"],
                                         WORK_NATIVE_FIELDS + ["audit_history",
                                                               "focused_review.reasons"])
            encode_value(wrapped, work_stripped)
            for i, a in enumerate(self.review["work"].get("audit_history") or [], 1):
                ae = etree.SubElement(rv, jm("audit"))
                ae.set("change", f"#change-{i}")
                encode_value(ae, {"field": a["field"], "prior_value": a["prior_value"],
                                  "new_value": a["new_value"]})
            for t in self.review["transitions"]:
                te = etree.SubElement(rv, jm("adjudication"))
                te.set("annot", f"#{self._adj_placement[t['transition_id']]}")
                encode_value(te, strip_fields(t, TRANSITION_NATIVE_FIELDS))
        return rec


def write_mei(model, review, out_path, generation_date=None):
    tree = MeiBuilder(model, review, generation_date=generation_date).build()
    tree.write(str(out_path), xml_declaration=True, encoding="UTF-8",
               pretty_print=True)
