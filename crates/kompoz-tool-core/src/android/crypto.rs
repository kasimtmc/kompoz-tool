//! The symmetric cryptography Android's key stores are locked with, and nothing more: SHA-1 (FIPS 180-4; JKS's
//! key protector, PKCS #12's older MACs), HMAC (RFC 2104) over SHA-1 or SHA-256, PBKDF2 (RFC 8018) and AES (FIPS
//! 197) in CBC mode with PKCS #7 padding — what a PKCS #12 file's PBES2 shrouds keys and certificates with (keytool's
//! and Android Studio's since JDK 12). SHA-256 is KompozR's (`crate::sha256`: kompoz-api-index's).

/// A hash function of the two the key stores use.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hash {
    Sha1,
    Sha256,
}

impl Hash {
    pub fn digest(self, data: &[u8]) -> Vec<u8> {
        match self {
            Hash::Sha1 => sha1(data).to_vec(),
            Hash::Sha256 => {
                let mut h = crate::sha256::Sha256::new();
                h.update(data);
                h.digest().to_vec()
            }
        }
    }

    #[allow(clippy::len_without_is_empty)]
    pub fn len(self) -> usize {
        match self {
            Hash::Sha1 => 20,
            Hash::Sha256 => 32,
        }
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = crate::sha256::Sha256::new();
    h.update(data);
    h.digest()
}

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in message.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hmac(hash: Hash, key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut k = if key.len() > 64 { hash.digest(key) } else { key.to_vec() };
    k.resize(64, 0);
    let mut inner: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    inner.extend_from_slice(data);
    let mut outer: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    outer.extend_from_slice(&hash.digest(&inner));
    hash.digest(&outer)
}

pub fn pbkdf2(hash: Hash, password: &[u8], salt: &[u8], iterations: u32, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut block = 1u32;
    while out.len() < len {
        let mut s = salt.to_vec();
        s.extend_from_slice(&block.to_be_bytes());
        let mut u = hmac(hash, password, &s);
        let mut t = u.clone();
        for _ in 1..iterations {
            u = hmac(hash, password, &u);
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        out.extend_from_slice(&t);
        block += 1;
    }
    out.truncate(len);
    out
}

/// AES with a 128-, 192- or 256-bit key.
pub struct Aes {
    round_keys: Vec<[u8; 16]>,
}

const SBOX: [u8; 256] = {
    // (the S-box computed at compile time: the multiplicative inverse in GF(2^8), then the affine map)
    let mut sbox = [0u8; 256];
    let mut p: u8 = 1;
    let mut q: u8 = 1;
    loop {
        // p * 3
        p = p ^ (p << 1) ^ (if p & 0x80 != 0 { 0x1b } else { 0 });
        // q / 3
        q ^= q << 1;
        q ^= q << 2;
        q ^= q << 4;
        if q & 0x80 != 0 {
            q ^= 0x09;
        }
        let x = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4);
        sbox[p as usize] = x ^ 0x63;
        if p == 1 {
            break;
        }
    }
    sbox[0] = 0x63;
    sbox
};

const INV_SBOX: [u8; 256] = {
    let mut inv = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        inv[SBOX[i] as usize] = i as u8;
        i += 1;
    }
    inv
};

fn xtime(b: u8) -> u8 {
    (b << 1) ^ if b & 0x80 != 0 { 0x1b } else { 0 }
}

fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0;
    while b != 0 {
        if b & 1 != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

impl Aes {
    pub fn new(key: &[u8]) -> Result<Aes, String> {
        let nk = match key.len() {
            16 | 24 | 32 => key.len() / 4,
            n => return Err(format!("an AES key of {n} bytes")),
        };
        let rounds = nk + 6;
        let mut words: Vec<[u8; 4]> = key.chunks(4).map(|c| c.try_into().unwrap()).collect();
        let mut rcon = 1u8;
        for i in nk..4 * (rounds + 1) {
            let mut t = words[i - 1];
            if i % nk == 0 {
                t = [SBOX[t[1] as usize] ^ rcon, SBOX[t[2] as usize], SBOX[t[3] as usize], SBOX[t[0] as usize]];
                rcon = xtime(rcon);
            } else if nk > 6 && i % nk == 4 {
                t = t.map(|b| SBOX[b as usize]);
            }
            let prev = words[i - nk];
            words.push([prev[0] ^ t[0], prev[1] ^ t[1], prev[2] ^ t[2], prev[3] ^ t[3]]);
        }
        let round_keys = words.chunks(4).map(|c| c.concat().try_into().unwrap()).collect();
        Ok(Aes { round_keys })
    }

    pub fn encrypt_block(&self, block: &mut [u8; 16]) {
        let last = self.round_keys.len() - 1;
        xor(block, &self.round_keys[0]);
        for r in 1..=last {
            block.iter_mut().for_each(|b| *b = SBOX[*b as usize]);
            shift_rows(block);
            if r != last {
                for c in 0..4 {
                    let col = [block[4 * c], block[4 * c + 1], block[4 * c + 2], block[4 * c + 3]];
                    for i in 0..4 {
                        block[4 * c + i] =
                            gmul(col[i], 2) ^ gmul(col[(i + 1) % 4], 3) ^ col[(i + 2) % 4] ^ col[(i + 3) % 4];
                    }
                }
            }
            xor(block, &self.round_keys[r]);
        }
    }

    pub fn decrypt_block(&self, block: &mut [u8; 16]) {
        let last = self.round_keys.len() - 1;
        xor(block, &self.round_keys[last]);
        for r in (0..last).rev() {
            inv_shift_rows(block);
            block.iter_mut().for_each(|b| *b = INV_SBOX[*b as usize]);
            xor(block, &self.round_keys[r]);
            if r != 0 {
                for c in 0..4 {
                    let col = [block[4 * c], block[4 * c + 1], block[4 * c + 2], block[4 * c + 3]];
                    for i in 0..4 {
                        block[4 * c + i] = gmul(col[i], 14)
                            ^ gmul(col[(i + 1) % 4], 11)
                            ^ gmul(col[(i + 2) % 4], 13)
                            ^ gmul(col[(i + 3) % 4], 9);
                    }
                }
            }
        }
    }

    /// CBC with PKCS #7 padding.
    pub fn encrypt_cbc(&self, iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
        let pad = 16 - data.len() % 16;
        let mut plain = data.to_vec();
        plain.extend(std::iter::repeat_n(pad as u8, pad));
        let mut prev = *iv;
        let mut out = Vec::with_capacity(plain.len());
        for chunk in plain.chunks(16) {
            let mut block: [u8; 16] = chunk.try_into().unwrap();
            xor(&mut block, &prev);
            self.encrypt_block(&mut block);
            out.extend_from_slice(&block);
            prev = block;
        }
        out
    }

    /// CBC with PKCS #7 padding; an error where the padding is wrong (the password, most often).
    pub fn decrypt_cbc(&self, iv: &[u8; 16], data: &[u8]) -> Result<Vec<u8>, String> {
        if data.is_empty() || !data.len().is_multiple_of(16) {
            return Err("encrypted data not a whole number of AES blocks".into());
        }
        let mut prev = *iv;
        let mut out = Vec::with_capacity(data.len());
        for chunk in data.chunks(16) {
            let cipher: [u8; 16] = chunk.try_into().unwrap();
            let mut block = cipher;
            self.decrypt_block(&mut block);
            xor(&mut block, &prev);
            out.extend_from_slice(&block);
            prev = cipher;
        }
        let pad = *out.last().unwrap() as usize;
        if pad == 0 || pad > 16 || out[out.len() - pad..].iter().any(|&b| b as usize != pad) {
            return Err("the decrypted data's padding is wrong (a wrong password?)".into());
        }
        out.truncate(out.len() - pad);
        Ok(out)
    }
}

fn xor(block: &mut [u8; 16], key: &[u8; 16]) {
    block.iter_mut().zip(key).for_each(|(a, b)| *a ^= b);
}

fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[4 * c + r] = t[4 * ((c + r) % 4) + r];
        }
    }
}

fn inv_shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[4 * ((c + r) % 4) + r] = t[4 * c + r];
        }
    }
}

/// Random bytes from the system (`/dev/urandom`; `RtlGenRandom` on Windows).
pub fn random_bytes(n: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; n];
    #[cfg(windows)]
    {
        #[link(name = "advapi32")]
        unsafe extern "system" {
            #[link_name = "SystemFunction036"]
            fn rtl_gen_random(buffer: *mut u8, length: u32) -> u8;
        }
        // SAFETY: the buffer is `n` bytes long and writable.
        if unsafe { rtl_gen_random(out.as_mut_ptr(), n as u32) } == 0 {
            return Err("the system gave no random bytes".into());
        }
    }
    #[cfg(not(windows))]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut out))
            .map_err(|e| format!("/dev/urandom: {e}"))?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    fn sha1_vectors() {
        assert_eq!(hex(&sha1(b"abc")), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(hex(&sha1(b"")), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        assert_eq!(hex(&sha1(long)), "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn hmac_and_pbkdf2_vectors() {
        // RFC 4231 case 2, RFC 2202 case 2
        assert_eq!(
            hex(&hmac(Hash::Sha256, b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            hex(&hmac(Hash::Sha1, b"Jefe", b"what do ya want for nothing?")),
            "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"
        );
        // RFC 6070 case 2; PBKDF2-HMAC-SHA256's common vector
        assert_eq!(hex(&pbkdf2(Hash::Sha1, b"password", b"salt", 2, 20)), "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957");
        assert_eq!(
            hex(&pbkdf2(Hash::Sha256, b"password", b"salt", 2, 32)),
            "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43"
        );
    }

    #[test]
    fn aes_vectors() {
        // FIPS 197 appendix C.1 and C.3
        for (key, cipher) in [
            ("000102030405060708090a0b0c0d0e0f", "69c4e0d86a7b0430d8cdb78070b4c55a"),
            ("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f", "8ea2b7ca516745bfeafc49904b496089"),
        ] {
            let aes = Aes::new(&unhex(key)).unwrap();
            let mut block: [u8; 16] = unhex("00112233445566778899aabbccddeeff").try_into().unwrap();
            aes.encrypt_block(&mut block);
            assert_eq!(hex(&block), cipher);
            aes.decrypt_block(&mut block);
            assert_eq!(hex(&block), "00112233445566778899aabbccddeeff");
        }
        let aes = Aes::new(&[7; 32]).unwrap();
        let iv = [9; 16];
        for len in [0, 1, 15, 16, 17, 100] {
            let data: Vec<u8> = (0..len as u8).collect();
            assert_eq!(aes.decrypt_cbc(&iv, &aes.encrypt_cbc(&iv, &data)).unwrap(), data);
        }
    }
}
