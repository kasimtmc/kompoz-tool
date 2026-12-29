//! `kompoz keys generate <file>`: a key pair a release's SHA256SUMS is signed with (release.rs), in OpenBSD signify's
//! format, unencrypted (as `signify -G -n` makes it: CI keeps it in a secret).
//!
//! - `<file>` (`release.sec`, say): the secret key, created anew (an existing file is never overwritten) with mode
//!   0600 on Unix. Its text is what `KOMPOZ_SIGNING_KEY` holds (a CI secret); it never goes into a repository.
//! - `<file>` with `.pub` for `.sec` (or `.pub` added): the public key, signify's file (`signify -V -p` checks a
//!   release with it).
//! - The public key's line printed for the app's manifest, `[package.metadata.kompoz.updates] public_key`: the one
//!   its updater checks releases with.

use kompoz_crypto::signify::SecretKey;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: kompoz keys generate <secret key file>   (the public key beside it, as <name>.pub)";

/// `kompoz keys …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    match args {
        ["generate", file] if !file.starts_with('-') => {
            let (secret, public, key) = generate(&cwd.join(file))?;
            println!(
                "keys: the secret key: {} (keep it out of the repository: CI takes its text as the",
                secret.display()
            );
            println!("keys:     {} secret)", crate::release::SIGNING_KEY_VARIABLE);
            println!("keys: the public key: {}", public.display());
            println!("keys: the app's manifest checks releases with it:\n");
            println!("[package.metadata.kompoz.updates]\npublic_key = \"{key}\"");
            Ok(())
        }
        ["--help" | "-h"] | ["generate", "--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

/// The public key's file beside the secret's: `.pub` for its `.sec`, else `.pub` added.
pub fn public_file_of(secret: &Path) -> PathBuf {
    match secret.extension() {
        Some(ext) if ext == "sec" => secret.with_extension("pub"),
        _ => {
            let mut name = secret.as_os_str().to_owned();
            name.push(".pub");
            PathBuf::from(name)
        }
    }
}

/// A new key pair written: the secret into `secret` (mode 0600, never over a file there), the public key beside it.
/// The two files and the public key's base64 line.
pub fn generate(secret: &Path) -> Result<(PathBuf, PathBuf, String), String> {
    let public = public_file_of(secret);
    for path in [secret, public.as_path()] {
        if path.exists() {
            return Err(format!("{}: there already (not overwritten)", path.display()));
        }
    }
    let key = SecretKey::generate().map_err(|e| format!("the system's randomness: {e}"))?;
    let secret_text = key.to_file("signify secret key").map_err(|e| e.to_string())?;
    let public_key = key.public_key();
    let public_text = public_key.to_file("signify public key").map_err(|e| e.to_string())?;
    write_new(secret, secret_text.as_bytes(), 0o600)?;
    if let Err(e) = write_new(&public, public_text.as_bytes(), 0o644) {
        let _ = std::fs::remove_file(secret);
        return Err(e);
    }
    Ok((secret.to_path_buf(), public, public_key.to_base64()))
}

/// A new file (never one there) with `mode` from its creation on Unix.
fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    use std::io::Write;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(bytes).and_then(|()| file.sync_all()).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kompoz_crypto::signify::PublicKey;

    #[test]
    fn a_key_pair_is_written_and_signs() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (secret, public, line) = generate(&dir.join("release.sec")).unwrap();
        assert_eq!(public, dir.join("release.pub"));
        let key = SecretKey::parse(&std::fs::read_to_string(&secret).unwrap()).unwrap();
        let text = std::fs::read_to_string(&public).unwrap();
        assert!(text.starts_with("untrusted comment: signify public key\nRW"), "{text}");
        let public_key = PublicKey::parse(&text).unwrap();
        assert_eq!((public_key, public_key.to_base64()), (key.public_key(), line.clone()));
        // (the manifest's form of it: the manifest standard takes it)
        kompoz_api_index::manifest::signify_public_key(&line).unwrap();
        public_key.verify(b"SHA256SUMS", &key.sign(b"SHA256SUMS")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&secret).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Never over a file there; a name without `.sec` gets `.pub` added.
        assert!(generate(&secret).unwrap_err().contains("not overwritten"));
        assert_eq!(public_file_of(Path::new("ci-key")), PathBuf::from("ci-key.pub"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
