# kompoz

[Türkçe](README.tr.md)

`kompoz` is the command-line tool of [KompozR](https://github.com/kasimtmc/KompozR), the Rust app framework. It
makes new apps, adds and removes KompozR libraries, runs apps as their sources change, checks and previews them,
packages them for every platform, reports the toolchain and the licenses an app ships, and installs the prebuilt
non-Rust parts some libraries need.

```sh
cargo install --path crates/kompoz-tool     # from this repository (crates.io: `cargo install kompoz-tool`, later)
kompoz new my-app --android
cd my-app
kompoz add media camera
kompoz dev                                  # desktop; `kompoz dev web`, `kompoz dev android`
kompoz package linux                        # or windows, macos, android, web
kompoz doctor
```

## Layout

| Crate | What it is |
| --- | --- |
| `crates/kompoz-tool-core` | All of the tool as a Rust API: each command is a module (`new`, `add`, `doctor`, `licenses`, `repository`, `package`, `dev`, `check`, `preview`, `web`, …). KompozR's editor plugins and developer tools use it, or the `kompoz` program with `--json`. |
| `crates/kompoz-tool` | The `kompoz` program: a thin command line over the core. |

The tool links none of KompozR's crates. Everything it needs to know about KompozR comes from the app's resolved
dependency graph (`cargo metadata` and `cargo tree`):

- the umbrella crate's `libraries.txt`, which says which library and feature each crate belongs to;
- each crate's `[package.metadata.kompoz]`;
- the `android/` Gradle modules next to the crates, with their permissions;
- KompozR's LICENSE and NOTICE.

So one tool works with any KompozR version an app uses, whether it comes from a path, Git or crates.io.

The tool has no parser of its own for these files. It reads them with KompozR's own code, the std-only
`kompoz-api-index` crate (`libraries` for the table, `linked` for the crates of an app's build, `bridges` for the
prebuilt Android bridges' index, `compat` for the versions), pinned in the workspace's `Cargo.toml`. A file says
its format's version in its first record (`format <major>.<minor>`), and the tool reads it as a *reader*:

- a file of a newer minor is read, and the kinds of record this tool does not know are left out;
- a file of a newer major is refused, and the error says to update the tool;
- a table without the record is KompozR 0.4.0's (format 1.0).

## Commands

| Command | What it does |
| --- | --- |
| `kompoz new <name> [--kotlin \| --rust] [--android] [--web] [--framework <source>]` | Makes a new app. `--framework` says where KompozR comes from: `path:<checkout>`, `git[:<url>#tag=…\|branch=…\|rev=…]` or `crates-io[:<version>]`. Until KompozR is on crates.io, the default is Git at the tag of the release this tool knows (`framework::PUBLISHED`). |
| `kompoz new --library <name> [--path <dir>] [--framework <source>]` | Makes a new library on top of KompozR: its manifest (`part = "library"`, the core it works with), a composable with its `prelude`, a headless test. The rules it keeps are KompozR's [libraries](https://github.com/kasimtmc/KompozR/blob/main/docs/reference/en/libraries.md) page. |
| `kompoz add <library \| feature \| crate[@version]>…` | Adds a library: <ul><li>For an umbrella app, its feature goes in `kompoz`'s `features`; otherwise its crates are added, with the same source as the app's other KompozR crates. Any other crate goes through `cargo add`. Comments and layout in Cargo.toml are kept.</li><li>The resolved graph is then checked for compatibility. A library that doesn't work with the app's core is taken back out, and the tool says what to do (`--force` keeps it).</li><li>It reports the Android modules and permissions that come with the library.</li><li>It fetches the prebuilt parts the library needs on the host and on each `--target` (it says what first and asks unless `--yes`; `--no-fetch` skips this).</li></ul>`--dry-run` and `--json` are available. |
| `kompoz remove <library \| feature \| crate>…` | The reverse of `add`. Features that enable the library are removed too. It also lists the modules and permissions that go away, the app's own permissions only that library needed, and the prebuilt packages nothing needs any longer. |
| `kompoz dev [desktop \| web \| android]` | Runs the app and restarts or reloads it as its sources change. |
| `kompoz check` | Runs `cargo check`, with errors reported on the Kotlin-syntax lines (through `kompoz-lsp`). |
| `kompoz preview …` | Lists and renders the app's previews. |
| `kompoz web build \| serve` | Builds or serves the app for the web. |
| `kompoz package linux \| windows \| macos \| android \| web [--check]` | Builds what is shipped: AppImage, Flatpak, .deb, .rpm, AUR, MSIX/zip, .app/.dmg, APK/AAB, or a web folder. An app without its own `android/` gets a Gradle project generated in its target directory. It also writes `SHA256SUMS` of what it made, signed with `KOMPOZ_SIGNING_KEY` (see *Signed releases*). |
| `kompoz release sign <dir>` | Writes `SHA256SUMS` over every file of `<dir>` and signs it into `SHA256SUMS.sig` with `KOMPOZ_SIGNING_KEY`. It fails without the key when the app's manifest has `updates.public_key`. For a release whose packages are made in several jobs: run it in the release job, over the collected files. |
| `kompoz release verify <dir> [--public-key <key \| file.pub>]` | Checks a release as the app's updater does: the signature (by `--public-key`, else the app's `updates.public_key`) over `SHA256SUMS`, then every file's SHA-256, and that every file is listed. |
| `kompoz keys generate <file>` | Makes a signing key pair in signify's format: the secret key in `<file>` (mode 0600, never over an existing file), the public key beside it (`.pub`), and prints the `public_key` line for the manifest. |
| `kompoz index check [<kotlin.txt \| crate dir>]` | Checks the Kotlin index fragment a library ships, `kompoz-index/kotlin.txt` beside its Cargo.toml (see KompozR's [libraries](https://github.com/kasimtmc/KompozR/blob/main/docs/reference/en/libraries.md) page), strictly, as KompozR's CI checks its own: <ul><li>the format and every record</li><li>the package rules, and each name's `package` and `outside` records</li><li>the fragment's `crate` is the crate's name</li><li>`kompoz-index/docs.txt` against it, where there is one</li></ul>The argument is the fragment itself, the crate's folder or its `kompoz-index/`; without one, the current folder's crate. Each problem is printed as `<file>:<line>: <message>` and the command fails; otherwise it prints one line of what each file has. |
| `kompoz windows-dist [<package>]` | Lays the app out as a folder for Windows. |
| `kompoz licenses [--json] [--out <dir>] [--target <triple>]` | Lists the licenses of what the app ships, taken from its resolved graph for the target: <ul><li>each crate's license and license files</li><li>PATENTS files</li><li>KompozR's LICENSE and NOTICE</li><li>the system libraries packaged with it</li><li>the installed prebuilt packages</li></ul> |
| `kompoz doctor [--json] [--sysinfo [--run]] [--install <part>…] [--update] [--yes]` | Reports the toolchain: <ul><li>Rust and its targets</li><li>Android SDK, NDK and cargo-ndk</li><li>the web's nightly and browsers</li><li>Windows' cross linker and software Vulkan</li><li>Linux packaging tools and libraries</li><li>macOS tools</li><li>kompoz-lsp</li><li>the prebuilt packages</li></ul>Inside an app's folder it also checks whether the app's KompozR packages work together. `--install` and `--update` show the commands they will run and run them only after a yes (`--yes`). `--sysinfo` prints the block an issue report needs: the system, CPU, memory, each GPU with its driver, the display, the media engines, the toolchain, and in an app's folder its KompozR and libraries (`--run`: the app's own `KOMPOZ_INFO` report too; `--json`). |
| `kompoz packages list \| install \| remove \| update \| archive` | Manages the prebuilt package repository and the local store. |

Each command's own help: `kompoz <command> --help`.

**AppImage updates.** An app that publishes its AppImage on GitHub's releases names where its next versions are
in its manifest, in the AppImage specification's update information:

```toml
[package.metadata.kompoz.linux]
appimage_update = "gh-releases-zsync|owner|repo|latest|my-app-*-linux-x86_64.AppImage.zsync"
```

`kompoz package linux` embeds it in the AppImage (its `.upd_info` section) and writes
`<package>-<version>-linux-<arch>.AppImage.zsync` beside it (appimagetool's own zsyncmake: nothing more to install).
Publish both in the release: AppImageUpdate and the AppImage launchers then update the app with only the blocks
that changed. `zsync|<URL>` and `pling-v1-zsync|<id>|<file>` are taken too; any other value is refused as the
manifest is read, and a file pattern that doesn't match this AppImage's `.zsync` (another arch's) before anything
is built. After packaging, the section is read back and must be the manifest's value, and the `.zsync` must be
this AppImage's (its name, length and, with `--check`, its SHA-1).

When the manifest has `[package.metadata.kompoz.updates] github = "owner/repo"` (the releases the app updates
itself from) and no `appimage_update`, the update information is derived from it:
`gh-releases-zsync|owner|repo|latest|<package>-*-linux-<arch>.AppImage.zsync` (`latest-all` with
`prereleases = true`).

**Signed releases.** KompozR's updater library installs a release's file only when `SHA256SUMS` lists it with
the right SHA-256, and, when the app's manifest has a public key, only when `SHA256SUMS.sig` (OpenBSD signify's
Ed25519 signature) verifies with that key:

```toml
[package.metadata.kompoz.updates]
github = "owner/repo"
public_key = "RWQ…"   # `kompoz keys generate`'s, or signify's own (`signify -G -n`)
```

- `kompoz keys generate release.sec` makes the pair. Keep `release.sec` out of the repository: CI keeps its text
  in a secret, given to the tool as `KOMPOZ_SIGNING_KEY` (the file's text or its base64 line).
- `kompoz package` writes `SHA256SUMS` in its output folder, merged: the lines of the files it made are replaced or
  added, and the other lines are kept while their files are there, so several runs into one folder make one list.
  With `KOMPOZ_SIGNING_KEY` set it signs the list too. The key's public half must be the manifest's `public_key`,
  and a key set for an app whose manifest has none is an error (its updater would never check it). A manifest with
  a key and no secret: the list is written unsigned, with a warning that the updater would refuse the release.
- `kompoz release sign dist` does the same over a whole folder of collected files, and `kompoz release verify dist`
  checks the result. `signify -V -p release.pub -m SHA256SUMS` checks the signature too.
- `kompoz new` writes an app's `.github/workflows/release.yml` doing all of it: on a pushed tag the packages of
  each desktop (the AppImage's `.zsync` among them), then `kompoz release sign dist` with the repository's secret
  `KOMPOZ_SIGNING_KEY` in that one step's environment, `kompoz release verify dist`, and the GitHub release.

The .tar.gz also lists what it installs in `lib/<package>/kompoz-installed-files.txt` (every file and link,
relative to the prefix): the updater replaces a tar install by it and removes what an older version had that the
newer one hasn't. `--check` compares the list with what the system's tar unpacks.

**Privileged helpers and D-Bus services (KompozR 0.7.0, stage 21).** The manifest's
`[[package.metadata.kompoz.linux.privileged_helpers]]` (each a `name`, a `message`, an `allow`) and
`[package.metadata.kompoz.linux] dbus_services` go into the Linux packages:

| Package | Privileged helpers | D-Bus service files |
|---|---|---|
| .deb, .rpm | `/usr/libexec/<id>/<name>` (0755), and one polkit policy, `/usr/share/polkit-1/actions/<id>.policy`: an action `<id>.<name>` of each (kompoz-api-index's `App::polkit_policy`), pkexec running that program, with the authentication prompt's action where the app has one | `/usr/share/dbus-1/services/<id>.<last part>.service` of each name (`manifest::dbus_service_file`), `Exec=/usr/bin/<program>` |
| AUR | `/usr/lib/<id>/<name>` (Arch has no libexec: namcap refuses a program there), the policy naming it there | as the .deb's |
| .tar.gz | `libexec/<id>/<name>`, the policy made for `/usr/local` (its README: install it for everyone, then copy the policy into `/usr/share/polkit-1/actions`) | made for `/usr/local` (the README's `sed` line points them at `~/.local`) |
| Flatpak | none: nothing in a sandbox runs as root (said as it is made) | a name of its own id (`<id>.<one part>`) exported (flatpak runs the app for it); any other name owned while it runs (`--own-name`), never started for it (said) |
| AppImage | none: polkit reads no policy from inside an AppImage, whose path changes as it is mounted (said) | none: no fixed path for the bus to start (said) |

A helper is the app's package's program of that name (built as the app is, stripped as it is), else a file of that
name beside its `Cargo.toml`; neither stops packaging. The privileged library's `helper_path` finds it at either
place. The .deb recommends `pkexec | policykit-1`, the .rpm `polkit`, the AUR package lists polkit as optional,
where the app links the privileged library. The service files are named `<id>.<the name's last part>.service`
(the app's own, beside other apps' for the same name; lintian's `dbus-session-service-wrong-name` is
informational).

**The Flatpak's permissions.** Beyond the window's, the GPU's and the network's, a Flatpak asks for what the
KompozR libraries it links need: the Secret Service (`secrets`), the tray's D-Bus names (`tray`), the MPRIS name
(`media-control`), feedbackd (`haptics`), every device (`camera`); and from KompozR 0.7.0 the sound server
(`--socket=pulseaudio`, with `audio`, `media` or `mpv`), UDisks2 on the system bus and the folders it mounts in
(`storage-volumes`: `--system-talk-name=org.freedesktop.UDisks2`, `--filesystem=/run/media`, `--filesystem=/media`),
the file manager's name (`file-manager-service`: `--own-name=org.freedesktop.FileManager1`) and each of
`linux.dbus_services`' names outside its id. Open with, the wallpaper, the wake lock and the icon theme go through
the portals and ask for nothing; the privileged helpers and the terminal have nothing in a sandbox; no permission
gives the trash, the recent files or the thumbnails the desktop's own (a Flatpak keeps its own under
`~/.var/app/<id>`: KompozR's limits).

## Compatibility metadata

`kompoz doctor` and `kompoz add` read each KompozR package's metadata, as KompozR defines it (the tool uses
KompozR's own reader, the `compat` module of `kompoz-api-index`):

```toml
[package.metadata.kompoz]
part = "library"         # "core" (a crate of the core), "library" (an add-on) or "tool"
core = "0.3.0"           # libraries and tools: the KompozR cores it works with (a Cargo version requirement)
```

- A package's requirements of its sibling libraries are its ordinary Cargo dependencies.
- The umbrella crate `kompoz` ships two files beside its Cargo.toml:
  - `kompoz-set.txt`: the tested set, every package of a release with the version tested together, and the
    library each crate belongs to.
  - `compat-matrix.txt`: each (package version, core version) pair that KompozR's CI built together.
- A library's name comes from the tested set. A third-party library, which isn't in the set, is named by its crate.
- When a library doesn't work with the app's core, the tool suggests the newest version of it tested with that
  core. If there is none, it names the cores the library was tested with.
- When `add` writes a library's crate with a crates.io version, it picks the newest version tested with the app's
  core.
- A package that declares no `core` is reported as "undeclared", never as compatible. A pair that was declared
  compatible but never built together is reported as untested.

## Prebuilt packages

Some libraries need non-Rust parts a platform doesn't provide. They are built once from the recipes in
[`packages/`](packages/) (pinned sources with their SHA-256, built on GitHub's runners by
[`.github/workflows/packages.yml`](.github/workflows/packages.yml)) and published as files of this repository's
`packages-1` release:

| Package | Version | Targets | For | Its own license | Size (.tar.gz) |
| --- | --- | --- | --- | --- | --- |
| `gstreamer-core`, `gstreamer-base`, `gstreamer-good` | 1.28.10 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `media`, `webview` | LGPL-2.1-or-later | core 1.3 / 1.2 / 1.2; base 4.7 / 4.3 / 3.8; good 6.8 / 6.5 / 5.5 MB |
| `gstreamer-bad`, `gstreamer-libav` | 1.28.10 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `webview` | LGPL-2.1-or-later | bad 3.9 / 3.2 / 3.1; libav 1.7 / 1.6 / 1.4 MB |
| `wpewebkit` | 2.54.5 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `armv7-unknown-linux-gnueabihf` | `webview` | LGPL-2.1-or-later AND BSD-2-Clause | 73.1 / 70.3 / 55.3 MB |
| `libmpv` | 0.42.0 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu`, `aarch64-pc-windows-msvc`, `aarch64-pc-windows-gnullvm` | `mpv` | LGPL-2.1-or-later (Linux), LGPL-3.0-or-later (Windows) | 15.9 / 15.0 / 54.3 / 54.3 / 38.0 / 38.0 MB |
| `libmpv-no-hevc-vvc` | 0.42.0 | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | `mpv`, an app's `mpv = { codecs_left_out = ["hevc", "vvc"] }` | LGPL-2.1-or-later | not yet built |
| `lavapipe` | 26.2.4 | `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu` | Windows' software Vulkan | MIT AND Apache-2.0 WITH LLVM-exception AND Zlib AND BSD-3-Clause | 20.9 / 20.9 MB |
| `vulkan-loader` | 1.4.341.0 | `x86_64-pc-windows-msvc`, `x86_64-pc-windows-gnu` | Windows' software Vulkan | Apache-2.0 | 0.3 / 0.3 MB |
| `kompozr-android-bridges` | 0.4.0 | `android` | Android without Gradle | Apache-2.0 | 4.8 MB |

- GStreamer is shared libraries, nothing GPL (no -ugly, no x264). The media library needs core, base and good
  (KompozR decodes AV1, VP9, VP8, Theora, Opus, Vorbis, FLAC and MP3 itself). `gstreamer-bad` has the parsers, the
  MPEG-TS demuxer, libaom's AV1 decoder and VA-API's decoders; `gstreamer-libav` has FFmpeg's decoders of H.264, H.265, AAC, MP3
  and AC-3 (FFmpeg built LGPL, decoders only, linked into its plugin: no FFmpeg libraries of its own that could
  take the place of libmpv's or the system's).
- The sizes are each archive's, in the order of its targets.
- WPE WebKit is built for the WPE Platform API that KompozR's WebView uses (no libwpe, no WPEBackend-fdo), with
  media through the GStreamer packages (`<video>`, `<audio>`, Web Audio, Media Source Extensions; it depends on all
  five). It finds its helper processes beside its library, so it runs from wherever it is unpacked.
- libmpv on Linux is mpv built without its GPL parts, with FFmpeg and libplacebo as LGPL shared libraries. On
  Windows it is mpv's own LGPL build (`libmpv-2.dll`; FFmpeg in it is LGPL version 3).
- `libmpv-no-hevc-vvc` is the same Linux build with FFmpeg configured without HEVC and VVC: no decoder and no
  encoder of either (`packages/libmpv-linux.sh --codecs-left-out hevc,vvc`: `--disable-decoder=hevc,hevc_*,vvc,vvc_*`
  and `--disable-encoder=` the same, every one of each codec, its own and the hardware ones such as `hevc_v4l2m2m`,
  `hevc_vaapi` or `hevc_nvenc`; their VA-API acceleration goes with them, and the external encoders, libx265,
  kvazaar, VVenC, aren't enabled at all). The parsers stay, so a file's HEVC track is still recognized and
  reported, never decoded. Its build checks the configuration and the result: `packages/verify-codecs.sh` finds no
  `ff_hevc*_decoder`/`_encoder` or `ff_vvc*_decoder`/`_encoder` symbol in its libavcodec, and loads it to see that
  `avcodec_find_decoder` and `avcodec_find_encoder` find nothing for either codec and that none of its decoders and
  encoders has their codec ids (`packages/checks/codecs-check.c`). `verify-linux.sh` runs the same check on the
  package installed on another system.
- lavapipe is mesa-dist-win's MSVC build, as KompozR's CI ships it. The Vulkan loader is built from Khronos' source.
- The Linux packages carry the libraries they need that a desktop may not have (with their copyright files in
  `share/licenses/<name>/`). GLib, the GPU's and display's libraries, the sound servers', fonts and the C++ runtime
  are left to the system. Each package's `share/licenses/<name>/` holds its license texts. The license an archive
  records (in `index.json` and its `kompoz-package.json`) also names those of the libraries it carries.

**Repository.** A repository is an `index.json` file (format 1) plus one `.tar.gz` archive per package and target.

- The index lists, for each package: name, version, revision, license, the KompozR libraries it is for, its dependencies, and its archives (target, file, size, SHA-256).
- Each archive holds `kompoz-package.json`, `lib/`, `bin/` and `share/licenses/<name>/`.
- The SHA-256 is checked before anything is unpacked.
- Paths that would leave the package's folder are refused.

**Store.** Packages are installed into a per-user store:

- Location: `$KOMPOZ_PACKAGES_HOME`, otherwise `<data dir>/kompoz/packages`.
- Layout: `<target>/<name>/`.
- A new version is unpacked next to the old one and then swapped in.

`kompoz package windows` takes `lavapipe`, `vulkan-loader` and `libmpv` from there (and ships their license
files), `kompoz package android` takes `kompozr-android-bridges`; `kompoz doctor` and `kompoz licenses` report what
is installed. `kompoz package linux` ships the Linux packages an app's libraries need (with the packages they
depend on) in its .tar.gz, AppImage and Flatpak: `lib/<package>/packages/<name>/`, their licenses in
`share/licenses/<package>/packages/`, and `bin/<program>` (the AppImage's AppRun) a launcher that runs the program
with them (`LD_LIBRARY_PATH`, GStreamer's `GST_PLUGIN_SYSTEM_PATH_1_0`, `GST_PLUGIN_SCANNER_1_0` and a registry of
the app's own); its .deb, .rpm and AUR package ask the system instead. `kompoz dev` runs the app with the same
variables pointing into the store. A package that isn't installed is said, and the system's is used.

**libmpv without HEVC and VVC.** An app whose licensing rules out shipping some codecs (HEVC's and VVC's
patents) says so in its manifest:

```toml
[package.metadata.kompoz]
mpv = { codecs_left_out = ["hevc", "vvc"] }
```

A table for `mpv` means the app ships libmpv, as `mpv = true` does. `codecs_left_out` names codecs as FFmpeg names
them (lowercase letters, digits and `_`); each is left out whole, its decoders and its encoders. The tool takes only
a set it has a package of: today `["hevc", "vvc"]`, in any order. A name no package leaves out, or a set no package
matches exactly, is refused with the sets it offers, before anything is built. With it:

- `kompoz add` installs `libmpv-no-hevc-vvc` instead of `libmpv`, and `kompoz dev` runs the app with it.
- `kompoz package linux` ships `libmpv-no-hevc-vvc` in the .tar.gz, the AppImage and the Flatpak. First it checks
  that the package's libavcodec neither decodes nor encodes either codec: its symbols, and, for the tool's own
  architecture, the library loaded (`avcodec_find_decoder`, `avcodec_find_encoder`, its codecs' ids). Where the
  package isn't installed, packaging stops and says to install it; the system's libmpv, which may have HEVC, is
  never shipped in its place.
- `kompoz licenses` names it as shipped: libmpv's line says `libmpv-no-hevc-vvc, built without hevc, vvc`.
- The .deb, .rpm and AUR package still depend on the system's libmpv (`libmpv2`, `libmpv.so.2`, `mpv`). Its
  codecs are the distribution's, not the app's, and it may include HEVC.
- `kompoz package windows` refuses to ship libmpv: the repository's Windows libmpv is mpv's own build, with every
  codec. Pass `--no-mpv` for a folder without libmpv, or `--mpv` with a build of your own, which is shipped as
  given.

**Other sources.** `--repository <dir>` (or `KOMPOZ_PACKAGES`) installs from a folder instead, which is useful offline
and for testing. `kompoz packages archive` builds an archive and its index entry from a folder.

Downloads use `curl` and are cached by their SHA-256. Nothing is downloaded unless you ask.

## Development

```sh
cargo test                                   # unit tests; the commands' test on a temporary app
KOMPOZR_SOURCE=/path/to/KompozR cargo test   # the tests that need a KompozR checkout use this one
KOMPOZ_NEW_APP_TEST=1 KOMPOZR_SOURCE=… cargo test -p kompoz-tool --test new_app   # builds and runs new apps
```

Without `KOMPOZR_SOURCE`, the tests use a KompozR checkout next to this repository (`../KompozR`), or skip what
needs one.

KompozR's own `cargo xtask new | package | dev | check | preview | web | windows-dist` runs this tool. It finds the
tool in this order:

1. `KOMPOZ_TOOL`
2. `kompoz` on PATH
3. this repository, next to KompozR's checkout or named by `KOMPOZ_TOOL_SOURCE`

KompozR's CI installs it at the revision in its `xtask/kompoz-tool.toml`.

## License

Apache-2.0 ([LICENSE](LICENSE)).
