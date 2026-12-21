//! The key an APK or a bundle is signed with, read from a key store as keytool, Android Studio and Gradle keep it:
//!
//! - PKCS #12 (`.p12`, `.keystore`, `.jks` made by keytool since JDK 9): keys in PKCS #8 shrouded bags and
//!   certificates in encrypted data, both under PBES2 (PBKDF2 with HMAC-SHA-256 or -SHA-1, AES-CBC: keytool's since
//!   JDK 12), the store's MAC checked (PKCS #12's own key derivation over SHA-256 or SHA-1). The older PBE schemes
//!   (3DES, RC2: JDK 8's and 11's) are said to be unsupported, with the keytool command converting the store.
//! - JKS (magic FEEDFEED): Sun's key protector (SHA-1's key stream) and the store's SHA-1 integrity check.
//!
//! The debug key: `~/.android/debug.keystore` (`ANDROID_USER_HOME`'s, else `~/.android`'s), store and key password
//! `android`, alias `androiddebugkey`, as the SDK's tools make it; where it isn't there yet the tool makes it the way
//! they do (RSA 2048, a self-signed certificate `CN=Android Debug,O=Android,C=US` for 30 years, PKCS #12 under PBES2
//! with AES-256 and 10,000 iterations), so APKs built with and without Gradle are signed alike and install over each
//! other.

use super::crypto::{self, Aes, Hash};
use super::der::{self, Value};
use super::rsa::{self, PrivateKey};
use std::path::{Path, PathBuf};

/// A key and its certificate chain (the signer's first), as DER.
#[derive(Clone, Debug)]
pub struct Signer {
    pub key: PrivateKey,
    pub chain: Vec<Vec<u8>>,
}

impl Signer {
    /// The signer's certificate.
    pub fn certificate(&self) -> &[u8] {
        &self.chain[0]
    }
}

pub const DEBUG_PASSWORD: &str = "android";
pub const DEBUG_ALIAS: &str = "androiddebugkey";

const DATA: &str = "1.2.840.113549.1.7.1";
const ENCRYPTED_DATA: &str = "1.2.840.113549.1.7.6";
const KEY_BAG: &str = "1.2.840.113549.1.12.10.1.1";
const SHROUDED_KEY_BAG: &str = "1.2.840.113549.1.12.10.1.2";
const CERT_BAG: &str = "1.2.840.113549.1.12.10.1.3";
const X509_CERTIFICATE: &str = "1.2.840.113549.1.9.22.1";
const FRIENDLY_NAME: &str = "1.2.840.113549.1.9.20";
const LOCAL_KEY_ID: &str = "1.2.840.113549.1.9.21";
const PBES2: &str = "1.2.840.113549.1.5.13";
const PBKDF2: &str = "1.2.840.113549.1.5.12";
const HMAC_SHA1: &str = "1.2.840.113549.2.7";
const HMAC_SHA256: &str = "1.2.840.113549.2.9";
const SHA1: &str = "1.3.14.3.2.26";
const AES128_CBC: &str = "2.16.840.1.101.3.4.1.2";
const AES192_CBC: &str = "2.16.840.1.101.3.4.1.22";
const AES256_CBC: &str = "2.16.840.1.101.3.4.1.42";
const JKS_KEY_PROTECTOR: &str = "1.3.6.1.4.1.42.2.17.1.1";

/// The debug key store's place.
pub fn debug_keystore() -> PathBuf {
    let home =
        std::env::var_os("ANDROID_USER_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default())
                .join(".android")
        });
    home.join("debug.keystore")
}

/// The debug key, its store made first where there is none.
pub fn debug_signer() -> Result<Signer, String> {
    let path = debug_keystore();
    if !path.is_file() {
        println!("package: no debug key store at {}: making one (RSA 2048, 30 years)", path.display());
        make_debug_keystore(&path)?;
    }
    load(&path, DEBUG_PASSWORD, Some(DEBUG_ALIAS), DEBUG_PASSWORD)
}

/// The key `alias` (the store's only key without one) of the store at `path`.
pub fn load(path: &Path, store_password: &str, alias: Option<&str>, key_password: &str) -> Result<Signer, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let at = |e: String| format!("{}: {e}", path.display());
    if bytes.starts_with(&[0xfe, 0xed, 0xfe, 0xed]) {
        jks(&bytes, store_password, alias, key_password).map_err(at)
    } else if bytes.starts_with(&[0xce, 0xce, 0xce, 0xce]) {
        Err(at("a JCEKS key store: convert it to PKCS #12 (`keytool -importkeystore -srckeystore <it> -destkeystore \
                <new>.p12 -deststoretype pkcs12`)"
            .into()))
    } else {
        pkcs12(&bytes, store_password, alias, key_password).map_err(at)
    }
}

// ---- PKCS #12 ----

struct Bag {
    alias: Option<String>,
    local_id: Option<Vec<u8>>,
    kind: BagKind,
}

enum BagKind {
    Key(Vec<u8>),
    Certificate(Vec<u8>),
}

fn pkcs12(bytes: &[u8], store_password: &str, alias: Option<&str>, key_password: &str) -> Result<Signer, String> {
    let pfx = der::parse(bytes)?.expect(der::SEQUENCE, "the PKCS #12 store")?;
    let auth_safe = pfx.get(1).ok_or("no contents")?;
    let content = content_data(auth_safe)?;
    if let Some(mac) = pfx.get(2) {
        check_mac(mac, &content, store_password)?;
    }
    let mut bags = Vec::new();
    for info in der::parse(&content)?.expect(der::SEQUENCE, "the store's contents")? {
        let c = info.expect(der::SEQUENCE, "a content")?;
        let kind = c.first().ok_or("a content without type")?.oid()?;
        let safe = match kind.as_str() {
            DATA => content_data(&info)?,
            ENCRYPTED_DATA => {
                let encrypted = c.get(1).ok_or("encrypted data missing")?.children()?;
                let data =
                    encrypted.first().ok_or("encrypted data missing")?.expect(der::SEQUENCE, "encrypted data")?;
                let info = data.get(1).ok_or("encrypted data missing")?.expect(der::SEQUENCE, "encrypted content")?;
                let algorithm = info.get(1).ok_or("no algorithm")?;
                let cipher = info.get(2).ok_or("no encrypted content")?;
                let cipher = if cipher.tag == 0x80 {
                    cipher.content.to_vec()
                } else {
                    cipher.children()?.iter().flat_map(|v| v.content.to_vec()).collect()
                };
                decrypt(algorithm, &cipher, store_password)?
            }
            other => return Err(format!("a content of type {other}")),
        };
        for bag in der::parse(&safe)?.expect(der::SEQUENCE, "a safe")? {
            bags.extend(read_bag(&bag, key_password)?);
        }
    }
    let keys: Vec<&Bag> = bags.iter().filter(|b| matches!(b.kind, BagKind::Key(_))).collect();
    let key =
        match alias {
            Some(a) => keys.iter().find(|b| b.alias.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(a))).ok_or_else(
                || format!("no key `{a}` (its keys: {:?})", keys.iter().map(|b| &b.alias).collect::<Vec<_>>()),
            )?,
            None => match keys.as_slice() {
                [one] => one,
                [] => return Err("no key in the store".into()),
                _ => {
                    return Err(format!(
                        "keys {:?}: name one (--key-alias)",
                        keys.iter().map(|b| &b.alias).collect::<Vec<_>>()
                    ));
                }
            },
        };
    let BagKind::Key(pkcs8) = &key.kind else { unreachable!() };
    let key_der = PrivateKey::from_pkcs8(pkcs8)?;
    let certificates: Vec<&Vec<u8>> = bags
        .iter()
        .filter_map(|b| match &b.kind {
            BagKind::Certificate(c) => Some(c),
            _ => None,
        })
        .collect();
    let own = bags
        .iter()
        .find(|b| matches!(b.kind, BagKind::Certificate(_)) && b.local_id.is_some() && b.local_id == key.local_id)
        .and_then(|b| match &b.kind {
            BagKind::Certificate(c) => Some(c.clone()),
            _ => None,
        })
        .or_else(|| {
            certificates
                .iter()
                .find(|c| certificate_key(c).ok() == Some(key_der.public_key_info()))
                .map(|c| (*c).clone())
        })
        .ok_or("no certificate of the key in the store")?;
    let mut chain = vec![own];
    // (the issuers after it, as far as the store has them)
    while let Ok(issuer) = certificate_issuer(chain.last().unwrap()) {
        let next = certificates
            .iter()
            .find(|c| certificate_subject(c).ok().as_ref() == Some(&issuer) && !chain.iter().any(|x| x == **c));
        match next {
            Some(c) => chain.push((*c).clone()),
            None => break,
        }
    }
    Ok(Signer { key: key_der, chain })
}

/// A ContentInfo's data (its `[0]` OCTET STRING, constructed or not).
fn content_data(info: &Value) -> Result<Vec<u8>, String> {
    let c = info.expect(der::SEQUENCE, "a content")?;
    let wrapped = c.get(1).ok_or("a content without data")?.children()?;
    let octets = wrapped.first().ok_or("a content without data")?;
    if octets.tag == der::OCTET_STRING {
        Ok(octets.content.to_vec())
    } else if octets.tag == 0x24 {
        Ok(octets.children()?.iter().flat_map(|v| v.content.to_vec()).collect())
    } else {
        Err("a content's data isn't an OCTET STRING".into())
    }
}

fn read_bag(bag: &Value, key_password: &str) -> Result<Option<Bag>, String> {
    let c = bag.expect(der::SEQUENCE, "a bag")?;
    let kind = c.first().ok_or("a bag without type")?.oid()?;
    let value = c.get(1).ok_or("a bag without value")?.children()?;
    let value = value.first().ok_or("a bag without value")?;
    let mut alias = None;
    let mut local_id = None;
    if let Some(attributes) = c.get(2) {
        for attribute in attributes.children()? {
            let a = attribute.children()?;
            let (Some(name), Some(values)) = (a.first(), a.get(1)) else { continue };
            let first = values.children()?.into_iter().next();
            match (name.oid()?.as_str(), first) {
                (FRIENDLY_NAME, Some(v)) => {
                    let units: Vec<u16> =
                        v.content.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();
                    alias = Some(String::from_utf16_lossy(&units));
                }
                (LOCAL_KEY_ID, Some(v)) => local_id = Some(v.content.to_vec()),
                _ => {}
            }
        }
    }
    let kind = match kind.as_str() {
        KEY_BAG => BagKind::Key(value.raw.to_vec()),
        SHROUDED_KEY_BAG => {
            let e = value.expect(der::SEQUENCE, "a shrouded key")?;
            let cipher = e.get(1).ok_or("a shrouded key without data")?;
            BagKind::Key(decrypt(e.first().ok_or("no algorithm")?, cipher.content, key_password)?)
        }
        CERT_BAG => {
            let cert = value.expect(der::SEQUENCE, "a certificate bag")?;
            if cert.first().ok_or("a certificate bag without type")?.oid()? != X509_CERTIFICATE {
                return Ok(None);
            }
            let inner = cert.get(1).ok_or("a certificate bag without certificate")?.children()?;
            BagKind::Certificate(inner.first().ok_or("a certificate bag without certificate")?.content.to_vec())
        }
        _ => return Ok(None),
    };
    Ok(Some(Bag { alias, local_id, kind }))
}

/// PBES2's decryption (PBKDF2, AES-CBC); other schemes said to be unsupported.
fn decrypt(algorithm: &Value, cipher: &[u8], password: &str) -> Result<Vec<u8>, String> {
    let a = algorithm.expect(der::SEQUENCE, "an encryption algorithm")?;
    let oid = a.first().ok_or("no algorithm")?.oid()?;
    if oid != PBES2 {
        return Err(format!(
            "the store is encrypted with {oid}, an older scheme the tool doesn't read (3DES or RC2: JDK 8's and 11's \
             keytool): convert it once with a newer keytool (`keytool -importkeystore -srckeystore <it> -destkeystore \
             <new>.p12 -deststoretype pkcs12`) or with `openssl pkcs12` and its -legacy reading"
        ));
    }
    let params = a.get(1).ok_or("PBES2 without parameters")?.expect(der::SEQUENCE, "PBES2's parameters")?;
    let kdf = params.first().ok_or("PBES2 without a key derivation")?.expect(der::SEQUENCE, "the key derivation")?;
    if kdf.first().ok_or("no key derivation")?.oid()? != PBKDF2 {
        return Err("PBES2 with a key derivation other than PBKDF2".into());
    }
    let k = kdf.get(1).ok_or("PBKDF2 without parameters")?.expect(der::SEQUENCE, "PBKDF2's parameters")?;
    let salt = k.first().ok_or("PBKDF2 without salt")?.content;
    let iterations = k.get(1).ok_or("PBKDF2 without iterations")?.small_int()? as u32;
    let mut hash = Hash::Sha1;
    for v in &k[2..] {
        if v.tag == der::SEQUENCE {
            hash = match v.children()?.first().ok_or("no PRF")?.oid()?.as_str() {
                HMAC_SHA1 => Hash::Sha1,
                HMAC_SHA256 => Hash::Sha256,
                other => return Err(format!("PBKDF2 with the PRF {other}")),
            };
        }
    }
    let scheme = params.get(1).ok_or("PBES2 without a cipher")?.expect(der::SEQUENCE, "the cipher")?;
    let key_len = match scheme.first().ok_or("no cipher")?.oid()?.as_str() {
        AES128_CBC => 16,
        AES192_CBC => 24,
        AES256_CBC => 32,
        other => return Err(format!("PBES2 with the cipher {other}")),
    };
    let iv: [u8; 16] = scheme.get(1).ok_or("no IV")?.content.try_into().map_err(|_| "an IV not 16 bytes long")?;
    let key = crypto::pbkdf2(hash, password.as_bytes(), salt, iterations, key_len);
    Aes::new(&key)?.decrypt_cbc(&iv, cipher).map_err(|e| format!("{e}: the password is wrong"))
}

fn encrypt(data: &[u8], password: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let salt = crypto::random_bytes(16)?;
    let iv: [u8; 16] = crypto::random_bytes(16)?.try_into().unwrap();
    let iterations = 10_000;
    let key = crypto::pbkdf2(Hash::Sha256, password.as_bytes(), &salt, iterations, 32);
    let algorithm = der::seq(&[
        der::oid(PBES2),
        der::seq(&[
            der::seq(&[
                der::oid(PBKDF2),
                der::seq(&[
                    der::octets(&salt),
                    der::small(iterations as u64),
                    der::seq(&[der::oid(HMAC_SHA256), der::null()]),
                ]),
            ]),
            der::seq(&[der::oid(AES256_CBC), der::octets(&iv)]),
        ]),
    ]);
    Ok((algorithm, Aes::new(&key)?.encrypt_cbc(&iv, data)))
}

/// PKCS #12's key derivation (RFC 7292 appendix B.2), the password as a BMPString with its two zeros.
fn pkcs12_kdf(hash: Hash, password: &str, salt: &[u8], id: u8, iterations: u32, len: usize) -> Vec<u8> {
    let v = 64;
    let mut bmp: Vec<u8> = password.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    bmp.extend_from_slice(&[0, 0]);
    let fill = |s: &[u8]| -> Vec<u8> {
        if s.is_empty() {
            return Vec::new();
        }
        s.iter().cycle().take(v * s.len().div_ceil(v)).copied().collect()
    };
    let mut i: Vec<u8> = fill(salt);
    i.extend(fill(&bmp));
    let mut out = Vec::new();
    while out.len() < len {
        let mut a = vec![id; v];
        a.extend_from_slice(&i);
        let mut a = hash.digest(&a);
        for _ in 1..iterations {
            a = hash.digest(&a);
        }
        out.extend_from_slice(&a);
        let b: Vec<u8> = a.iter().cycle().take(v).copied().collect();
        for block in i.chunks_mut(v) {
            let mut carry = 1u16;
            for k in (0..v).rev() {
                let s = block[k] as u16 + b[k] as u16 + carry;
                block[k] = s as u8;
                carry = s >> 8;
            }
        }
    }
    out.truncate(len);
    out
}

fn check_mac(mac: &Value, content: &[u8], password: &str) -> Result<(), String> {
    let m = mac.expect(der::SEQUENCE, "the store's MAC")?;
    let digest_info = m.first().ok_or("no MAC")?.expect(der::SEQUENCE, "the MAC")?;
    let hash = match digest_info[0].children()?.first().ok_or("no MAC algorithm")?.oid()?.as_str() {
        SHA1 => Hash::Sha1,
        rsa::SHA256 => Hash::Sha256,
        other => return Err(format!("a MAC by {other}")),
    };
    let expected = digest_info.get(1).ok_or("no MAC")?.content;
    let salt = m.get(1).ok_or("no MAC salt")?.content;
    let iterations = m.get(2).map(|v| v.small_int()).transpose()?.unwrap_or(1) as u32;
    let key = pkcs12_kdf(hash, password, salt, 3, iterations, hash.len());
    if crypto::hmac(hash, &key, content) != expected {
        return Err("the store's password is wrong (its MAC doesn't match)".into());
    }
    Ok(())
}

/// A PKCS #12 store holding `signer`'s key and certificate as `alias`, keytool's layout.
pub fn write_pkcs12(signer: &Signer, alias: &str, password: &str) -> Result<Vec<u8>, String> {
    let local_id = crypto::sha1(signer.certificate()).to_vec();
    let bmp: Vec<u8> = alias.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    let attributes = der::set(&[
        der::seq(&[der::oid(FRIENDLY_NAME), der::set(&[der::tlv(0x1e, &bmp)])]),
        der::seq(&[der::oid(LOCAL_KEY_ID), der::set(&[der::octets(&local_id)])]),
    ]);
    let (key_algorithm, key_cipher) = encrypt(&signer.key.to_pkcs8(), password)?;
    let key_bag = der::seq(&[
        der::oid(SHROUDED_KEY_BAG),
        der::explicit(0, &der::seq(&[key_algorithm, der::octets(&key_cipher)])),
        attributes.clone(),
    ]);
    let cert_bag = der::seq(&[
        der::oid(CERT_BAG),
        der::explicit(
            0,
            &der::seq(&[der::oid(X509_CERTIFICATE), der::explicit(0, &der::octets(signer.certificate()))]),
        ),
        attributes,
    ]);
    let (cert_algorithm, cert_cipher) = encrypt(&der::seq(&[cert_bag]), password)?;
    let encrypted = der::seq(&[
        der::oid(ENCRYPTED_DATA),
        der::explicit(
            0,
            &der::seq(&[der::small(0), der::seq(&[der::oid(DATA), cert_algorithm, der::tlv(0x80, &cert_cipher)])]),
        ),
    ]);
    let plain = der::seq(&[der::oid(DATA), der::explicit(0, &der::octets(&der::seq(&[key_bag])))]);
    let content = der::seq(&[encrypted, plain]);
    let salt = crypto::random_bytes(20)?;
    let iterations = 10_000;
    let mac_key = pkcs12_kdf(Hash::Sha256, password, &salt, 3, iterations, 32);
    let mac = crypto::hmac(Hash::Sha256, &mac_key, &content);
    Ok(der::seq(&[
        der::small(3),
        der::seq(&[der::oid(DATA), der::explicit(0, &der::octets(&content))]),
        der::seq(&[
            der::seq(&[der::seq(&[der::oid(rsa::SHA256), der::null()]), der::octets(&mac)]),
            der::octets(&salt),
            der::small(iterations as u64),
        ]),
    ]))
}

// ---- JKS ----

fn jks(bytes: &[u8], store_password: &str, alias: Option<&str>, key_password: &str) -> Result<Signer, String> {
    let utf16 = |p: &str| -> Vec<u8> { p.encode_utf16().flat_map(|u| u.to_be_bytes()).collect() };
    if bytes.len() < 32 {
        return Err("a JKS store cut short".into());
    }
    let (body, check) = bytes.split_at(bytes.len() - 20);
    let mut h = utf16(store_password);
    h.extend_from_slice(b"Mighty Aphrodite");
    h.extend_from_slice(body);
    if crypto::sha1(&h) != check {
        return Err("the store's password is wrong (its integrity check doesn't match)".into());
    }
    let mut r = Reader { b: body, at: 8 };
    let count = r.u32()?;
    let mut keys = Vec::new();
    for _ in 0..count {
        let tag = r.u32()?;
        let name = r.utf()?;
        r.take(8)?;
        match tag {
            1 => {
                let len = r.u32()? as usize;
                let protected = r.take(len)?.to_vec();
                let mut chain = Vec::new();
                for _ in 0..r.u32()? {
                    r.utf()?;
                    let len = r.u32()? as usize;
                    chain.push(r.take(len)?.to_vec());
                }
                keys.push((name, protected, chain));
            }
            2 => {
                r.utf()?;
                let len = r.u32()? as usize;
                r.take(len)?;
            }
            t => return Err(format!("a JKS entry of kind {t}")),
        }
    }
    let (_, protected, chain) = match alias {
        Some(a) => keys.iter().find(|k| k.0.eq_ignore_ascii_case(a)).ok_or_else(|| format!("no key `{a}`"))?,
        None => match keys.as_slice() {
            [one] => one,
            _ => {
                return Err(format!(
                    "keys {:?}: name one (--key-alias)",
                    keys.iter().map(|k| &k.0).collect::<Vec<_>>()
                ));
            }
        },
    };
    let info = der::parse(protected)?.expect(der::SEQUENCE, "the protected key")?;
    if info.first().ok_or("no algorithm")?.children()?.first().ok_or("no algorithm")?.oid()? != JKS_KEY_PROTECTOR {
        return Err("a JKS key protected by an unknown algorithm".into());
    }
    let data = info.get(1).ok_or("no protected key")?.content;
    if data.len() < 40 {
        return Err("a protected key cut short".into());
    }
    let (salt, rest) = data.split_at(20);
    let (cipher, check) = rest.split_at(rest.len() - 20);
    let password = utf16(key_password);
    let mut stream = Vec::with_capacity(cipher.len());
    let mut digest = salt.to_vec();
    while stream.len() < cipher.len() {
        let mut d = password.clone();
        d.extend_from_slice(&digest);
        digest = crypto::sha1(&d).to_vec();
        stream.extend_from_slice(&digest);
    }
    let plain: Vec<u8> = cipher.iter().zip(&stream).map(|(c, k)| c ^ k).collect();
    let mut d = password;
    d.extend_from_slice(&plain);
    if crypto::sha1(&d) != check {
        return Err("the key's password is wrong".into());
    }
    if chain.is_empty() {
        return Err("the key has no certificate".into());
    }
    Ok(Signer { key: PrivateKey::from_pkcs8(&plain)?, chain: chain.clone() })
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.at..self.at + n).ok_or("a JKS store cut short")?;
        self.at += n;
        Ok(s)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn utf(&mut self) -> Result<String, String> {
        let len = u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize;
        Ok(String::from_utf8_lossy(self.take(len)?).into_owned())
    }
}

// ---- certificates ----

fn tbs(certificate: &[u8]) -> Result<Vec<Value<'_>>, String> {
    let c = der::parse(certificate)?.expect(der::SEQUENCE, "the certificate")?;
    let mut t = c.first().ok_or("an empty certificate")?.expect(der::SEQUENCE, "the certificate's body")?;
    // (without its version, v1's, the fields start one earlier)
    if t.first().is_some_and(|v| v.tag == 0xa0) {
        t.remove(0);
    }
    Ok(t)
}

/// A certificate's SubjectPublicKeyInfo.
pub fn certificate_key(certificate: &[u8]) -> Result<Vec<u8>, String> {
    Ok(tbs(certificate)?.get(5).ok_or("a certificate without its key")?.raw.to_vec())
}

fn certificate_issuer(certificate: &[u8]) -> Result<Vec<u8>, String> {
    Ok(tbs(certificate)?.get(2).ok_or("a certificate without issuer")?.raw.to_vec())
}

fn certificate_subject(certificate: &[u8]) -> Result<Vec<u8>, String> {
    Ok(tbs(certificate)?.get(4).ok_or("a certificate without subject")?.raw.to_vec())
}

/// A certificate's issuer (its DER Name) and serial number (its DER INTEGER), what a PKCS #7 signer names.
pub fn issuer_and_serial(certificate: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let t = tbs(certificate)?;
    Ok((t.get(2).ok_or("no issuer")?.raw.to_vec(), t.first().ok_or("no serial number")?.raw.to_vec()))
}

/// A self-signed certificate of `key` for `subject` (C, O, CN), valid from now for `years`.
pub fn self_signed(
    key: &PrivateKey,
    common_name: &str,
    organisation: &str,
    country: &str,
    years: u32,
) -> Result<Vec<u8>, String> {
    let name = der::seq(&[
        der::set(&[der::seq(&[der::oid("2.5.4.6"), der::tlv(der::PRINTABLE_STRING, country.as_bytes())])]),
        der::set(&[der::seq(&[der::oid("2.5.4.10"), der::tlv(der::PRINTABLE_STRING, organisation.as_bytes())])]),
        der::set(&[der::seq(&[der::oid("2.5.4.3"), der::tlv(der::PRINTABLE_STRING, common_name.as_bytes())])]),
    ]);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut serial = crypto::random_bytes(8)?;
    serial[0] &= 0x7f;
    serial[0] |= 0x01;
    let algorithm = der::seq(&[der::oid(rsa::SHA256_WITH_RSA), der::null()]);
    let tbs = der::seq(&[
        der::explicit(0, &der::small(2)),
        der::uint(&serial),
        algorithm.clone(),
        name.clone(),
        der::seq(&[time(now, 0), time(now, years)]),
        name,
        key.public_key_info(),
    ]);
    let signature = key.sign_sha256(&tbs);
    Ok(der::seq(&[tbs, algorithm, der::bits(&signature)]))
}

/// `secs` (Unix time) `years` later as X.509's UTCTime (before 2050) or GeneralizedTime.
fn time(secs: u64, years: u32) -> Vec<u8> {
    let days = (secs / 86_400) as i64;
    let (y, m, d) = crate::package::archive::civil_from_days(days);
    let y = y + years as i64;
    let rest = secs % 86_400;
    let (hh, mm, ss) = (rest / 3600, rest % 3600 / 60, rest % 60);
    // (29 February in a year that hasn't one: 28 February)
    let d = if m == 2 && d == 29 && !(y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)) { 28 } else { d };
    if y < 2050 {
        der::tlv(der::UTC_TIME, format!("{:02}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z", y % 100).as_bytes())
    } else {
        der::tlv(der::GENERALIZED_TIME, format!("{y:04}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z").as_bytes())
    }
}

/// The debug key store as the SDK's tools make it.
pub fn make_debug_keystore(path: &Path) -> Result<(), String> {
    let key = PrivateKey::generate(2048)?;
    let certificate = self_signed(&key, "Android Debug", "Android", "US", 30)?;
    let signer = Signer { key, chain: vec![certificate] };
    let bytes = write_pkcs12(&signer, DEBUG_ALIAS, DEBUG_PASSWORD)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_store_reads_back() {
        let key = PrivateKey::generate(1024).unwrap();
        let certificate = self_signed(&key, "Android Debug", "Android", "US", 30).unwrap();
        assert_eq!(certificate_key(&certificate).unwrap(), key.public_key_info());
        let signer = Signer { key: key.clone(), chain: vec![certificate.clone()] };
        let bytes = write_pkcs12(&signer, "androiddebugkey", "android").unwrap();
        let read = pkcs12(&bytes, "android", Some("androiddebugkey"), "android").unwrap();
        assert_eq!(read.key, key);
        assert_eq!(read.chain, vec![certificate]);
        assert!(pkcs12(&bytes, "wrong", None, "wrong").unwrap_err().contains("password"));
    }

    /// RFC 7292's key derivation against OpenSSL's (`PKCS12_key_gen_utf8`, SHA-1, ID 1, "smeg").
    #[test]
    fn pkcs12_kdf_vector() {
        let salt = [0x0A, 0x58, 0xCF, 0x64, 0x53, 0x0D, 0x82, 0x3F];
        let key = pkcs12_kdf(Hash::Sha1, "smeg", &salt, 1, 1, 24);
        let hex: String = key.iter().map(|b| format!("{b:02X}")).collect();
        assert_eq!(hex, "8AAAE6297B6CB04642AB5B077851284EB7128F1A2A7FBCA3");
    }

    /// The machine's debug key store, where it has one (keytool's or Android Studio's, PKCS #12 under PBES2).
    #[test]
    fn the_machines_debug_key_reads() {
        let path = debug_keystore();
        if !path.is_file() {
            return;
        }
        let signer = load(&path, DEBUG_PASSWORD, Some(DEBUG_ALIAS), DEBUG_PASSWORD).unwrap();
        assert_eq!(certificate_key(signer.certificate()).unwrap(), signer.key.public_key_info());
    }
}
