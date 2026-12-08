// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

// The measuring host for AAP (Audio Plugins For Android). It is a test tool,
// not a product: it replays a plan of UMP (Universal MIDI Packet) words into
// one installed AAP plug-in and records the plug-in's output buffers.
//
// The AAP host library is a third-party file kept outside the repository.
// Pass its path:  -PaapCoreAar=/absolute/path/androidaudioplugin-release.aar
// Build offline only; every other dependency below is one MeloPresto Jammer
// already uses, so it is in the local Gradle cache.

plugins {
    id("com.android.application")
}

val aapCoreAar = providers.gradleProperty("aapCoreAar")

android {
    namespace = "org.melopresto.conformance.aapmeasure"
    compileSdk = 36

    defaultConfig {
        applicationId = "org.melopresto.conformance.aapmeasure"
        minSdk = 29 // AAP 0.12.2 declares 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk {
            abiFilters += listOf("arm64-v8a")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // The NDK (native development kit) MeloPresto Jammer already builds with.
    ndkVersion = "28.2.13676358"
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("generated/libcxx"))
}

// The AAP library links the shared C++ runtime but does not carry it; an app
// that builds native code gets it from its own build. This app has no native
// code, so the runtime is copied from the installed NDK.
val copySharedCxxRuntime by tasks.registering(Copy::class) {
    val prebuilt = android.ndkDirectory.resolve("toolchains/llvm/prebuilt").listFiles()!!.first { it.isDirectory }
    from(prebuilt.resolve("sysroot/usr/lib/aarch64-linux-android/libc++_shared.so"))
    into(layout.buildDirectory.dir("generated/libcxx/arm64-v8a"))
}
tasks.named("preBuild") { dependsOn(copySharedCxxRuntime) }

dependencies {
    implementation(files(aapCoreAar.get()))
    // The AAP library is compiled Kotlin; it needs these at run time.
    implementation("org.jetbrains.kotlin:kotlin-stdlib:2.0.21")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core-jvm:1.7.3")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.7.3")
    // Only ContextCompat is reached (the library registers a package-change
    // receiver). The rest of what this module names is not in the local cache
    // at these versions and is not needed, so it is left out.
    implementation("androidx.core:core:1.13.1") { isTransitive = false }
}

// AAP 0.12.2 asks for compile SDK 37, which the Android Gradle plug-in cached
// here (8.7.3) does not know. This tool calls only the hosting classes, none
// of which use SDK 37 interfaces, so the check is skipped rather than met.
tasks.matching { it.name.startsWith("check") && it.name.endsWith("AarMetadata") }.configureEach {
    enabled = false
}
