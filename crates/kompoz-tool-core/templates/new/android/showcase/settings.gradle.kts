// The showcase on Android: the app (`:app`, dev.kompozr.showcase) and KompozR's Android side (`:kompoz`, the Kotlin
// half of kompoz-platform's android module; the modules of the KompozR libraries the app's crate added), the Rust
// library built by cargo-ndk from the app's build. Another crate of the workspace is packaged here with
// `-Pkompozr.crate=<package>` (its modules its own). Offline: `./gradlew --offline assembleDebug` (or
// `cargo xtask android`).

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

rootProject.name = "kompozr-showcase"

// The app's crate (app/build.gradle.kts reads the same property) and the manifest Cargo is run with: KompozR's
// workspace, three folders up.
val kompozrCrate: String = providers.gradleProperty("kompozr.crate").orElse("showcase").get()
val kompozrManifest: File = rootDir.resolve("../../../Cargo.toml").canonicalFile

// KompozR's Android side, as the app's build has it (stage 20: an app ships only the KompozR libraries it added).
// `cargo tree` lists the crates the app's library links on Android (its features as its Cargo.toml enables them:
// `kompoz` with `camera`, or kompoz-camera depended on directly), `cargo metadata` where each one is (a path's
// folder, a git checkout's); each of them whose name starts with `kompoz` and that has an android/ module beside its
// manifest is included — kompoz-platform's as `:kompoz` (KompozActivity, what every module compiles against), every
// other under its crate's name (`:kompoz-media`, `:kompoz-camera`, …) — and the app depends on each
// (app/build.gradle.kts: `kompozrModules`). A module's manifest (its permissions, services, receivers) is merged
// into the app's only when it is included: an app without the camera asks for no CAMERA. The list is written to
// build/kompozr-modules.txt, a crate's name per line (`kompoz package android --check` compares it with the kompoz
// tool's own). The same block is in the settings `kompoz new --android` writes.
val kompozrModules: List<Triple<String, String, File>> = run {
    fun cargo(vararg args: String): String {
        val command = mutableListOf("cargo", *args, "--manifest-path", kompozrManifest.path)
        if (gradle.startParameter.isOffline) command += "--offline"
        val process = ProcessBuilder(command).directory(kompozrManifest.parentFile)
            .redirectError(ProcessBuilder.Redirect.INHERIT).start()
        val output = process.inputStream.bufferedReader().readText()
        if (process.waitFor() != 0) throw GradleException("`${command.joinToString(" ")}` failed")
        return output
    }
    val linked = cargo("tree", "-p", kompozrCrate, "--target", "aarch64-linux-android", "-e", "normal",
        "--prefix", "none", "--format", "{p}")
        .lines().map { it.split(' ') }.filter { it.size >= 2 }.map { it[0] to it[1].removePrefix("v") }.toSet()
    @Suppress("UNCHECKED_CAST")
    val packages = (groovy.json.JsonSlurper().parseText(
        cargo("metadata", "--format-version", "1", "--filter-platform", "aarch64-linux-android")
    ) as Map<String, Any?>)["packages"] as List<Map<String, Any?>>
    packages.map { it["name"] as String to it }
        .filter { (name, p) -> name.startsWith("kompoz") && (name to p["version"] as String) in linked }
        .map { (name, p) -> name to File(p["manifest_path"] as String).parentFile.resolve("android") }
        .filter { (_, dir) -> dir.resolve("build.gradle.kts").isFile }
        .distinctBy { it.first }
        .map { (name, dir) -> Triple(name, if (name == "kompoz-platform") ":kompoz" else ":$name", dir) }
        .sortedBy { it.second }
}
rootDir.resolve("build").mkdirs()
rootDir.resolve("build/kompozr-modules.txt").writeText(kompozrModules.joinToString("") { "${it.first}\n" })
include(":app")
for ((_, path, dir) in kompozrModules) {
    include(path)
    project(path).projectDir = dir
}
gradle.extra["kompozrModules"] = kompozrModules.map { it.second }
