#!/usr/bin/env python3
"""Direct semantic parity runner.

Modes:
  --fixtures            adversarial fixture works under fixtures/works/
  --corpus MANIFEST     the fixed 100-work corpus named by the conversion
                        plan's release manifest (PRODUCTION_100_RESULTS.json
                        shape: receipts[].work_id, with each work's
                        converted score in <work_id>/ beside the manifest,
                        under the file name its receipts[].output_path records)
Common:
  --review-root DIR     directory holding review-register.json
  --out DIR             where generated MEI and the parity manifest go

For every work: convert to MEI, validate (RelaxNG + Schematron + exact
checks), read the MEI back with no other input, and require deep semantic-
snapshot equality. Exit 0 only on 100 percent parity.
"""

import argparse
import json
import pathlib
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from melomei.musicxml import parse_melo_musicxml  # noqa: E402
from melomei.reviewio import load_slice, attach_ready_analysis  # noqa: E402
from melomei.meiwrite import write_mei  # noqa: E402
from melomei.meiread import read_mei  # noqa: E402
from melomei.snapshot import build_snapshot, diff_snapshots  # noqa: E402
import validate_mei  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent


def run_work(work_id, musicxml, register, out_dir, provisional, ready=None, receipt=None):
    out = out_dir / f"{work_id}.mei"
    model = parse_melo_musicxml(musicxml)
    review = load_slice(register, work_id) if register else None
    if ready:
        review = attach_ready_analysis(review, ready, receipt, musicxml)
    write_mei(model, review, out)
    errors = validate_mei.validate(out)
    src = build_snapshot(model, review)
    mei = build_snapshot(*read_mei(out))
    diffs = [{"path": d[0], "source": str(d[1])[:120], "mei": str(d[2])[:120]}
             for d in diff_snapshots(src, mei)]
    return {
        "work_id": work_id,
        "mei": str(out),
        "validation_errors": errors,
        "snapshot_diffs": diffs,
        "transitions": len(review["transitions"]) if review else 0,
        "parity": not errors and not diffs,
        "provisional_manifest": provisional,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixtures", action="store_true")
    ap.add_argument("--corpus")
    ap.add_argument('--musicxml', type=pathlib.Path, help='One explicitly selected complete work')
    ap.add_argument('--melo-ready', type=pathlib.Path)
    ap.add_argument('--conversion-receipt', type=pathlib.Path)
    ap.add_argument("--review-root")
    ap.add_argument("--out", default=str(ROOT / "reports" / "generated"))
    ap.add_argument("--provisional", action="store_true",
                    help="label results as run from a provisional manifest")
    args = ap.parse_args()
    if sum(bool(x) for x in (args.fixtures, args.corpus, args.musicxml)) != 1:
        ap.error('select exactly one of --fixtures, --corpus or --musicxml')
    if bool(args.melo_ready) != bool(args.conversion_receipt):
        ap.error('--melo-ready and --conversion-receipt must appear together')
    if args.melo_ready and not args.musicxml:
        ap.error('complete package arguments require one --musicxml specimen')

    out_dir = pathlib.Path(args.out)
    out_dir.mkdir(parents=True, exist_ok=True)
    register = None
    if args.review_root:
        register = str(pathlib.Path(args.review_root) / "review-register.json")

    works = []
    if args.musicxml:
        works.append((args.musicxml.stem, args.musicxml, register))
    elif args.fixtures:
        fixture_files = sorted((ROOT / "fixtures" / "works").glob("*.melo.musicxml"))
        # direct-only fixtures exercise shapes the fork's MusicXML import
        # cannot carry (they fail the MuseScore gate loudly by design and
        # are excluded from it; the direct path must carry them exactly)
        fixture_files += sorted(
            (ROOT / "fixtures" / "works" / "direct-only").glob("*.melo.musicxml"))
        for f in fixture_files:
            wid = f.name.replace(".melo.musicxml", "")
            local = f.with_name(f"{wid}.review-slice.json")
            works.append((wid, f, str(local) if local.exists() else register))
    elif args.corpus:
        manifest = pathlib.Path(args.corpus)
        res = json.load(open(manifest))
        for r in res["receipts"]:
            wid = r["work_id"]
            # The file name comes from the manifest's own record of what it
            # wrote, so this reader holds no spelling of the frozen set's names.
            mx = manifest.parent / wid / pathlib.PurePath(r["output_path"]).name
            works.append((wid, mx, register))
    else:
        sys.exit("one of --fixtures / --corpus is required")

    t0 = time.time()
    results = []
    for wid, mx, reg in works:
        if reg and reg.endswith(".review-slice.json"):
            # fixture-local slice: wrap into a one-work register shape
            sl = json.load(open(reg))
            tmp = out_dir / f"{wid}.register.json"
            json.dump({"schema": sl["schema"], "works": [sl["work"]],
                       "transitions": sl["transitions"],
                       "plan": {"reviewer": sl.get("review_agent")}}, open(tmp, "w"))
            reg = str(tmp)
        results.append(run_work(wid, mx, reg, out_dir, args.provisional,
                                args.melo_ready, args.conversion_receipt))

    ok = [r for r in results if r["parity"]]
    manifest = {
        "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "works": len(results), "parity_pass": len(ok),
        "transitions": sum(r["transitions"] for r in results),
        "provisional_manifest": args.provisional,
        "results": results,
    }
    mf = out_dir / "parity-manifest.json"
    json.dump(manifest, open(mf, "w"), indent=1)
    print(f"{len(ok)}/{len(results)} works pass parity "
          f"({manifest['transitions']} transitions) in {time.time()-t0:.1f}s; "
          f"manifest: {mf}")
    if args.provisional:
        print("NOTE: run against a PROVISIONAL corpus manifest; re-run when the "
              "conversion plan's release manifest lands.")
    sys.exit(0 if len(ok) == len(results) else 1)


if __name__ == "__main__":
    main()
