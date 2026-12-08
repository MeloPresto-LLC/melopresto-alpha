#!/usr/bin/env python3
"""Publish the durable per-work MeloPresto MEI archive.

Writes one validated MEI file beside each work's canonical converted score,
whose file name the corpus manifest records in receipts[].output_path (owner decision 2026-08-26, option 1a: the MEI
sits next to the source it was generated from, so the pairing can never be
orphaned), and emits a release manifest recording, per work, the source and
MEI SHA-256 (Secure Hash Algorithm 256-bit) digests, the validation result,
and the semantic-parity result.

Nothing is published unless it validates AND round-trips: a work that fails
either gate is reported and its MEI file is removed, so a published archive
never contains an unverified file. Re-running regenerates in place.

Usage:
  publish_corpus.py --corpus <PRODUCTION_100_RESULTS.json> \
                    --review-root <dir with review-register.json> \
                    [--manifest <path>] [--dry-run]
"""

import argparse
import hashlib
import json
import pathlib
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from melomei import TOOL_NAME, TOOL_VERSION  # noqa: E402
from melomei.musicxml import parse_melo_musicxml  # noqa: E402
from melomei.reviewio import load_slice  # noqa: E402
from melomei.meiwrite import write_mei  # noqa: E402
from melomei.meiread import read_mei  # noqa: E402
from melomei.snapshot import build_snapshot, diff_snapshots  # noqa: E402
import validate_mei  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent


def sha256(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--corpus", required=True)
    ap.add_argument("--review-root", required=True)
    ap.add_argument("--manifest")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()

    corpus = pathlib.Path(args.corpus)
    register = str(pathlib.Path(args.review_root) / "review-register.json")
    res = json.load(open(corpus))
    # The source file name comes from the manifest's own record of what it
    # wrote, so this reader holds no spelling of the corpus's file names.
    sources = {r["work_id"]: pathlib.PurePath(r["output_path"]).name for r in res["receipts"]}
    work_ids = list(sources)

    entries = []
    failures = []
    t0 = time.time()
    for wid in sorted(work_ids):
        src = corpus.parent / wid / sources[wid]
        out = corpus.parent / wid / f"{wid}.mei"
        model = parse_melo_musicxml(src)
        review = load_slice(register, wid)
        write_mei(model, review, out)
        errors = validate_mei.validate(out)
        diffs = [d[0] for d in diff_snapshots(build_snapshot(model, review),
                                              build_snapshot(*read_mei(out)))]
        ok = not errors and not diffs
        if not ok:
            failures.append({"work_id": wid, "validation_errors": errors[:5],
                             "snapshot_diffs": diffs[:5]})
            out.unlink(missing_ok=True)
        elif args.dry_run:
            out.unlink(missing_ok=True)
        entries.append({
            "work_id": wid,
            "source": str(src), "source_sha256": sha256(src),
            "mei": str(out) if ok and not args.dry_run else None,
            "mei_sha256": sha256(out) if ok and not args.dry_run else None,
            "transitions": len(review["transitions"]),
            "validated": not errors,
            "parity": not diffs,
        })

    manifest = {
        "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "generator": f"{TOOL_NAME} {TOOL_VERSION} (mei-melo publish_corpus)",
        "profile": "MeloPresto MEI: MEI 5.1 CMN + urn:melopresto:mei:1 (see spec/MAPPING.md)",
        "corpus_manifest": str(corpus),
        "corpus_manifest_sha256": sha256(corpus),
        "review_register": register,
        "review_register_sha256": sha256(register),
        "works": len(entries),
        "published": sum(1 for e in entries if e["mei"]),
        "transitions": sum(e["transitions"] for e in entries),
        "failures": failures,
        "note": ("Each MEI file is self-contained: it carries the complete "
                 "musical record and the per-work review record. Regenerate "
                 "rather than hand-editing. MeloPresto MusicXML plus the review "
                 "register remains the canonical source."),
        "entries": entries,
    }
    mpath = pathlib.Path(args.manifest) if args.manifest else (
        corpus.parent / "MEI_ARCHIVE_MANIFEST.json")
    if not args.dry_run:
        json.dump(manifest, open(mpath, "w"), indent=1)
    print(f"{manifest['published']}/{len(entries)} works published "
          f"({manifest['transitions']} transitions) in {time.time()-t0:.1f}s"
          + (" [dry run]" if args.dry_run else f"; manifest: {mpath}"))
    for f in failures:
        print(f"  NOT PUBLISHED {f['work_id']}: "
              f"{(f['validation_errors'] or f['snapshot_diffs'])[:1]}")
    sys.exit(1 if failures else 0)


if __name__ == "__main__":
    main()
