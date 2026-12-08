# MeloPresto Alpha

MeloPresto is a music system for learning, playing and writing music. This repository is the starting point for testing the Alpha and reporting problems.

## Get a build

Look for the prerelease in [GitHub Releases](https://github.com/MeloPresto-LLC/melopresto-alpha/releases). Choose only a file explicitly listed for your device and operating system. A platform without a release asset does not have an installable package here. Release notes identify the exact source revision, supported systems, file hashes, and known limitations.

| Component | What has been verified |
| --- | --- |
| MeloPresto Jammer for Android | The local debug build passed 309 tests and played both included synths in an Android emulator. The tested package has an Android debug signature, not a distribution signature. No physical phone install was verified. |
| MeloPresto Jammer for iPhone | Local unsigned iPhone and simulator builds succeeded, both including MeloSinger and MeloPresto Synth. These are not installable downloads for testers. The current volume-button SHIFT uses an interface Apple does not document for app distribution. |
| MeloSinger and MeloPresto Synth for Mac | Both local Apple silicon plug-ins passed the Virtual Studio Technology 3 (VST3) format validator. These are local test builds. No signed distribution installer or publicly downloadable package has been verified. |
| MeloPresto Score for Mac | The connection to the shared MeloPresto code passed its local check. A full build from publicly available source and a clean Mac install have not been verified. |

See [Install and try](docs/INSTALL.md) for package and source-build paths, and [Build and test](docs/BUILD.md) for the developer commands. For normal Alpha use, follow the install steps in the release notes when a build appears. Do not change device-wide security settings to install an Alpha package.

## Work with scores and notation

Start with the [TiMS-to-MeloPresto conversion guide](docs/CONVERT.md). The [notation example](notation/examples/README.md) lets you compare enriched Melo-MusicXML, ordinary MusicXML, and Melo-MEI without downloading a corpus.

## Report a bug

Search [Issues](https://github.com/MeloPresto-LLC/melopresto-alpha/issues) before creating a report. If the tracker is not available yet, use the published [MeloPresto feedback contact](https://www.melopresto.com/corrections/) for ordinary feedback. Include the component, build, device and operating system, steps to reproduce, expected result, and actual result. Remove personal information and credentials from screenshots or logs.

For contributions, see [CONTRIBUTING](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md). For vulnerabilities or potentially sensitive reports, read [SECURITY](SECURITY.md) before posting anything.
