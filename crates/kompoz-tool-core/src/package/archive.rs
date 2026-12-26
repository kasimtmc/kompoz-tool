//! The packages' archives, written here rather than by the system's `tar` and `zip`: the same bytes on every host
//! (Windows has no `zip`, macOS's `tar` is bsdtar, Linux's GNU tar), the entries in a fixed order with one time
//! (`SOURCE_DATE_EPOCH` where it is set, as reproducible builds set it), the Unix modes kept (a program stays
//! executable, a symbolic link a link). Deflate is miniz_oxide's (as the jars are read).
//!
//! - `.tar.gz`: POSIX ustar entries (a path over 100 bytes split into its prefix field; one that can't be split
//!   with GNU's `././@LongLink` record before it, which GNU tar and bsdtar read), gzip around them (RFC 1952).
//! - `.zip`: deflated entries (stored where deflating doesn't help), made by "Unix" with each mode in the external
//!   attributes (Info-ZIP's and bsdtar's way), so `unzip` restores them.

use std::path::{Path, PathBuf};

/// An entry of an archive: its path in it (`/`-separated, relative) and what it is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub path: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    Dir,
    /// A file: its Unix mode (0o755 for a program) and where its bytes are.
    File {
        mode: u32,
        source: PathBuf,
    },
    /// A file's bytes given here (the tests' entries).
    #[cfg_attr(not(test), allow(dead_code))]
    Bytes {
        mode: u32,
        data: Vec<u8>,
    },
    Symlink(String),
}

/// The entries of the tree at `dir` under `prefix` (`name/`, or empty): its folders, files and links, sorted by
/// path (a folder before what is in it).
pub(crate) fn entries_of(dir: &Path, prefix: &str) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    if !prefix.is_empty() {
        entries.push(Entry { path: prefix.trim_end_matches('/').to_string(), kind: Kind::Dir });
    }
    walk(dir, prefix.trim_end_matches('/'), &mut entries)?;
    Ok(entries)
}

fn walk(dir: &Path, prefix: &str, entries: &mut Vec<Entry>) -> Result<(), String> {
    let mut children: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    children.sort();
    for (name, path) in children {
        let at = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            entries.push(Entry { path: at, kind: Kind::Symlink(target.to_string_lossy().replace('\\', "/")) });
        } else if meta.is_dir() {
            entries.push(Entry { path: at.clone(), kind: Kind::Dir });
            walk(&path, &at, entries)?;
        } else {
            entries.push(Entry { path: at, kind: Kind::File { mode: mode_of(&meta, &path), source: path } });
        }
    }
    Ok(())
}

/// A file's Unix mode: its own on Unix; elsewhere 0o755 for what runs (a program, a script), else 0o644.
fn mode_of(meta: &std::fs::Metadata, path: &Path) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = path;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if matches!(ext.as_str(), "exe" | "dll" | "sh" | "appimage") { 0o755 } else { 0o644 }
    }
}

/// The time the entries carry: `SOURCE_DATE_EPOCH` (seconds) where it is set, else now.
pub(crate) fn mtime() -> u64 {
    std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|s| s.trim().parse().ok()).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    })
}

fn data_of(kind: &Kind) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    match kind {
        Kind::File { source, .. } => {
            std::fs::read(source).map(Into::into).map_err(|e| format!("{}: {e}", source.display()))
        }
        Kind::Bytes { data, .. } => Ok(data.as_slice().into()),
        Kind::Symlink(target) => Ok(target.as_bytes().into()),
        Kind::Dir => Ok((&[][..]).into()),
    }
}

// ---- tar ---------------------------------------------------------------------------------------------------------

/// A field of a header: `value` in octal, `len - 1` digits and a NUL.
fn octal(field: &mut [u8], value: u64) {
    let digits = field.len() - 1;
    let text = format!("{value:0digits$o}");
    field[..digits].copy_from_slice(&text.as_bytes()[text.len() - digits..]);
    field[digits] = 0;
}

/// A ustar header (512 bytes).
fn tar_header(name: &[u8], prefix: &[u8], mode: u32, size: u64, mtime: u64, flag: u8, link: &[u8]) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name);
    octal(&mut h[100..108], u64::from(mode));
    octal(&mut h[108..116], 0);
    octal(&mut h[116..124], 0);
    octal(&mut h[124..136], size);
    octal(&mut h[136..148], mtime);
    h[156] = flag;
    h[157..157 + link.len()].copy_from_slice(link);
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[265..269].copy_from_slice(b"root");
    h[297..301].copy_from_slice(b"root");
    h[345..345 + prefix.len()].copy_from_slice(prefix);
    // (the checksum: the header's bytes summed with its own field as spaces)
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|&b| u32::from(b)).sum();
    let text = format!("{sum:06o}\0 ");
    h[148..156].copy_from_slice(text.as_bytes());
    h
}

/// `path` as ustar's name and prefix fields, where it fits them.
fn split_path(path: &str) -> Option<(&str, &str)> {
    if path.len() <= 100 {
        return Some((path, ""));
    }
    // (the prefix: up to 155 bytes, ending before a `/`; the name the rest, up to 100)
    path.char_indices()
        .filter(|&(i, c)| c == '/' && i <= 155 && path.len() - i - 1 <= 100 && i > 0)
        .map(|(i, _)| (&path[i + 1..], &path[..i]))
        .next()
}

fn pad(out: &mut Vec<u8>) {
    let rest = out.len() % 512;
    if rest != 0 {
        out.resize(out.len() + 512 - rest, 0);
    }
}

/// The entries as a tar archive (uncompressed).
pub(crate) fn tar(entries: &[Entry]) -> Result<Vec<u8>, String> {
    let time = mtime();
    let mut out = Vec::new();
    for entry in entries {
        let path = if entry.kind == Kind::Dir { format!("{}/", entry.path) } else { entry.path.clone() };
        let (mode, flag, size, link) = match &entry.kind {
            Kind::Dir => (0o755, b'5', 0, String::new()),
            Kind::File { mode, source } => {
                let len = std::fs::metadata(source).map_err(|e| format!("{}: {e}", source.display()))?.len();
                (*mode, b'0', len, String::new())
            }
            Kind::Bytes { mode, data } => (*mode, b'0', data.len() as u64, String::new()),
            Kind::Symlink(target) => (0o777, b'2', 0, target.clone()),
        };
        if link.len() > 100 {
            return Err(format!("{}: a link's target over 100 bytes ({link})", entry.path));
        }
        let (name, prefix) = match split_path(&path) {
            Some(fields) => fields,
            None => {
                // (GNU's long name: a record of its own holding the path, then the header with it cut)
                let mut long = path.as_bytes().to_vec();
                long.push(0);
                out.extend_from_slice(&tar_header(b"././@LongLink", b"", 0o644, long.len() as u64, time, b'L', b""));
                out.extend_from_slice(&long);
                pad(&mut out);
                (&path[..100], "")
            }
        };
        out.extend_from_slice(&tar_header(name.as_bytes(), prefix.as_bytes(), mode, size, time, flag, link.as_bytes()));
        if flag == b'0' {
            out.extend_from_slice(&data_of(&entry.kind)?);
            pad(&mut out);
        }
    }
    // (the end: two empty records)
    out.resize(out.len() + 1024, 0);
    Ok(out)
}

/// `data` gzipped (one member, no name, the entries' time).
pub(crate) fn gzip(data: &[u8]) -> Vec<u8> {
    gzip_at(data, mtime())
}

/// `data` gzipped (one member, no name), its time `time` (0: none, as `gzip -n` writes a file in a package).
pub(crate) fn gzip_at(data: &[u8], time: u64) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0];
    out.extend_from_slice(&(time as u32).to_le_bytes());
    // (the best compression; made on Unix)
    out.extend_from_slice(&[2, 3]);
    out.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(data, 9));
    out.extend_from_slice(&kompoz_api_index::png::crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

/// The tree at `dir` as `<out>` (`.tar.gz`), its entries under `prefix`.
pub(crate) fn write_tar_gz(dir: &Path, prefix: &str, out: &Path) -> Result<(), String> {
    let tar = tar(&entries_of(dir, prefix)?)?;
    std::fs::write(out, gzip(&tar)).map_err(|e| format!("{}: {e}", out.display()))
}

// ---- zip ---------------------------------------------------------------------------------------------------------

/// MS-DOS's date and time of `secs` (UTC), as zip's headers keep them (1980 at the earliest).
fn dos_time(secs: u64) -> (u16, u16) {
    let days = (secs / 86400) as i64;
    let rest = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    if y < 1980 {
        return (0, (1 << 5) | 1);
    }
    let time = ((rest / 3600) << 11) as u16 | (((rest % 3600) / 60) << 5) as u16 | ((rest % 60) / 2) as u16;
    let date = (((y - 1980) as u16) << 9) | ((m as u16) << 5) | d as u16;
    (time, date)
}

/// The civil date (year, month, day) of a day count since 1970-01-01 (Howard Hinnant's algorithm).
pub(crate) fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The entries as a zip archive.
pub(crate) fn zip(entries: &[Entry]) -> Result<Vec<u8>, String> {
    let (time, date) = dos_time(mtime());
    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let name = if entry.kind == Kind::Dir { format!("{}/", entry.path) } else { entry.path.clone() };
        let data = data_of(&entry.kind)?;
        let (unix_mode, dos_attributes) = match &entry.kind {
            Kind::Dir => (0o040_755, 0x10),
            Kind::File { mode, .. } | Kind::Bytes { mode, .. } => (0o100_000 | mode, 0),
            Kind::Symlink(_) => (0o120_777, 0),
        };
        let crc = kompoz_api_index::png::crc32(&data);
        let deflated = if data.is_empty() { Vec::new() } else { miniz_oxide::deflate::compress_to_vec(&data, 9) };
        let (method, stored): (u16, &[u8]) =
            if !data.is_empty() && deflated.len() < data.len() { (8, &deflated) } else { (0, &data) };
        if out.len() > u32::MAX as usize || data.len() > u32::MAX as usize {
            return Err(format!("{}: over 4 GiB (zip64 isn't written)", entry.path));
        }
        let offset = out.len() as u32;
        // (version 2.0 needed; bit 11: the name is UTF-8)
        let common = |v: &mut Vec<u8>| {
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&0x0800u16.to_le_bytes());
            v.extend_from_slice(&method.to_le_bytes());
            v.extend_from_slice(&time.to_le_bytes());
            v.extend_from_slice(&date.to_le_bytes());
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            v.extend_from_slice(&(data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(name.len() as u16).to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(stored);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        // (made by: Unix, 2.0)
        central.extend_from_slice(&((3u16 << 8) | 20).to_le_bytes());
        common(&mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&((unix_mode << 16) | dos_attributes).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let count = u16::try_from(entries.len()).map_err(|_| "over 65535 entries (zip64 isn't written)".to_string())?;
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Ok(out)
}

/// The tree at `dir` as `<out>` (`.zip`), its entries under `prefix`.
pub(crate) fn write_zip(dir: &Path, prefix: &str, out: &Path) -> Result<(), String> {
    let zip = zip(&entries_of(dir, prefix)?)?;
    std::fs::write(out, zip).map_err(|e| format!("{}: {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Entry> {
        let long = format!("app/{}/{}", "d".repeat(80), "f".repeat(60));
        vec![
            Entry { path: "app".into(), kind: Kind::Dir },
            Entry { path: "app/bin".into(), kind: Kind::Dir },
            Entry {
                path: "app/bin/run".into(),
                kind: Kind::Bytes { mode: 0o755, data: b"#!/bin/sh\necho hi\n".to_vec() },
            },
            Entry { path: "app/link".into(), kind: Kind::Symlink("bin/run".into()) },
            Entry { path: long, kind: Kind::Bytes { mode: 0o644, data: vec![7; 3000] } },
            Entry {
                path: format!("app/{}", "x".repeat(170)),
                kind: Kind::Bytes { mode: 0o644, data: b"long".to_vec() },
            },
        ]
    }

    #[test]
    fn civil_dates_are_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_423), (2025, 12, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn long_paths_split_into_ustar_fields() {
        assert_eq!(split_path("a/b"), Some(("a/b", "")));
        let path = format!("{}/{}", "p".repeat(120), "n".repeat(90));
        assert_eq!(split_path(&path), Some((&path[121..], &path[..120])));
        assert_eq!(split_path(&"z".repeat(101)), None);
    }

    #[test]
    fn headers_carry_their_checksum() {
        let h = tar_header(b"a", b"", 0o644, 5, 0, b'0', b"");
        let stored = u32::from_str_radix(std::str::from_utf8(&h[148..154]).unwrap(), 8).unwrap();
        let mut copy = h;
        copy[148..156].copy_from_slice(b"        ");
        assert_eq!(stored, copy.iter().map(|&b| u32::from(b)).sum::<u32>());
    }

    /// The archives read back by the system's own tools, where it has them: what they hold, the modes, the link.
    #[test]
    fn the_systems_tools_read_them() {
        let dir = std::env::temp_dir().join(format!("kompoz-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let entries = sample();
        std::fs::write(dir.join("a.tar.gz"), gzip(&tar(&entries).unwrap())).unwrap();
        std::fs::write(dir.join("a.zip"), zip(&entries).unwrap()).unwrap();
        let tools: [(&str, &[&str], &str); 2] =
            [("tar", &["-xzf", "a.tar.gz", "-C", "t"], "t"), ("unzip", &["-q", "a.zip", "-d", "z"], "z")];
        for (tool, args, out) in tools {
            std::fs::create_dir_all(dir.join(out)).unwrap();
            let Ok(status) = std::process::Command::new(tool).args(args).current_dir(&dir).status() else {
                eprintln!("no {tool}: not checked");
                continue;
            };
            assert!(status.success(), "{tool}");
            let root = dir.join(out).join("app");
            assert_eq!(std::fs::read(root.join("bin/run")).unwrap(), b"#!/bin/sh\necho hi\n");
            assert_eq!(
                std::fs::read(root.join(format!("{}/{}", "d".repeat(80), "f".repeat(60)))).unwrap(),
                vec![7; 3000]
            );
            assert_eq!(std::fs::read(root.join("x".repeat(170))).unwrap(), b"long");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(root.join("bin/run")).unwrap().permissions().mode();
                assert_eq!(mode & 0o111, 0o111, "{tool}: the program isn't executable");
                assert_eq!(std::fs::read_link(root.join("link")).unwrap(), Path::new("bin/run"), "{tool}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
