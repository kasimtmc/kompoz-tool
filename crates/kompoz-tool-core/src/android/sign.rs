//! Signing, as apksigner and jarsigner do it:
//!
//! - APKs: APK Signature Scheme v2 and v3 (one signer, RSASSA-PKCS1-v1_5 with SHA-256: algorithm 0x0103), the
//!   APK Signing Block put before the central directory; v2's signed data has v3's stripping protection
//!   (0xbeeff00d). Without v1 (JAR signing): Android verifies v2 from 7.0, and apps start at Android 10.
//! - Bundles (AAB): v1, a JAR signature (META-INF/MANIFEST.MF, `<NAME>.SF`, `<NAME>.RSA`: PKCS #7 SignedData without
//!   signed attributes), what Play's upload key check reads.

use super::der;
use super::keystore::Signer;
use super::zip::central_directory;

const RSA_PKCS1_SHA256: u32 = 0x0103;
const V2_BLOCK: u32 = 0x7109_871a;
const V3_BLOCK: u32 = 0xf053_68c0;
const STRIPPING_PROTECTION: u32 = 0xbeef_f00d;
const VERITY_PADDING: u32 = 0x4272_6577;
const MAGIC: &[u8; 16] = b"APK Sig Block 42";
const CHUNK: usize = 1 << 20;

fn lp(data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(data);
    out
}

/// The v2/v3 content digest of a zip without a signing block: its entries, its central directory and its end
/// record, in 1 MiB chunks.
fn content_digest(zip: &[u8]) -> Result<Vec<u8>, String> {
    let (eocd, cd_start, cd_size) = central_directory(zip)?;
    if cd_start + cd_size != eocd {
        return Err("the zip has bytes between its central directory and its end record".into());
    }
    let sections = [&zip[..cd_start], &zip[cd_start..eocd], &zip[eocd..]];
    let mut digests = Vec::new();
    let mut count = 0u32;
    for section in sections {
        for chunk in section.chunks(CHUNK) {
            let mut h = crate::sha256::Sha256::new();
            h.update(&[0xa5]);
            h.update(&(chunk.len() as u32).to_le_bytes());
            h.update(chunk);
            digests.extend_from_slice(&h.digest());
            count += 1;
        }
    }
    let mut h = crate::sha256::Sha256::new();
    h.update(&[0x5a]);
    h.update(&count.to_le_bytes());
    h.update(&digests);
    Ok(h.digest().to_vec())
}

/// The APK signed with v2 and v3 (`min_sdk`: the app's; v3's signer is for it on up).
pub fn sign_apk(zip: &[u8], signer: &Signer, min_sdk: u32) -> Result<Vec<u8>, String> {
    let digest = content_digest(zip)?;
    let digests = lp(&lp(&[RSA_PKCS1_SHA256.to_le_bytes().to_vec(), lp(&digest)].concat()));
    let certificates = lp(&signer.chain.iter().map(|c| lp(c)).collect::<Vec<_>>().concat());
    let public_key = signer.key.public_key_info();
    let signatures_of = |signed: &[u8]| -> Vec<u8> {
        let signature = signer.key.sign_sha256(signed);
        lp(&lp(&[RSA_PKCS1_SHA256.to_le_bytes().to_vec(), lp(&signature)].concat()))
    };
    // v2: its stripping protection says a v3 signature is there too
    let protection = lp(&[STRIPPING_PROTECTION.to_le_bytes().to_vec(), 3u32.to_le_bytes().to_vec()].concat());
    let v2_signed = [digests.clone(), certificates.clone(), lp(&protection)].concat();
    let v2_signer = [lp(&v2_signed), signatures_of(&v2_signed), lp(&public_key)].concat();
    let v2 = lp(&lp(&v2_signer));
    // v3: the signer's platform range, in its signed data and beside it
    let (min, max) = (min_sdk.max(28), i32::MAX as u32);
    let range = [min.to_le_bytes(), max.to_le_bytes()].concat();
    let v3_signed = [digests, certificates, range.clone(), lp(&[])].concat();
    let v3_signer = [lp(&v3_signed), range, signatures_of(&v3_signed), lp(&public_key)].concat();
    let v3 = lp(&lp(&v3_signer));
    let pair = |id: u32, value: &[u8]| -> Vec<u8> {
        let mut out = ((value.len() + 4) as u64).to_le_bytes().to_vec();
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(value);
        out
    };
    let mut pairs = [pair(V2_BLOCK, &v2), pair(V3_BLOCK, &v3)].concat();
    // (the block a whole number of 4 KiB pages, as apksigner pads it: its size fields and magic are 32 bytes)
    let unpadded = pairs.len() + 32;
    if unpadded % 4096 != 0 {
        let padding = (4096 - (unpadded + 12) % 4096) % 4096;
        pairs.extend(pair(VERITY_PADDING, &vec![0; padding]));
    }
    let size = (pairs.len() + 24) as u64;
    let block = [size.to_le_bytes().to_vec(), pairs, size.to_le_bytes().to_vec(), MAGIC.to_vec()].concat();
    let (eocd, cd_start, _) = central_directory(zip)?;
    let mut out = Vec::with_capacity(zip.len() + block.len());
    out.extend_from_slice(&zip[..cd_start]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&zip[cd_start..eocd]);
    let mut end = zip[eocd..].to_vec();
    end[16..20].copy_from_slice(&((cd_start + block.len()) as u32).to_le_bytes());
    out.extend_from_slice(&end);
    Ok(out)
}

/// What a signed APK's v2/v3 blocks say, checked as Android checks them (the tool's own `--check`; apksigner
/// verifies too where it is): each scheme's signature over its signed data by the certificate's key, and the content
/// digest over the APK as it is. The certificates' SHA-256s.
pub fn verify_apk(apk: &[u8]) -> Result<Vec<String>, String> {
    let (eocd, cd_start, cd_size) = central_directory(apk)?;
    if cd_start + cd_size != eocd || cd_start < 32 || &apk[cd_start - 16..cd_start] != MAGIC {
        return Err("no APK Signing Block".into());
    }
    let size = u64::from_le_bytes(apk[cd_start - 24..cd_start - 16].try_into().unwrap()) as usize;
    let block_start = cd_start.checked_sub(size + 8).ok_or("an APK Signing Block larger than the APK")?;
    let pairs = &apk[block_start + 8..cd_start - 24];
    // the APK without its block, its end record pointing at its central directory again
    let mut unsigned = apk[..block_start].to_vec();
    unsigned.extend_from_slice(&apk[cd_start..eocd]);
    let mut end = apk[eocd..].to_vec();
    end[16..20].copy_from_slice(&(block_start as u32).to_le_bytes());
    unsigned.extend_from_slice(&end);
    let digest = content_digest(&unsigned)?;
    let mut found = Vec::new();
    let mut at = 0;
    while at + 12 <= pairs.len() {
        let len = u64::from_le_bytes(pairs[at..at + 8].try_into().unwrap()) as usize;
        let id = u32::from_le_bytes(pairs[at + 8..at + 12].try_into().unwrap());
        let value = pairs.get(at + 12..at + 8 + len).ok_or("an APK Signing Block pair cut short")?;
        if id == V2_BLOCK || id == V3_BLOCK {
            let scheme = if id == V2_BLOCK { "v2" } else { "v3" };
            found.push(verify_scheme(value, id == V3_BLOCK, &digest).map_err(|e| format!("{scheme}: {e}"))?);
        }
        at += 8 + len;
    }
    if found.len() != 2 {
        return Err(format!("{} of the v2 and v3 signatures", found.len()));
    }
    Ok(found)
}

struct Lp<'a>(&'a [u8]);

impl<'a> Lp<'a> {
    fn next(&mut self) -> Result<&'a [u8], String> {
        let len = u32::from_le_bytes(self.0.get(..4).ok_or("cut short")?.try_into().unwrap()) as usize;
        let v = self.0.get(4..4 + len).ok_or("cut short")?;
        self.0 = &self.0[4 + len..];
        Ok(v)
    }

    fn u32(&mut self) -> Result<u32, String> {
        let v = u32::from_le_bytes(self.0.get(..4).ok_or("cut short")?.try_into().unwrap());
        self.0 = &self.0[4..];
        Ok(v)
    }
}

fn verify_scheme(value: &[u8], v3: bool, digest: &[u8]) -> Result<String, String> {
    let signer = Lp(value).next()?.to_vec();
    let mut s = Lp(Lp(&signer).next()?);
    let signed = s.next()?;
    if v3 {
        s.u32()?;
        s.u32()?;
    }
    let signatures = s.next()?;
    let public_key = s.next()?;
    let mut d = Lp(signed);
    let digests = d.next()?;
    let certificates = d.next()?;
    let certificate = Lp(certificates).next()?;
    if super::keystore::certificate_key(certificate)? != public_key {
        return Err("the certificate's key isn't the signer's".into());
    }
    let first = Lp(signatures).next()?;
    let mut sig = Lp(first);
    if sig.u32()? != RSA_PKCS1_SHA256 {
        return Err("a signature of another algorithm".into());
    }
    let signature = sig.next()?;
    let key = der::parse(public_key)?.expect(der::SEQUENCE, "the public key")?;
    let bits = key.get(1).ok_or("no key")?.content.get(1..).ok_or("no key")?;
    let rsa = der::parse(bits)?.expect(der::SEQUENCE, "the RSA key")?;
    let n = super::bigint::Big::from_be(rsa[0].unsigned()?);
    let e = super::bigint::Big::from_be(rsa[1].unsigned()?);
    if !super::rsa::verify_sha256(&n, &e, signed, signature) {
        return Err("the signature doesn't verify".into());
    }
    let mut ds = Lp(Lp(digests).next()?);
    if ds.u32()? != RSA_PKCS1_SHA256 || ds.next()? != digest {
        return Err("the APK's contents don't match its digest".into());
    }
    Ok(super::crypto::sha256(certificate).iter().map(|b| format!("{b:02x}")).collect())
}

// ---- v1 (JAR) ----

pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A manifest line (`Name: value`), wrapped at 72 bytes as JAR manifests are (continuations start with a space).
fn manifest_line(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    let mut first = true;
    while at < bytes.len() {
        let room = if first { 70 } else { 69 };
        let mut end = (at + room).min(bytes.len());
        // (never inside a UTF-8 sequence)
        while end < bytes.len() && (bytes[end] & 0xc0) == 0x80 {
            end -= 1;
        }
        if !first {
            out.push(b' ');
        }
        out.extend_from_slice(&bytes[at..end]);
        out.extend_from_slice(b"\r\n");
        at = end;
        first = false;
    }
    String::from_utf8(out).unwrap()
}

/// The JAR signature's files for `entries` (name, bytes), to add to the archive: MANIFEST.MF, the .SF, the .RSA.
pub fn jar_signature(
    entries: &[(String, Vec<u8>)],
    signer: &Signer,
    name: &str,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let created = format!("Created-By: {} (KompozR)\r\n", env!("CARGO_PKG_NAME"));
    let mut manifest = format!("Manifest-Version: 1.0\r\n{created}\r\n");
    let mut sf_entries = String::new();
    for (entry, data) in entries {
        let section = format!(
            "{}{}\r\n",
            manifest_line(&format!("Name: {entry}")),
            manifest_line(&format!("SHA-256-Digest: {}", base64(&super::crypto::sha256(data))))
        );
        sf_entries += &manifest_line(&format!("Name: {entry}"));
        sf_entries +=
            &manifest_line(&format!("SHA-256-Digest: {}", base64(&super::crypto::sha256(section.as_bytes()))));
        sf_entries += "\r\n";
        manifest += &section;
    }
    let main = format!("Manifest-Version: 1.0\r\n{created}\r\n");
    let sf = format!(
        "Signature-Version: 1.0\r\n{created}{}{}\r\n{sf_entries}",
        manifest_line(&format!("SHA-256-Digest-Manifest: {}", base64(&super::crypto::sha256(manifest.as_bytes())))),
        manifest_line(&format!(
            "SHA-256-Digest-Manifest-Main-Attributes: {}",
            base64(&super::crypto::sha256(main.as_bytes()))
        )),
    );
    let signature = signer.key.sign_sha256(sf.as_bytes());
    let (issuer, serial) = super::keystore::issuer_and_serial(signer.certificate())?;
    let sha256 = der::seq(&[der::oid(super::rsa::SHA256), der::null()]);
    let signer_info = der::seq(&[
        der::small(1),
        der::seq(&[issuer, serial]),
        sha256.clone(),
        der::seq(&[der::oid(super::rsa::RSA_ENCRYPTION), der::null()]),
        der::octets(&signature),
    ]);
    let signed_data = der::seq(&[
        der::small(1),
        der::set(&[sha256]),
        der::seq(&[der::oid("1.2.840.113549.1.7.1")]),
        der::tlv(0xa0, &signer.chain.concat()),
        der::set(&[signer_info]),
    ]);
    let pkcs7 = der::seq(&[der::oid("1.2.840.113549.1.7.2"), der::explicit(0, &signed_data)]);
    Ok(vec![
        ("META-INF/MANIFEST.MF".into(), manifest.into_bytes()),
        (format!("META-INF/{name}.SF"), sf.into_bytes()),
        (format!("META-INF/{name}.RSA"), pkcs7),
    ])
}

/// The name a key's JAR signature files have (jarsigner's: its alias, upper case, eight characters at most).
pub fn jar_signature_name(alias: &str) -> String {
    let name: String = alias
        .chars()
        .take(8)
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c.to_ascii_uppercase() } else { '_' })
        .collect();
    if name.is_empty() { "CERT".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_manifest_lines() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        let long = format!("Name: {}", "a".repeat(100));
        let wrapped = manifest_line(&long);
        assert!(wrapped.split("\r\n").all(|l| l.len() <= 72));
        assert_eq!(wrapped.replace("\r\n ", "").trim_end(), long);
        assert_eq!(jar_signature_name("androiddebugkey"), "ANDROIDD");
    }

    #[test]
    fn a_signed_zip_verifies_and_a_changed_one_doesnt() {
        let key = super::super::rsa::PrivateKey::generate(1024).unwrap();
        let certificate = super::super::keystore::self_signed(&key, "Test", "KompozR", "US", 1).unwrap();
        let signer = Signer { key, chain: vec![certificate] };
        let zip = super::super::zip::write(&[super::super::zip::Entry::deflated("a.txt", b"hello".to_vec())]).unwrap();
        let signed = sign_apk(&zip, &signer, 29).unwrap();
        assert_eq!(verify_apk(&signed).unwrap().len(), 2);
        let mut changed = signed.clone();
        changed[35] ^= 1;
        assert!(verify_apk(&changed).is_err());
        let files = jar_signature(&[("a.txt".into(), b"hello".to_vec())], &signer, "TEST").unwrap();
        assert_eq!(files.len(), 3);
    }
}
