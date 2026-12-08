# MeloPresto Jammer for Android and iOS

This project builds the ordinary MeloPresto Jammer and its bundled synth and singer. It uses the Rust workspace at Libraries/melo, the receiver profiles and the sound library from the source bundle, and the host and plug-in notices in notices/aap.

Android needs the Android SDK, Android NDK, a Java 17 or compatible runtime, Rust Android targets and cargo-ndk. Use the checked-in Gradle wrapper. The AAP host AAR is a separately obtained, SHA-256-pinned dependency; use the release and checksum named in build.gradle.kts, then supply its path with the aapCoreAar Gradle property. The ordinary package identity is com.melopresto.jammer.

For a local Android build, run ./gradlew :app:assembleDebug. For the iOS simulator, run iosApp/build_ios.sh simulator with Xcode, XcodeGen and the Rust arm64 simulator target installed. Debug and simulator builds are not signed release packages. Do not bypass the release checks.

## License

MeloPresto’s own Jammer app code is Apache-2.0. See the [Android dependency notices](notices/android/NOTICE.md) and the separate attributions in the packaged app.
