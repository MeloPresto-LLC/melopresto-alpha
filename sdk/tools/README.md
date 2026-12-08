<!-- SPDX-FileCopyrightText: 2026 Jim Plamondon -->
<!-- SPDX-License-Identifier: Apache-2.0 -->

# MeloPresto SDK — Tools

SDK build and helper tooling.

- The browser/MeloPresto Simulator build scripts live with the code they build, under `../web/melo-sound/` (`build_library.py`, `build_wasm.py`, `build_prototype.py`).
- Repository-wide checks (architecture rules, dependency boundaries, split readiness) live in the top-level `../../tools/` and are run by `.github/workflows/checks.yml`.

This directory is a home for SDK-specific helper scripts that are neither repo-wide checks nor part of a single build step. Add them here with a short usage note and an SPDX header.
