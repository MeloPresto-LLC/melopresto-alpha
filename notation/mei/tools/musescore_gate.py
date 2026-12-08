#!/usr/bin/env python3
"""MeloPresto Score round-trip gates (plan Phase 5, paths 2 and 3).

Path 2: canonical MeloPresto MusicXML -> MeloPresto Score -> MEI -> semantic snapshot,
compared against the canonical source (musical and MeloPresto MusicXML facts; the
review record never enters MuseScore through MusicXML, and the source
encoding/miscellaneous identification block is external to MuseScore).

Path 3: direct MeloPresto MEI -> MeloPresto Score import -> native .mscz save ->
reload -> MEI export -> semantic snapshot, compared against the direct file.

Every MEI file the fork exports (path 2, path 3) must also pass the full
validation gate (tools/validate_mei.py: RelaxNG, the official MEI 5.1
Schematron layer, the profile Schematron, exact checks); a validation error
fails the gate (owner decision 3a, 2026-09-14).
Exactly four named limitation classes are tolerated, each value-bounded and
context-checked (see classify); everything else, including tempo, verse
identity, lyric extension, grace-slash, and the mid-score key/clef change
timelines, is compared exactly. The evidentiary review record is compared exactly on path 3 and its loss
is a semantic failure. Stated residuals: a MID-MEASURE
conventional key change - regardless of what precedes it - is not
carriable through the fork (the MusicXML import moves it to the measure
start and drops its mode; a native .mscz save deletes it: MuseScore has no
mid-measure key-signature model). Such works fail this gate loudly; the
direct path carries them exactly; zero corpus instances exist, and the
shape is exercised as a direct-only fixture (fixtures/works/direct-only/).
Measure-boundary key changes and all clef changes are carried on every
path. The evidentiary review record does not yet survive native .mscz
(the Level 2 remainder).

Usage: musescore_gate.py --mscore <binary> [--review-root DIR] [--out DIR]
"""

import argparse
import re
import json
import pathlib
from fractions import Fraction
import subprocess
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from melomei.musicxml import parse_melo_musicxml  # noqa: E402
from melomei.reviewio import load_slice, slice_to_review  # noqa: E402
from melomei.meiwrite import write_mei  # noqa: E402
from melomei.meiread import read_mei  # noqa: E402
from melomei.snapshot import build_snapshot, diff_snapshots  # noqa: E402
import validate_mei  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent

# Named limitation classes of the through-MuseScore paths - exactly FOUR,
# each restricted to one proven transformation, checked against the actual
# values and snapshot context (Codex acceptance reviews, 2026-08-26). Every
# classified difference is reported WITH its before/after values in the
# manifest - never silently dropped - and the direct Level-1 files preserve
# all of these exactly. Tempo, verse identity, lyric extension, and
# grace-slash are NOT classes: they are compared exactly and any difference
# is a semantic failure.

# The fork's hidden placeholder clef on a MeloPresto staff.
MELO_PLACEHOLDER_CLEF = {"sign": "G", "line": 2, "octave_change": 0}

_MEASURE_RE = re.compile(r"^\$\.measures\[(\d+)\]\.(number|implicit)$")
_CLEF_RE = re.compile(r"^\$\.parts\[(\d+)\]\.clef(?:\.|$)")


def _coherent_numbering(snap):
    """True when the measure numbering is one coherent sequence: every
    numbered measure is exactly one more than the previous numbered
    measure, the first is 0 or 1, and every number is plain numeric.
    Unnumbered (None) measures are allowed anywhere."""
    prev = None
    for m in snap["measures"]:
        n = m.get("number")
        if n is None:
            continue
        if not str(n).isdigit():
            return False
        v = int(n)
        if prev is None:
            if v not in (0, 1):
                return False
        elif v != prev + 1:
            return False
        prev = v
    return True


def _key_fifths(snap, part_idx):
    part = snap["parts"][part_idx]
    return (part.get("key") or {}).get("fifths")


_KEYMODE_RE = re.compile(r"^\$\.parts\[(\d+)\]\.key\.mode$")


def _irregular_measures(snap):
    """Indices of measures whose exact length differs from the governing
    meter (pickups and complements) - the only measures MuseScore may
    re-flag as implicit."""
    out = set()
    meter = None
    for i, m in enumerate(snap["measures"]):
        if m.get("time"):
            meter = m["time"]
        if meter is None:
            continue
        expected = Fraction(4 * meter["beats"], meter["beat_type"])
        if Fraction(m["len"]) != expected:
            out.add(i)
    return out


def classify(diffs, src_snap, dst_snap):
    """Split diffs into {class: [diff...]} and unclassified (semantic).
    Each class checks the concrete values, not just the path:

    - clef-normalization: the destination clef must BE the fork's hidden
      G2 placeholder (arbitrary clef changes and clef deletion are
      semantic).
    - key-mode-label: conventional mode label value->absent only.
    - measure-numbering: the destination number must be MuseScore's own
      sequential document number (or absent), and an implicit-flag change
      is allowed only on a measure whose exact length is irregular.
    - kernel-change-summary: loss only; the two adjacent states (compared
      exactly elsewhere) remain the authority the summary derives from.
    """
    known, real = {}, []
    # On a source whose own numbering is one plain sequence, MuseScore's
    # renumbering must also be one plain sequence - a duplicate or jump in
    # the destination is corruption, not renumbering. Only a source with
    # non-plain numbering (letter suffixes, restarts, "0"-pickups breaking
    # the sequence) licenses per-value acceptance; there, a displaced number
    # within the pickup offset is indistinguishable from the fork's own
    # renumbering, which is documented as the class's residual bound.
    dst_numbering_ok = _coherent_numbering(dst_snap) or not _coherent_numbering(src_snap)
    for d in diffs:
        p, a, b = d
        name = None
        m = _CLEF_RE.match(p)
        if m:
            dst_clef = dst_snap["parts"][int(m.group(1))].get("clef")
            if dst_clef == MELO_PLACEHOLDER_CLEF:
                name = "clef-normalization"
        elif (km := _KEYMODE_RE.match(p)):
            # mode LABEL loss only, with the key signature itself unchanged
            # (the fork's MusicXML importer materializes no redundant
            # zero-fifths KeySig, so the label rides nowhere on that path)
            pi = int(km.group(1))
            if b in (None, "None") and _key_fifths(src_snap, pi) == _key_fifths(dst_snap, pi):
                name = "key-mode-label"
        elif (mm := _MEASURE_RE.match(p)):
            idx = int(mm.group(1))
            if mm.group(2) == "number":
                # MuseScore renumbers sequentially; the whole destination
                # sequence must be coherent, and each displayed number can
                # differ from the 1-based document index only by the pickup
                # offset (0 or 1). Anything else is semantic.
                if dst_numbering_ok and (
                        b is None or (str(b).isdigit() and int(b) in (idx, idx + 1))):
                    name = "measure-numbering"
            else:
                if idx in _irregular_measures(src_snap):
                    name = "measure-numbering"
        elif p.endswith(".change") and b == "<missing>":
            name = "kernel-change-summary"
        if name:
            known.setdefault(name, []).append(d)
        else:
            real.append(d)
    return known, real


def limitation_report(known):
    return {k: {"count": len(v),
                "detail": [[d[0], str(d[1])[:80], str(d[2])[:80]] for d in v]}
            for k, v in known.items()}


def convert(mscore, src, dst):
    r = subprocess.run([mscore, "-o", str(dst), str(src)],
                       capture_output=True, text=True, timeout=300)
    if r.returncode != 0 or not pathlib.Path(dst).exists():
        raise RuntimeError(f"mscore conversion failed: {src} -> {dst}\n{r.stderr[-400:]}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--mscore", required=True)
    ap.add_argument("--out", default=str(ROOT / "reports" / "generated" / "musescore-gate"))
    args = ap.parse_args()
    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)

    results = []
    t0 = time.time()
    for f in sorted((ROOT / "fixtures" / "works").glob("*.melo.musicxml")):
        wid = f.name.replace(".melo.musicxml", "")
        local = f.with_name(f"{wid}.review-slice.json")
        review = None
        if local.exists():
            review = slice_to_review(json.load(open(local)))
        model = parse_melo_musicxml(f)
        rec = {"work_id": wid}

        # Path 2
        p2 = out / f"{wid}.path2.mei"
        convert(args.mscore, f, p2)
        p2_errors = validate_mei.validate(p2)
        a = build_snapshot(model, None)
        b = build_snapshot(*read_mei(p2))
        for excl in ("encoding", "misc", "review"):
            a.pop(excl, None)
            b.pop(excl, None)
        known, real = classify(list(diff_snapshots(a, b)), a, b)
        rec["path2"] = {"semantic_diffs": len(real),
                        "validation_errors": p2_errors[:20],
                        "named_limitations": limitation_report(known),
                        "detail": [[d[0], str(d[1])[:80], str(d[2])[:80]] for d in real[:20]]}

        # Path 3
        direct = out / f"{wid}.direct.mei"
        if review is not None:
            reg = out / f"{wid}.register.json"
            json.dump({"schema": review["schema"], "works": [review["work"]],
                       "transitions": review["transitions"],
                       "plan": {"reviewer": review.get("review_agent")}}, open(reg, "w"))
            review_full = load_slice(reg, wid)
        else:
            review_full = None
        write_mei(model, review_full, direct)
        mscz = out / f"{wid}.path3.mscz"
        p3 = out / f"{wid}.path3.mei"
        convert(args.mscore, direct, mscz)
        convert(args.mscore, mscz, p3)
        p3_errors = validate_mei.validate(p3)
        a = build_snapshot(*read_mei(direct))
        b = build_snapshot(*read_mei(p3))
        # The evidentiary review record must survive the native .mscz save
        # (Level 2, closed 2026-08-27): compared exactly, and its loss is a
        # semantic failure, not a tolerated limitation.
        review_diffs = list(diff_snapshots(a.get("review"), b.get("review")))
        review_lost = a.get("review") is not None and b.get("review") is None
        for excl in ("encoding", "misc", "review"):
            a.pop(excl, None)
            b.pop(excl, None)
        known, real = classify(list(diff_snapshots(a, b)), a, b)
        real += review_diffs
        rec["path3"] = {"semantic_diffs": len(real),
                        "validation_errors": p3_errors[:20],
                        "named_limitations": limitation_report(known),
                        "review_record_lost": review_lost,
                        "review_record_diffs": len(review_diffs),
                        "detail": [[d[0], str(d[1])[:80], str(d[2])[:80]] for d in real[:20]]}
        results.append(rec)
        def counts(p):
            return {k: v["count"] for k, v in rec[p]["named_limitations"].items()}
        print(f"{wid}: path2 {rec['path2']['semantic_diffs']} semantic {counts('path2')}, "
              f"{len(p2_errors)} validation errors; "
              f"path3 {rec['path3']['semantic_diffs']} semantic {counts('path3')}, "
              f"{len(p3_errors)} validation errors, review lost: {review_lost}")

    ok = all(r["path2"]["semantic_diffs"] == 0 and r["path3"]["semantic_diffs"] == 0
             and not r["path2"]["validation_errors"] and not r["path3"]["validation_errors"]
             for r in results)
    manifest = {"date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
                "mscore": args.mscore,
                "named_limitation_classes": ["clef-normalization", "key-mode-label",
                                             "measure-numbering", "kernel-change-summary"],
                "review_record_carriage": "carried through native .mscz and compared exactly (Level 2 closed 2026-08-27)",
                "validation": "every fork-exported MEI must pass tools/validate_mei.py (RelaxNG + official MEI Schematron + profile Schematron + exact checks)",
                "results": results}
    json.dump(manifest, open(out / "musescore-gate-manifest.json", "w"), indent=1)
    print(f"{'PASS' if ok else 'FAIL'} (musical facts + validation) in {time.time()-t0:.1f}s; "
          f"manifest: {out / 'musescore-gate-manifest.json'}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
