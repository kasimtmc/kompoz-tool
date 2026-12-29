//! A release's checksums and their signature: `SHA256SUMS` and `SHA256SUMS.sig`, which an app's updater (KompozR's
//! updater library) requires of a release before it installs one of its files.
//!
//! ```text
//! kompoz release sign <dir> [--package <crate> | --manifest-path <Cargo.toml>]
//!     SHA256SUMS written anew over every file of <dir> (not its folders, not its dot files), and signed with
//!     KOMPOZ_SIGNING_KEY; an app whose manifest has `updates.public_key` fails without the key (a workflow whose
//!     packages are made in several jobs runs it in the release job, over the files collected)
//! kompoz release verify <dir> [--public-key <key | file.pub>] [--package <crate> | --manifest-path <Cargo.toml>]
//!     the release checked as the updater checks it: the signature (by --public-key, else the app's
//!     `updates.public_key`, where one is found) over SHA256SUMS's exact bytes first, then every line's file and
//!     digest, and every file of <dir> listed
//! ```
//!
//! `kompoz package` writes SHA256SUMS too, merged into `--out`'s: the lines of the files it made replaced or added,
//! the others kept while their files are there (several runs into one folder make one list), and signs it where
//! KOMPOZ_SIGNING_KEY is set.
//!
//! - **SHA256SUMS**: `sha256sum`'s format, `<64 hex digits>  <name>` a line, sorted by name; at most 1 MiB, a name a
//!   plain file name (no folder, no line break, no backslash: `sha256sum`'s escaped names aren't written), no name
//!   twice.
//! - **SHA256SUMS.sig**: OpenBSD signify's signature of SHA256SUMS's bytes (`signify -V -p <key>.pub -m SHA256SUMS`
//!   checks it), by kompoz-crypto's Ed25519.
//! - **The key**: KOMPOZ_SIGNING_KEY holds signify's secret key, unencrypted (`kompoz keys generate`'s, or
//!   `signify -G -n`'s), as its file's text or its base64 line (a CI secret). Its public half must be the manifest's
//!   `[package.metadata.kompoz.updates] public_key`, the one the app's updater checks with: a key set for an app
//!   whose manifest has none, or another one, is an error (an app would refuse the release, or never check it).
//!   A manifest with a key and no secret here: `kompoz package` writes SHA256SUMS and says that the release would
//!   be refused unsigned; `kompoz release sign` fails.

use kompoz_crypto::signify::{PublicKey, SecretKey, Signature};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The checksums' file.
pub const SUMS: &str = "SHA256SUMS";
/// Its signature's file.
pub const SIGNATURE: &str = "SHA256SUMS.sig";
/// The environment variable that holds the secret key.
pub const SIGNING_KEY_VARIABLE: &str = "KOMPOZ_SIGNING_KEY";
/// The largest SHA256SUMS read (the updater's limit).
pub const SUMS_LIMIT: u64 = 1 << 20;

const USAGE: &str = "usage: kompoz release sign <dir> [--package <crate> | --manifest-path <Cargo.toml>]\n\
                     \x20      kompoz release verify <dir> [--public-key <key | file.pub>] [--package <crate> | \
                     --manifest-path <Cargo.toml>]";

/// A release's checksums: each file's name and its SHA-256 in lowercase hex, sorted by name.
pub type Sums = BTreeMap<String, String>;

/// `kompoz release …` run in `cwd`.
pub fn run(cwd: &Path, args: &[&str]) -> Result<(), String> {
    let (command, rest) = args.split_first().ok_or(USAGE)?;
    let mut dir = None;
    let mut package = None;
    let mut manifest = None;
    let mut public_key = None;
    let mut it = rest.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().map(|v| v.to_string()).ok_or_else(|| format!("{arg}: a value is missing"));
        match arg {
            "--package" | "-p" => package = Some(value()?),
            "--manifest-path" => manifest = Some(PathBuf::from(value()?)),
            "--public-key" if *command == "verify" => public_key = Some(value()?),
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            a if !a.starts_with('-') && dir.is_none() => dir = Some(cwd.join(a)),
            other => return Err(format!("{other}?\n{USAGE}")),
        }
    }
    let dir = dir.ok_or_else(|| format!("which folder?\n{USAGE}"))?;
    match *command {
        "sign" => {
            let (app, table) = crate::project::AppCrate::find_with_table(package.as_deref(), manifest.as_deref(), cwd)?;
            let key = table.updates.as_ref().and_then(|u| u.public_key.as_deref());
            let secret = signing_key(key, signing_key_from_env()?, true)?;
            let files = files_of(&dir)?;
            if files.is_empty() {
                return Err(format!("{}: no files to sign", dir.display()));
            }
            let written = write_sums(&dir, &files, false, secret.as_ref(), &app.package)?;
            for path in &written {
                println!("release: {}", path.display());
            }
            println!("release: {} files in {SUMS}{}", files.len(), if secret.is_some() { ", signed" } else { "" });
            Ok(())
        }
        "verify" => {
            let key = match public_key {
                Some(text) => Some(public_key_of(cwd, &text)?),
                None => {
                    let given = package.is_some() || manifest.is_some();
                    let found = if given || cwd.join("Cargo.toml").is_file() {
                        match crate::project::AppCrate::find_with_table(package.as_deref(), manifest.as_deref(), cwd) {
                            Ok(found) => Some(found),
                            Err(e) if given => return Err(e),
                            Err(_) => None,
                        }
                    } else {
                        None
                    };
                    let key = found
                        .as_ref()
                        .and_then(|(app, table)| Some((app, table.updates.as_ref()?.public_key.as_deref()?)));
                    match key {
                        Some((app, key)) => {
                            println!("release: checked with {}'s updates.public_key", app.package);
                            Some(PublicKey::parse(key).map_err(|e| format!("updates.public_key: {e}"))?)
                        }
                        None => None,
                    }
                }
            };
            let verified = verify(&dir, key.as_ref())?;
            println!("release: {}: {verified}", dir.display());
            Ok(())
        }
        other => Err(format!("{other}?\n{USAGE}")),
    }
}

/// A public key given on the command line: a file's (signify's `.pub`) where `text` names one, else the key itself
/// (its base64 line, as a manifest's `updates.public_key`).
fn public_key_of(cwd: &Path, text: &str) -> Result<PublicKey, String> {
    let path = cwd.join(text);
    let (what, key) = if !text.starts_with("RW") && path.is_file() {
        (path.display().to_string(), std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
    } else {
        ("--public-key".to_string(), text.to_string())
    };
    PublicKey::parse(&key).map_err(|e| format!("{what}: {e}"))
}

/// The secret key in [`SIGNING_KEY_VARIABLE`], where it is set (not empty).
pub fn signing_key_from_env() -> Result<Option<SecretKey>, String> {
    match std::env::var(SIGNING_KEY_VARIABLE) {
        Ok(text) if !text.trim().is_empty() => {
            // (its text is a secret: never in an error)
            SecretKey::parse(&text).map(Some).map_err(|e| format!("{SIGNING_KEY_VARIABLE}: {e}"))
        }
        Ok(_) | Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{SIGNING_KEY_VARIABLE}: not text")),
    }
}

/// The key a release is signed with: `secret`, checked against the manifest's `public_key` (its public half must be
/// it). A manifest with a key and no secret: an error where `required` (`kompoz release sign`), else said and none
/// (`kompoz package`: SHA256SUMS unsigned). A secret for an app whose manifest has no key: an error (its updater
/// would never check the signature).
pub fn signing_key(
    public_key: Option<&str>,
    secret: Option<SecretKey>,
    required: bool,
) -> Result<Option<SecretKey>, String> {
    match (public_key, secret) {
        (Some(key), Some(secret)) => {
            let manifest = PublicKey::parse(key).map_err(|e| format!("updates.public_key: {e}"))?;
            let own = secret.public_key();
            if own != manifest {
                return Err(format!(
                    "{SIGNING_KEY_VARIABLE}'s public half is {}, not the manifest's updates.public_key {}: the app's \
                     updater would refuse the release",
                    own.to_base64(),
                    manifest.to_base64()
                ));
            }
            Ok(Some(secret))
        }
        (None, Some(secret)) => Err(format!(
            "{SIGNING_KEY_VARIABLE} is set, but the manifest has no [package.metadata.kompoz.updates] public_key: the \
             app's updater would never check the signature (add public_key = \"{}\", or unset {SIGNING_KEY_VARIABLE})",
            secret.public_key().to_base64()
        )),
        (Some(_), None) if required => Err(format!(
            "the manifest's updates.public_key asks for a signed SHA256SUMS: {SIGNING_KEY_VARIABLE} isn't set (the \
             secret key: `kompoz keys generate`'s file's text)"
        )),
        (Some(_), None) => {
            println!(
                "package: warning: {SIGNING_KEY_VARIABLE} isn't set: {SUMS} isn't signed, and the app's updater \
                 refuses a release without its signature (the manifest's updates.public_key); sign it with \
                 `kompoz release sign <dir>`"
            );
            Ok(None)
        }
        (None, None) => Ok(None),
    }
}

/// The files of `dir` a release has: its regular files but SHA256SUMS, its signature and dot files (an editor's, a
/// system's), sorted; its folders left out.
pub fn files_of(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == SUMS || name == SIGNATURE || name.starts_with('.') || !entry.path().is_file() {
            continue;
        }
        files.push(entry.path());
    }
    files.sort();
    Ok(files)
}

/// A name SHA256SUMS can hold: a plain file name, written as it is.
fn check_name(name: &str) -> Result<(), String> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\n', '\r', '\0'])
        || name.starts_with(char::is_whitespace);
    if bad { Err(format!("{name:?}: not a file name {SUMS} lists")) } else { Ok(()) }
}

/// SHA256SUMS's text read: `<64 hex digits> <' ' or '*'><name>` a line (`sha256sum`'s text and binary forms), every
/// line ending in a line break, no name twice.
pub fn parse_sums(text: &str) -> Result<Sums, String> {
    let mut sums = Sums::new();
    let body = text.strip_suffix('\n').ok_or_else(|| {
        if text.is_empty() { format!("{SUMS} is empty") } else { format!("{SUMS}: its last line has no line break") }
    })?;
    for (number, line) in body.split('\n').enumerate() {
        let at = |why: &str| format!("{SUMS} line {}: {why}", number + 1);
        let (hex, rest) = line.split_at_checked(64).ok_or_else(|| at("not `<SHA-256> <name>`"))?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(at("its SHA-256 isn't 64 hex digits"));
        }
        let name = rest
            .strip_prefix("  ")
            .or_else(|| rest.strip_prefix(" *"))
            .ok_or_else(|| at("no two spaces (or ` *`) between the SHA-256 and the name"))?;
        check_name(name).map_err(|e| at(&e))?;
        if sums.insert(name.to_string(), hex.to_ascii_lowercase()).is_some() {
            return Err(at(&format!("{name} is listed twice")));
        }
    }
    Ok(sums)
}

/// SHA256SUMS's text of `sums`: `sha256sum`'s, sorted by name.
pub fn format_sums(sums: &Sums) -> String {
    sums.iter().map(|(name, hex)| format!("{hex}  {name}\n")).collect()
}

/// The SHA-256 of the file at `path` in lowercase hex, read as it streams.
pub fn file_sha256(path: &Path) -> Result<String, String> {
    use std::io::Read;
    let what = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::File::open(path).map_err(what)?;
    let mut hash = kompoz_crypto::sha256::Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buffer).map_err(what)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hash.digest().iter().map(|b| format!("{b:02x}")).collect())
}

/// SHA256SUMS written in `dir` with the lines of `files` (files of `dir`), and its signature by `key`: merged into
/// the one there (`merge`: its other lines kept while their files are there) or anew. Without a key an earlier
/// signature is removed (it is of another SHA256SUMS). `package`: the signature's comment names its key
/// (`verify with <package>.pub`, signify's way). The paths written.
pub fn write_sums(
    dir: &Path,
    files: &[PathBuf],
    merge: bool,
    key: Option<&SecretKey>,
    package: &str,
) -> Result<Vec<PathBuf>, String> {
    let sums_path = dir.join(SUMS);
    let mut sums = Sums::new();
    if merge && sums_path.is_file() {
        let text = read_sums(&sums_path)?;
        let earlier =
            parse_sums(&text).map_err(|e| format!("{e} (in {}: remove it to begin a new one)", dir.display()))?;
        sums.extend(earlier.into_iter().filter(|(name, _)| dir.join(name).is_file()));
    }
    for file in files {
        let name = file.file_name().and_then(|n| n.to_str()).ok_or_else(|| format!("{}: no name", file.display()))?;
        check_name(name)?;
        if file.parent() != Some(dir) {
            return Err(format!("{}: not a file of {}", file.display(), dir.display()));
        }
        sums.insert(name.to_string(), file_sha256(file)?);
    }
    let text = format_sums(&sums);
    write_atomically(&sums_path, text.as_bytes())?;
    let mut written = vec![sums_path];
    let signature_path = dir.join(SIGNATURE);
    match key {
        Some(key) => {
            let signature = key.sign(text.as_bytes());
            // (checked as the updater checks it, before it is shipped)
            key.public_key().verify(text.as_bytes(), &signature).map_err(|e| format!("{SIGNATURE}: {e}"))?;
            let file = signature.to_file(&format!("verify with {package}.pub")).map_err(|e| e.to_string())?;
            write_atomically(&signature_path, file.as_bytes())?;
            written.push(signature_path);
        }
        None if signature_path.exists() => {
            std::fs::remove_file(&signature_path).map_err(|e| format!("{}: {e}", signature_path.display()))?;
            println!("release: {}: removed (it signed an earlier {SUMS})", signature_path.display());
        }
        None => {}
    }
    Ok(written)
}

fn read_sums(path: &Path) -> Result<String, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > SUMS_LIMIT {
        return Err(format!("{}: over 1 MiB ({size} bytes), which an updater doesn't read", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    String::from_utf8(bytes).map_err(|_| format!("{}: not UTF-8", path.display()))
}

/// `bytes` written into `path` through a file beside it renamed over it.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let partial = path.with_file_name(format!(".{name}.part"));
    std::fs::write(&partial, bytes).map_err(|e| format!("{}: {e}", partial.display()))?;
    std::fs::rename(&partial, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// What [`verify`] found right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    /// The files SHA256SUMS lists, each checked.
    pub files: usize,
    /// The key number (hex) of the key its signature was checked with; none where none was given.
    pub signed_by: Option<String>,
    /// Whether a signature is there that wasn't checked (no key given).
    pub unchecked_signature: bool,
}

impl std::fmt::Display for Verified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} files, each its line of {SUMS}", self.files)?;
        match (&self.signed_by, self.unchecked_signature) {
            (Some(number), _) => write!(f, "; signed by the key {number}"),
            (None, true) => write!(f, "; its signature not checked (no public key: --public-key)"),
            (None, false) => write!(f, "; not signed (no public key asked for one)"),
        }
    }
}

/// The release in `dir` checked as an app's updater checks it: with `key`, SHA256SUMS.sig there and made by it
/// over SHA256SUMS's exact bytes, before SHA256SUMS is read; SHA256SUMS there, at most 1 MiB, of well-formed lines;
/// every line's file there with its digest; every file of `dir` ([`files_of`]) listed. Every problem found is said.
pub fn verify(dir: &Path, key: Option<&PublicKey>) -> Result<Verified, String> {
    let sums_path = dir.join(SUMS);
    if !sums_path.is_file() {
        return Err(format!("{}: no {SUMS}: an updater refuses the release", dir.display()));
    }
    let text = read_sums(&sums_path)?;
    let signature_path = dir.join(SIGNATURE);
    let hex = |n: &[u8]| n.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let signed_by = match key {
        Some(key) => {
            let signature = std::fs::read_to_string(&signature_path).map_err(|e| {
                format!("{}: {e}: an updater with this key refuses the release unsigned", signature_path.display())
            })?;
            let signature = Signature::parse(&signature).map_err(|e| format!("{}: {e}", signature_path.display()))?;
            key.verify(text.as_bytes(), &signature)
                .map_err(|e| format!("{}: {e}: the release would be refused", signature_path.display()))?;
            Some(hex(&key.key_number))
        }
        None => None,
    };
    let sums = parse_sums(&text)?;
    let mut problems = Vec::new();
    for (name, want) in &sums {
        let path = dir.join(name);
        if !path.is_file() {
            problems.push(format!("{name}: listed in {SUMS}, not in {}", dir.display()));
            continue;
        }
        let got = file_sha256(&path)?;
        if &got != want {
            problems.push(format!("{name}: its SHA-256 is {got}, {SUMS} says {want}"));
        }
    }
    for file in files_of(dir)? {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !sums.contains_key(&name) {
            problems.push(format!("{name}: not in {SUMS}: an updater refuses to install it"));
        }
    }
    if !problems.is_empty() {
        return Err(format!("{}:\n  {}", dir.display(), problems.join("\n  ")));
    }
    Ok(Verified { files: sums.len(), signed_by, unchecked_signature: key.is_none() && signature_path.exists() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed key of the tests'.
    fn secret(seed: u8) -> SecretKey {
        SecretKey::from_signing_key([seed; 8], kompoz_crypto::ed25519::SigningKey::from_seed(&[seed; 32]))
    }

    fn folder(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(format!("kompoz-release-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn sums_are_read_in_sha256sums_forms() {
        let text = format!("{ABC}  b.tar.gz\n{} *a.zip\n", ABC.to_uppercase());
        let sums = parse_sums(&text).unwrap();
        assert_eq!(sums.keys().collect::<Vec<_>>(), ["a.zip", "b.tar.gz"]);
        assert!(sums.values().all(|v| v == ABC));
        assert_eq!(format_sums(&sums), format!("{ABC}  a.zip\n{ABC}  b.tar.gz\n"));
        for (bad, why) in [
            ("", "empty"),
            (&format!("{ABC}  a"), "no line break"),
            (&format!("{ABC}  a\n{ABC}  a\n"), "twice"),
            (&format!("{ABC} a\n"), "two spaces"),
            (&format!("{}  a\n", &ABC[1..]), "hex"),
            (&format!("{}g  a\n", &ABC[1..]), "hex"),
            (&format!("{ABC}  dir/a\n"), "file name"),
            (&format!("{ABC}  ..\n"), "file name"),
            (&format!("\\{ABC}  a\\\\b\n"), "hex"),
            (&format!("{ABC}  a\n\n"), "not `<SHA-256> <name>`"),
            (&format!("{ABC}  a\r\n"), "file name"),
        ] {
            let e = parse_sums(bad).unwrap_err();
            assert!(e.contains(why), "{bad:?}: {e}");
        }
    }

    /// SHA256SUMS merged: a run's files replaced or added, the others kept while their files are there, sorted;
    /// a signature that would sign an earlier list removed.
    #[test]
    fn package_runs_merge_into_one_list() {
        let dir = folder("merge");
        std::fs::write(dir.join("b-linux.tar.gz"), "abc").unwrap();
        std::fs::write(dir.join("gone.zip"), "x").unwrap();
        let written = write_sums(&dir, &[dir.join("b-linux.tar.gz"), dir.join("gone.zip")], true, None, "b").unwrap();
        assert_eq!(written, [dir.join(SUMS)]);
        std::fs::remove_file(dir.join("gone.zip")).unwrap();
        std::fs::write(dir.join("a-windows.zip"), "abc").unwrap();
        std::fs::write(dir.join(SIGNATURE), "stale").unwrap();
        write_sums(&dir, &[dir.join("a-windows.zip")], true, None, "b").unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(SUMS)).unwrap(),
            format!("{ABC}  a-windows.zip\n{ABC}  b-linux.tar.gz\n")
        );
        assert!(!dir.join(SIGNATURE).exists());
        // (anew: the given files only)
        write_sums(&dir, &[dir.join("a-windows.zip")], false, None, "b").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(SUMS)).unwrap(), format!("{ABC}  a-windows.zip\n"));
        // (a damaged list isn't merged into)
        std::fs::write(dir.join(SUMS), "nonsense\n").unwrap();
        assert!(write_sums(&dir, &[dir.join("a-windows.zip")], true, None, "b").unwrap_err().contains("remove it"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Signed, then verified as the updater does: by its key over the exact bytes, every file's digest, every file
    /// listed; each kind of damage refused.
    #[test]
    fn a_signed_release_verifies_and_damage_is_refused() {
        let dir = folder("verify");
        std::fs::write(dir.join("app-0.1.0-linux-x86_64.tar.gz"), "abc").unwrap();
        std::fs::write(dir.join("app-0.1.0-windows-x86_64.zip"), "zip").unwrap();
        std::fs::write(dir.join(".hidden"), "not a release's").unwrap();
        std::fs::create_dir_all(dir.join("app-aur")).unwrap();
        let key = secret(3);
        let files = files_of(&dir).unwrap();
        assert_eq!(files.len(), 2);
        let written = write_sums(&dir, &files, false, Some(&key), "app").unwrap();
        assert_eq!(written, [dir.join(SUMS), dir.join(SIGNATURE)]);
        let public = key.public_key();
        let ok = verify(&dir, Some(&public)).unwrap();
        assert_eq!(ok, Verified { files: 2, signed_by: Some("0303030303030303".into()), unchecked_signature: false });
        assert!(verify(&dir, None).unwrap().unchecked_signature);
        // (signify's own form: its comment, the base64 line; kompoz-crypto reads it back)
        let sig = std::fs::read_to_string(dir.join(SIGNATURE)).unwrap();
        assert!(sig.starts_with("untrusted comment: verify with app.pub\nRW"), "{sig}");
        let sums = std::fs::read(dir.join(SUMS)).unwrap();
        public.verify(&sums, &Signature::parse(&sig).unwrap()).unwrap();
        // Another key's.
        let other = secret(4).public_key();
        assert!(verify(&dir, Some(&other)).unwrap_err().contains("another key"));
        // A changed list (the signature over the exact bytes).
        let mut changed = sums.clone();
        changed.extend_from_slice(format!("{ABC}  more.zip\n").as_bytes());
        std::fs::write(dir.join(SUMS), &changed).unwrap();
        assert!(verify(&dir, Some(&public)).unwrap_err().contains(SIGNATURE));
        std::fs::write(dir.join(SUMS), &sums).unwrap();
        // A damaged file, a missing one, an unlisted one: each said.
        std::fs::write(dir.join("app-0.1.0-windows-x86_64.zip"), "zap").unwrap();
        std::fs::remove_file(dir.join("app-0.1.0-linux-x86_64.tar.gz")).unwrap();
        std::fs::write(dir.join("extra.deb"), "deb").unwrap();
        let e = verify(&dir, Some(&public)).unwrap_err();
        assert!(e.contains("windows-x86_64.zip: its SHA-256 is"), "{e}");
        assert!(e.contains("linux-x86_64.tar.gz: listed in SHA256SUMS, not in"), "{e}");
        assert!(e.contains("extra.deb: not in SHA256SUMS"), "{e}");
        // No signature where a key asks for one; no list at all.
        std::fs::remove_file(dir.join(SIGNATURE)).unwrap();
        assert!(verify(&dir, Some(&public)).unwrap_err().contains("unsigned"));
        std::fs::remove_file(dir.join(SUMS)).unwrap();
        assert!(verify(&dir, None).unwrap_err().contains("no SHA256SUMS"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_signing_key_must_be_the_manifests() {
        let key = secret(5);
        let public = key.public_key().to_base64();
        assert!(signing_key(Some(&public), Some(key.clone()), true).unwrap().is_some());
        let other = secret(6).public_key().to_base64();
        assert!(signing_key(Some(&other), Some(key.clone()), false).unwrap_err().contains("not the manifest's"));
        let e = signing_key(None, Some(key.clone()), false).unwrap_err();
        assert!(e.contains(&format!("public_key = \"{public}\"")), "{e}");
        assert!(signing_key(Some(&public), None, true).unwrap_err().contains("isn't set"));
        assert!(signing_key(Some(&public), None, false).unwrap().is_none());
        assert!(signing_key(None, None, true).unwrap().is_none());
    }

    /// The command line: a key given as its line or as a `.pub` file, a folder signed anew.
    #[test]
    fn public_keys_are_given_as_lines_or_files() {
        let dir = folder("keys");
        let public = secret(7).public_key();
        std::fs::write(dir.join("app.pub"), public.to_file("signify public key").unwrap()).unwrap();
        assert_eq!(public_key_of(&dir, "app.pub").unwrap(), public);
        assert_eq!(public_key_of(&dir, &public.to_base64()).unwrap(), public);
        assert!(public_key_of(&dir, "nothing.pub").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
