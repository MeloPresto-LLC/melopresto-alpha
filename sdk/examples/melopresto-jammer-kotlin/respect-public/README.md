<!--
SPDX-FileCopyrightText: 2026 Jim Plamondon
SPDX-License-Identifier: Apache-2.0
-->

# MeloPresto™ Jammer RESPECT public bundle

RESPECT is the discovery, launch, and Experience API interoperability contract exercised by the external Test Suite. This directory contains source facts and a deterministic generator; generated deployment output belongs in an ignored `dist/` or an external evidence directory. The generator inventories the real MeloPresto Song source files that are deliberately excluded from the Android Package Kit. It creates one OPDS (Open Publication Distribution System) publication, one Readium Web Publication wrapper, one acquisition App Link, one generated cover, and one Secure Hash Algorithm 256-bit integrity declaration for each real lesson, and it copies the exact MeloPresto Song bytes into that lesson's independently downloadable wrapper.

Generate a bundle by supplying the selected root HTTPS origin and the public SHA-256 fingerprint of the selected Android signing certificate:

`python generate.py --origin https://host.example --fingerprint AA:BB:... --output dist`

Serve the generated directory with `serve.py` for diagnostic tunneling. The server supplies role-specific media types, content lengths, entity tags, and conditional `304 Not Modified` responses. Supply `--certfile` and `--keyfile` together to exercise a local Transport Layer Security endpoint and `--bind` when an emulator must reach the host. Production deployment must provide equivalent behavior at the stable owner-controlled origin.

Temporary origins and debug fingerprints are provisional inputs only. Neither is stored in the source model.
