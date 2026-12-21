//! Android's toolchain as the tool finds it (the SDK, its build tools, the NDK), and the Gradle project an app is
//! built in: its own (`android/` beside its manifest, what `kompoz new --android` writes), else one the tool makes for
//! it from the same template in its target directory (`<target>/kompoz/android/<package>/`), regenerated each time.

pub mod bigint;
pub mod bridges;
pub mod crypto;
pub mod der;
pub mod dex;
pub mod gradle_free;
pub mod keystore;
pub mod manifest;
pub mod rsa;
pub mod sign;
pub mod zip;

use crate::project::AppCrate;
use std::path::{Path, PathBuf};

/// The NDK KompozR's Android side is built with (the Gradle project's `ndkRelease`).
pub const NDK: &str = "29.0.14206865";
/// The apps' minSdk (cargo-ndk's platform).
pub const MIN_SDK: &str = "29";

/// The Android SDK: `ANDROID_HOME`, else `ANDROID_SDK_ROOT`, else the place Android Studio installs it.
pub fn sdk() -> PathBuf {
    std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_sdk)
}

/// Where Android Studio puts the SDK on this system.
fn default_sdk() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(home.join("AppData/Local")).join("Android/Sdk")
    } else if cfg!(target_os = "macos") {
        home.join("Library/Android/sdk")
    } else {
        home.join("Android/Sdk")
    }
}

/// The NDK of [`NDK`]'s version in the SDK, where it is.
pub fn ndk() -> Option<PathBuf> {
    let dir = sdk().join("ndk").join(NDK);
    dir.is_dir().then_some(dir)
}

/// The newest of the SDK's build tools in `dir` (its `build-tools`: one folder a version, `37.0.0`, `36.1.0`,
/// `35.0.0-rc1`) that has zipalign and apksigner, by their versions' numbers; none if there are none.
pub fn newest_build_tools(dir: &Path) -> Option<PathBuf> {
    let version = |name: &str| -> Option<Vec<u64>> {
        let numbers = name.split('-').next()?;
        numbers.split('.').map(|n| n.parse().ok()).collect()
    };
    let exe = |name: &str| if cfg!(windows) { format!("{name}.bat") } else { name.to_string() };
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((version(e.file_name().to_str()?)?, e.path())))
        .filter(|(_, path)| {
            path.join(exe("apksigner")).is_file()
                && (path.join("zipalign").is_file() || path.join("zipalign.exe").is_file())
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

/// The Gradle project building `app`: its own, else one made for it in its target directory, with whether it is
/// the made one.
pub fn project_for(app: &AppCrate, title: &str, id: &str) -> Result<(PathBuf, bool), String> {
    if let Some(own) = app.own_android_project() {
        return Ok((own, false));
    }
    let place = app.target_dir.join("kompoz/android").join(&app.package);
    crate::new::hosted_android_project(&place, &app.dir, &app.package, title, id)?;
    Ok((place.join("android"), true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_build_tools_with_apksigner_are_found() {
        let dir = std::env::temp_dir().join(format!("kompoz-build-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (version, complete) in [("35.0.0", true), ("36.1.0", true), ("37.0.0-rc1", false), ("9.0.0", true)] {
            let tools = dir.join(version);
            std::fs::create_dir_all(&tools).unwrap();
            if complete {
                let signer = if cfg!(windows) { "apksigner.bat" } else { "apksigner" };
                std::fs::write(tools.join(signer), "").unwrap();
                std::fs::write(tools.join("zipalign"), "").unwrap();
            }
        }
        assert_eq!(newest_build_tools(&dir), Some(dir.join("36.1.0")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(newest_build_tools(&dir), None);
    }
}
