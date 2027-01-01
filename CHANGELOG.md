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
- `kompoz web` and `kompoz dev web` check the web's toolchain before building: one without rust-src (the web's
  std is rebuilt from it) or not installed at all is refused with the command to run (`rustup component add
  rust-src --toolchain nightly-2026-11-13`), and another nightly that has it is named as the other way
  (`KOMPOZ_WEB_TOOLCHAIN=nightly`). Nothing is installed by the tool.
- The Gradle project's cargo-ndk task finds the library where cargo built it: the target directory cargo reports
  for the crate (`cargo metadata`'s `target_directory`), so an app that is a member of a bigger workspace (its
  target/ above its own folder) builds with Gradle without `CARGO_TARGET_DIR`. (KompozR's showcase has the same
  task; the tool's copy is its.)
- `kompoz new` writes `.icon_bytes(kompoz::app_icon!())` in the program where the app's KompozR has the macro (a
  checkout that has it, a Git branch or revision, a tag or version of 0.5.0 or later): the packages' icon is the
  running app's own from its start, before a window's or a tray's.
- The packages workflow: a target with no packages in a partial run (`[only …]`) has nothing to verify instead of
  failing; ARMv7's packages (WPE WebKit, GStreamer) are verified too, in an emulated armhf Ubuntu 24.04 container,
  installed by the runner's tool into a store mounted at the same path (`verify-linux.sh --installed`). The
  gstreamer-libav package's summary says FFmpeg is linked into its plugin (it was "shared").
- `windows-dist`: a program importing MinGW's `libstdc++-6.dll` is told how KompozR's build helper links that
  runtime in (`kompoz_platform::build::windows_resources` with MinGW-w64's `g++` for the target).
- The .deb of an app with the WebView recommends `libwpewebkit-2.0-1 (>= 2.50)` (KompozR reads WPE 2.5x's platform
  API; Debian trixie's 2.48 is too old, forky's and sid's do).
- The Gradle-free Android build merges the app crate's own manifest, `app/src/<crate>/AndroidManifest.xml` (the
  showcase's permissions), as the app's build.gradle.kts does for that crate only, before the linked modules' parts.
- No copies of KompozR's readers: JSON, XML, zip and PNG are the
  index's (`json`, `xml`, and with its `archives` feature `jar`, `png`); an app's `[package.metadata.kompoz]` is
  read by the manifest standard's keys (`manifest::App::read`: the id, MIME types and `opens` checked there;
  `Opens` is the standard's); libmpv's shipped folder and list are the index's names (`shipped`); the Android
  modules an app includes are those its crates' manifests declare (`android.module`, `android.project`), no longer
  a `kompoz` name prefix and kompoz-platform's special case, as the Gradle settings `kompoz new --android` writes
  now read them too. `kompoz-tool-core`'s `json`, `xml`, `jar` and `png` modules are gone (use the index's).
- The prebuilt packages and the system libraries' licences come from the crates an app links, not the tool's
  tables (kompoz-api-index pinned at KompozR 54e8cc33): a crate's `[package.metadata.kompoz.prebuilt]` (by
  platform) is what `kompoz add` installs and removes (by what the app's crates need on each target, before and
  after), what `kompoz dev` and the Linux packages use and what `kompoz doctor` warns of where neither the system
  (its system libraries' files, by their `shipped` package) nor the store has it; a system library with a
  `license` is listed in the licence report, shipped with the app where its `shipped` package is one of the crate's
  for the platform (with the license text the tool carries for libmpv, lavapipe and the Vulkan loader, written as
  `system/<package>.txt`). `repository::needed_by` is gone (`prebuilt::needed`); the licence text's line no longer
  says a library's name twice.
- `kompoz-tool-core`'s `compat` module is gone: `kompoz doctor` and `kompoz add` use kompoz-api-index's
  `compat::graph`, the language server's (its `Report` has `tested` for `set` and `matrix`; a `Problem` has its
  `kind`).
- The threaded decoding module (`kompoz web build|serve --threads`) has the codec libraries the app links
  (kompoz-web-decoder's features of their names), as KompozR's xtask built it; the xtask's web checks now build the
  page with this tool.
- `--threads` (`kompoz web build|serve`, `dev web`, and now `kompoz package web`) builds the threaded decoding
  module of what the app links: kompoz-web-decoder from the KompozR checkout the app takes kompoz-media from, with
  the codec libraries the app links as its features. Before, the module was built as a package of the app's
  workspace, which only KompozR's own apps have, and without features, so since KompozR's codecs became libraries
  of their own (stage 20) the module had no codecs. An app without kompoz-media gets no module (nothing to decode). `kompoz package web
  --threads` puts decoder-threads.wasm in the page's archive, to be served cross-origin isolated by the hosting.
- libmpv without HEVC and VVC (patent licensing): an app's `[package.metadata.kompoz] mpv = { codecs_left_out =
  ["hevc", "vvc"] }` (the manifest standard's `mpv.codecs_left_out`, kompoz-api-index pinned at KompozR e374222c)
  chooses the prebuilt `libmpv-no-hevc-vvc`, whose FFmpeg has neither a decoder nor an encoder of either codec.
  `kompoz add` installs it, `kompoz dev` runs with it and `kompoz package linux` ships it in the .tar.gz, AppImage
  and Flatpak (never the system's libmpv in its place), after checking its libavcodec has none of them (no
  `ff_<codec>*_decoder`/`_encoder` symbol; loaded, where it is the tool's architecture: `avcodec_find_decoder` and
  `avcodec_find_encoder` null, no decoder or encoder of their ids); `kompoz licenses` names it as shipped, with the
  codecs it leaves out (`licenses::system_libraries` takes the app's choice). Only sets the repository builds are
  taken (`prebuilt::LIBMPV_WITHOUT`, `libmpv_package`, `needed_by_app`), any other refused with what is offered;
  the .deb, .rpm and AUR package still depend on the system's libmpv, and `kompoz package windows` refuses to ship
  libmpv (`--no-mpv`, or `--mpv` with one's own build). The recipe: `packages/libmpv-linux.sh --codecs-left-out
  hevc,vvc` (`--disable-decoder=hevc,hevc_*,vvc,vvc_*` and `--disable-encoder=` the same, the configured build
  checked to have no such decoder, encoder or hardware acceleration; `--dry-run` prints the package and the
  configure line), `packages/verify-codecs.sh` and `packages/checks/codecs-check.c` run on its build and by
  `verify-linux.sh`, two entries of the packages workflow's Linux matrix (`[only libmpv-no-hevc-vvc]`). The loaded
  check is built only on Linux, where it runs (the tool didn't build with warnings denied on Windows and macOS: its
  result's kind was never made there).
- The other apps an Android app sees (Android 11+'s package visibility, what KompozR's `open_app` needs): an app's
  `[package.metadata.kompoz.android.queries] packages = ["com.example.gallery"]` (the manifest standard's, read with
  kompoz-api-index's `App::android_manifest`, pinned at KompozR s20-open-app e04b27fc) becomes its manifest's
  `<queries>`, merged after the project's own manifests: by the build without Gradle (`kompoz package android`, `kompoz
  dev android`), and by Gradle through the settings `kompoz new --android` writes
  (build/kompozr-manifest/AndroidManifest.xml, as KompozR's showcase makes it; the showcase template follows KompozR's).
  `kompoz package android --check` fails where the merged manifest lacks one of them (a project made before the key:
  what to take from `kompoz new --android`'s files).
- AppImage updates: an app's `[package.metadata.kompoz.linux] appimage_update` (the manifest standard's, the
  AppImage specification's update information: `gh-releases-zsync|<owner>|<repo>|<release>|<file>.zsync`,
  `zsync|<URL>`, `pling-v1-zsync|<id>|<file>.zsync`; kompoz-api-index pinned at KompozR appimage-update 2c287620)
  is embedded by appimagetool (`--updateinformation`), which runs in the output folder so that its own zsyncmake
  writes `<AppImage>.zsync` beside the AppImage. A file pattern that doesn't match this AppImage's `.zsync`
  stops packaging before the build. Afterwards the AppImage's `.upd_info` section is read back (an ELF reader of
  the tool's, no binutils) and must be the manifest's, and the `.zsync` must be this AppImage's (its Filename and
  Length; with `--check` its SHA-1). An earlier build's `.zsync` is removed, so a release can't ship a stale one.
- Signed releases (KompozR's updater library: kompoz-api-index, kompoz-crypto and kompoz-archive pinned at KompozR
  updater c75d0a3f, kompoz-api-index with its `crypto` feature, which the bridges' index and sources' hash and the
  signify public key's reader are behind there):
  - `kompoz package` writes `SHA256SUMS` (`sha256sum`'s format, sorted by name) in its output folder, merged: the
    lines of the files it made replaced or added, the others kept while their files are there. With
    `KOMPOZ_SIGNING_KEY` (signify's unencrypted secret key, its file's text or its base64 line) it writes
    `SHA256SUMS.sig` too, signify's Ed25519 signature by kompoz-crypto. The key's public half must be the
    manifest's `[package.metadata.kompoz.updates] public_key` (checked before anything is built); a key for an app
    whose manifest has none is an error; a manifest with a key and no secret gets its list unsigned and a warning.
    An earlier signature is removed when the list changes unsigned.
  - `kompoz release sign <dir>`: `SHA256SUMS` anew over every file of `<dir>` (not its folders or dot files), and
    its signature; it fails without the key when the manifest has one. `kompoz release verify <dir>
    [--public-key <key | file.pub>]`: the release checked as the updater checks it (the signature over the exact
    bytes first, then every file's digest, every file listed, every problem said).
  - `kompoz keys generate <file>`: a signify key pair, the secret created anew with mode 0600, the public key
    beside it (`.pub`), the manifest's `public_key` line printed.
- The .tar.gz lists what it installs in `lib/<package>/kompoz-installed-files.txt` (files and links, relative to
  the prefix, sorted, the list itself among them), which the updater replaces a tar install by; `--check`
  compares it with what the system's tar unpacks, and the README says to remove the app by it.
- The AppImage's update information is derived from `[package.metadata.kompoz.updates] github` where
  `linux.appimage_update` isn't given (kompoz-api-index's `App::appimage_update(package, arch)`:
  `gh-releases-zsync|<owner>|<repo>|latest|<package>-*-linux-<arch>.AppImage.zsync`, `latest-all` with
  `prereleases = true`).
- `kompoz new` writes the app's release workflow, `.github/workflows/release.yml` (where the app is a repository
  of its own): on a pushed tag `v*`, the app packaged on Linux (the .tar.gz, the AppImage with its `.zsync`, the
  .deb), Windows (the zip) and macOS (the zip and the dmg) runners, then `kompoz release sign dist` (the
  repository's secret `KOMPOZ_SIGNING_KEY` in that step's environment alone) and `kompoz release verify dist`,
  and the tag's GitHub release with the packages, `SHA256SUMS` and `SHA256SUMS.sig`. By hand (workflow_dispatch)
  the same as a dry run, the sums kept as an artifact. Its comments say how to make the key and keep its secret
  half in the repository's secrets, never in the repository.
- The packages' zip and tar.gz writers are kompoz-archive's now (`write`: the same bytes as before, moved there),
  and the prebuilt packages' archives are unpacked by its tar reader, which also refuses a link leading out of the
  store's folder and a file written through one. APKs and bundles are read with its `zip::ZipReader`. SHA-256,
  SHA-1 and the system's randomness (the Android key stores' and signatures') are kompoz-crypto's; the tool keeps
  only its own civil-date helper.
- The showcase's Gradle copy (`kompoz new --android`) follows KompozR 0.5.0's (`versionName` 0.5.0, `versionCode`
  5).
- The desktop entry's `Version` is the lowest Desktop Entry Specification version its keys need (1.0 for the
  keys written today), no longer 1.5: Ubuntu 22.04's desktop-file-validate 0.26 refused 1.5 ("not a known
  version"), which stopped `kompoz package linux` there.
- (KompozR 0.7.0, stage 21) The Linux packages install the manifest's privileged helpers and D-Bus services:
  `linux.privileged_helpers`' programs (the package's program of each name, built and stripped as the app's, else
  a file of that name beside the manifest) at `<prefix>/libexec/<id>/<name>` in the .deb, .rpm and .tar.gz and at
  `/usr/lib/<id>/<name>` in the AUR package (Arch has no libexec), with one polkit policy,
  `share/polkit-1/actions/<id>.policy`, of an action each (kompoz-api-index's `App::polkit_policy` and
  `polkit_policy_in`) and the authentication prompt's (which is now named `<id>.policy` too, the manifest
  standard's); `linux.dbus_services`' service files, `share/dbus-1/services/<id>.<last part>.service`
  (`manifest::dbus_service_file`), starting `<prefix>/bin/<program>`. The .tar.gz's are made for `/usr/local`
  (its README says how to install them, and the `sed` line for `~/.local`); the AUR package installs its own made
  for /usr in their place, each a source with its digest. The Flatpak exports a service file of each name of its
  own id and owns the others (`--own-name`); it and the AppImage have no helper (nothing in a sandbox runs as root;
  polkit reads no policy from inside an AppImage) and the AppImage no service file, as packaging says. The .deb
  recommends `pkexec | policykit-1`, the .rpm `polkit`, the AUR package lists it as optional, where the app has
  the privileged library.
- (stage 21) The Flatpak's permissions of the stage 21 libraries: `--socket=pulseaudio` with `audio`, `media` or
  `mpv` (kompoz-audio's PulseAudio output and devices, the players' sound: without it a Flatpak had no sound),
  `--system-talk-name=org.freedesktop.UDisks2`, `--filesystem=/run/media` and `--filesystem=/media` with
  `storage-volumes`, `--own-name=org.freedesktop.FileManager1` with `file-manager-service`. The portals' libraries
  (open with, wallpaper, wake lock, icon theme) ask for nothing.
- (stage 21) `kompoz package android --check` checks the merged manifest's `<queries>` for the app's
  `android.queries.intents` and `providers` too (KompozR's `App::android_manifest` writes them, with Gradle and
  without it), and `kompoz new --android`'s settings write them: the showcase's Gradle copy follows KompozR
  0.7.0's (its queries' intents and providers; the media session's Android Auto part with Media3's session).
- `kompoz new --library`: the library's `core` is its KompozR's core, read from a checkout's tested set
  (`kompoz-set.txt`'s `core`), not `kompoz`'s version: from KompozR 0.7.0 `kompoz`'s version is the set's own
  number. A crates.io version or a tag of 0.7.0 or later whose set the tool doesn't know is refused with what to do
  (a checkout, or the set's `core` by hand). The template's comment says so.
- `kompoz index check [<kotlin.txt | crate dir | kompoz-index dir>]`: a library author's check of the Kotlin index
  fragment their library ships (`kompoz-index/kotlin.txt` beside its Cargo.toml, as KompozR's libraries page says;
  without an argument the current folder's crate, its Cargo.toml or the nearest above it). It is KompozR's own
  check, kompoz-api-index's `fragment::check`, strict (the format this KompozR writes, an unknown record an error):
  the format, every record, the package rules and each name's `package` and `outside` records; besides, the
  fragment's `crate` is the crate's name as Rust says it, and `kompoz-index/docs.txt` beside it, where there is one,
  is checked against it (`docs::check`). Each problem is printed as `<file>:<line>: <message>` and the command
  fails; a fragment that keeps the rules gets one line of what it has (its crate, format, items and Kotlin
  packages), and docs.txt one of its own. A library without a fragment is told where a library ships it.
- KompozR's crates pinned at KompozR rel07-toolpin 52b38085 (its updater branch, KompozR 0.7.0's, with
  `App::polkit_policy_in` and the privileged library's `helper_path` of the tool's layout); kompoz-archive's formats
  are features of their own there, the tool's zip, tar and gzip.
- `kompoz-tool-core`: all of the above as a Rust API, for editor plugins and developer tools. Its `libraries`
  module is `kompoz-api-index`'s and its `sha256` module kompoz-crypto's, re-exported (`libraries::Table::parse`
  takes the file's name and the mode; `libraries::TABLE` is `libraries::PATH`), and `android::bridges::Bridges` is
  a folder and KompozR's `Index` (`bridges.index.modules`). New: `release` (SHA256SUMS, its signature, verifying a
  release), `keys` (`generate`), `index` (`find`, `check`), `project::AppCrate::find_with_table`.
