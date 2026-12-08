#!/usr/bin/env python3
"""Generate fixtures/negative/*.mei — each a single-defect mutation of the
green synthetic fixture — and assert that every one FAILS the full
validation gate (tools/validate_mei.py). `make test` regenerates and
re-asserts, so validator regressions cannot pass silently.
"""

import copy
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from lxml import etree  # noqa: E402
from melomei import MEI_NS, XML_NS, JM_NS  # noqa: E402
from melomei.musicxml import parse_melo_musicxml  # noqa: E402
from melomei.meiwrite import MeiBuilder  # noqa: E402
from melomei.reviewio import slice_to_review  # noqa: E402
import json  # noqa: E402
import validate_mei  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
NS = {"m": MEI_NS, "jm": JM_NS}
FIXTURE_GENERATION_DATE = "2026-09-14"
XID = "{%s}id" % XML_NS


def base_tree():
    model = parse_melo_musicxml(ROOT / "fixtures/works/melo-synthetic-001.melo.musicxml")
    review = slice_to_review(json.load(
        open(ROOT / "fixtures/works/melo-synthetic-001.review-slice.json")))
    # pinned so regenerated fixtures stay byte-stable evidence
    return MeiBuilder(model, review, generation_date=FIXTURE_GENERATION_DATE).build()


def mutations():
    def duplicate_tonic_ambit(t):
        score = t.xpath("//m:score", namespaces=NS)[0]
        amb = t.xpath("//m:annot[@type='melo-tonic-ambit']", namespaces=NS)[0]
        dup = copy.deepcopy(amb)
        dup.set(XID, "amb-2")
        score.insert(list(score).index(amb) + 1, dup)

    def ambitus_mismatch(t):
        an = t.xpath("//m:ambNote[@type='highest']", namespaces=NS)[0]
        an.set("oct", str(int(an.get("oct")) + 1))

    def broken_note_pointer(t):
        jn = t.xpath("//jm:notes/jm:note", namespaces=NS)[0]
        jn.set("ref", "#n-P1-does-not-exist")

    def invalid_chord_name(t):
        h = t.xpath("//m:harm[@type='melo-chord-name']", namespaces=NS)[0]
        h.text = "Do maj"

    def syllable_bass_chord_name(t):
        h = t.xpath("//m:harm[@type='melo-chord-name']", namespaces=NS)[0]
        h.text = "Ti:m3³/Le"

    def state_without_exact_time(t):
        s = t.xpath("//jm:state", namespaces=NS)[0]
        del s.attrib["off"]

    def uncertain_without_reason(t):
        a = t.xpath("//jm:adjudication/jm:o/jm:a[@n='reasons']", namespaces=NS)[0]
        for child in list(a):
            a.remove(child)

    def undeclared_responsible_agent(t):
        a = t.xpath("//m:annot[@type='melo-adjudication']", namespaces=NS)[0]
        a.set("resp", "#resp-missing")

    def missing_source_pointer(t):
        p = t.xpath("//m:annot[@type='melo-adjudication']"
                    "/m:p[m:ptr[@type='melo-source-analysis']]", namespaces=NS)[0]
        for ptr in p.xpath("m:ptr[@type='melo-source-analysis']", namespaces=NS):
            p.remove(ptr)

    def stale_analysis_record(t):
        # a tonal-state annotation no state record links to
        s = t.xpath("//jm:state", namespaces=NS)[0]
        s.set("annot", "#st-does-not-exist")

    def change_without_date(t):
        # official MEI rule: every revisionDesc/change carries its date
        ch = t.xpath("//m:revisionDesc/m:change[@label='melo-mei-generation']", namespaces=NS)[0]
        del ch.attrib["isodate"]

    def audit_change_without_agent(t):
        # official MEI rule: every change names the responsible agent
        ch = t.xpath("//m:revisionDesc/m:change[@resp='#resp-agent']", namespaces=NS)[0]
        del ch.attrib["resp"]

    return {
        "duplicate-tonic-ambit": duplicate_tonic_ambit,
        "extent-ambitus-mismatch": ambitus_mismatch,
        "broken-note-pointer": broken_note_pointer,
        "invalid-chord-name": invalid_chord_name,
        "syllable-bass-chord-name": syllable_bass_chord_name,
        "state-without-exact-time": state_without_exact_time,
        "uncertain-without-reason": uncertain_without_reason,
        "undeclared-responsible-agent": undeclared_responsible_agent,
        "missing-source-pointer": missing_source_pointer,
        "stale-analysis-record": stale_analysis_record,
        "change-without-date": change_without_date,
        "audit-change-without-agent": audit_change_without_agent,
    }


def snapshot_negative_checks():
    """Semantic-oracle regressions (Codex acceptance review, 2026-08-26):
    mutations the schema validators rightly accept must still FAIL the
    parity snapshot. Returns a list of failed check names."""
    from melomei.meiread import read_mei
    from melomei.snapshot import build_snapshot, diff_snapshots

    failures = []
    base = base_tree()
    src_model = parse_melo_musicxml(ROOT / "fixtures/works/melo-synthetic-001.melo.musicxml")
    review = slice_to_review(json.load(
        open(ROOT / "fixtures/works/melo-synthetic-001.review-slice.json")))

    # 1) verse renumbering must be a semantic difference
    t = base_tree()
    changed = 0
    for v in t.getroot().iter("{%s}verse" % MEI_NS):
        v.set("n", str(int(v.get("n", "1")) + 1))
        changed += 1
    out = ROOT / "fixtures" / "negative" / "verse-renumbered.mei"
    t.write(str(out), xml_declaration=True, encoding="UTF-8", pretty_print=True)
    diffs = list(diff_snapshots(build_snapshot(src_model, review),
                                build_snapshot(*read_mei(out))))
    verse_diffs = [d for d in diffs if ".lyrics[" in d[0]]
    if changed == 0 or not verse_diffs:
        failures.append("verse-renumbered NOT caught by the snapshot oracle")
    else:
        print(f"rejected as required: verse-renumbered "
              f"({len(verse_diffs)} lyric snapshot diffs)")

    # 2) dropping a mid-score key or clef change must be a semantic
    #    difference (Codex round-4 falsification, 2026-08-26)
    t = base_tree()
    removed = 0
    for ks in t.getroot().iter("{%s}keySig" % MEI_NS):
        parent = ks.getparent()
        if etree.QName(parent).localname in ("scoreDef", "layer"):
            parent.remove(ks)
            removed += 1
    for cl in t.getroot().iter("{%s}clef" % MEI_NS):
        if etree.QName(cl.getparent()).localname == "layer":
            cl.getparent().remove(cl)
            removed += 1
    out = ROOT / "fixtures" / "negative" / "change-timelines-dropped.mei"
    t.write(str(out), xml_declaration=True, encoding="UTF-8", pretty_print=True)
    diffs = list(diff_snapshots(build_snapshot(src_model, review),
                                build_snapshot(*read_mei(out))))
    change_diffs = [d for d in diffs
                    if "key_changes" in d[0] or "clef_changes" in d[0]]
    if removed == 0 or not change_diffs:
        failures.append("dropped key/clef change timelines NOT caught")
    else:
        print(f"rejected as required: change-timelines-dropped "
              f"({len(change_diffs)} timeline snapshot diffs)")

    # 3) snapshot building must not mutate the input model
    before = json.dumps(src_model, default=str, sort_keys=True)
    build_snapshot(src_model, review)
    after = json.dumps(src_model, default=str, sort_keys=True)
    if before != after:
        failures.append("build_snapshot mutated its input model")
    else:
        print("rejected as required: snapshot input-mutation (model unchanged)")
    return failures


def classifier_bound_checks():
    """The gate's limitation classifier must reject value-unbounded
    laundering (Codex re-review attacks, 2026-08-26). Returns failed
    check names."""
    import musescore_gate as gate

    failures = []
    src = {"measures": [{"time": {"beats": 4, "beat_type": 4}, "len": "1/1",
                         "number": "0", "implicit": True},
                        {"time": None, "len": "4/1", "number": "1",
                         "implicit": False}],
           "parts": [{"clef": {"sign": "F", "line": 4, "octave_change": 0},
                      "key": {"fifths": 0, "mode": "minor"}}]}
    seq_measures = [{"time": {"beats": 4, "beat_type": 4}, "len": "4/1",
                     "number": str(i + 1), "implicit": False} for i in range(3)]
    dst_g2 = {"measures": seq_measures,
              "parts": [{"clef": {"sign": "G", "line": 2, "octave_change": 0},
                         "key": {"fifths": 0, "mode": None}}]}
    dst_c = {"measures": seq_measures,
             "parts": [{"clef": {"sign": "C", "line": 3, "octave_change": 0},
                        "key": {"fifths": 0, "mode": None}}]}
    dst_none = {"measures": seq_measures, "parts": [{"clef": None,
                                                     "key": {"fifths": 0, "mode": None}}]}
    dup_measures = [dict(m) for m in seq_measures]
    dup_measures[1]["number"] = "1"     # 1, 1, 3: not a MuseScore sequence
    dst_dup = {"measures": dup_measures, "parts": dst_g2["parts"]}
    dst_key_changed = {"measures": seq_measures,
                       "parts": [{"clef": dst_g2["parts"][0]["clef"],
                                  "key": {"fifths": 2, "mode": None}}]}

    cases = [
        # (name, diff, dst, must_be_semantic)
        ("measure-1-to-999", ("$.measures[1].number", "1", "999"), dst_g2, True),
        ("measure-renumber-sequential", ("$.measures[1].number", "1a", "2"), dst_g2, False),
        ("measure-renumber-pickup-shift", ("$.measures[5].number", "4a", "5"), dst_g2, False),
        ("measure-swap", ("$.measures[0].number", "1", "2"), dst_g2, True),
        ("pickup-implicit-flag", ("$.measures[0].implicit", False, True), dst_g2, False),
        ("regular-measure-implicit-flag", ("$.measures[1].implicit", False, True), dst_g2, True),
        ("clef-to-placeholder", ("$.parts[0].clef.sign", "F", "G"), dst_g2, False),
        ("clef-arbitrary-change", ("$.parts[0].clef.sign", "F", "C"), dst_c, True),
        ("clef-deletion", ("$.parts[0].clef", {"sign": "F"}, None), dst_none, True),
        ("key-mode-loss", ("$.parts[0].key.mode", "minor", None), dst_g2, False),
        ("key-mode-invention", ("$.parts[0].key.mode", None, "minor"), dst_g2, True),
        ("extend-loss-is-semantic", ("$.parts[0].notes[3].lyrics[0].extend", True, False), dst_g2, True),
        ("tempo-loss-is-semantic", ("$.tempo.timeline#len", 1, 0), dst_g2, True),
        ("change-summary-loss", ("$.parts[0].states[1].change", "<xml>", "<missing>"), dst_g2, False),
        ("change-summary-invention", ("$.parts[0].states[1].change", "<missing>", "<xml>"), dst_g2, True),
        # Codex round-3 probes (2026-08-26)
        ("duplicate-measure-sequence", ("$.measures[1].number", "2", "1"), dst_dup, True),
        ("mode-loss-with-key-change", ("$.parts[0].key.mode", "minor", None), dst_key_changed, True),
    ]
    # duplicate destination numbering IS acceptable when the source's own
    # numbering was non-plain (letter suffix): MuseScore genuinely emits it
    src_suffixed = json.loads(json.dumps(src))
    src_suffixed["measures"] = [dict(m) for m in seq_measures]
    src_suffixed["measures"][1]["number"] = "1a"
    known, real = None, None
    import musescore_gate as gate
    known, real = gate.classify([("$.measures[1].number", "1a", "1")],
                                src_suffixed, dst_dup)
    if real:
        failures.append("classifier bound violated: suffixed-source-renumber "
                        "(expected classified)")
    else:
        print("classifier bound holds: suffixed-source-renumber")
    for name, diff, dst, must_be_semantic in cases:
        known, real = gate.classify([diff], src, dst)
        is_semantic = bool(real)
        if is_semantic != must_be_semantic:
            failures.append(f"classifier bound violated: {name} "
                            f"(semantic={is_semantic}, expected {must_be_semantic})")
        else:
            print(f"classifier bound holds: {name}")
    return failures


def main():
    out_dir = ROOT / "fixtures" / "negative"
    out_dir.mkdir(exist_ok=True)
    failures = []
    for name, mutate in mutations().items():
        tree = base_tree()
        mutate(tree)
        out = out_dir / f"{name}.mei"
        tree.write(str(out), xml_declaration=True, encoding="UTF-8",
                   pretty_print=True)
        errs = validate_mei.validate(out)
        if errs:
            print(f"rejected as required: {name} ({errs[0][:90]})")
        else:
            failures.append(name)
            print(f"NOT REJECTED (defect in validator): {name}")
    failures += snapshot_negative_checks()
    failures += classifier_bound_checks()
    if failures:
        for f in failures:
            print(f"NOT REJECTED (defect in oracle): {f}")
        sys.exit(1)
    print(f"all {len(mutations())} negative fixtures, 3 snapshot-oracle "
          "regressions, and 18 classifier-bound checks hold")


if __name__ == "__main__":
    main()
