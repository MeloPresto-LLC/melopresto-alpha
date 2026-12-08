#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Jim Plamondon
# SPDX-License-Identifier: Apache-2.0
"""MeloPresto chord naming for Python tools: a thin client of the Kernel.

The chord-naming rules live in the Kernel crate `melo-chord` and are reached
through `melo-api`. This package holds no rule: `kernel` keeps one child
process of the `melo-api` example program `chord_name` for the life of the
Python process, and the other modules hand it requests and return its
replies under the names the tools import.

Layout:

- `kernel`     -- the one connection to the Kernel's `chord_name` program.
- `tables`     -- lookups in the tables the Kernel's grammar is built on
                  (`melo_api::chord_naming_tables_json`).
- `grammar`    -- names read and written by the Kernel.
- `construct`  -- the notes of a name, and the fold into a naming field.
- `normalize`  -- one chord record in, one typed result out.
- `adapter`    -- the TiMS pitch-frame to MeloPresto note-class boundary.
- `cli`        -- one corpus record in, one result record out.

Build the Kernel's program once from `Libraries/melo/`:
`cargo build --release -p melo-api --example chord_name`.
"""

from __future__ import annotations

__all__ = ["kernel", "tables", "grammar", "construct", "normalize", "adapter", "cli"]
