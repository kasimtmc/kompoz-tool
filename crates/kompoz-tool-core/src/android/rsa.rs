//! RSA as APK signing uses it: a private key read from PKCS #1 / PKCS #8, signatures by PKCS #1 v1.5 with SHA-256
//! (what APK Signature Scheme v2/v3's algorithm 0x0103 and a JAR's SHA256withRSA are), keys made for the debug key
//! store (65537, two primes found by Miller–Rabin), and the public key in the forms certificates carry.

use super::bigint::Big;
use super::der;

pub const RSA_ENCRYPTION: &str = "1.2.840.113549.1.1.1";
pub const SHA256_WITH_RSA: &str = "1.2.840.113549.1.1.11";
pub const SHA256: &str = "2.16.840.1.101.3.4.2.1";

#[derive(Clone, Debug, PartialEq)]
pub struct PrivateKey {
    pub n: Big,
    pub e: Big,
    pub d: Big,
    pub p: Big,
    pub q: Big,
    pub dp: Big,
    pub dq: Big,
    pub qinv: Big,
}

impl PrivateKey {
    /// From a PKCS #8 PrivateKeyInfo (an RSA key's; others are said to be unsupported).
    pub fn from_pkcs8(der_bytes: &[u8]) -> Result<PrivateKey, String> {
        let info = der::parse(der_bytes)?;
        let c = info.expect(der::SEQUENCE, "the private key")?;
        let algorithm = c.get(1).ok_or("the private key: no algorithm")?.children()?;
        let oid = algorithm.first().ok_or("the private key: no algorithm")?.oid()?;
        if oid != RSA_ENCRYPTION {
            return Err(format!(
                "the key is not an RSA key (algorithm {oid}; an EC key, most likely): the tool signs with RSA keys \
                 (what keytool makes by default and the debug key is)"
            ));
        }
        let inner = c.get(2).ok_or("the private key: no key")?;
        if inner.tag != der::OCTET_STRING {
            return Err("the private key: no key".into());
        }
        PrivateKey::from_pkcs1(inner.content)
    }

    /// From a PKCS #1 RSAPrivateKey.
    pub fn from_pkcs1(der_bytes: &[u8]) -> Result<PrivateKey, String> {
        let k = der::parse(der_bytes)?.expect(der::SEQUENCE, "the RSA key")?;
        if k.len() < 9 {
            return Err("the RSA key: too few numbers".into());
        }
        let n = |i: usize| -> Result<Big, String> { Ok(Big::from_be(k[i].unsigned()?)) };
        Ok(PrivateKey { n: n(1)?, e: n(2)?, d: n(3)?, p: n(4)?, q: n(5)?, dp: n(6)?, dq: n(7)?, qinv: n(8)? })
    }

    pub fn to_pkcs8(&self) -> Vec<u8> {
        let numbers = [&self.n, &self.e, &self.d, &self.p, &self.q, &self.dp, &self.dq, &self.qinv];
        let mut fields = vec![der::small(0)];
        fields.extend(numbers.iter().map(|b| der::uint(&b.to_be())));
        der::seq(&[der::small(0), der::seq(&[der::oid(RSA_ENCRYPTION), der::null()]), der::octets(&der::seq(&fields))])
    }

    /// The SubjectPublicKeyInfo of its public half.
    pub fn public_key_info(&self) -> Vec<u8> {
        let public = der::seq(&[der::uint(&self.n.to_be()), der::uint(&self.e.to_be())]);
        der::seq(&[der::seq(&[der::oid(RSA_ENCRYPTION), der::null()]), der::bits(&public)])
    }

    pub fn size(&self) -> usize {
        self.n.bits().div_ceil(8)
    }

    /// PKCS #1 v1.5 signature of `data`'s SHA-256.
    pub fn sign_sha256(&self, data: &[u8]) -> Vec<u8> {
        let digest = super::crypto::sha256(data);
        let info = der::seq(&[der::seq(&[der::oid(SHA256), der::null()]), der::octets(&digest)]);
        let k = self.size();
        let mut em = vec![0u8, 1];
        em.extend(std::iter::repeat_n(0xff, k - info.len() - 3));
        em.push(0);
        em.extend_from_slice(&info);
        let m = Big::from_be(&em);
        // (by the Chinese remainder theorem)
        let m1 = m.mod_pow(&self.dp, &self.p);
        let m2 = m.mod_pow(&self.dq, &self.q);
        let m2p = m2.rem(&self.p);
        let diff = if m1 >= m2p { m1.sub(&m2p) } else { m1.add(&self.p).sub(&m2p) };
        let h = self.qinv.mul(&diff).rem(&self.p);
        let s = m2.add(&h.mul(&self.q));
        s.to_be_padded(k).expect("a signature as long as the modulus")
    }

    /// A new key of `bits` (2048 for the debug key), e = 65537.
    pub fn generate(bits: usize) -> Result<PrivateKey, String> {
        let e = Big::from_u64(65537);
        let one = Big::from_u64(1);
        loop {
            let p = prime(bits / 2, &e)?;
            let q = prime(bits / 2, &e)?;
            if p == q {
                continue;
            }
            let (p, q) = if p > q { (p, q) } else { (q, p) };
            let n = p.mul(&q);
            if n.bits() != bits {
                continue;
            }
            let phi = p.sub(&one).mul(&q.sub(&one));
            let Some(d) = e.mod_inverse(&phi) else { continue };
            let dp = d.rem(&p.sub(&one));
            let dq = d.rem(&q.sub(&one));
            let Some(qinv) = q.mod_inverse(&p) else { continue };
            return Ok(PrivateKey { n, e, d, p, q, dp, dq, qinv });
        }
    }
}

/// A random number below 2^bits.
fn random(bits: usize) -> Result<Big, String> {
    let mut b = super::crypto::random_bytes(bits.div_ceil(8))?;
    let extra = b.len() * 8 - bits;
    if let Some(top) = b.first_mut() {
        *top &= 0xff >> extra;
    }
    Ok(Big::from_be(&b))
}

/// A prime of exactly `bits` (a multiple of 8) with its top two bits set, `p - 1` coprime to `e` (a prime).
fn prime(bits: usize, e: &Big) -> Result<Big, String> {
    let one = Big::from_u64(1);
    loop {
        let mut c = super::crypto::random_bytes(bits / 8)?;
        c[0] |= 0xc0;
        *c.last_mut().unwrap() |= 1;
        let c = Big::from_be(&c);
        if c.sub(&one).rem(e).is_zero() {
            continue;
        }
        let mut failed = None;
        let mut bases = |bits: usize| {
            random(bits).unwrap_or_else(|err| {
                failed = Some(err);
                Big::zero()
            })
        };
        let prime = c.is_probable_prime(40, &mut bases);
        if let Some(err) = failed {
            return Err(err);
        }
        if prime {
            return Ok(c);
        }
    }
}

/// Whether `signature` is the PKCS #1 v1.5 SHA-256 signature of `data` by the key whose modulus and exponent these
/// are (the tool's own check of what it signed).
pub fn verify_sha256(n: &Big, e: &Big, data: &[u8], signature: &[u8]) -> bool {
    let m = Big::from_be(signature).mod_pow(e, n);
    let digest = super::crypto::sha256(data);
    let info = der::seq(&[der::seq(&[der::oid(SHA256), der::null()]), der::octets(&digest)]);
    let k = n.bits().div_ceil(8);
    let Some(em) = m.to_be_padded(k) else { return false };
    em.len() > info.len() + 11
        && em[0] == 0
        && em[1] == 1
        && em[2..k - info.len() - 1].iter().all(|&b| b == 0xff)
        && em[k - info.len() - 1] == 0
        && em[k - info.len()..] == info[..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_key_signs_and_its_signature_verifies() {
        let key = PrivateKey::generate(1024).unwrap();
        assert_eq!(key.n.bits(), 1024);
        let signature = key.sign_sha256(b"KompozR");
        assert_eq!(signature.len(), 128);
        assert!(verify_sha256(&key.n, &key.e, b"KompozR", &signature));
        assert!(!verify_sha256(&key.n, &key.e, b"KompozR!", &signature));
        // (the plain exponent agrees with the CRT's)
        let digest_block = Big::from_be(&signature).mod_pow(&key.e, &key.n);
        assert_eq!(digest_block.mod_pow(&key.d, &key.n), Big::from_be(&signature));
        assert_eq!(PrivateKey::from_pkcs8(&key.to_pkcs8()).unwrap(), key);
    }
}
