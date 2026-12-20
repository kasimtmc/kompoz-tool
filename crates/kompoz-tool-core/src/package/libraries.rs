//! The shared libraries a Linux package ships with an app or asks the system for: libmpv (kompoz-mpv's player,
//! loaded at run time) shipped in the AppImage and the Flatpak, with the libraries it needs that a desktop doesn't
//! have (`lib/<package>/mpv/`: kompoz-mpv loads it from beside the program, those first, in the order a library's
//! own come before it, kompoz-mpv's `kompoz-mpv-libraries.txt`), and the glibc version a program needs (the deb's
//! `libc6 (>= …)`).
//!
//! What is left to the system, as AppImage's own exclude list does: glibc and the toolchain's runtime, the GPU's
//! drivers and the display's client libraries (GL, EGL, Vulkan, DRM, X11, XCB, Wayland), the sound servers' clients
//! (ALSA, PulseAudio, PipeWire, JACK), fonts (fontconfig, FreeType, HarfBuzz), D-Bus and systemd's: libraries that
//! must be the system's own to talk to it, or that every desktop has.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What kompoz-mpv loads (its `library_names()` on Linux).
pub(crate) const LIBMPV: &str = "libmpv.so.2";
/// The folder beside the program and the list in it (kompoz-mpv's `SHIPPED_FOLDER`, `SHIPPED_LIST`).
pub(crate) const MPV_FOLDER: &str = "mpv";
pub(crate) const MPV_LIST: &str = "kompoz-mpv-libraries.txt";

/// Whether the app ships and needs libmpv: as its manifest says, else whether its program loads it (the name is in
/// the program only where kompoz-mpv's player is: the linker drops what nothing calls).
pub(crate) fn uses_mpv(said: Option<bool>, program: &Path) -> Result<bool, String> {
    if let Some(said) = said {
        return Ok(said);
    }
    let bytes = std::fs::read(program).map_err(|e| format!("{}: {e}", program.display()))?;
    Ok(contains(&bytes, LIBMPV.as_bytes()))
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// The newest glibc version a program asks for (its `GLIBC_2.x` symbol versions), as (2, x).
pub(crate) fn glibc_needed(program: &Path) -> Result<Option<(u32, u32)>, String> {
    let bytes = std::fs::read(program).map_err(|e| format!("{}: {e}", program.display()))?;
    let mut newest = None;
    let marker = b"GLIBC_";
    let mut at = 0;
    while let Some(i) = bytes[at..].windows(marker.len()).position(|w| w == marker) {
        let start = at + i + marker.len();
        let end =
            bytes[start..].iter().position(|b| !(b.is_ascii_digit() || *b == b'.')).map_or(bytes.len(), |n| start + n);
        let text = String::from_utf8_lossy(&bytes[start..end]);
        let mut parts = text.split('.').map(|p| p.parse::<u32>());
        if let (Some(Ok(major)), Some(Ok(minor))) = (parts.next(), parts.next())
            && newest.is_none_or(|n| (major, minor) > n)
        {
            newest = Some((major, minor));
        }
        at = end.max(start);
    }
    Ok(newest)
}

/// Whether a library is the system's to give (module docs).
pub(crate) fn left_to_the_system(soname: &str) -> bool {
    const SYSTEM: &[&str] = &[
        // glibc, the toolchain's runtime
        "ld-linux",
        "libc.so",
        "libm.so",
        "libdl.so",
        "libpthread.so",
        "librt.so",
        "libresolv.so",
        "libutil.so",
        "libanl.so",
        "libnsl.so",
        "libBrokenLocale.so",
        "libmvec.so",
        "libgcc_s.so",
        // the GPU and the display
        "libGL.so",
        "libGLX",
        "libGLdispatch.so",
        "libOpenGL.so",
        "libEGL",
        "libGLES",
        "libgbm.so",
        "libdrm",
        "libvulkan.so",
        "libX",
        "libxcb",
        "libxkbcommon",
        "libxshmfence.so",
        "libwayland-",
        "libva.so",
        "libva-",
        "libvdpau.so",
        // sound servers
        "libasound.so",
        "libpulse",
        "libpipewire",
        "libjack",
        // fonts, D-Bus, systemd, the system's crypto services
        "libfontconfig.so",
        "libfreetype.so",
        "libharfbuzz.so",
        "libexpat.so",
        "libdbus-1.so",
        "libsystemd.so",
        "libudev.so",
        "libcap.so",
        "libgpg-error.so",
        "libcom_err.so",
    ];
    SYSTEM.iter().any(|s| soname.starts_with(s))
}

/// Where the dynamic linker finds a library by name (`ldconfig -p`'s cache for this architecture, else the usual
/// folders).
pub(crate) fn find_library(soname: &str) -> Option<PathBuf> {
    let arch = std::env::consts::ARCH;
    let tag = if arch == "x86_64" { "x86-64" } else { "AArch64" };
    let ldconfig =
        ["/usr/bin/ldconfig", "/sbin/ldconfig", "/usr/sbin/ldconfig"].into_iter().find(|p| Path::new(p).exists());
    if let Some(output) = ldconfig.and_then(|l| Command::new(l).arg("-p").output().ok()) {
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let line = line.trim();
            if let Some((name, rest)) = line.split_once(" (")
                && name == soname
                && rest.contains(tag)
                && let Some((_, path)) = rest.split_once("=> ")
            {
                return Some(PathBuf::from(path.trim()));
            }
        }
    }
    let triple = format!("{arch}-linux-gnu");
    ["/usr/lib64", "/usr/lib", "/lib64", "/lib"]
        .iter()
        .map(PathBuf::from)
        .chain([Path::new("/usr/lib").join(&triple), Path::new("/lib").join(&triple)])
        .map(|d| d.join(soname))
        .find(|p| p.exists())
}

/// A shared library's DT_SONAME and DT_NEEDED (ELF64, little-endian: x86_64's and aarch64's).
pub(crate) fn dynamic(bytes: &[u8]) -> Result<(Option<String>, Vec<String>), String> {
    let u16_at = |o: usize| bytes.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let u64_at = |o: usize| bytes.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    if bytes.get(..4) != Some(b"\x7fELF") || bytes.get(4) != Some(&2) || bytes.get(5) != Some(&1) {
        return Err("not a 64-bit little-endian ELF file".into());
    }
    let bad = || "a broken ELF file".to_string();
    let (phoff, phentsize, phnum) =
        (u64_at(0x20).ok_or_else(bad)? as usize, u16_at(0x36).ok_or_else(bad)?, u16_at(0x38).ok_or_else(bad)?);
    let mut loads = Vec::new();
    let mut dynamic = None;
    for i in 0..phnum {
        let h = phoff + i * phentsize;
        let kind = u32_at(h).ok_or_else(bad)?;
        let (offset, vaddr, filesz) =
            (u64_at(h + 8).ok_or_else(bad)?, u64_at(h + 16).ok_or_else(bad)?, u64_at(h + 32).ok_or_else(bad)?);
        match kind {
            1 => loads.push((vaddr, offset, filesz)),
            2 => dynamic = Some((offset as usize, filesz as usize)),
            _ => {}
        }
    }
    let Some((at, size)) = dynamic else { return Ok((None, Vec::new())) };
    let mut entries = Vec::new();
    let mut strtab = None;
    for i in 0..size / 16 {
        let (tag, value) = (u64_at(at + i * 16).ok_or_else(bad)?, u64_at(at + i * 16 + 8).ok_or_else(bad)?);
        match tag {
            0 => break,
            5 => strtab = Some(value),
            1 | 14 => entries.push((tag, value)),
            _ => {}
        }
    }
    let strtab = strtab.ok_or("no string table")?;
    let base = loads
        .iter()
        .find(|(vaddr, _, filesz)| strtab >= *vaddr && strtab < vaddr + filesz)
        .map(|(vaddr, offset, _)| (strtab - vaddr + offset) as usize)
        .ok_or_else(bad)?;
    let string = |o: u64| -> Result<String, String> {
        let start = base + o as usize;
        let rest = bytes.get(start..).ok_or_else(bad)?;
        let end = rest.iter().position(|b| *b == 0).ok_or_else(bad)?;
        Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
    };
    let mut soname = None;
    let mut needed = Vec::new();
    for (tag, value) in entries {
        if tag == 14 {
            soname = Some(string(value)?);
        } else {
            needed.push(string(value)?);
        }
    }
    Ok((soname, needed))
}

/// `libmpv` and the libraries it needs that are not the system's (each found as the dynamic linker would), copied
/// into `into` under their names, with the list of them in the order to load them (a library's own before it).
/// The list's names.
pub(crate) fn ship_with(libmpv: &Path, into: &Path) -> Result<Vec<String>, String> {
    // (each library's own, found once by name)
    let mut found: BTreeMap<String, (PathBuf, Vec<String>)> = BTreeMap::new();
    let mut waiting = vec![(LIBMPV.to_string(), libmpv.to_path_buf())];
    while let Some((name, path)) = waiting.pop() {
        if found.contains_key(&name) {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let (_, needed) = dynamic(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        // (a library named by its path, not its name — a build without a soname — is loaded from that path, there
        // or nowhere: it can't be shipped, and is said)
        for n in needed.iter().filter(|n| n.contains('/')) {
            println!("package: {name} needs {n} by its path: not shipped (the system's must have it there)");
        }
        let own: Vec<String> = needed.into_iter().filter(|n| !n.contains('/') && !left_to_the_system(n)).collect();
        for n in &own {
            if !found.contains_key(n) {
                let p = find_library(n).ok_or_else(|| format!("{n} (needed by {name}) isn't installed here"))?;
                waiting.push((n.clone(), p));
            }
        }
        found.insert(name, (path, own));
    }
    // (a library after the ones it needs: depth first)
    let mut order = Vec::new();
    fn visit(
        name: &str,
        found: &BTreeMap<String, (PathBuf, Vec<String>)>,
        order: &mut Vec<String>,
        seen: &mut Vec<String>,
    ) {
        if seen.iter().any(|s| s == name) {
            return;
        }
        seen.push(name.to_string());
        for n in &found[name].1 {
            visit(n, found, order, seen);
        }
        order.push(name.to_string());
    }
    visit(LIBMPV, &found, &mut order, &mut Vec::new());
    std::fs::create_dir_all(into).map_err(|e| format!("{}: {e}", into.display()))?;
    for name in &order {
        // (only ever a plain name inside `into`)
        let to = into.join(Path::new(name).file_name().ok_or_else(|| format!("{name}: no file name"))?);
        // (the file itself: links followed)
        std::fs::copy(&found[name].0, &to)
            .map_err(|e| format!("{} → {}: {e}", found[name].0.display(), to.display()))?;
    }
    let listed: Vec<String> = order.iter().filter(|n| *n != LIBMPV).cloned().collect();
    let text = format!(
        "# The libraries shipped with libmpv, in the order kompoz-mpv opens them (each after those it needs).\n{}\n",
        listed.join("\n")
    );
    super::write_file(&into.join(MPV_LIST), text.as_bytes(), 0o644)?;
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_keeps_its_own() {
        for name in
            ["libc.so.6", "libGL.so.1", "libX11.so.6", "libwayland-client.so.0", "libpulse.so.0", "libvulkan.so.1"]
        {
            assert!(left_to_the_system(name), "{name}");
        }
        for name in ["libavcodec.so.61", "libass.so.9", "libmpv.so.2", "libvapoursynth-script.so.0", "libstdc++.so.6"] {
            assert!(!left_to_the_system(name), "{name}");
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_libraries_names_are_read() {
        // (this test's own program: a Linux executable, linked to libc)
        let exe = std::env::current_exe().unwrap();
        let (_, needed) = dynamic(&std::fs::read(&exe).unwrap()).unwrap();
        assert!(needed.iter().any(|n| n.starts_with("libc.so")), "{needed:?}");
        let Some(libc) = find_library("libc.so.6") else { return };
        let (soname, _) = dynamic(&std::fs::read(libc).unwrap()).unwrap();
        assert_eq!(soname.as_deref(), Some("libc.so.6"));
        assert!(glibc_needed(&exe).unwrap().is_some_and(|(major, minor)| major == 2 && minor >= 2));
        assert!(dynamic(b"not elf").is_err());
    }

    #[test]
    fn libmpv_ships_with_what_it_needs() {
        let Some(libmpv) = find_library(LIBMPV) else {
            eprintln!("skipped: no libmpv here");
            return;
        };
        // (not /tmp: a hundred megabytes, where /tmp may be memory; the build's own folder)
        let exe = std::env::current_exe().unwrap();
        let dir = exe.ancestors().nth(2).unwrap().join("tmp").join(format!("kompoz-ship-mpv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let listed = ship_with(&libmpv, &dir).unwrap();
        assert!(dir.join(LIBMPV).is_file());
        assert!(listed.iter().all(|n| dir.join(n).is_file() && !left_to_the_system(n)));
        // (each listed after what it needs of the list)
        for (i, name) in listed.iter().enumerate() {
            let (_, needed) = dynamic(&std::fs::read(dir.join(name)).unwrap()).unwrap();
            for n in needed.iter().filter(|n| listed.contains(n)) {
                assert!(listed.iter().position(|l| l == n).unwrap() < i, "{n} before {name}");
            }
        }
        let text = std::fs::read_to_string(dir.join(MPV_LIST)).unwrap();
        assert_eq!(text.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>(), listed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
