# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Generate a versioned tonal-decision response from an accepted review register."""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from .decision_contract import response_from_review, validate_response


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--packet", type=Path, required=True)
    parser.add_argument("--review-register", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    packet = json.loads(args.packet.read_text(encoding="utf-8"))
    review = json.loads(args.review_register.read_text(encoding="utf-8"))
    response = response_from_review(packet, review, args.review_register)
    decisions, receipt = validate_response(packet, response)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(response, indent=2, sort_keys=True, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps({"decision_count": len(decisions), "validated": receipt["validated"], "output": str(args.output.resolve())}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
