pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "melopresto-jammer-kotlin"
include(":app")
include(":aap-host")
// MeloPresto Synth, the AAP plug-in that ships inside MeloPresto Jammer's package.
include(":synth-plugin")
