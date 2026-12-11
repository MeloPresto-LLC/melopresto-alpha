# MeloPresto Alpha

MeloPresto is a free and open-source music system for learning, playing, and writing music. This repository is the starting point for the developer Alpha. Start with the [Alpha downloads and checksums](https://github.com/MeloPresto-LLC/melopresto-alpha/releases/tag/alpha-2026-12-11-r2) or build from source below.

## Start here

| I want to… | Start with |
| --- | --- |
| Build MeloPresto Jammer | [Android](docs/BUILD.md#android-jammer) or [iPhone and iOS Simulator](docs/BUILD.md#iphone-jammer) |
| Build MeloSinger or MeloPresto Synth | [Apple silicon VST3 plug-ins](docs/BUILD.md#desktop-instruments-on-mac); both instruments are also included in Jammer |
| Build MeloPresto Score | [Separate public Score repository](https://github.com/MeloPresto-LLC/melopresto-score) and [tested macOS candidate](docs/BUILD.md#melopresto-score) |
| Convert a score or use the notation formats | [Convert and validate a small MusicXML exercise](docs/CONVERT.md#convert-a-musicxml-exercise), then see the [three exchange forms](notation/examples/README.md) |

See [Install and try](docs/INSTALL.md) for smoke tests and the [MeloPresto Alpha wiki](https://github.com/MeloPresto-LLC/melopresto-alpha/wiki) for more context. For iPhone, use the source build instructions. The Apple silicon synth download is a disk image containing both VST3 plug-ins. Score has separate Apple silicon and Intel disk images.

## Where things live

- [Libraries/melo](Libraries/melo/): shared Rust Kernel, API and native hosts.
- [sdk/examples/melopresto-jammer-kotlin](sdk/examples/melopresto-jammer-kotlin/): Jammer app and iOS project.
- [sdk/audio](sdk/audio/) and [Sounds](Sounds/): plug-in hosts, MeloSinger, and synth assets.
- [notation](notation/), [Specs](Specs/) and [tools](tools/): exchange formats, schemas, samples, and converters.

## Build evidence

- [Alpha hosted run](https://github.com/MeloPresto-LLC/melopresto-alpha/actions/runs/48241784817), source `1e9664070bf6441c0a4ea642b93e96cd1cbcfe4e`: Android debug build and unit-test job, converter example, MeloPresto Synth VST3 validator (47/47), and iOS Simulator app, Simulator UI-test bundle and unsigned device builds. The Simulator UI tests were compiled, not run. No physical phone installation or current Android synth measurement was verified by this run.
- [Score hosted run](https://github.com/MeloPresto-LLC/melopresto-score/actions/runs/48225264999), Score source `64f25618dc0261408ee869fb89fff3ccadc79047` and public Alpha dependency `4eb5099961da3f247ce1277272fbcfca41fba444`: macOS build, PDF export, Melo-MEI import and a four-note MIDI import check. This is candidate evidence, not verification of Score’s default branch or a packaged installer.

## Participate

[Support](SUPPORT.md) explains where to ask questions or report problems. Read [Contributing](CONTRIBUTING.md), the [code of conduct](CODE_OF_CONDUCT.md), and the [security reporting policy](SECURITY.md). See [software licenses](LICENSE), [third-party notices](RUST_THIRD_PARTY_NOTICES.md), and [converter fixture rights](docs/CONVERTER-FIXTURE-RIGHTS.md) before redistributing material.
