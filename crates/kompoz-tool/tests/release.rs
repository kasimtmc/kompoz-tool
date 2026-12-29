//! `kompoz keys generate`, `kompoz release sign` and `kompoz release verify` on a release folder of a small crate
//! of the test's own (no KompozR needed: cargo's metadata only, nothing built or downloaded): the key the manifest
//! names signs, another key or none where the manifest asks for one fails, and the signed release verifies by the
//! manifest's key and by the `.pub` file, and no longer once a file changes.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn kompoz(dir: &Path, args: &[&str], key: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kompoz"));
    command.current_dir(dir).env("CARGO_NET_OFFLINE", "true").args(args);
    match key {
        Some(key) => command.env("KOMPOZ_SIGNING_KEY", key),
        None => command.env_remove("KOMPOZ_SIGNING_KEY"),
    };
    command.output().unwrap_or_else(|e| panic!("kompoz {args:?}: {e}"))
}

fn said(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

fn ok(o: Output) -> String {
    assert!(o.status.success(), "{}", said(&o));
    said(&o)
}

fn failed(o: Output) -> String {
    assert!(!o.status.success(), "{}", said(&o));
    said(&o)
}

#[test]
fn a_release_is_signed_and_verified() {
    // (in the target directory: /tmp may be memory)
    let place = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tmp")
        .join(format!("kompoz-release-command-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(place.join("app/src")).unwrap();
    let keys = place.join("keys");

    let generated = ok(kompoz(&place, &["keys", "generate", "keys/release.sec"], None));
    let line = generated
        .lines()
        .find_map(|l| l.strip_prefix("public_key = \"")?.strip_suffix('"'))
        .unwrap_or_else(|| panic!("no public_key line: {generated}"))
        .to_string();
    let secret = std::fs::read_to_string(keys.join("release.sec")).unwrap();
    assert!(secret.starts_with("untrusted comment: signify secret key\n"));
    assert!(failed(kompoz(&place, &["keys", "generate", "keys/release.sec"], None)).contains("not overwritten"));
    let other = ok(kompoz(&place, &["keys", "generate", "keys/other.sec"], None));
    assert!(other.contains("other.pub"));
    let other_secret = std::fs::read_to_string(keys.join("other.sec")).unwrap();

    let app = place.join("app");
    std::fs::write(
        app.join("Cargo.toml"),
        format!(
            "[package]\nname = \"signed-app\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\n\n\
             [package.metadata.kompoz.updates]\ngithub = \"someone/signed-app\"\npublic_key = \"{line}\"\n"
        ),
    )
    .unwrap();
    std::fs::write(app.join("src/main.rs"), "fn main() {}\n").unwrap();
    let dist = app.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("signed-app-0.1.0-linux-x86_64.tar.gz"), "tar").unwrap();
    std::fs::write(dist.join("signed-app-0.1.0-windows-x86_64.zip"), "zip").unwrap();

    // The manifest asks for a signature: none, or another key's, fails.
    assert!(failed(kompoz(&app, &["release", "sign", "dist"], None)).contains("KOMPOZ_SIGNING_KEY isn't set"));
    let wrong = failed(kompoz(&app, &["release", "sign", "dist"], Some(&other_secret)));
    assert!(wrong.contains("not the manifest's updates.public_key"), "{wrong}");
    // Its own key signs (the file's text, or its base64 line alone as a CI secret may hold it).
    let base64_line = secret.lines().nth(1).unwrap();
    ok(kompoz(&app, &["release", "sign", "dist"], Some(base64_line)));
    let signed = ok(kompoz(&app, &["release", "sign", "dist"], Some(&secret)));
    assert!(signed.contains("2 files in SHA256SUMS, signed"), "{signed}");
    let sums = std::fs::read_to_string(dist.join("SHA256SUMS")).unwrap();
    assert_eq!(sums.lines().count(), 2, "{sums}");
    assert!(sums.lines().all(|l| l.len() > 66 && &l[64..66] == "  "), "{sums}");

    // Verified by the manifest's key, by the .pub file, by the line; not by another key.
    let verified = ok(kompoz(&app, &["release", "verify", "dist"], None));
    assert!(verified.contains("signed by the key"), "{verified}");
    let by_file = keys.join("release.pub");
    ok(kompoz(&app, &["release", "verify", "dist", "--public-key", by_file.to_str().unwrap()], None));
    ok(kompoz(&place, &["release", "verify", "app/dist", "--public-key", &line], None));
    let other_pub = keys.join("other.pub");
    let e = failed(kompoz(&app, &["release", "verify", "dist", "--public-key", other_pub.to_str().unwrap()], None));
    assert!(e.contains("another key"), "{e}");
    // A file changed after signing.
    std::fs::write(dist.join("signed-app-0.1.0-windows-x86_64.zip"), "zap").unwrap();
    assert!(failed(kompoz(&app, &["release", "verify", "dist"], None)).contains("its SHA-256 is"));
    let _ = std::fs::remove_dir_all(&place);
}
