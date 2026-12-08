// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

// MeloPresto Synth, the AAP (Audio Plugins For Android) plug-in that ships inside
// MeloPresto Jammer's package. This module carries what the package needs for it:
// the manifest entries (the AAP library's service and the library-text provider,
// both in the package's own process ":synth"), the provider's Java, the plug-in's
// native library libmelopresto_synth_aap.so (the Rust crate
// sdk/apps/melopresto-synth-aap/plugin) and its aap_metadata.xml. The AAP service
// class itself comes from the AAP host library that the app already packages.

plugins {
    id("com.android.library")
}

// The plug-in's own version, as AAP lists it (aap_metadata.xml): MeloPresto Jammer's versionName,
// which checkMeloPrestoSynthProfile (app/build.gradle.kts) holds it to. A host knows the plug-in
// by the package's version, which is MeloPresto Jammer's.
val synthPluginVersion = "0.1.0"
extra["synthPluginVersion"] = synthPluginVersion

android {
    namespace = "org.melopresto.jammer.synth"
    compileSdk = 36

    defaultConfig {
        minSdk = 29 // aap-core 0.12.2 declares 29
        ndk {
            abiFilters += listOf("armeabi-v7a", "arm64-v8a")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    // The NDK (native development kit) MeloPresto Jammer builds with.
    ndkVersion = "28.2.13676358"
    sourceSets["main"].jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs"))
    sourceSets["main"].res.srcDir(layout.buildDirectory.dir("generated/aapRes"))
}

@Suppress("UNCHECKED_CAST")
val rustSourceInputs = rootProject.extra["rustSourceInputs"] as (String, List<File>) -> Provider<List<File>>

val meloRustWorkspace = layout.projectDirectory.dir("../../../../Libraries/melo")
val meloSoundLibraryDir = layout.projectDirectory.dir("../../../../Sounds/library")
val pluginCrateDir = layout.projectDirectory.dir("../../../apps/melopresto-synth-aap/plugin")
val generatedAapMetadata = layout.buildDirectory.file("generated/aapRes/xml/aap_metadata.xml")
val generatedJniLibs = layout.buildDirectory.dir("generated/jniLibs")

// aap_metadata.xml is written from MeloPresto Synth's parameter registry and the
// library's catalog, so the host's ranges and the plug-in's have one source.
val writeAapMetadata by tasks.registering(Exec::class) {
    group = "build"
    description = "Write res/xml/aap_metadata.xml from MeloPresto Synth's parameter registry."
    workingDir = meloRustWorkspace.asFile
    commandLine(
        "cargo", "run", "-q", "-p", "melopresto-synth-aap", "--bin", "melopresto_synth_aap_metadata", "--locked", "--offline", "--",
        meloSoundLibraryDir.asFile.absolutePath, synthPluginVersion, generatedAapMetadata.get().asFile.absolutePath,
    )
    // The metadata generator is a binary of the plug-in crate: its closure holds the parameter
    // registry (melo-synth-bridge), and the library's catalog is read from Sounds/library.
    inputs.files(rustSourceInputs("melopresto-synth-aap", listOf(meloSoundLibraryDir.asFile)))
    outputs.file(generatedAapMetadata)
}

// libmelopresto_synth_aap.so for both ABIs. The shared C++ runtime it links is the
// one MeloPresto Jammer's app module already packages (the same NDK).
// The library is built by the one program that record-synth-build and restate-synth-digest also run
// (tools/build_melopresto_synth_aap.py: cargo-ndk through a fixed path, so that the library's bytes do
// not depend on where this checkout is, and the package can be held to the measured build byte for byte).
val buildMeloPrestoSynthAapProgram = layout.projectDirectory.file("../../../../tools/build_melopresto_synth_aap.py")
val buildMeloPrestoSynthAap by tasks.registering(Exec::class) {
    group = "build"
    description = "Build libmelopresto_synth_aap.so with cargo-ndk, through tools/build_melopresto_synth_aap.py."
    workingDir = meloRustWorkspace.asFile
    environment("ANDROID_NDK_HOME", android.ndkDirectory.absolutePath)
    commandLine("python3", buildMeloPrestoSynthAapProgram.asFile.absolutePath, "--out", generatedJniLibs.get().asFile.absolutePath)
    inputs.files(rustSourceInputs("melopresto-synth-aap", listOf(buildMeloPrestoSynthAapProgram.asFile)))
    outputs.dir(generatedJniLibs)
}

tasks.named("preBuild") { dependsOn(writeAapMetadata, buildMeloPrestoSynthAap) }

@Suppress("UNCHECKED_CAST")
val aapCoreAar = rootProject.extra["aapCoreAar"] as Provider<File>

dependencies {
    // MeloPresto Synth's service is a subclass of the AAP library's; compiled against, never
    // packaged from here (the app packages the library itself).
    compileOnly(files(aapCoreAar))
}
