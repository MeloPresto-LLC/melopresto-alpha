#!/usr/bin/env python3
"""Closed field inventory generator and checker.

Generates spec/field-inventory.json: every MeloPresto MusicXML version 5 field and
every per-work review-register field observed in the given corpus, each
assigned to a carrier row of spec/MAPPING.md. `make test` re-runs this in
--check mode: an observed field absent from the inventory fails the build,
so new source fields can never silently become losses.
"""

import argparse
import glob
import json
import pathlib
import sys

from lxml import etree

ROOT = pathlib.Path(__file__).resolve().parent.parent
JX = "urn:melopresto:musicxml:5"

# MusicXML elements -> carrier assignment ("native" = MEI CMN body/header,
# "extension" = jm/jx record in extMeta, "annot" = typed native annotation,
# "layout" = declared non-semantic, "playback" = declared external rendering
# config (reported, not carried)).
MUSICXML_CARRIERS = {
    # Source metadata and expressive detail retained in the MusicXML
    # fixtures, outside the direct semantic comparison.
    "movement-number": "source-metadata-not-carried", "rights": "source-metadata-not-carried",
    "source": "source-metadata-not-carried",
    "appearance": "layout", "credit-type": "layout", "dashes": "layout",
    "line-width": "layout", "note-size": "layout",
    "instrument-sound": "playback",
    "dynamics": "expression-not-carried", "f": "expression-not-carried",
    "ff": "expression-not-carried", "p": "expression-not-carried",
    "sf": "expression-not-carried", "sfz": "expression-not-carried",
    "words": "expression-not-carried",
    "time-modification": "native", "actual-notes": "native",
    "normal-notes": "native", "normal-type": "native", "tuplet": "native",
    "chord": "native",
    "staves": "native",
    "accidental": "native", "alter": "native", "attributes": "native",
    "backup": "native", "bar-style": "native", "barline": "native",
    "beam": "layout", "beat-type": "native", "beat-unit": "extension",
    "beats": "native", "bottom-margin": "layout", "clef": "native",
    "clef-octave-change": "native", "credit": "layout",
    "credit-words": "layout", "creator": "native", "defaults": "layout",
    "direction": "native", "direction-type": "native", "divisions": "native",
    "dot": "native", "duration": "native", "encoding": "extension",
    "encoding-date": "extension", "extend": "annot", "fermata": "native",
    "fifths": "native", "forward": "native", "grace": "native",
    "group-barline": "layout", "group-symbol": "layout", "harmony": "native",
    "identification": "native", "instrument": "playback",
    "instrument-abbreviation": "playback", "instrument-name": "playback",
    "key": "native", "left-margin": "layout", "line": "native",
    "lyric": "native", "lyric-font": "layout", "measure": "native",
    "metronome": "extension", "midi-channel": "playback",
    "midi-device": "playback", "midi-instrument": "playback",
    "midi-program": "playback", "millimeters": "layout",
    "miscellaneous": "extension", "miscellaneous-field": "extension",
    "mode": "native", "movement-title": "native", "music-font": "layout",
    "notations": "native", "note": "native", "octave": "native",
    "offset": "extension", "ornaments": "layout", "page-height": "layout",
    "page-layout": "layout", "page-margins": "layout", "page-width": "layout",
    "pan": "playback", "part": "native", "part-abbreviation": "native",
    "part-group": "layout", "part-list": "native", "part-name": "native",
    "per-minute": "extension", "pitch": "native", "print": "layout",
    "repeat": "native", "rest": "native", "right-margin": "layout",
    "scaling": "layout", "score-instrument": "playback",
    "score-part": "native", "score-partwise": "native", "sign": "native",
    "slur": "layout", "software": "extension", "sound": "extension",
    "staff": "native", "staff-details": "layout", "staff-distance": "layout",
    "staff-layout": "layout", "stem": "layout", "step": "native",
    "supports": "extension", "syllabic": "native", "system-distance": "layout",
    "system-layout": "layout", "system-margins": "layout", "tenths": "layout",
    "text": "native", "tie": "native", "tied": "native", "time": "native",
    "top-margin": "layout", "top-system-distance": "layout",
    "trill-mark": "layout", "type": "native", "voice": "native",
    "volume": "playback", "word-font": "layout", "work": "native",
    "work-title": "native",
    f"{{{JX}}}chord-name": "native", f"{{{JX}}}chord-evidence": "extension", f"{{{JX}}}collection-rotation": "extension",
    f"{{{JX}}}embedding": "extension", f"{{{JX}}}extent": "extension",
    f"{{{JX}}}generator-cents": "extension", f"{{{JX}}}melody-part": "annot",
    f"{{{JX}}}mode-rotation": "extension", f"{{{JX}}}period-cents": "extension",
    f"{{{JX}}}tone-diamond": "extension",
    f"{{{JX}}}pitch": "extension", f"{{{JX}}}provenance": "native",
    f"{{{JX}}}reference-timeline": "extension", f"{{{JX}}}initial-pitch": "extension",
    f"{{{JX}}}relative-key-change": "extension", f"{{{JX}}}resource": "native",
    f"{{{JX}}}scale": "extension", f"{{{JX}}}staff-state": "extension",
    f"{{{JX}}}step": "extension", f"{{{JX}}}tonic-ambit": "annot",
    f"{{{JX}}}tuning-trajectory": "extension", f"{{{JX}}}segment": "extension",
    f"{{{JX}}}control": "extension",
}

# Review-register per-work fields (dotted; [] marks array items) -> carrier.
REVIEW_CARRIERS = {
    "selected_analysis": "extension",
    "work_id": "native", "composer": "extension", "catalogue": "native",
    "family": "extension", "title": "extension",
    "source.score_path": "native", "source.score_sha256": "native",
    "source.score_revision": "native", "source.score_source": "extension",
    "source.analysis_path": "native", "source.analysis_sha256": "native",
    "source.analysis_revision": "native", "source.rights": "extension",
    "output": "extension", "native": "extension", "review_status": "extension",
    "confidence": "extension", "focused_review.flag": "extension",
    "focused_review.reasons": "annot", "focused_review.locations": "extension",
    "findings": "extension", "release_classification": "extension",
    "blockers": "extension", "limitations": "extension",
    "audit_history": "native",
    "audit_history[].date": "native", "audit_history[].phase": "native",
    "audit_history[].reason": "native", "audit_history[].field": "extension",
    "audit_history[].prior_value": "extension",
    "audit_history[].new_value": "extension",
    "transition.work_id": "native", "transition.transition_id": "extension",
    "transition.final_outcome": "annot",
    "transition.musical_review.notes": "annot",
    "transition.musical_review.reviewer": "native",
    "transition.musical_review.result": "extension",
    "transition.candidate_evidence": "annot",
    "transition.source_analysis.path": "annot",
    "transition.source_analysis.line_or_event": "extension",
    "transition.source_location": "extension",
    "transition.output_location": "extension",
    "transition.offset_quarter_notes": "extension",
    "transition.prior_state": "extension", "transition.proposed_state": "extension",
    "transition.operational_action": "extension",
    "transition.emitted_marker": "extension", "transition.reasons": "extension",
    "transition.confidence": "extension", "transition.ambiguity_class": "extension",
    "transition.changed_from_frozen": "extension",
    "transition.changed_from_earlier_research": "extension",
    "transition.visual_review_receipt": "extension",
    "transition.future_focused_review_reason": "extension",
    "transition.audit_history": "extension",
}


def observed_musicxml_tags(corpus_glob):
    tags = set()
    for f in glob.glob(corpus_glob, recursive=True):
        for e in etree.parse(f).getroot().iter():
            if isinstance(e.tag, str):
                tags.add(e.tag)
    return tags


def observed_review_fields(register_path):
    reg = json.load(open(register_path))
    if 'work' in reg:
        reg = dict(works=[reg['work']], transitions=reg['transitions'])
    fields = set()

    def top(obj, prefix, arrays=("audit_history",)):
        for k, v in obj.items():
            p = f"{prefix}{k}"
            if k in ("source",) and isinstance(v, dict):
                for k2 in v:
                    fields.add(f"{p}.{k2}")
            elif k == "audit_history":
                for item in v:
                    for k2 in item:
                        fields.add(f"{p}[].{k2}")
                fields.add(p) if not v else None
            elif k in ("musical_review", "source_analysis") and isinstance(v, dict):
                for k2 in v:
                    fields.add(f"{p}.{k2}")
            elif k == "focused_review" and isinstance(v, dict):
                for k2 in v:
                    fields.add(f"{p}.{k2}")
            else:
                fields.add(p)

    for w in reg["works"]:
        top(w, "")
    for t in reg["transitions"]:
        top(t, "transition.")
    return fields


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True,
                    help="glob of melo.musicxml files")
    ap.add_argument("--register", required=True, help="Glob of registers or finite per-work review slices")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--out", default=str(ROOT / "spec/field-inventory.json"))
    args = ap.parse_args()

    tags = observed_musicxml_tags(args.corpus)
    registers = sorted(glob.glob(args.register))
    if not tags or not registers:
        sys.exit('field inventory requires reachable score and review specimens')
    rfields = set().union(*(observed_review_fields(path) for path in registers))

    gaps = []
    for t in sorted(tags):
        if t not in MUSICXML_CARRIERS:
            gaps.append(f"musicxml element not in inventory: {t}")
    for f in sorted(rfields):
        base = f
        if base not in REVIEW_CARRIERS:
            # audit_history entries under transitions share the work rules
            alt = base.replace("transition.audit_history[]", "audit_history[]")
            if alt not in REVIEW_CARRIERS and not any(
                    base.startswith(k + ".") or base == k for k in REVIEW_CARRIERS):
                gaps.append(f"review field not in inventory: {f}")

    inv = {
        "date": "2026-09-17",
        "musicxml": {t if not t.startswith("{") else "melo:" + t.split("}")[1]:
                     MUSICXML_CARRIERS[t] for t in sorted(tags) if t in MUSICXML_CARRIERS},
        "review": {f: REVIEW_CARRIERS[f] for f in sorted(REVIEW_CARRIERS)},
        "gaps": gaps,
    }
    if not args.check:
        json.dump(inv, open(args.out, "w"), indent=1)
        print(f"wrote {args.out}")
    elif not pathlib.Path(args.out).exists() or any(
            json.loads(pathlib.Path(args.out).read_text()).get(key) != inv[key]
            for key in ('musicxml', 'review', 'gaps')):
        gaps.append('stored field inventory differs from the observed fixtures; regenerate the inventory')
    if gaps:
        for g in gaps:
            print(f"GAP: {g}")
        sys.exit(1)
    print(f"inventory closed: {len(tags)} musicxml elements, "
          f"{len(rfields)} review fields, 0 gaps")


if __name__ == "__main__":
    main()
