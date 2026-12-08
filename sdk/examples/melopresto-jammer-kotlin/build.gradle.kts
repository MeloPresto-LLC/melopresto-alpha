plugins {
    id("com.android.library") version "8.7.3" apply false
    id("com.android.application") version "8.7.3" apply false
    id("org.jetbrains.kotlin.multiplatform") version "2.0.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
    id("org.jetbrains.compose") version "1.7.3" apply false
}

// The AAP (Audio Plugins For Android) host library is a third-party file kept
// outside this repository: androidaudioplugin-release.aar of aap-core 0.12.2.
// Each machine states where its copy is, either on the command line
// (-PaapCoreAar=/absolute/path/androidaudioplugin-release.aar) or as the line
// aap.core.aar=/absolute/path/androidaudioplugin-release.aar in local.properties.
// The file is checked against the SHA-256 of the release that was measured.
val aapCoreAarSha256 = "0044a47e6c443959bf80a2a439f2578ae2b7d6d96741cb4dbd59c58e773616ca"
val aapCoreAar: Provider<File> = providers.provider {
    val stated = providers.gradleProperty("aapCoreAar").orNull
        ?: file("local.properties").takeIf(File::isFile)?.let { local ->
            java.util.Properties().apply { local.inputStream().use(::load) }.getProperty("aap.core.aar")
        }
    val missing = "MeloPresto Jammer hosts synthesizers through AAP (Audio Plugins For Android), and the AAP host " +
        "library is not in this repository. Obtain androidaudioplugin-release.aar of aap-core 0.12.2 " +
        "(the Releases page of https://github.com/atsushieno/aap-core; SHA-256 $aapCoreAarSha256) and state its path: " +
        "-PaapCoreAar=/absolute/path/androidaudioplugin-release.aar, or the line aap.core.aar=/absolute/path in local.properties."
    val aar = file(stated ?: throw GradleException(missing))
    if (!aar.isFile) throw GradleException("$missing The stated path ${aar.absolutePath} is not a file.")
    val digest = java.security.MessageDigest.getInstance("SHA-256").digest(aar.readBytes()).joinToString("") { "%02x".format(it) }
    if (digest != aapCoreAarSha256) {
        throw GradleException("${aar.absolutePath} is not the AAP host library MeloPresto Jammer was measured with: its SHA-256 is $digest, not $aapCoreAarSha256.")
    }
    aar
}
extra["aapCoreAar"] = aapCoreAar

// The sources a Rust package of the Libraries/melo workspace is built from: its folder, every
// local crate of its dependency closure, the workspace's Cargo.toml and Cargo.lock, every workspace
// crate when melo-api is built, the files the closure compiles in, and `extra` paths, read by
// tools/rust_source_closure.py. A cargo task declares them as its inputs, so that a change to any of
// them rebuilds what it makes; the same program gives the digest MeloPresto Synth's receiver profile
// records. The paths are read once per build, by one run of the program (one cargo metadata), only
// when a task that needs them runs: configuring the build (help, clean, an IDE sync) runs nothing,
// and a machine without python3, cargo or the cached crates fails only the cargo tasks.
val rustSourceClosureScript = file("../../../tools/rust_source_closure.py")
val rustClosurePackages = listOf("melopresto-synth-aap", "melopresto-jammer-engine", "melo-synth-bridge", "melo-uniffi")
val rustClosures: Map<String, List<File>> by lazy {
    val command = listOf("python3", rustSourceClosureScript.absolutePath, "paths-json") + rustClosurePackages
    val process = try {
        ProcessBuilder(command).redirectErrorStream(false).start()
    } catch (error: java.io.IOException) {
        throw GradleException("The cargo tasks read their inputs from tools/rust_source_closure.py, which needs python3: ${error.message}")
    }
    // Both streams are read at once (stderr on a thread of its own), so that a child writing more
    // than a pipe holds on either never blocks the build.
    var errors = ""
    val drain = Thread { errors = process.errorStream.bufferedReader().readText() }.apply { start() }
    val output = process.inputStream.bufferedReader().readText()
    drain.join()
    if (process.waitFor() != 0) {
        throw GradleException(
            "The cargo tasks read their inputs from tools/rust_source_closure.py, which needs python3, cargo and every " +
                "registry crate in the local cache (cargo metadata --offline); it failed:\n" + errors.trim(),
        )
    }
    @Suppress("UNCHECKED_CAST")
    val parsed = groovy.json.JsonSlurper().parseText(output) as Map<String, List<String>>
    parsed.mapValues { (_, paths) -> paths.map(::File) }
}
val rustSourceInputs: (String, List<File>) -> Provider<List<File>> = { pkg, extraPaths ->
    require(pkg in rustClosurePackages) { "$pkg is not among rustClosurePackages in build.gradle.kts" }
    providers.provider { rustClosures.getValue(pkg) + extraPaths }
}
extra["rustSourceInputs"] = rustSourceInputs
extra["rustSourceClosureScript"] = rustSourceClosureScript
