//! What `windows-dist` reads of a Windows binary (a PE file): its machine, the DLLs it imports (directly and
//! delay-loaded) and the types of the resources it has (its manifest, icon, version information).

/// A PE file's facts.
#[derive(Debug, Default, PartialEq)]
pub struct Pe {
    /// The COFF machine (0x8664 x86-64, 0xaa64 ARM64, 0x14c x86).
    pub machine: u16,
    /// The DLLs it imports, as written (their case kept).
    pub imports: Vec<String>,
    /// The resource types at the top of its resource directory (numbered ones: 3 icon, 14 icon group, 16 version,
    /// 24 manifest).
    pub resource_types: Vec<u32>,
}

pub const RT_GROUP_ICON: u32 = 14;
pub const RT_VERSION: u32 = 16;
pub const RT_MANIFEST: u32 = 24;

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| "cut short".to_string())
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or_else(|| "cut short".to_string())
}

/// A section: its RVA, size in memory, file offset and size in the file.
struct Section {
    rva: u32,
    size: u32,
    offset: u32,
    raw: u32,
}

/// Reads `bytes` as a PE file.
pub fn parse(bytes: &[u8]) -> Result<Pe, String> {
    if bytes.get(..2) != Some(b"MZ") {
        return Err("not a Windows binary (no MZ)".into());
    }
    let pe = u32_at(bytes, 0x3c)? as usize;
    if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("not a PE file".into());
    }
    let coff = pe + 4;
    let machine = u16_at(bytes, coff)?;
    let sections = u16_at(bytes, coff + 2)? as usize;
    let optional_size = u16_at(bytes, coff + 16)? as usize;
    let optional = coff + 20;
    let directories = match u16_at(bytes, optional)? {
        0x10b => optional + 96,  // PE32
        0x20b => optional + 112, // PE32+
        magic => return Err(format!("an optional header of magic {magic:#x}")),
    };
    let directory_count = u32_at(bytes, directories - 4)? as usize;
    let directory = |i: usize| -> Result<(u32, u32), String> {
        if i >= directory_count {
            return Ok((0, 0));
        }
        Ok((u32_at(bytes, directories + 8 * i)?, u32_at(bytes, directories + 8 * i + 4)?))
    };
    let table = optional + optional_size;
    let mut section_list = Vec::new();
    for s in 0..sections {
        let at = table + 40 * s;
        section_list.push(Section {
            size: u32_at(bytes, at + 8)?,
            rva: u32_at(bytes, at + 12)?,
            raw: u32_at(bytes, at + 16)?,
            offset: u32_at(bytes, at + 20)?,
        });
    }
    let offset_of = |rva: u32| -> Result<usize, String> {
        section_list
            .iter()
            .find(|s| rva >= s.rva && rva < s.rva + s.size.max(s.raw))
            .map(|s| (rva - s.rva + s.offset) as usize)
            .ok_or_else(|| format!("RVA {rva:#x} in no section"))
    };
    let c_string = |rva: u32| -> Result<String, String> {
        let at = offset_of(rva)?;
        let end = bytes[at..].iter().position(|&b| b == 0).ok_or("an unterminated name")?;
        Ok(String::from_utf8_lossy(&bytes[at..at + end]).into_owned())
    };
    let mut imports = Vec::new();
    // The import directory (1): 20-byte descriptors, the DLL's name at +12, ended by a zeroed one.
    let (rva, _) = directory(1)?;
    if rva != 0 {
        let mut at = offset_of(rva)?;
        loop {
            let name = u32_at(bytes, at + 12)?;
            if name == 0 {
                break;
            }
            imports.push(c_string(name)?);
            at += 20;
        }
    }
    // The delay-load directory (13): 32-byte descriptors, the name at +4.
    let (rva, _) = directory(13)?;
    if rva != 0 {
        let mut at = offset_of(rva)?;
        loop {
            let name = u32_at(bytes, at + 4)?;
            if name == 0 {
                break;
            }
            imports.push(c_string(name)?);
            at += 32;
        }
    }
    // The resource directory (2): its root's entries are the types (named ones first, then numbered).
    let mut resource_types = Vec::new();
    let (rva, _) = directory(2)?;
    if rva != 0 {
        let root = offset_of(rva)?;
        let named = u16_at(bytes, root + 12)? as usize;
        let numbered = u16_at(bytes, root + 14)? as usize;
        for e in named..named + numbered {
            resource_types.push(u32_at(bytes, root + 16 + 8 * e)?);
        }
    }
    Ok(Pe { machine, imports, resource_types })
}

/// The COFF machine of a Rust target's architecture.
pub fn machine_of_arch(arch: &str) -> Option<u16> {
    match arch {
        "x86_64" => Some(0x8664),
        "aarch64" => Some(0xaa64),
        "i686" | "x86" => Some(0x14c),
        _ => None,
    }
}

/// Whether DLL `name` is a C or C++ runtime that comes with a compiler, not with Windows (Visual C++'s
/// redistributable, its debug CRT, MinGW's): a program importing one doesn't run where it isn't installed.
pub fn is_toolchain_runtime(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    ["vcruntime", "msvcp", "concrt", "vccorlib", "vcomp", "ucrtbased", "libgcc_s", "libstdc++", "libwinpthread"]
        .iter()
        .any(|p| n.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PE32+ file of one section (RVA 0x1000, file offset 0x200) holding an import directory naming `dll`, and a
    /// resource directory with a manifest and a version.
    fn tiny_pe(dll: &str) -> Vec<u8> {
        let mut b = vec![0u8; 0x400];
        b[..2].copy_from_slice(b"MZ");
        b[0x3c..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        let coff = 0x84;
        b[coff..coff + 2].copy_from_slice(&0x8664u16.to_le_bytes());
        b[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes());
        let optional_size = 112 + 16 * 8;
        b[coff + 16..coff + 18].copy_from_slice(&(optional_size as u16).to_le_bytes());
        let optional = coff + 20;
        b[optional..optional + 2].copy_from_slice(&0x20bu16.to_le_bytes());
        let directories = optional + 112;
        b[directories - 4..directories].copy_from_slice(&16u32.to_le_bytes());
        // import directory at RVA 0x1000, resources at 0x1100
        b[directories + 8..directories + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        b[directories + 16..directories + 20].copy_from_slice(&0x1100u32.to_le_bytes());
        let table = optional + optional_size;
        b[table + 8..table + 12].copy_from_slice(&0x200u32.to_le_bytes()); // size
        b[table + 12..table + 16].copy_from_slice(&0x1000u32.to_le_bytes()); // rva
        b[table + 16..table + 20].copy_from_slice(&0x200u32.to_le_bytes()); // raw size
        b[table + 20..table + 24].copy_from_slice(&0x200u32.to_le_bytes()); // offset
        // the descriptor (name at RVA 0x1080), then a zeroed one
        b[0x200 + 12..0x200 + 16].copy_from_slice(&0x1080u32.to_le_bytes());
        b[0x280..0x280 + dll.len()].copy_from_slice(dll.as_bytes());
        // the resource root: two numbered entries
        let root = 0x300;
        b[root + 14..root + 16].copy_from_slice(&2u16.to_le_bytes());
        b[root + 16..root + 20].copy_from_slice(&RT_VERSION.to_le_bytes());
        b[root + 24..root + 28].copy_from_slice(&RT_MANIFEST.to_le_bytes());
        b
    }

    #[test]
    fn imports_and_resources_are_read() {
        let pe = parse(&tiny_pe("KERNEL32.dll")).unwrap();
        assert_eq!(pe.machine, 0x8664);
        assert_eq!(pe.imports, vec!["KERNEL32.dll".to_string()]);
        assert_eq!(pe.resource_types, vec![RT_VERSION, RT_MANIFEST]);
        assert!(parse(b"ELF").is_err());
    }

    #[test]
    fn the_toolchains_runtimes_are_told() {
        assert!(is_toolchain_runtime("VCRUNTIME140.dll"));
        assert!(is_toolchain_runtime("msvcp140.dll"));
        assert!(is_toolchain_runtime("libgcc_s_seh-1.dll"));
        assert!(!is_toolchain_runtime("api-ms-win-crt-runtime-l1-1-0.dll"));
        assert!(!is_toolchain_runtime("ucrtbase.dll"));
        assert!(!is_toolchain_runtime("KERNEL32.dll"));
    }
}
