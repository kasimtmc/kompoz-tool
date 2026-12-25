# Changelog

## 0.1.0 (unreleased)

The first version of `kompoz`. The app-facing commands of KompozR's `cargo xtask` move here; KompozR's xtask now
runs this tool.

- `kompoz new`, `dev`, `check`, `preview`, `web build|serve`, `package`, `windows-dist`: moved from KompozR's
  xtask. They work on any app (`-p`, `--manifest-path`, or the current folder's crate), whether KompozR comes from
  a path, Git or crates.io. Everything they need of KompozR is read from the app's resolved graph:
  - the libraries' table
  - `[package.metadata.kompoz]`
  - the Android modules
  - the core's JavaScript
  - LICENSE and NOTICE

  An app without its own Android project gets one generated in its target directory.
- `kompoz new --framework path:<dir> | git[:<url>#…] | crates-io[:<version>]`: where KompozR comes from. The
  default is Git at the tag of KompozR 0.3.0 until KompozR is on crates.io (`framework::PUBLISHED`).
- `kompoz new --library <name>`: a library on top of KompozR, keeping KompozR's rules for libraries (its
  docs/reference/en/libraries.md): its manifest (`[package.metadata.kompoz] part = "library"`, the core it works
  with, `kompoz` without default features, `rust-version` KompozR's 1.95), a composable with its `prelude`, a
  headless test on one thread, a README. The tool's own `rust-version` is 1.95, KompozR's.
- `kompoz add` / `kompoz remove`: KompozR libraries (the umbrella's features, or a library's crates), sub-features
  and third-party crates. Each call:
  - edits Cargo.toml, keeping its layout
  - checks compatibility and rolls back on a problem (`--force` keeps the change)
  - reports the Android modules and permissions
  - fetches the prebuilt parts, after a yes
- `kompoz doctor`: reports the toolchain, the app's compatibility, `--sysinfo` (and `--run` for the app's own
  report), and `--install <part>` / `--update` (each runs only after a yes). `--sysinfo` names each GPU with its
  driver and Vulkan version, the media engines the system has (GStreamer, libmpv), the CPU and memory on Windows and
  macOS too, and in an app's folder the app's version, its KompozR and the KompozR libraries it links; `--run` keeps
  only the app's `KOMPOZ_INFO` lines; `--json` gives the block as JSON.
- The compatibility check itself is KompozR's (`kompoz-api-index`'s `compat::graph`: the packages of a graph, the
  problems with what to do, the report as text and JSON, the version that goes with a core), which the tool's
  `compat` module re-exports: KompozR's language server marks the same problems on a Cargo.toml's dependency lines
  with the same words, and its quick fix writes the version `kompoz add` chooses. The tool has no copy of the rule.
- What `kompoz add` writes in Cargo.toml is KompozR's rule too (`kompoz-api-index`'s `add`: the feature in the
  `kompoz` dependency's list, a library's crates with the source of the app's KompozR, as edits of the manifest's
  text): the language server's quick fix of "`Icons.Filled.Add` needs the `icons` library", *Add the `icons`
  library*, writes the same thing. A feature is added where the list ends and a crate's line where
  `[dependencies]` ends, nothing else of the file touched (the `kompoz` table is no longer reformatted).
- Compatibility follows KompozR's own scheme (stage 20), read by KompozR's reader (`kompoz-api-index`'s `compat`
  module, a Git dependency until KompozR is on crates.io):
  - `[package.metadata.kompoz]`'s `part` (core, library, tool) and `core`
  - sibling requirements from the Cargo dependencies, a library in two versions reported with who wants which
  - the tested set (`kompoz-set.txt`) and the matrix (`compat-matrix.txt`) beside the umbrella's manifest: library
    names, packages off the set, untested pairs, and the newest version tested with the app's core as the fix
  - `add` writes a library's crates.io version as the newest tested with the app's core

  The earlier draft keys (`part` as the library's name, `requires`, the umbrella's `tested` table) are gone.
- `kompoz licenses`: the licenses of what an app ships, including PATENTS, KompozR's notices, the system libraries
  and the prebuilt packages. Output as text, JSON or a folder.
- `kompoz packages`: the prebuilt package repository:
  - index format 1, gzipped-tar archives with SHA-256 checks
  - a per-user store
  - install from a URL or a folder; list, remove, update, archive
- `kompoz package android` without Gradle or a JDK, where the app has no Kotlin or Java of its own and KompozR's
  prebuilt Android bridges are there (`--bridges`, `KOMPOZ_ANDROID_BRIDGES`, the package store's
  `kompozr-android-bridges`); `--gradle` / `--no-gradle` choose. The bridges' versions and sources hashes checked
  against the app's KompozR. aapt2 compiles and links the resources; the tool writes the R classes of every module
  and library package and the app's activities as dex itself, merges the manifests (`tools:node`, placeholders),
  writes the APK (aligned: 4 bytes for dex and resources, 16 KiB for native libraries) and signs it (APK signature
  v2 and v3, RSA SHA-256). `--bundle` adds the app bundle (JAR-signed), with Gradle too; `--release` a release
  build, `--keystore` / `--key-alias` its key (PKCS12 with PBES2, JKS; passwords in `KOMPOZ_KEYSTORE_PASSWORD`,
  `KOMPOZ_KEY_PASSWORD`). The debug key is made by the tool where there is none. SHA-1, SHA-256, HMAC, PBKDF2,
  AES-CBC, big integers, RSA and DER are the tool's own (no new dependency).
- `kompoz dev android` builds its APK the same way, without Gradle or a JDK by default (`--gradle` / `--no-gradle`,
  `--bridges` as package's): the library by cargo-ndk, the debug APK (debuggable, the debug key, the device's ABI)
  by the tool; a change of the Rust still pushes the library alone. The way is chosen again at each install, and
  without `--no-gradle` an app whose bridges don't fit falls back to Gradle and says why, for example when the app
  has Kotlin of its own or a KompozR module's Android sources changed. `kompoz package android` falls back the same
  way where before it stopped on bridges of another KompozR. `dev android`'s Gradle build is given the app's
  label and version as package's is.
- `kompoz dev` watches KompozR's crates too where the app has KompozR from a path (every path package of the
  app's graph, not only its workspace's): a change of the framework rebuilds the app. `kompoz dev web` puts every
  file of the page again at each build (the module, the framework's JavaScript and page, the libraries' modules
  and libraries.js, the threaded decoding module with `--threads`), so a change of the framework's JavaScript
  alone is served after the page reloads; before, the copies made when the session started were served until it
  was restarted.
- KompozR's Kotlin-syntax files are `.kr` (KompozR's first and last letters; a `.kt` file is an error to KompozR,
  which says to rename it): `kompoz new --kotlin` makes `src/app.kr`, read by `kompoz_file!("src/app.kr")`, its
  imports KompozR's `dev.kompozr.<crate>` (the deprecated `plyg.kompozr` no longer written).
- The tool has no parser of its own for KompozR's files: the umbrella's table of libraries, the crates of an
  app's build (each one's library and JavaScript) and the prebuilt Android bridges' index and sources' hash are
  read with KompozR's own code, `kompoz-api-index`'s `libraries`, `linked` and `bridges` modules (as its `compat`
  already was for the tested set and the matrix). Before, the tool had copies of those parsers, and a new kind of
  record in KompozR's table (`by-import`) made every command that reads the table fail. The tool reads these
  files as a reader of their format's version (the table's first record, `format <major>.<minor>`; KompozR
  0.4.0's table, which has none, is 1.0): a newer minor's unknown kinds of record are left out, a newer major is
  refused, saying so — "this KompozR's table of libraries (format 2.0) is newer than this kompoz tool
  understands (format 1.1): update the tool".
- `kompoz-tool-core`: all of the above as a Rust API, for editor plugins and developer tools. Its `libraries`
  and `sha256` modules are now `kompoz-api-index`'s, re-exported (`libraries::Table::parse` takes the file's name
  and the mode; `libraries::TABLE` is `libraries::PATH`), and `android::bridges::Bridges` is a folder and KompozR's
  `Index` (`bridges.index.modules`).
