# Vendored official MEI schemas

Downloaded 2026-08-26 from the official Music Encoding Initiative (MEI) schema service at `https://music-encoding.org/schema/5.1/`. These files are verbatim, unmodified generated schemas for MEI release 5.1 and are licensed under the Educational Community License version 2.0 (ECL-2.0), as stated in each file's header. They are vendored here as read-only validation baselines; this repository never hand-edits them.

| File | SHA-256 (Secure Hash Algorithm 256-bit) |
|---|---|
| `mei-CMN.rng` | `f6440d5eb59c3e903f2a7a64ea26518646186f8449b86096106846a269eb354b` |
| `mei-all.rng` | `24f0d6e53eebdaf6e85f91f38fccc479bf91a200e15177d5284070cafd3b29bc` |
| `mei-basic.rng` | `18c5f54324ba55cba264a79959b638f5eab95e04b42bb93d858d90e136c98a4a` |

The upstream ODD (One Document Does-it-all) sources for these schemas live in the official `music-encoding/music-encoding` repository; `make schemas` in this repository regenerates only JiMS-owned artifacts and re-verifies these hashes rather than regenerating upstream MEI.
