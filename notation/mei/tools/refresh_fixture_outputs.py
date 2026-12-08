"""Regenerate only the nine selected fixtures from retained Melo-Ready packages."""
import argparse
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent.parent


def refresh(core_root, selected=None):
    sys.path.insert(0, str(core_root))
    from tools.musicxml_to_melo.ready_writer import convert_package
    from melomei.reviewio import attach_ready_analysis
    names = ['openscore-lieder-lc6019054', 'openscore-lieder-lc6019300', 'openscore-lieder-lc6045936', 'openscore-lieder-lc6050301', 'openscore-lieder-lc6053984']
    names += ['melo-synthetic-001', 'melo-synthetic-002', 'melo-synthetic-003', 'voice-and-piano']
    if selected:
        if not set(selected).issubset(names):
            raise ValueError('selection must name retained finite packages')
        names = [name for name in names if name in selected]
    for name in names:
        package = ROOT / 'fixtures/packages' / name
        folder = ROOT / 'fixtures/works'
        if name == 'melo-synthetic-002':
            folder /= 'direct-only'
        output = folder / (name + '.melo.musicxml')
        receipt = convert_package(package, output)
        # Keep diagnostic scratch paths out of receipts shipped with fixtures.
        for kind, result in receipt["validation"].items():
            if result["passed"]:
                result["diagnostic"] = f"{output.name}: {kind} validation passed"
        receipt_path = package / 'conversion-receipt.json'
        receipt_path.write_text(json.dumps(receipt, indent=2) + '\n')
        review_path = folder / (name + '.review-slice.json')
        if review_path.exists():
            review = json.loads(review_path.read_text())
            review = attach_ready_analysis(review, package / 'melo-ready.json', receipt_path, output)
            review_path.write_text(json.dumps(review, indent=1, ensure_ascii=False) + '\n')
        print(name, 'validated and regenerated', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--core-root', required=True, type=Path)
    parser.add_argument('--work', action='append', help='Refresh only this retained finite package; repeat for more selections')
    args = parser.parse_args()
    refresh(args.core_root.resolve(), args.work)
