// SPDX-FileCopyrightText: 2026 Jim Plamondon
// SPDX-License-Identifier: Apache-2.0

// The AAP (Audio Plugins For Android) host wrapper for MeloPresto Jammer.
//
// AAP is a third-party library (MIT licence) under which each synthesizer is
// its own installed app that a host app calls across processes. Its host
// library, androidaudioplugin-release.aar of aap-core 0.12.2, is compiled
// Kotlin whose metadata the Kotlin compiler MeloPresto Jammer builds with
// (2.0.21) does not read. This module is therefore written in Java and is
// the only code that names an AAP class: MeloPresto Jammer's Kotlin sees
// this module's own types and never has the library on its compile classpath.
//
// The library is not in this repository. Its path is given per machine; see
// the root build file's `aapCoreAar`.

import java.io.File

plugins {
    id("com.android.library")
}

@Suppress("UNCHECKED_CAST")
val aapCoreAar = rootProject.extra["aapCoreAar"] as Provider<File>

android {
    namespace = "org.melopresto.jammer.aaphost"
    compileSdk = 36

    defaultConfig {
        minSdk = 29 // aap-core 0.12.2 declares 29
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    // Compiled against, never packaged from here: the app packages the library itself.
    compileOnly(files(aapCoreAar))
    // The library's public types name these Kotlin types (Unit, Continuation).
    compileOnly("org.jetbrains.kotlin:kotlin-stdlib:2.0.21")
}
