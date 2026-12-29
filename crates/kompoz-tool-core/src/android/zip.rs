//! The zip an APK, a bundle or a bridge is: entries stored or deflated, each stored one's data aligned in the file
//! (what zipalign does, done as it is written: 4 bytes for resources.arsc and dex files, 16 KiB for native libraries
//! so Android maps them from the APK as they are on devices with 16 KiB pages) by an extra field of apksigner's kind
//! (0xd935: the alignment, then zeros). The same time on every entry (1981-01-01, as Android's build tools write):
//! the same inputs give the same bytes.

/// An entry to write.
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
    /// Deflated (else stored).
    pub deflate: bool,
    /// For a stored entry, the alignment of its data (1: none).
    pub align: usize,
}

impl Entry {
    pub fn stored(name: impl Into<String>, data: Vec<u8>, align: usize) -> Entry {
        Entry { name: name.into(), data, deflate: false, align }
    }

    pub fn deflated(name: impl Into<String>, data: Vec<u8>) -> Entry {
        Entry { name: name.into(), data, deflate: true, align: 1 }
    }
}

/// 1981-01-01 00:00 in DOS's form (time, date).
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 9) | (1 << 5) | 1;
const ALIGNMENT_EXTRA: u16 = 0xd935;

/// The entries as a zip, in their order.
pub fn write(entries: &[Entry]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for e in entries {
        let crc = kompoz_api_index::png::crc32(&e.data);
        let deflated;
        let (method, stored): (u16, &[u8]) = if e.deflate && !e.data.is_empty() {
            deflated = miniz_oxide::deflate::compress_to_vec(&e.data, 9);
            if deflated.len() < e.data.len() { (8, &deflated) } else { (0, &e.data) }
        } else {
            (0, &e.data)
        };
        if out.len() > u32::MAX as usize || e.data.len() > u32::MAX as usize {
            return Err(format!("{}: over 4 GiB (zip64 isn't written)", e.name));
        }
        let offset = out.len();
        let mut extra = Vec::new();
        // (every stored entry 4-byte aligned at least, as zipalign checks: one too small to shrink by deflating too)
        if method == 0 {
            let align = e.align.max(4);
            let data_at = offset + 30 + e.name.len() + 6;
            let padding = (align - data_at % align) % align;
            extra.extend_from_slice(&ALIGNMENT_EXTRA.to_le_bytes());
            extra.extend_from_slice(&((2 + padding) as u16).to_le_bytes());
            extra.extend_from_slice(&(align.min(u16::MAX as usize) as u16).to_le_bytes());
            extra.resize(6 + padding, 0);
        }
        let common = |v: &mut Vec<u8>, extra_len: usize| {
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&0x0800u16.to_le_bytes());
            v.extend_from_slice(&method.to_le_bytes());
            v.extend_from_slice(&DOS_TIME.to_le_bytes());
            v.extend_from_slice(&DOS_DATE.to_le_bytes());
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&(stored.len() as u32).to_le_bytes());
            v.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
            v.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
            v.extend_from_slice(&(extra_len as u16).to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out, extra.len());
        out.extend_from_slice(e.name.as_bytes());
        out.extend_from_slice(&extra);
        out.extend_from_slice(stored);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central, 0);
        central.extend_from_slice(&[0; 6]); // comment, disk, internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&(offset as u32).to_le_bytes());
        central.extend_from_slice(e.name.as_bytes());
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

/// Where a zip's end of central directory record is, and its central directory's offset and size.
pub fn central_directory(zip: &[u8]) -> Result<(usize, usize, usize), String> {
    let lowest = zip.len().saturating_sub(22 + 0xFFFF);
    let last = zip.len().checked_sub(22).ok_or("not a zip file")?;
    let eocd = (lowest..=last)
        .rev()
        .find(|&i| zip[i..i + 4] == 0x0605_4b50u32.to_le_bytes())
        .ok_or("not a zip file (no end of central directory)")?;
    let u32_at = |at: usize| u32::from_le_bytes(zip[at..at + 4].try_into().unwrap()) as usize;
    Ok((eocd, u32_at(eocd + 16), u32_at(eocd + 12)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_entries_are_aligned_and_read_back() {
        let entries = vec![
            Entry::deflated("AndroidManifest.xml", vec![1; 1000]),
            Entry::stored("resources.arsc", vec![2; 33], 4),
            Entry::stored("lib/x86_64/libapp.so", vec![3; 5000], 16384),
        ];
        let zip = write(&entries).unwrap();
        let dir = std::env::temp_dir().join(format!("kompoz-zip-{}.zip", std::process::id()));
        std::fs::write(&dir, &zip).unwrap();
        let jar = kompoz_archive::zip::ZipReader::open(&dir).unwrap();
        for e in &entries {
            assert_eq!(jar.bytes(&e.name).unwrap(), e.data);
        }
        let _ = std::fs::remove_file(&dir);
        // (the library's data on a 16 KiB boundary: find it after its name)
        let name = b"lib/x86_64/libapp.so";
        let at = zip.windows(name.len()).position(|w| w == name).unwrap() + name.len();
        let extra = u16::from_le_bytes([zip[at + 2], zip[at + 3]]) as usize + 4;
        assert_eq!((at + extra) % 16384, 0);
        let (eocd, start, size) = central_directory(&zip).unwrap();
        assert_eq!(start + size, eocd);
    }
}
