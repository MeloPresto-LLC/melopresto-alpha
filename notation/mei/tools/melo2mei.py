#!/usr/bin/env python3
"""Direct reference converter: one canonical MeloPresto MusicXML file plus its
per-work review slice -> one self-contained MeloPresto MEI file.

    python3 tools/melo2mei.py \
        --musicxml fixtures/works/openscore-lieder-lc6019054.melo.musicxml \
        --melo-ready fixtures/packages/openscore-lieder-lc6019054/melo-ready.json \
        --conversion-receipt fixtures/packages/openscore-lieder-lc6019054/conversion-receipt.json \
        --out work.mei

Omit --register/--work-id and the selected-analysis inputs for a score-only
conversion; the resulting MEI then carries the musical and MeloPresto MusicXML facts
only.
"""

import argparse
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from melomei.musicxml import parse_melo_musicxml  # noqa: E402
from melomei.reviewio import load_slice, attach_ready_analysis  # noqa: E402
from melomei.meiwrite import write_mei  # noqa: E402


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--musicxml", required=True)
    ap.add_argument("--register")
    ap.add_argument("--work-id")
    ap.add_argument("--melo-ready", help="Complete selected-analysis manifest to preserve")
    ap.add_argument("--conversion-receipt", help="Receipt binding the manifest and emitted MusicXML")
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    if bool(args.melo_ready) != bool(args.conversion_receipt):
        ap.error('--melo-ready and --conversion-receipt must be supplied together')
    model = parse_melo_musicxml(args.musicxml)
    review = None
    if args.register:
        if not args.work_id:
            sys.exit("--work-id is required with --register")
        review = load_slice(args.register, args.work_id)
    if args.melo_ready:
        review = attach_ready_analysis(review, args.melo_ready, args.conversion_receipt, args.musicxml)
    write_mei(model, review, args.out)
    print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
