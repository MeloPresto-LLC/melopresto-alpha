import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import groovy.json.JsonSlurper
import java.net.URI
import java.util.Properties
import java.util.zip.ZipFile

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.multiplatform")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jetbrains.compose")
}

// The plug-in module states its own version, which checkMeloPrestoSynthProfile reads.
evaluationDependsOn(":synth-plugin")

val respectModelFile = file("../respect-public/model.json")
@Suppress("UNCHECKED_CAST")
val respectModel =
    JsonSlurper().parse(respectModelFile) as Map<String, Any?>
val respectPublicationOrigin = providers.gradleProperty(
    "respectPublicationOrigin",
).getOrElse("https://disabled.invalid").trimEnd('/')
val respectPublicationUri = URI(respectPublicationOrigin)
require(
    respectPublicationUri.scheme == "https" &&
        !respectPublicationUri.host.isNullOrBlank() &&
        respectPublicationUri.path.orEmpty() in setOf("", "/"),
) {
    "respectPublicationOrigin must be a root HTTPS origin"
}

kotlin {
    androidTarget {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_17)
        }
    }
    val iosDevice = iosArm64()
    val iosSimulator = iosSimulatorArm64()
    listOf(iosDevice, iosSimulator).forEach { target ->
        target.compilations.getByName("main").cinterops.create("melo_ios_kernel") {
            definitionFile.set(project.file("src/nativeInterop/cinterop/melo_ios_kernel.def"))
            includeDirs(project.file("../engine/include"))
        }
    }
    targets.withType<org.jetbrains.kotlin.gradle.plugin.mpp.KotlinNativeTarget>().configureEach {
        val rustTarget = if (name == "iosArm64") "aarch64-apple-ios" else "aarch64-apple-ios-sim"
        val rustLibrary = layout.projectDirectory.dir("../../../../Libraries/melo/target/$rustTarget/release")
            .file("libmelopresto_jammer_engine.a").asFile.absolutePath
        binaries.framework {
            baseName = "MeloPrestoJammerShared"
            isStatic = true
            linkerOpts(
                "-L${layout.projectDirectory.dir("../../../../Libraries/melo/target/$rustTarget/release").asFile.absolutePath}",
                "-lmelopresto_jammer_engine",
                "-framework", "AudioToolbox",
                "-framework", "CoreAudio",
                "-framework", "CoreFoundation",
                "-framework", "Security",
                "-framework", "SystemConfiguration",
            )
        }
        binaries.configureEach {
            if (name.endsWith("Test")) {
                linkerOpts(
                    rustLibrary,
                    "-framework", "AudioToolbox",
                    "-framework", "CoreAudio",
                    "-framework", "CoreFoundation",
                    "-framework", "Security",
                    "-framework", "SystemConfiguration",
                )
            }
        }
    }

    sourceSets {
        val commonMain by getting {
            dependencies {
                implementation(compose.runtime)
                implementation(compose.foundation)
                implementation(compose.ui)
                implementation(compose.material3)
                implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.3")
            }
        }
        val commonTest by getting {
            dependencies {
                implementation(kotlin("test"))
            }
        }
        val androidMain by getting {
            dependencies {
                // MeloPresto Jammer's Java wrapper of the AAP (Audio Plugins For
                // Android) host library; the Kotlin here sees the wrapper's own types only.
                implementation(project(":aap-host"))
                // MeloPresto Synth's AAP plug-in, shipped in this package in its own process.
                implementation(project(":synth-plugin"))
                implementation("androidx.activity:activity-compose:1.9.3")
                implementation(platform("androidx.compose:compose-bom:2024.10.01"))
                implementation("androidx.compose.foundation:foundation")
                implementation("androidx.compose.material3:material3")
                implementation("androidx.compose.ui:ui")
                implementation("androidx.compose.ui:ui-graphics")
                implementation("net.java.dev.jna:jna:5.19.1@aar")
            }
        }
        val androidUnitTest by getting {
            dependencies {
                implementation(kotlin("test"))
                implementation("org.json:json:20240303")
                implementation("net.java.dev.jna:jna:5.19.1")
            }
        }
    }
}

android {
    namespace = "org.melopresto.jammer"
    compileSdk = 36
    buildFeatures {
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "com.melopresto.jammer"
        minSdk = 29 // the AAP host library (aap-core 0.12.2) declares 29
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        manifestPlaceholders["respectAppLinkHost"] =
            providers.gradleProperty("respectAppLinkHost")
                .getOrElse(respectPublicationUri.host)
        manifestPlaceholders["respectLaunchPathPrefix"] =
            respectModel.getValue("launch_path_prefix").toString()
        buildConfigField(
            "String",
            "RESPECT_LESSON_IDENTIFIER_ROOT",
            "\"${respectModel.getValue("lesson_identifier_root")}\"",
        )
        buildConfigField(
            "String",
            "RESPECT_LAUNCH_PATH_PREFIX",
            "\"${respectModel.getValue("launch_path_prefix")}\"",
        )
        buildConfigField(
            "String",
            "RESPECT_DESCRIPTOR_URL",
            "\"$respectPublicationOrigin/melopresto-jammer/descriptor.json\"",
        )
        buildConfigField(
            "String",
            "RESPECT_LESSON_MEDIA_TYPE",
            "\"${respectModel.getValue("lesson_media_type")}\"",
        )

        ndk {
            abiFilters += listOf("armeabi-v7a", "arm64-v8a")
        }
    }

    sourceSets["debug"].jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs/debug"))
    sourceSets["release"].jniLibs.srcDir(layout.buildDirectory.dir("generated/jniLibs/release"))
    sourceSets["main"].assets.srcDir(layout.buildDirectory.dir("generated/meloSoundLibrary"))
    sourceSets["main"].assets.srcDir(layout.buildDirectory.dir("generated/meloReceiverProfiles"))
    sourceSets["main"].assets.srcDir(layout.buildDirectory.dir("generated/notices"))
}

// The AAP (Audio Plugins For Android) host library is under the MIT licence with cmidi2 (MIT)
// compiled into it; this package carries both licence texts, for MeloPresto Jammer's host and
// for MeloPresto Synth's plug-in alike, from the one record (THIRD_PARTY_NOTICES.md).
val copyAapNotices by tasks.registering(Copy::class) {
    from(layout.projectDirectory.dir("../notices/aap")) { include("*.txt", "sources.json") }
    into(layout.buildDirectory.dir("generated/notices/notices/aap"))
}

// Keep the app and dependency licenses in the Android package.
val androidLicenseNotices = listOf("NOTICE.md", "Apache-2.0.txt", "JNA-LICENSE.txt")
val copyAndroidLicenseNotices by tasks.registering(Copy::class) {
    from(layout.projectDirectory.dir("../notices/android")) { include(androidLicenseNotices) }
    into(layout.buildDirectory.dir("generated/notices/notices/android"))
}

// MeloPresto Singer, the second plug-in of MeloPresto Synth's library, sings with MeloSinger's voice
// (Katy, recordings by digifishmusic, Creative Commons Attribution 4.0), which is compiled into that
// library. The package carries the voice's attribution, with its source pages and the statement of
// what was changed, and the licence text, from MeloSinger's own folder (THIRD_PARTY_NOTICES.md).
val meloSingerNotices = listOf("ATTRIBUTION.md", "licenses/CC-BY-4.0.txt")
val copyMeloSingerNotices by tasks.registering(Copy::class) {
    from(layout.projectDirectory.dir("../../../audio/melosinger")) { include(meloSingerNotices) }
    into(layout.buildDirectory.dir("generated/notices/notices/melosinger"))
}

// The receiver profiles are data the app loads (one JSON array that the Rust
// selection reads); the app decides nothing from them itself.
val meloReceiverProfilesDir = layout.projectDirectory.dir("../../../realtime-export/profiles")
val generatedMeloReceiverProfilesAsset =
    layout.buildDirectory.file("generated/meloReceiverProfiles/receiver-profiles.json")
val writeMeloReceiverProfilesAsset by tasks.registering {
    group = "build"
    description = "Write the receiver profiles asset from sdk/realtime-export/profiles/."
    inputs.dir(meloReceiverProfilesDir)
    outputs.file(generatedMeloReceiverProfilesAsset)
    doLast {
        val profiles = meloReceiverProfilesDir.asFile
            .listFiles { file -> file.extension == "json" && file.name != "schema.json" }!!
            .sortedBy { it.name }
        generatedMeloReceiverProfilesAsset.get().asFile.apply { parentFile.mkdirs() }
            .writeText(profiles.joinToString(",\n", "[\n", "\n]\n") { it.readText().trim() })
    }
}

val meloRustWorkspace = layout.projectDirectory.dir("../../../../Libraries/melo")

fun registerIosRustBuild(taskName: String, rustTarget: String) = tasks.register<Exec>(taskName) {
    group = "build"
    description = "Build the Jammer's shared Rust engine for $rustTarget."
    workingDir = meloRustWorkspace.asFile
    commandLine(
        "cargo", "build", "-p", "melopresto-jammer-engine",
        "--target", rustTarget, "--release", "--locked", "--offline",
    )
    inputs.files(rustSourceInputs("melopresto-jammer-engine", emptyList()))
    outputs.file(meloRustWorkspace.file("target/$rustTarget/release/libmelopresto_jammer_engine.a"))
}

val buildMeloIosDevice = registerIosRustBuild("buildMeloIosDevice", "aarch64-apple-ios")
val buildMeloIosSimulator = registerIosRustBuild("buildMeloIosSimulator", "aarch64-apple-ios-sim")
tasks.matching { it.name.startsWith("link") && it.name.endsWith("FrameworkIosArm64") }.configureEach {
    dependsOn(buildMeloIosDevice)
}
tasks.matching { it.name.startsWith("link") && it.name.endsWith("FrameworkIosSimulatorArm64") }.configureEach {
    dependsOn(buildMeloIosSimulator)
}
tasks.matching { it.name.startsWith("link") && it.name.endsWith("TestIosSimulatorArm64") }.configureEach {
    dependsOn(buildMeloIosSimulator)
}
@Suppress("UNCHECKED_CAST")
val rustSourceInputs = rootProject.extra["rustSourceInputs"] as (String, List<File>) -> Provider<List<File>>
val meloSoundLibraryDir = layout.projectDirectory.dir("../../../../Sounds/library")
val generatedMeloSoundLibraryAsset =
    layout.buildDirectory.file("generated/meloSoundLibrary/melo_sound_library.json")

// The engine compiles no sound in (KERN-014): the app ships the MeloPresto Sound
// library as one generated asset, written from Sounds/library/ by the same
// melo_synth_library program that writes the MeloPresto Synth plug-in's library
// file, and hands its text to the engine at start-up.
val writeMeloSoundLibraryAsset by tasks.registering(Exec::class) {
    group = "build"
    description = "Write the MeloPresto Sound library asset from Sounds/library/."
    workingDir = meloRustWorkspace.asFile
    commandLine(
        "cargo", "run", "-q", "-p", "melo-synth-bridge", "--bin", "melo_synth_library",
        "--locked", "--offline", "--",
        meloSoundLibraryDir.asFile.absolutePath,
        generatedMeloSoundLibraryAsset.get().asFile.absolutePath,
    )
    inputs.files(rustSourceInputs("melo-synth-bridge", listOf(meloSoundLibraryDir.asFile)))
    outputs.file(generatedMeloSoundLibraryAsset)
    doFirst { generatedMeloSoundLibraryAsset.get().asFile.parentFile.mkdirs() }
}

// Every task that reads the generated asset directory runs after the task that
// writes it: the asset merges, and the lint tasks of a release build, which
// Gradle otherwise refuses for reading another task's output undeclared.
tasks.named {
    (it.endsWith("Assets") && (it.startsWith("merge") || it.startsWith("generate"))) ||
        it.startsWith("lint") || it.contains("Lint")
}.configureEach {
    dependsOn(writeMeloSoundLibraryAsset, writeMeloReceiverProfilesAsset, copyAapNotices, copyMeloSingerNotices)
    dependsOn(copyAndroidLicenseNotices)
}
val generatedDebugJniLibsDir = layout.buildDirectory.dir("generated/jniLibs/debug")
val generatedReleaseJniLibsDir = layout.buildDirectory.dir("generated/jniLibs/release")

@Suppress("UNCHECKED_CAST")
val aapCoreAar = rootProject.extra["aapCoreAar"] as Provider<File>

dependencies {
    debugImplementation("org.java-websocket:Java-WebSocket:1.5.6")
    // The AAP host library itself is packaged into the app and is never on
    // the Kotlin compile classpath: it is compiled Kotlin whose metadata
    // (2.3.0) the Kotlin compiler used here (2.0.21) does not read. Only the
    // Java wrapper module :aap-host compiles against it.
    runtimeOnly(files(aapCoreAar))
}

// aap-core 0.12.2 asks for compile SDK 37, which the Android Gradle plug-in
// used here (8.7.3) does not know. The wrapper calls only the hosting
// classes, none of which uses an SDK 37 interface, so that one check is not
// met. It is switched off by the plug-in's own option
// android.experimental.disableCompileSdkChecks in gradle.properties, which
// leaves the other parts of the AAR metadata check (the AAR format, the
// least plug-in version, library desugaring) running. Known limit: the
// plug-in has no way to switch the compile-SDK part off for one file, and it
// fixes the check task's own property, so the option holds for every
// dependency of every module of this build.

fun androidSdkDirFromLocalProperties(): File {
    val properties = Properties()
    val localProperties = rootProject.file("local.properties")
    if (localProperties.isFile) {
        localProperties.inputStream().use(properties::load)
    }
    val sdkDir = properties.getProperty("sdk.dir")
        ?: System.getenv("ANDROID_HOME")
        ?: System.getenv("ANDROID_SDK_ROOT")
        ?: error("Android SDK not found; set sdk.dir in local.properties or ANDROID_HOME")
    return file(sdkDir)
}

val androidNdkHome = providers.provider {
    val ndkDir = androidSdkDirFromLocalProperties().resolve("ndk")
    ndkDir.listFiles()
        ?.filter(File::isDirectory)
        ?.maxByOrNull(File::getName)
        ?: error("Android NDK not found under ${ndkDir.absolutePath}")
}

fun androidNdkPrebuiltDir(): File {
    val prebuilt = androidNdkHome.get().resolve("toolchains/llvm/prebuilt")
    return prebuilt.listFiles()
        ?.filter(File::isDirectory)
        ?.firstOrNull()
        ?: error("Android NDK prebuilt toolchain not found under ${prebuilt.absolutePath}")
}

fun androidNdkCxxSharedLibForAbi(abi: String): File {
    val ndkArch = when (abi) {
        "armeabi-v7a" -> "arm-linux-androideabi"
        "arm64-v8a" -> "aarch64-linux-android"
        else -> error("Unsupported ABI for libc++_shared packaging: $abi")
    }
    return androidNdkPrebuiltDir()
        .resolve("sysroot/usr/lib")
        .resolve(ndkArch)
        .resolve("libc++_shared.so")
}

// MeloPresto Jammer's own engine library holds no sound production: a synthesizer in another process
// (MeloPresto Synth in :synth, or a third-party one) makes the sound. Every engine library the app
// packages is therefore built through tools/check_jammer_no_sound_production.py, which is handed the
// cargo command stated here, adds the linker-map option to it, and then reads the map and the
// library's symbol table: it fails, naming each one, if either holds any sound-production code, data
// or symbol, or if what the linker kept of melo-sound is not in its stated list of file reading and
// facts. A library that fails is removed, so no variant can be assembled from one that was not
// checked. The map is kept beside cargo's own output in Libraries/melo/target, which `clean` here does
// not reach, because cargo links, and so writes the map, only when something changed; the check holds
// the map to the library by content every time, and links again when they do not match. The same
// program, run alone with no argument, builds and checks the release library for both ABIs
// (Application Binary Interfaces).
val noSoundProductionScript = rootProject.file("../../../tools/check_jammer_no_sound_production.py")
val engineAbis = listOf("armeabi-v7a", "arm64-v8a")

fun registerMeloEngineAbiTask(
    taskName: String,
    abi: String,
    outputDir: Provider<Directory>,
    linkMaps: Provider<Directory>,
    debugBridge: Boolean,
) = tasks.register<Exec>(taskName) {
    group = "build"
    description = "Build MeloPresto Jammer's engine library for $abi" +
        (if (debugBridge) ", with the debug bridge," else "") + " with a linker map, and check that it holds no sound production."
    workingDir = meloRustWorkspace.asFile
    environment("ANDROID_NDK_HOME", androidNdkHome.get().absolutePath)
    environment("ANDROID_HOME", androidSdkDirFromLocalProperties().absolutePath)
    val features = if (debugBridge) "jammer-debug-param-bridge" else null
    // The check runs this cargo command (`rustc --lib` in place of `build`, so that the map option it
    // adds reaches the engine library's own link alone) and then checks what it built.
    val cargo = mutableListOf(
        "cargo",
        "ndk",
        "-t",
        abi,
        "-o",
        outputDir.get().asFile.absolutePath,
        "rustc",
        "--release",
        "-p",
        "melopresto-jammer-engine",
        "--offline",
        "--lib",
    )
    val check = mutableListOf(
        "python3", noSoundProductionScript.absolutePath, "build",
        "--abi", abi,
        "--jni-libs", outputDir.get().asFile.absolutePath,
        "--maps", linkMaps.get().asFile.absolutePath,
        "--tables", linkMaps.get().asFile.resolve("tables").absolutePath,
    )
    if (features != null) {
        cargo += listOf("--features", features)
        check += listOf("--features", features)
    }
    commandLine(check + "--" + cargo)
    // The engine crate (beside the app), every local crate it is built from, and the check itself.
    inputs.files(rustSourceInputs("melopresto-jammer-engine", emptyList()))
    inputs.file(noSoundProductionScript)
    outputs.dir(outputDir.map { it.dir(abi) })
    // A copy of the checked map and its table, for readers; the map the check reads stays beside cargo's output.
    outputs.file(linkMaps.map { it.file("$abi.map") })
    outputs.file(linkMaps.map { it.file("tables/$abi.by_crate.tsv") })
    val library = outputDir.get().asFile.resolve(abi).resolve("libmelopresto_jammer_engine.so")
    val cxxSharedLib = androidNdkCxxSharedLibForAbi(abi)
    doLast {
        if (!library.isFile) throw GradleException("the check left no ${library.absolutePath}")
        copy {
            from(cxxSharedLib)
            into(library.parentFile)
        }
    }
}

fun registerMeloUniffiAndroidTask(
    taskName: String,
    outputDir: Provider<Directory>,
    debugBridge: Boolean,
) {
    val linkMaps = layout.buildDirectory.dir("linkmaps/${if (debugBridge) "debug" else "release"}")
    val perAbi = engineAbis.map { abi ->
        val suffix = abi.split("-").joinToString("") { part -> part.replaceFirstChar { it.uppercase() } }
        registerMeloEngineAbiTask(taskName + suffix, abi, outputDir, linkMaps, debugBridge)
    }
    tasks.register(taskName) {
        group = "build"
        description = if (debugBridge) {
            "Build MeloPresto Jammer's engine library for debug, with the debug bridge, for each ABI, and check that it holds no sound production."
        } else {
            "Build MeloPresto Jammer's engine library for release for each ABI, and check that it holds no sound production."
        }
        dependsOn(perAbi)
    }
}

registerMeloUniffiAndroidTask(
    taskName = "buildMeloUniffiAndroidDebug",
    outputDir = generatedDebugJniLibsDir,
    debugBridge = true,
)

registerMeloUniffiAndroidTask(
    taskName = "buildMeloUniffiAndroidRelease",
    outputDir = generatedReleaseJniLibsDir,
    debugBridge = false,
)

tasks.named { it == "mergeDebugJniLibFolders" }.configureEach {
    dependsOn("buildMeloUniffiAndroidDebug")
}
tasks.named { it == "mergeReleaseJniLibFolders" }.configureEach {
    dependsOn("buildMeloUniffiAndroidRelease")
}
tasks.register("buildMeloUniffiAndroid") {
    group = "build"
    description = "Build and check MeloPresto Jammer's engine library for both variants."
    dependsOn("buildMeloUniffiAndroidDebug", "buildMeloUniffiAndroidRelease")
}

val buildLessonReaderHost by tasks.registering(Exec::class) {
    group = "verification"
    description = "Build the actual Rust canonical reader used by lesson unit tests."
    workingDir = meloRustWorkspace.asFile
    commandLine("cargo","build","-p","melo-uniffi","--locked","--offline")
    inputs.files(rustSourceInputs("melo-uniffi", emptyList()))
    outputs.file(meloRustWorkspace.file("target/debug/${System.mapLibraryName("melo_uniffi")}"))
}

tasks.withType<Test>().configureEach {
    val requested = providers.gradleProperty("meloUniffiLibraryPath")
    if (!requested.isPresent) dependsOn(buildLessonReaderHost)
    val directory = requested.orElse(meloRustWorkspace.dir("target/debug").asFile.absolutePath).get()
    systemProperty("jna.library.path", directory)
    systemProperty("uniffi.component.melo_uniffi.libraryOverride",File(directory,System.mapLibraryName("melo_uniffi")).absolutePath)
}

// MeloPresto Synth ships inside this package: the AAP (Audio Plugins For Android) plug-in's service
// and its library-text provider, both in the package's own process ":synth" (module :synth-plugin).
// Every variant's merged manifest is checked before the variant is assembled, so that a build that
// lost either, or moved them into MeloPresto Jammer's own process, is refused.
fun verifySynthPluginManifest(manifest: File, applicationId: String) {
    val synthBindPermission = "$applicationId.permission.BIND_MELOPRESTO_SYNTH"
    val android = "http://schemas.android.com/apk/res/android"
    val document = javax.xml.parsers.DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }
        .newDocumentBuilder().parse(manifest)
    fun elements(parent: org.w3c.dom.Element, tag: String) =
        parent.getElementsByTagName(tag).let { list -> (0 until list.length).map { list.item(it) as org.w3c.dom.Element } }
    fun attribute(element: org.w3c.dom.Element, name: String) = element.getAttributeNS(android, name)
    val root = document.documentElement
    val problems = mutableListOf<String>()
    // MeloPresto Synth's subclass of the AAP library's service (it frees every instance when the last
    // client is gone), closed to every app not signed with MeloPresto Jammer's certificate: the library
    // gives instances no owner, so an app that can bind can act on another app's instance.
    val service = elements(root, "service").singleOrNull { attribute(it, "name") == "org.melopresto.jammer.synth.MeloPrestoSynthService" }
    if (elements(root, "service").any { attribute(it, "name") == "org.androidaudioplugin.AudioPluginService" }) {
        problems += "the AAP library's own service is declared; MeloPresto Synth's subclass is to be"
    }
    if (service == null) {
        problems += "no service org.melopresto.jammer.synth.MeloPrestoSynthService"
    } else {
        if (attribute(service, "process") != ":synth") problems += "the AAP service is not in process :synth (${attribute(service, "process")})"
        if (attribute(service, "permission") != synthBindPermission) {
            problems += "the AAP service is not protected by $synthBindPermission (${attribute(service, "permission")})"
        }
        val actions = elements(service, "action").map { attribute(it, "name") }
        if ("org.androidaudioplugin.AudioPluginService.V4" !in actions) problems += "the AAP service has no V4 intent filter ($actions)"
        val metadata = elements(service, "meta-data").singleOrNull { attribute(it, "name") == "org.androidaudioplugin.AudioPluginService.V4#Plugins" }
        if (metadata == null || attribute(metadata, "resource") != "@xml/aap_metadata") problems += "the AAP service does not name @xml/aap_metadata"
        if (attribute(service, "foregroundServiceType").isNotEmpty()) problems += "the AAP service states a foreground-service type"
    }
    val declared = elements(root, "permission").singleOrNull { attribute(it, "name") == synthBindPermission }
    if (declared == null || attribute(declared, "protectionLevel") !in setOf("signature", "0x2", "2")) {
        problems += "the package does not declare $synthBindPermission at protection level signature"
    }
    val provider = elements(root, "provider").singleOrNull { attribute(it, "name") == "org.melopresto.jammer.synth.LibraryTextProvider" }
    if (provider == null) {
        problems += "no provider org.melopresto.jammer.synth.LibraryTextProvider"
    } else {
        if (attribute(provider, "authorities") != "$applicationId.synth.library") problems += "the provider's authority is ${attribute(provider, "authorities")}, not $applicationId.synth.library"
        if (attribute(provider, "process") != ":synth") problems += "the provider is not in process :synth"
        if (attribute(provider, "exported") != "false") problems += "the provider is exported"
    }
    // Only MeloPresto Jammer and its own signed tools bind the service, and none asks it to run in the
    // foreground, so the package states none of the AAP library's three plug-in permissions.
    val permissions = elements(root, "uses-permission").map { attribute(it, "name") }
    for (unused in listOf("FOREGROUND_SERVICE", "FOREGROUND_SERVICE_MEDIA_PLAYBACK", "POST_NOTIFICATIONS")) {
        if ("android.permission.$unused" in permissions) problems += "the package states android.permission.$unused"
    }
    if (problems.isNotEmpty()) {
        throw GradleException("MeloPresto Synth is not declared as it ships in MeloPresto Jammer ($manifest):\n  " + problems.joinToString("\n  "))
    }
}

// Every packaged form of the app: an APK assembled or installed, and an app bundle.
fun packagingTasks(name: String) = setOf("package$name", "assemble$name", "install$name", "bundle$name", "package${name}Bundle")

// What the package holds for MeloPresto Synth: its native library for every ABI the package ships,
// the aap_metadata resource its service names, the AAP library's licence texts, and the notices of
// the voice MeloPresto Singer (the library's second plug-in) sings with.
fun verifySynthPluginPackage(apk: File, abis: Set<String>, aapt2: File) {
    val entries = ZipFile(apk).use { zip -> zip.entries().asSequence().map { it.name }.toSet() }
    val problems = mutableListOf<String>()
    for (abi in abis.sorted()) {
        if ("lib/$abi/libmelopresto_synth_aap.so" !in entries) problems += "no lib/$abi/libmelopresto_synth_aap.so"
    }
    // A native library built with the plug-in crate's test-hooks feature (fault points and test
    // hooks, for its integration tests only) holds this marker; no package may ship one.
    val testHooksMarker = "MELOPRESTO_SYNTH_TEST_HOOKS_ENABLED".toByteArray()
    ZipFile(apk).use { zip ->
        for (abi in abis.sorted()) {
            val entry = zip.getEntry("lib/$abi/libmelopresto_synth_aap.so") ?: continue
            val bytes = zip.getInputStream(entry).use { it.readBytes() }
            val holds = (0..bytes.size - testHooksMarker.size).any { at ->
                bytes[at] == testHooksMarker[0] && testHooksMarker.indices.all { bytes[at + it] == testHooksMarker[it] }
            }
            if (holds) problems += "lib/$abi/libmelopresto_synth_aap.so was built with the test-hooks feature"
        }
    }
    for (notice in listOf("aap-core-LICENSE.txt", "cmidi2-LICENSE.txt", "sources.json")) {
        if ("assets/notices/aap/$notice" !in entries) problems += "no assets/notices/aap/$notice"
    }
    // MeloPresto Singer's voice is in the same library: its attribution and its licence text.
    for (notice in androidLicenseNotices) {
        if ("assets/notices/android/$notice" !in entries) problems += "no assets/notices/android/$notice"
    }
    for (notice in meloSingerNotices) {
        if ("assets/notices/melosinger/$notice" !in entries) problems += "no assets/notices/melosinger/$notice"
    }
    val resources = ProcessBuilder(aapt2.absolutePath, "dump", "resources", apk.absolutePath).redirectErrorStream(true).start()
    val listing = resources.inputStream.bufferedReader().readText()
    if (resources.waitFor() != 0 || !Regex("""resource 0x[0-9a-f]+ xml/aap_metadata\b""").containsMatchIn(listing)) {
        problems += "no xml/aap_metadata resource"
    }
    if (problems.isNotEmpty()) {
        throw GradleException("The package does not hold MeloPresto Synth ($apk):\n  " + problems.joinToString("\n  "))
    }
}

// MeloPresto Synth's receiver profile matches exactly the build that was measured. Before a variant is
// packaged, checkMeloPrestoSynthProfile<Variant> runs the generator's own check (probe_to_facts.py
// --check: the claim is its build record, and the measurements name that build's APK as installed),
// and after it is packaged, checkSynthPlugin<Variant>Package and checkSynthPlugin<Variant>Bundle compare
// the parts the APK or the bundle holds (both native libraries, the library asset, and the metadata
// source Gradle compiled in) with the record's (probe_to_facts.py check-synth-package): a release
// variant is refused when either differs, a debug variant warns. The debug and the release variant
// package the same cargo-ndk output (one --release build, synth-plugin's buildMeloPrestoSynthAap), which
// the Android Gradle Plugin's stripping leaves byte for byte as it is; the release check compares those
// bytes as packaged with the ones recorded from the measured debug APK. Two more things are checked
// against the claim of profile melopresto-synth-in-jammer-0-1 before a variant is packaged:
// the versions (the package's version against the measured one, and the plug-in's own version,
// synth-plugin, against the package's); and the digest of every source the plug-in is built from
// (computed by tools/rust_source_closure.py synth-digest, the function the conformance test also runs).
// The plug-in's own version against the package's refuses every variant. A measured version or a digest
// that differs refuses the release variant, the one that ships; for a debug variant it prints a warning
// and the build goes on, because crates of the plug-in's closure change daily for work that has nothing
// to do with the plug-in, and because record-synth-build must build a new version to be measured. The
// release checks run for assembleRelease, installRelease, bundleRelease and packageRelease run alone (the
// package and bundle checks finalize the tasks that write them), and a refused package or bundle is
// rejected by the preflight check.
val synthProfileClaimFile = layout.projectDirectory.file("../../../conformance/realtime-export/android-aap/part1-claims.json")
val synthProfileFile = layout.projectDirectory.file("../../../realtime-export/profiles/melopresto-synth-in-jammer-0-1.json")
// The generator that writes the claim and checks that it is tied to its build record and to the
// measurements of that build's APK (probe_to_facts.py --check), and that compares a package with the
// recorded parts (check-synth-package). The release checks run it; they do not copy its logic.
val synthGenerator = layout.projectDirectory.file("../../../conformance/realtime-export/probe/probe_to_facts.py")
val synthBuildRecord = layout.projectDirectory.file("../../../conformance/realtime-export/android-aap/results/synth-build-record.json")
// The metadata in the form the build record states it: the source Gradle generated and compiled into the package.
val synthMetadataSource = project(":synth-plugin").layout.buildDirectory.file("generated/aapRes/xml/aap_metadata.xml")
val synthRemeasure =
    "To state a build that was measured: run sdk/conformance/realtime-export/probe/probe_to_facts.py record-synth-build " +
        "(it builds the debug APK from this tree), install that APK and measure it on the emulator " +
        "(sdk/conformance/realtime-export/android-aap: run_measure.py install, ready, pitch --preset-index 12 and native " +
        "--preset-index 12 with --package com.melopresto.jammer, collect into part1-summary.json as melopresto_synth_in_jammer, " +
        "run_part2_e2e.py --only melopresto-synth-in-jammer-0-1 --merge), then run probe_to_facts.py state-synth-claim. When only " +
        "sources that do not change the built parts moved, run probe_to_facts.py restate-synth-digest instead. The claim and the " +
        "build record are written only by these commands. To abandon a build recorded but not stated (or a measurement given up), " +
        "restore the committed record: git checkout -- sdk/conformance/realtime-export/android-aap/results/synth-build-record.json"

/** Runs the generator with `arguments`; its exit value and everything it printed (both streams, drained by Gradle). */
fun Project.runSynthGenerator(vararg arguments: String): Pair<Int, String> {
    val run = providers.exec {
        commandLine("python3", synthGenerator.asFile.absolutePath, *arguments)
        isIgnoreExitValue = true
    }
    val printed = (run.standardOutput.asText.get() + run.standardError.asText.get()).trim()
    return run.result.get().exitValue to printed
}

/**
 * Compares MeloPresto Synth's parts in `pkg` (an APK or an Android App Bundle) with the measured build's:
 * refuses when `mustMatch` (a release), warns otherwise.
 */
fun Project.checkSynthParts(pkg: File, mustMatch: Boolean) {
    val (exit, printed) = runSynthGenerator("check-synth-package", "--package", pkg.absolutePath, "--metadata-source", synthMetadataSource.get().asFile.absolutePath)
    if (exit == 0) return
    if (mustMatch) {
        // Do not distribute an unverified package.
        val removed = pkg.delete()
        throw GradleException(printed + "\n" + (if (removed) "The refused package was removed: $pkg" else "The refused package could not be removed: $pkg"))
    }
    logger.warn("warning: $printed\n(a debug build goes on; a release build is refused)")
}

fun registerSynthProfileCheck(variantName: String, sourcesMustMatch: Boolean) = tasks.register("checkMeloPrestoSynthProfile$variantName") {
    group = "verification"
    description = "Check that MeloPresto Synth's receiver profile was measured on this version" +
        (if (sourcesMustMatch) " and these sources (refused when they differ)." else " (refused when it differs) and these sources (a warning when they differ).")
    val script = rootProject.extra["rustSourceClosureScript"] as File
    val versionName = android.defaultConfig.versionName
    val versionCode = android.defaultConfig.versionCode
    val pluginVersion = project(":synth-plugin").extra["synthPluginVersion"] as String
    inputs.files(synthProfileClaimFile, synthProfileFile, script, synthGenerator, synthBuildRecord)
    inputs.files(rustSourceInputs("melopresto-synth-aap", emptyList()))
    outputs.upToDateWhen { false }
    doLast {
        @Suppress("UNCHECKED_CAST")
        val claims = JsonSlurper().parse(synthProfileClaimFile.asFile) as Map<String, Any?>
        @Suppress("UNCHECKED_CAST")
        val claim = (claims["profiles"] as List<Map<String, Any?>>).single { it["profile_id"] == "melopresto-synth-in-jammer-0-1" }
        @Suppress("UNCHECKED_CAST")
        val plugin = claim["plugin"] as Map<String, Any?>
        @Suppress("UNCHECKED_CAST")
        val profile = JsonSlurper().parse(synthProfileFile.asFile) as Map<String, Any?>
        @Suppress("UNCHECKED_CAST")
        val firmware = (profile["endpoint_match"] as Map<String, Any?>)["firmware_prefix"]
        // Problems MeloPresto Synth's route (measure again, or restate) answers; any other problem.
        val synth = mutableListOf<String>()
        val other = mutableListOf<String>()
        val problems = mutableListOf<String>()
        if (plugin["version_name"] != versionName || (plugin["version_code"] as Number).toInt() != versionCode || firmware != "$versionName ($versionCode)") {
            // A debug build goes on, so that record-synth-build can build the new version to be measured.
            synth += "the package is version $versionName ($versionCode), the profile was measured on ${plugin["version_name"]} (${plugin["version_code"]}), firmware $firmware"
        }
        if (pluginVersion != versionName) problems += "synthPluginVersion ($pluginVersion) in synth-plugin/build.gradle.kts is not the package's versionName ($versionName)"
        // The digest program refuses (exits non-zero) when a file the build could compile is not
        // tracked: that counts as sources that were not measured.
        val run = providers.exec {
            commandLine("python3", script.absolutePath, "synth-digest")
            isIgnoreExitValue = true
        }
        val digest = run.standardOutput.asText.get().trim()
        val sources = when {
            run.result.get().exitValue != 0 -> "the plug-in's sources cannot be hashed: " + run.standardError.asText.get().trim()
            plugin["source_digest"] != digest -> "the plug-in's sources have changed since it was measured (digest ${plugin["source_digest"]}, now $digest)"
            else -> null
        }
        if (sources != null) synth += sources
        // The generator's own check of every claim and generated profile; it exits 3 (after a marker
        // line) when MeloPresto Synth's claim is not tied to its build record and that build's
        // measurements, and 1 for any other disagreement, which its own output names.
        val (checkExit, checked) = runSynthGenerator("--check")
        val printedCheck = checked.replace("\n", "\n    ")
        when (checkExit) {
            0 -> {}
            3 -> synth += "the claim is not tied to its measured build (probe_to_facts.py --check):\n    $printedCheck"
            else -> other += "the generated profiles and claims do not agree (probe_to_facts.py --check):\n    $printedCheck"
        }
        // What the measurements and the generated files say refuses the variant that ships; a debug
        // build prints it and goes on, like the digest, so that work on a claim does not stop a build.
        if (sourcesMustMatch) problems += synth + other
        if (problems.isNotEmpty()) {
            throw GradleException(
                "checkMeloPrestoSynthProfile$variantName refuses this build:\n  " +
                    problems.joinToString("\n  ") + (if (sourcesMustMatch && synth.isNotEmpty()) "\n" + synthRemeasure else ""),
            )
        }
        for (problem in synth) {
            logger.warn("warning: MeloPresto Synth's profile melopresto-synth-in-jammer-0-1: $problem\n(a debug build goes on; a release build is refused)")
        }
        for (problem in other) {
            logger.warn("warning: $problem\n(a debug build goes on; a release build is refused)")
        }
    }
}

androidComponents {
    onVariants { variant ->
        val name = variant.name.replaceFirstChar { it.uppercase() }
        val manifest = variant.artifacts.get(com.android.build.api.artifact.SingleArtifact.MERGED_MANIFEST)
        val applicationId = variant.applicationId
        val check = tasks.register("checkSynthPlugin${name}Manifest") {
            group = "verification"
            description = "Check that the merged manifest declares MeloPresto Synth's AAP service and provider in process :synth."
            inputs.file(manifest)
            doLast { verifySynthPluginManifest(manifest.get().asFile, applicationId.get()) }
        }
        val apks = variant.artifacts.get(com.android.build.api.artifact.SingleArtifact.APK)
        val abis = android.defaultConfig.ndk.abiFilters.toSet()
        val aapt2 = android.sdkDirectory.resolve("build-tools/${android.buildToolsVersion}/aapt2")
        val release = variant.buildType == "release"
        val packageCheck = tasks.register("checkSynthPlugin${name}Package") {
            group = "verification"
            description = "Check that the package holds MeloPresto Synth's native library for every ABI, its aap_metadata resource and the AAP notices, " +
                "and that its parts are the measured build's (" + (if (release) "refused" else "a warning") + " when they differ)."
            inputs.dir(apks)
            inputs.files(synthBuildRecord, synthGenerator, synthMetadataSource)
            outputs.upToDateWhen { false }
            doLast {
                val found = apks.get().asFile.walk().filter { it.extension == "apk" }.toList()
                if (found.isEmpty()) throw GradleException("no APK in ${apks.get().asFile}")
                found.forEach {
                    verifySynthPluginPackage(it, abis, aapt2)
                    checkSynthParts(it, mustMatch = release)
                }
            }
        }
        val bundle = variant.artifacts.get(com.android.build.api.artifact.SingleArtifact.BUNDLE)
        val bundleCheck = tasks.register("checkSynthPlugin${name}Bundle") {
            group = "verification"
            description = "Check that the bundle holds MeloPresto Synth's native library for every ABI, its aap_metadata resource and the AAP notices, " +
                "and that its parts are the measured build's (" + (if (release) "refused" else "a warning") + " when they differ)."
            inputs.file(bundle)
            inputs.files(synthBuildRecord, synthGenerator, synthMetadataSource)
            outputs.upToDateWhen { false }
            doLast {
                val aab = bundle.get().asFile
                val entries = ZipFile(aab).use { zip -> zip.entries().asSequence().map { it.name }.toSet() }
                val missing = abis.sorted().map { "base/lib/$it/libmelopresto_synth_aap.so" }.filter { it !in entries } +
                    listOf("base/res/xml/aap_metadata.xml", "base/assets/melo_sound_library.json").filter { it !in entries } +
                    listOf("aap-core-LICENSE.txt", "cmidi2-LICENSE.txt", "sources.json").map { "base/assets/notices/aap/$it" }.filter { it !in entries } +
                    meloSingerNotices.map { "base/assets/notices/melosinger/$it" }.filter { it !in entries } +
                    androidLicenseNotices.map { "base/assets/notices/android/$it" }.filter { it !in entries }
                if (missing.isNotEmpty()) throw GradleException("The bundle does not hold MeloPresto Synth ($aab):\n  " + missing.joinToString("\n  "))
                checkSynthParts(aab, mustMatch = release)
            }
        }
        // Of the package's native libraries only MeloPresto Synth's plug-in library, which the manifest
        // loads in process :synth alone (checked above), holds sound production. Every task that makes a
        // package is followed by this check of what it made: an APK (package, assemble, install) and an
        // app bundle (bundle, package…Bundle). A package that fails is removed.
        fun registerNoSoundProductionPackageCheck(taskName: String, kind: String, extension: String, packages: Provider<out FileSystemLocation>) =
            tasks.register(taskName) {
                group = "verification"
                description = "Check that MeloPresto Synth's plug-in library is the only native library of the $kind that holds sound production."
                inputs.files(packages)
                inputs.file(noSoundProductionScript)
                val sdk = androidSdkDirFromLocalProperties()
                doLast {
                    val made = packages.get().asFile
                    val found = if (made.isDirectory) made.walk().filter { it.extension == extension }.toList() else listOf(made)
                    if (found.isEmpty()) throw GradleException("no $kind in $made")
                    found.forEach { made ->
                        val result = providers.exec {
                            commandLine("python3", noSoundProductionScript.absolutePath, "apk", made.absolutePath)
                            environment("ANDROID_HOME", sdk.absolutePath)
                            isIgnoreExitValue = true
                        }
                        logger.lifecycle(result.standardOutput.asText.get().trim())
                        if (result.result.get().exitValue != 0) {
                            // Nothing may be shipped from a package that failed.
                            made.delete()
                            throw GradleException("MeloPresto Jammer's $kind holds sound production outside MeloPresto Synth's library, and was removed ($made):\n" + result.standardError.asText.get())
                        }
                    }
                }
            }
        val noSoundProductionCheck = registerNoSoundProductionPackageCheck("checkNoSoundProduction${name}Package", "APK", "apk", apks)
        val noSoundProductionBundleCheck = registerNoSoundProductionPackageCheck(
            "checkNoSoundProduction${name}Bundle", "app bundle", "aab", variant.artifacts.get(com.android.build.api.artifact.SingleArtifact.BUNDLE))
        val packaging = packagingTasks(name)
        val profileCheck = registerSynthProfileCheck(name, sourcesMustMatch = release)
        tasks.named { it in packaging }.configureEach { dependsOn(check, profileCheck) }
        // Two sets of checks follow every task that makes a package, and neither replaces the other: that the
        // package holds MeloPresto Synth as it was measured (packageCheck, bundleCheck), and that MeloPresto
        // Synth's plug-in library is the only native library in it that holds sound production
        // (noSoundProductionCheck, noSoundProductionBundleCheck).
        tasks.named { it == "assemble$name" || it == "install$name" }.configureEach { dependsOn(packageCheck, noSoundProductionCheck) }
        tasks.named { it == "bundle$name" }.configureEach { dependsOn(bundleCheck, noSoundProductionBundleCheck) }
        // The checks finalize the tasks that write the package and the bundle, so that packaging run
        // directly (package<Variant>, package<Variant>Bundle, sign<Variant>Bundle) is checked too.
        tasks.named { it == "package$name" }.configureEach { finalizedBy(packageCheck, noSoundProductionCheck) }
        tasks.named { it == "package${name}Bundle" }.configureEach { finalizedBy(noSoundProductionBundleCheck) }
        tasks.named { it == "sign${name}Bundle" }.configureEach { finalizedBy(bundleCheck, noSoundProductionBundleCheck) }
    }
}
