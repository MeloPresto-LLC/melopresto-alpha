# Build and test the MeloPresto Alpha

Run commands from the Alpha source root unless directed otherwise. Use the exact source revision in the release notes. Previous local test results below describe the tested builds, not every combination of machine, platform, or release revision. See [Install and try](INSTALL.md) for when to build from source and what can be installed.

## Android Jammer

The Android app needs Android 10 or later (API level 29). For a developer build, use the checked-in Gradle 8.10.2 wrapper, Android software development kit (SDK) platform 36, Android native development kit (NDK) 28.2.13676358, Java 17 or a compatible Java runtime, Rust with the `aarch64-linux-android` and `armv7-linux-androideabi` targets, and cargo-ndk. The local verification used Java 21, Rust 1.96.0 and cargo-ndk 4.1.2. From the Alpha source root, prefetch the locked Rust dependencies with `cargo fetch --locked --manifest-path Libraries/melo/Cargo.toml`. The Gradle tasks inspect those dependencies offline. Install the Python package `jsonschema` to check the bundled synth’s receiver profile.

Set `JAVA_HOME` to your JDK directory and `ANDROID_HOME` to your installed Android SDK directory before running Gradle.

Jammer needs the Audio Plugins For Android (AAP) host library separately. Download `androidaudioplugin-release.aar` from [aap-core 0.12.2](https://github.com/atsushieno/aap-core/releases). Its SHA-256 checksum is `0044a47e6c443959bf80a2a439f2578ae2b7d6d96741cb4dbd59c58e773616ca`. Set `AAP_CORE_AAR` to the full path of that verified file. A fresh checkout still needs its normal Gradle and Cargo dependency downloads.

```sh
cd sdk/examples/melopresto-jammer-kotlin
./gradlew "-PaapCoreAar=$AAP_CORE_AAR" :app:testDebugUnitTest :app:assembleDebug
```

The debug Android application package (APK) is at `app/build/outputs/apk/debug/app-debug.apk`. The local candidate passed 309 tests and played both included instruments on an isolated Android emulator. For your own emulator, install that local debug package, open MeloPresto Jammer, select MeloSinger or MeloPresto Synth, and check that playing a note makes sound. The tested package has a debug signature, not a distribution signature. No physical phone install was verified. On a Mac, leave the Rust build output in its normal workspace location so the test runner can load the local Rust library; if it was explicitly relocated, pass the matching directory with `-PmeloUniffiLibraryPath`.

## iPhone Jammer

Use an Apple silicon Mac with Xcode, XcodeGen, and the Android build dependencies above, because Gradle generates the shared build assets. The local checks used Xcode 27.2 and XcodeGen 2.49.0. Install the Rust `aarch64-apple-ios` and `aarch64-apple-ios-sim` targets. The deployment target in the project is iOS 16.0. Set `JAVA_HOME` to your installed JDK 17 or later, and `ANDROID_HOME` to your Android SDK directory. Export the Gradle property below from the same verified AAP path used for Android; leave the Rust output in its default workspace location.

```sh
: "${JAVA_HOME:?Set JAVA_HOME to the root of your JDK first}"
export JAVA_HOME
export ORG_GRADLE_PROJECT_aapCoreAar="$AAP_CORE_AAR"
cd sdk/examples/melopresto-jammer-kotlin/iosApp
./build_ios.sh simulator
./build_ios.sh device
```

Both local builds contained the MeloSinger and MeloPresto Synth extensions. The iPhone-target build is unsigned and cannot be installed as a tester download. The volume-button SHIFT in this version uses an unpublished Apple interface. No signed distribution route has been verified for this build.

## Desktop instruments on Mac

MeloSinger and MeloPresto Synth are Virtual Studio Technology 3 (VST3) plug-ins. The local verification used an Apple silicon Mac, Xcode 27.2, CMake 4.4.0, Ninja 1.13.2, Rust 1.96.0 and the [Steinberg VST3 software development kit](https://github.com/steinbergmedia/vst3sdk) at tag `v3.8.1_build_84` (commit `3cdf9ca5d1f5b1b21e0a86832aa4abe55607bd96`, including its submodules). The development kit is a separate dependency. Follow the build and asset instructions for the instrument you want.

- **MeloSinger:** Follow “Build and verify on macOS” in `sdk/audio/melosinger/README.md`. The script takes the full paths to the SDK and to a new build directory. This source includes the eight checksum-verified voice recordings used by the build. Their [attribution and license](../sdk/audio/melosinger/ATTRIBUTION.md) are separate from the plug-in code.
- **MeloPresto Synth:** Use `Libraries/melo/hosts/vst3/CMakeLists.txt`. From `Libraries/melo`, build the Rust library with `cargo build --locked --release -p melo-synth-bridge --lib`. Configure the VST3 target with `MELO_SYNTH_BUILD_PLUGIN=ON`, the SDK directory in `MELO_SYNTH_VST3_SDK_DIR`, and an explicit build directory. The build reads the pinned sound library in `Sounds/library`; do not substitute assets from another source revision. Build `MeloPrestoSynth` and `validator`, then run the validator against the produced bundle.

Both local plug-ins passed 47 validator checks each. MeloSinger passed 12 additional pitch and silence cases, and MeloPresto Synth passed its host and processing checks. These are Apple silicon development builds, not signed packages for distribution. A release must state supported macOS versions, provide an actual package and verify that it is detected in a supported host.

## MeloPresto Score

MeloPresto Score is a fork of MuseScore Studio. Upstream MuseScore build steps by themselves do not build MeloPresto Score. The [MeloPresto Score repository](https://github.com/MeloPresto-LLC/melopresto-score) is public. The [macOS build guide for the Alpha candidate](https://github.com/MeloPresto-LLC/melopresto-score/blob/64f25618dc0261408ee869fb89fff3ccadc79047/MACOS-BUILD.md) identifies the build prerequisites. Use Score revision `64f25618dc0261408ee869fb89fff3ccadc79047` with its [pinned public Alpha Core revision](https://github.com/MeloPresto-LLC/melopresto-alpha/tree/4eb5099961da3f247ce1277272fbcfca41fba444) for this rehearsal. The candidate is not a published installer. Do not substitute an unrelated Core revision or a private credential.
