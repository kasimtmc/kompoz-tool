//! The `kompoz` program's commands on a temporary app (KompozR from the checkout `KOMPOZR_SOURCE` names, else
//! `../KompozR` beside this repository; skipped without one): `new`, then `add` and `remove` of a library with an
//! Android module (its feature in Cargo.toml, its module and permission said), `licenses`, `doctor --json` (the
//! tested set and the compatibility matrix read, where the checkout has them), and the prebuilt packages from a
//! repository on disk (`packages archive`, `install`, `list`, `remove`) into a store of the test's own. Nothing is
//! built (cargo's metadata and tree only) and nothing is downloaded.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn checkout() -> Option<PathBuf> {
    let named = std::env::var_os("KOMPOZR_SOURCE").filter(|v| !v.is_empty()).map(PathBuf::from);
    let beside = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../KompozR");
    named.or(Some(beside)).filter(|d| d.join("crates/core/kompoz/libraries.txt").is_file())
}

fn kompoz(dir: &Path, args: &[&str], store: &Path) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_kompoz"))
        .current_dir(dir)
        .env("CARGO_NET_OFFLINE", "true")
        .env("KOMPOZ_PACKAGES_HOME", store)
        .env_remove("KOMPOZ_PACKAGES")
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("kompoz {args:?}: {e}"));
    assert!(
        output.status.success(),
        "kompoz {args:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn commands_work_on_a_new_app() {
    let Some(checkout) = checkout() else {
        eprintln!("no KompozR checkout (KOMPOZR_SOURCE): skipped");
        return;
    };
    let place = std::env::temp_dir().join(format!("kompoz-commands-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(&place).unwrap();
    let store = place.join("store");
    let framework = format!("path:{}", checkout.display());
    let place_text = place.to_string_lossy().into_owned();
    kompoz(&place, &["new", "demo", "--framework", &framework, "--path", &place_text, "--android"], &store);
    let app = place.join("demo");
    for file in ["Cargo.toml", "src/main.rs", "src/app.kr", "android/settings.gradle.kts", "README.md"] {
        assert!(app.join(file).is_file(), "no {file}");
    }

    // add and remove: the feature, the module and its permission
    let added = text(&kompoz(&app, &["add", "camera", "--no-fetch", "--json"], &store));
    let manifest = std::fs::read_to_string(app.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("\"camera\""), "{manifest}");
    assert!(added.contains("\"applied\":true") && added.contains(":kompoz-camera"), "{added}");
    assert!(added.contains("android.permission.CAMERA"), "{added}");
    // (a checkout with KompozR's tested set: the library's name is the set's, never its `part`)
    let tested = checkout.join("crates/core/kompoz/kompoz-set.txt").is_file();
    if tested {
        assert!(added.contains("\"part\":\"library\",\"library\":\"camera\""), "{added}");
    }
    let again = text(&kompoz(&app, &["add", "camera", "--no-fetch"], &store));
    assert!(again.contains("already enabled"), "{again}");
    let removed = text(&kompoz(&app, &["remove", "camera", "--json"], &store));
    assert!(removed.contains("\"removeFeatures\":[\"camera\"]") && removed.contains(":kompoz-camera"), "{removed}");
    assert!(!std::fs::read_to_string(app.join("Cargo.toml")).unwrap().contains("\"camera\""));
    let dry = text(&kompoz(&app, &["add", "haptics", "--dry-run"], &store));
    assert!(dry.contains("(would be) added: kompoz's feature `haptics`"), "{dry}");
    assert!(!std::fs::read_to_string(app.join("Cargo.toml")).unwrap().contains("haptics"));

    // licenses: KompozR's own, and the crates'
    let licenses = text(&kompoz(&app, &["licenses", "--json"], &store));
    assert!(licenses.contains("Apache-2.0") && licenses.contains("kompoz-runtime"), "{licenses}");
    let out = place.join("licenses");
    kompoz(&app, &["licenses", "--out", &out.to_string_lossy()], &store);
    assert!(out.join("THIRD-PARTY.txt").is_file() && out.join("licenses.json").is_file());

    // doctor: the toolchain and the app's packages
    let doctor = text(&kompoz(&app, &["doctor", "--json"], &store));
    assert!(doctor.contains("\"area\":\"rust\"") && doctor.contains("\"compat\":{\"cores\":["), "{doctor}");
    assert!(doctor.contains("\"ok\":true"), "{doctor}");
    if tested {
        assert!(doctor.contains("\"matrix\":true") && !doctor.contains("\"set\":null"), "{doctor}");
        assert!(!doctor.contains("\"library\":\"library\"") && !doctor.contains("\"library\":\"tool\""), "{doctor}");
    }

    // the prebuilt packages: a repository on disk, a store of the test's
    let target = "x86_64-unknown-linux-gnu";
    let src = place.join("libmpv-src");
    std::fs::create_dir_all(src.join("lib")).unwrap();
    std::fs::create_dir_all(src.join("share/licenses/libmpv")).unwrap();
    std::fs::write(src.join("lib/libmpv.so.2"), "mpv").unwrap();
    std::fs::write(src.join("share/licenses/libmpv/COPYING"), "GPL").unwrap();
    let repo = place.join("repo");
    let archive = text(&kompoz(
        &place,
        &[
            "packages",
            "archive",
            &src.to_string_lossy(),
            "--name",
            "libmpv",
            "--version",
            "0.40.0",
            "--license",
            "GPL-2.0-or-later",
            "--target",
            target,
            "--out",
            &repo.to_string_lossy(),
        ],
        &store,
    ));
    let index = format!(
        r#"{{"format":1,"packages":[{{"name":"libmpv","version":"0.40.0","revision":1,"license":"GPL-2.0-or-later","libraries":["mpv"],"depends":[],"archives":[{}]}}]}}"#,
        archive.trim()
    );
    std::fs::write(repo.join("index.json"), index).unwrap();
    let repo_text = repo.to_string_lossy().into_owned();
    let installed = text(&kompoz(
        &place,
        &["packages", "install", "libmpv", "--target", target, "--repository", &repo_text, "--yes"],
        &store,
    ));
    assert!(installed.contains("installed libmpv 0.40.0-1"), "{installed}");
    assert_eq!(std::fs::read_to_string(store.join(target).join("libmpv/lib/libmpv.so.2")).unwrap(), "mpv");
    let list = text(&kompoz(
        &place,
        &["packages", "list", "--available", "--target", target, "--repository", &repo_text],
        &store,
    ));
    assert!(list.contains("libmpv 0.40.0-1 (GPL-2.0-or-later)") && list.contains("* libmpv"), "{list}");
    let gone = text(&kompoz(&place, &["packages", "remove", "libmpv", "--target", target], &store));
    assert!(gone.contains("removed libmpv") && !store.join(target).join("libmpv").exists(), "{gone}");
    let _ = std::fs::remove_dir_all(&place);
}
