# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""Run the pure MeloPresto chord normalizer as a module."""

from __future__ import annotations

from .cli import main


if __name__ == "__main__":
    raise SystemExit(main(prog="python -m tools.chord_normalizer"))
