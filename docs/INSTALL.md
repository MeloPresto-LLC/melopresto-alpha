# Install and try the Alpha

Start with the source build instructions below. If [GitHub Releases](https://github.com/MeloPresto-LLC/melopresto-alpha/releases) later lists a download for your platform, check its filename and checksum against the release notes. Unsigned builds are not distribution packages.

| Component | How to try it | What to check |
| --- | --- | --- |
| Jammer on Android | Follow [Android Jammer](BUILD.md#android-jammer) to build a debug package. Install the resulting APK in a running emulator or a USB-debugging device you own with `adb install path/to/app-debug.apk`. If a release lists a matching APK, the same command applies to that package. | Open Jammer and play notes first with MeloSinger, then with MeloPresto Synth. A debug APK is for Alpha testing, not a store upgrade path. |
| Jammer on iPhone | Use [the Xcode Simulator source-build instructions](BUILD.md#iphone-jammer). Boot a supported iPhone simulator and run the simulator build. In the iOS project directory use `open -a Simulator`, use `xcrun simctl list devices booted` to find the simulator ID, then run `xcrun simctl install SIMULATOR_ID "DerivedData/Build/Products/Debug-iphonesimulator/MeloPresto Jammer.app"` once the simulator is booted. | Open Jammer from the simulator Home Screen. The device-target build is unsigned and is not a phone-install package. |
| MeloSinger and MeloPresto Synth (Apple silicon Mac) | Follow [Desktop instruments on Mac](BUILD.md#desktop-instruments-on-mac). Install the resulting `.vst3` bundle in `~/Library/Audio/Plug-Ins/VST3/` and rescan in a compatible host. | Play a note in each plug-in. A locally built bundle does not establish that a downloaded bundle will pass macOS security checks. No Intel, Windows or Linux package is represented as tested. |
| MeloPresto Score | Use the matching Score and Alpha dependency revisions in the [tested candidate build guide](BUILD.md#melopresto-score). | Open a short Melo document, save it, close it and reopen it. Only use a download when the release notes list it for your Mac. |
| Converter and notation extensions | Follow the [conversion guide](CONVERT.md), then try the [three notation forms](../notation/examples/README.md). | Generate the C-major exercise and [validate the generated file](CONVERT.md#validate-the-generated-file). The three-form example contains pre-generated files. |

Do not disable device-wide security settings to install an Alpha package. If a download is blocked by your operating system, use the verified source or simulator route where available, and report the exact error.
