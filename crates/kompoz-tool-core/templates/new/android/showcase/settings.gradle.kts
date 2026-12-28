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
// folder, a git checkout's) and its Android module: each that declares one in its manifest
// (`[package.metadata.kompoz.android]`: `module`, its folder, a Gradle module's; `project`, its Gradle project's path,
// else `:<crate>` — kompoz-platform's is `:kompoz`, KompozActivity, what every module compiles against) is included,
// and the app depends on each (app/build.gradle.kts: `kompozrModules`). The kompoz tool reads the same keys
// (kompoz-api-index's `linked`). A module's manifest (its permissions, services, receivers) is merged
// into the app's only when it is included: an app without the camera asks for no CAMERA. The list is written to
// build/kompozr-modules.txt, a crate's name per line (`kompoz package android --check` compares it with the kompoz
// tool's own). The same block is in the settings `kompoz new --android` writes.
fun cargo(vararg args: String): String {
    val command = mutableListOf("cargo", *args, "--manifest-path", kompozrManifest.path)
    if (gradle.startParameter.isOffline) command += "--offline"
    val process = ProcessBuilder(command).directory(kompozrManifest.parentFile)
        .redirectError(ProcessBuilder.Redirect.INHERIT).start()
    val output = process.inputStream.bufferedReader().readText()
    if (process.waitFor() != 0) throw GradleException("`${command.joinToString(" ")}` failed")
    return output
}
@Suppress("UNCHECKED_CAST")
val kompozrPackages = (groovy.json.JsonSlurper().parseText(
    cargo("metadata", "--format-version", "1", "--filter-platform", "aarch64-linux-android")
) as Map<String, Any?>)["packages"] as List<Map<String, Any?>>
@Suppress("UNCHECKED_CAST")
fun kompozrAndroid(p: Map<String, Any?>): Map<String, Any?>? =
    ((p["metadata"] as? Map<String, Any?>)?.get("kompoz") as? Map<String, Any?>)?.get("android") as? Map<String, Any?>
val kompozrModules: List<Triple<String, String, File>> = run {
    val linked = cargo("tree", "-p", kompozrCrate, "--target", "aarch64-linux-android", "-e", "normal",
        "--prefix", "none", "--format", "{p}")
        .lines().map { it.split(' ') }.filter { it.size >= 2 }.map { it[0] to it[1].removePrefix("v") }.toSet()
    kompozrPackages.filter { (it["name"] as String to it["version"] as String) in linked }
        .mapNotNull { p ->
            val name = p["name"] as String
            val module = kompozrAndroid(p)?.get("module") as? String ?: return@mapNotNull null
            val dir = File(p["manifest_path"] as String).parentFile.resolve(module)
            val project = kompozrAndroid(p)?.get("project") as? String ?: ":$name"
            Triple(name, project, dir).takeIf { dir.resolve("build.gradle.kts").isFile }
        }
        .distinctBy { it.first }
        .sortedBy { it.second }
}
rootDir.resolve("build").mkdirs()
rootDir.resolve("build/kompozr-modules.txt").writeText(kompozrModules.joinToString("") { "${it.first}\n" })

// (stage 20) The app's own part of its manifest that its Cargo.toml says (`[package.metadata.kompoz.android]`, the
// manifest standard's): `<queries>` with a `<package>` of each of `queries.packages` — the other apps it sees on
// Android 11 and later, those `open_app` opens —, as the kompoz tool makes it without Gradle (kompoz-api-index's
// `manifest::App::android_manifest`). Written to build/kompozr-manifest/AndroidManifest.xml where the table names any
// (else no file), merged by app/build.gradle.kts. The same block is in the settings `kompoz new --android` writes.
@Suppress("UNCHECKED_CAST")
val kompozrQueries: List<String> = kompozrPackages.firstOrNull { it["name"] == kompozrCrate }
    ?.let { (kompozrAndroid(it)?.get("queries") as? Map<String, Any?>)?.get("packages") as? List<String> }
    .orEmpty()
for (name in kompozrQueries) {
    if (!Regex("[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+").matches(name)) {
        throw GradleException("$kompozrCrate: `android.queries.packages`: \"$name\" isn't a package name")
    }
}
val kompozrOwnManifest = rootDir.resolve("build/kompozr-manifest/AndroidManifest.xml")
if (kompozrQueries.isEmpty()) {
    kompozrOwnManifest.delete()
} else {
    kompozrOwnManifest.parentFile.mkdirs()
    kompozrOwnManifest.writeText(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- Made from [package.metadata.kompoz.android] of the " +
            "app's Cargo.toml. -->\n<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n" +
            "    <queries>\n" + kompozrQueries.joinToString("") { "        <package android:name=\"$it\" />\n" } +
            "    </queries>\n</manifest>\n"
    )
}
include(":app")
for ((_, path, dir) in kompozrModules) {
    include(path)
    project(path).projectDir = dir
}
gradle.extra["kompozrModules"] = kompozrModules.map { it.second }
