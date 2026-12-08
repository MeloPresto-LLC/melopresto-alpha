# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Refuse changes to accepted source/prepared audio before packaging."""
import hashlib
import json
from pathlib import Path

root = Path(__file__).resolve().parent
for name, expected in json.loads((root / "assets/sha256.json").read_text()).items():
    actual = hashlib.sha256((root / name).read_bytes()).hexdigest()
    if actual != expected:
        raise SystemExit(f"Accepted asset changed: {name}")
print("Accepted audio asset hashes verified")
