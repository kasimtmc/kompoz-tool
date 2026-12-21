//! Unsigned integers of any size, what RSA needs and no more: comparison, addition, subtraction, multiplication,
//! division with remainder (Knuth's algorithm D), modular powers and inverses, and Miller–Rabin for making keys.
//! 32-bit limbs, least significant first, never with zero limbs at the top.

use std::cmp::Ordering;

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Big(Vec<u32>);

impl Big {
    pub fn zero() -> Big {
        Big(Vec::new())
    }

    pub fn from_u64(v: u64) -> Big {
        Big(vec![v as u32, (v >> 32) as u32]).trimmed()
    }

    /// From big-endian bytes (an ASN.1 INTEGER's, a signature's).
    pub fn from_be(bytes: &[u8]) -> Big {
        let mut limbs = Vec::with_capacity(bytes.len().div_ceil(4));
        for chunk in bytes.rchunks(4) {
            let mut word = [0u8; 4];
            word[4 - chunk.len()..].copy_from_slice(chunk);
            limbs.push(u32::from_be_bytes(word));
        }
        Big(limbs).trimmed()
    }

    /// Big-endian bytes, as few as hold it (none for zero).
    pub fn to_be(&self) -> Vec<u8> {
        let mut out: Vec<u8> = self.0.iter().rev().flat_map(|w| w.to_be_bytes()).collect();
        let leading = out.iter().take_while(|&&b| b == 0).count();
        out.drain(..leading);
        out
    }

    /// Big-endian bytes, `len` of them (zeros in front); none if it doesn't fit.
    pub fn to_be_padded(&self, len: usize) -> Option<Vec<u8>> {
        let bytes = self.to_be();
        (bytes.len() <= len).then(|| {
            let mut out = vec![0; len - bytes.len()];
            out.extend_from_slice(&bytes);
            out
        })
    }

    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }

    pub fn is_odd(&self) -> bool {
        self.0.first().is_some_and(|w| w & 1 == 1)
    }

    pub fn bits(&self) -> usize {
        match self.0.last() {
            None => 0,
            Some(top) => self.0.len() * 32 - top.leading_zeros() as usize,
        }
    }

    pub fn bit(&self, i: usize) -> bool {
        self.0.get(i / 32).is_some_and(|w| (w >> (i % 32)) & 1 == 1)
    }

    fn trimmed(mut self) -> Big {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
        self
    }

    pub fn add(&self, other: &Big) -> Big {
        let (long, short) = if self.0.len() >= other.0.len() { (self, other) } else { (other, self) };
        let mut out = Vec::with_capacity(long.0.len() + 1);
        let mut carry = 0u64;
        for (i, &w) in long.0.iter().enumerate() {
            let sum = w as u64 + *short.0.get(i).unwrap_or(&0) as u64 + carry;
            out.push(sum as u32);
            carry = sum >> 32;
        }
        out.push(carry as u32);
        Big(out).trimmed()
    }

    /// `self - other`; `other` must not be larger.
    pub fn sub(&self, other: &Big) -> Big {
        debug_assert!(self >= other);
        let mut out = Vec::with_capacity(self.0.len());
        let mut borrow = 0i64;
        for (i, &w) in self.0.iter().enumerate() {
            let mut d = w as i64 - *other.0.get(i).unwrap_or(&0) as i64 - borrow;
            borrow = 0;
            if d < 0 {
                d += 1 << 32;
                borrow = 1;
            }
            out.push(d as u32);
        }
        Big(out).trimmed()
    }

    pub fn mul(&self, other: &Big) -> Big {
        if self.is_zero() || other.is_zero() {
            return Big::zero();
        }
        let mut out = vec![0u32; self.0.len() + other.0.len()];
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.0.iter().enumerate() {
                let t = a as u64 * b as u64 + out[i + j] as u64 + carry;
                out[i + j] = t as u32;
                carry = t >> 32;
            }
            out[i + other.0.len()] = carry as u32;
        }
        Big(out).trimmed()
    }

    /// The quotient and the remainder of `self / d`; `d` not zero.
    pub fn div_rem(&self, d: &Big) -> (Big, Big) {
        assert!(!d.is_zero(), "division by zero");
        if self < d {
            return (Big::zero(), self.clone());
        }
        if d.0.len() == 1 {
            let d = d.0[0] as u64;
            let mut q = vec![0u32; self.0.len()];
            let mut r = 0u64;
            for i in (0..self.0.len()).rev() {
                let cur = (r << 32) | self.0[i] as u64;
                q[i] = (cur / d) as u32;
                r = cur % d;
            }
            return (Big(q).trimmed(), Big::from_u64(r));
        }
        // Knuth, TAOCP vol. 2, 4.3.1, algorithm D: normalised so the divisor's top bit is set.
        let shift = d.0.last().unwrap().leading_zeros();
        let v = shl_limbs(&d.0, shift);
        let mut u = shl_limbs(&self.0, shift);
        u.push(0);
        if u.len() < self.0.len() + 1 {
            u.resize(self.0.len() + 1, 0);
        }
        let n = v.len();
        let m = u.len() - n - 1;
        let mut q = vec![0u32; m + 1];
        let b = 1u64 << 32;
        for j in (0..=m).rev() {
            let top = ((u[j + n] as u64) << 32) | u[j + n - 1] as u64;
            let mut qhat = top / v[n - 1] as u64;
            let mut rhat = top % v[n - 1] as u64;
            while qhat >= b || qhat as u128 * v[n - 2] as u128 > (((rhat as u128) << 32) | u[j + n - 2] as u128) {
                qhat -= 1;
                rhat += v[n - 1] as u64;
                if rhat >= b {
                    break;
                }
            }
            // u[j..=j+n] -= qhat * v
            let mut borrow = 0i64;
            let mut carry = 0u64;
            for i in 0..n {
                let p = qhat * v[i] as u64 + carry;
                carry = p >> 32;
                let t = u[i + j] as i64 - borrow - (p & 0xffff_ffff) as i64;
                u[i + j] = t as u32;
                borrow = if t < 0 { 1 } else { 0 };
            }
            let t = u[j + n] as i64 - borrow - carry as i64;
            u[j + n] = t as u32;
            if t < 0 {
                // (qhat was one too large: add v back)
                qhat -= 1;
                let mut c = 0u64;
                for i in 0..n {
                    let s = u[i + j] as u64 + v[i] as u64 + c;
                    u[i + j] = s as u32;
                    c = s >> 32;
                }
                u[j + n] = u[j + n].wrapping_add(c as u32);
            }
            q[j] = qhat as u32;
        }
        let r = shr_limbs(&u[..n], shift);
        (Big(q).trimmed(), Big(r).trimmed())
    }

    pub fn rem(&self, m: &Big) -> Big {
        self.div_rem(m).1
    }

    /// `self ^ e mod m`.
    pub fn mod_pow(&self, e: &Big, m: &Big) -> Big {
        let mut result = Big::from_u64(1).rem(m);
        let base = self.rem(m);
        for i in (0..e.bits()).rev() {
            result = result.mul(&result).rem(m);
            if e.bit(i) {
                result = result.mul(&base).rem(m);
            }
        }
        result
    }

    /// The inverse of `self` mod `m` (extended Euclid), if they are coprime.
    pub fn mod_inverse(&self, m: &Big) -> Option<Big> {
        // (r0, r1) the remainders, (t0, t1) the coefficients of self, kept mod m
        let (mut r0, mut r1) = (m.clone(), self.rem(m));
        let (mut t0, mut t1) = (Big::zero(), Big::from_u64(1));
        while !r1.is_zero() {
            let (q, r) = r0.div_rem(&r1);
            r0 = std::mem::replace(&mut r1, r);
            // t0 - q * t1 mod m
            let qt = q.mul(&t1).rem(m);
            let next = if t0 >= qt { t0.sub(&qt) } else { m.sub(&qt.sub(&t0)) };
            t0 = std::mem::replace(&mut t1, next);
        }
        (r0 == Big::from_u64(1)).then_some(t0)
    }

    /// Whether it is (very probably) prime: small primes' trial division, then Miller–Rabin with `rounds` bases from
    /// `random` (each below it).
    pub fn is_probable_prime(&self, rounds: usize, random: &mut dyn FnMut(usize) -> Big) -> bool {
        if self.bits() < 2 {
            return false;
        }
        for &p in SMALL_PRIMES {
            let p = Big::from_u64(p);
            if *self == p {
                return true;
            }
            if self.rem(&p).is_zero() {
                return false;
            }
        }
        let one = Big::from_u64(1);
        let minus_one = self.sub(&one);
        let mut s = 0;
        while !minus_one.bit(s) {
            s += 1;
        }
        let d = shr_big(&minus_one, s);
        'witness: for _ in 0..rounds {
            let a = random(self.bits() - 1).add(&Big::from_u64(2)).rem(&minus_one);
            if a.bits() < 2 {
                continue;
            }
            let mut x = a.mod_pow(&d, self);
            if x == one || x == minus_one {
                continue;
            }
            for _ in 1..s {
                x = x.mul(&x).rem(self);
                if x == minus_one {
                    continue 'witness;
                }
            }
            return false;
        }
        true
    }
}

const SMALL_PRIMES: &[u64] = &[
    2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97, 101, 103, 107, 109,
    113, 127, 131, 137, 139, 149, 151, 157, 163, 167, 173, 179, 181, 191, 193, 197, 199, 211, 223, 227, 229, 233, 239,
    241, 251, 257, 263, 269, 271, 277, 281, 283, 293, 307, 311, 313, 317, 331, 337, 347, 349, 353, 359, 367, 373, 379,
    383, 389, 397, 401, 409, 419, 421, 431, 433, 439, 443, 449, 457, 461, 463, 467, 479, 487, 491, 499, 503, 509, 521,
    523, 541, 547, 557, 563, 569, 571, 577, 587, 593, 599, 601, 607, 613, 617, 619, 631, 641, 643, 647, 653, 659, 661,
    673, 677, 683, 691, 701, 709, 719, 727, 733, 739, 743, 751, 757, 761, 769, 773, 787, 797, 809, 811, 821, 823, 827,
    829, 839, 853, 857, 859, 863, 877, 881, 883, 887, 907, 911, 919, 929, 937, 941, 947, 953, 967, 971, 977, 983, 991,
    997,
];

impl PartialOrd for Big {
    fn partial_cmp(&self, other: &Big) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Big {
    fn cmp(&self, other: &Big) -> Ordering {
        self.0.len().cmp(&other.0.len()).then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }
}

fn shl_limbs(limbs: &[u32], shift: u32) -> Vec<u32> {
    if shift == 0 {
        return limbs.to_vec();
    }
    let mut out = Vec::with_capacity(limbs.len() + 1);
    let mut carry = 0u32;
    for &w in limbs {
        out.push((w << shift) | carry);
        carry = w >> (32 - shift);
    }
    if carry != 0 {
        out.push(carry);
    }
    out
}

fn shr_limbs(limbs: &[u32], shift: u32) -> Vec<u32> {
    if shift == 0 {
        return limbs.to_vec();
    }
    let mut out = vec![0u32; limbs.len()];
    for i in 0..limbs.len() {
        let high = limbs.get(i + 1).map_or(0, |w| w << (32 - shift));
        out[i] = (limbs[i] >> shift) | high;
    }
    out
}

fn shr_big(v: &Big, bits: usize) -> Big {
    let limbs = &v.0[(bits / 32).min(v.0.len())..];
    Big(shr_limbs(limbs, (bits % 32) as u32)).trimmed()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big(hex: &str) -> Big {
        let hex = if hex.len() % 2 == 1 { format!("0{hex}") } else { hex.to_string() };
        Big::from_be(
            &(0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect::<Vec<_>>(),
        )
    }

    #[test]
    fn arithmetic_agrees_with_u128() {
        let values: [u128; 7] = [0, 1, 0xffff_ffff, 0x1_0000_0000, 0xdead_beef_1234_5678_9abc, u64::MAX as u128, 7];
        for &a in &values {
            for &b in &values {
                let (x, y) = (Big::from_be(&a.to_be_bytes()), Big::from_be(&b.to_be_bytes()));
                assert_eq!(x.add(&y), Big::from_be(&(a + b).to_be_bytes()));
                if a >= b {
                    assert_eq!(x.sub(&y), Big::from_be(&(a - b).to_be_bytes()));
                }
                if let Some(quotient) = a.checked_div(b) {
                    let (q, r) = x.div_rem(&y);
                    assert_eq!((q, r), (Big::from_be(&quotient.to_be_bytes()), Big::from_be(&(a % b).to_be_bytes())));
                }
                if a < (1 << 64) && b < (1 << 64) {
                    assert_eq!(x.mul(&y), Big::from_be(&(a * b).to_be_bytes()));
                }
            }
        }
    }

    #[test]
    fn long_division_and_powers() {
        // (2^255 - 19)^2 / (2^127 - 1), checked by multiplying back
        let p = big("7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed");
        let m = big("7fffffffffffffffffffffffffffffff");
        let sq = p.mul(&p);
        let (q, r) = sq.div_rem(&m);
        assert!(r < m);
        assert_eq!(q.mul(&m).add(&r), sq);
        // Fermat: a^(p-1) = 1 mod p for the prime p
        let a = big("123456789abcdef");
        assert_eq!(a.mod_pow(&p.sub(&Big::from_u64(1)), &p), Big::from_u64(1));
        let inv = a.mod_inverse(&p).unwrap();
        assert_eq!(a.mul(&inv).rem(&p), Big::from_u64(1));
        let mut seed = 1u64;
        let mut random = |bits: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            Big::from_u64(seed).rem(&Big::from_u64(1).add(&Big::from_u64(1 << bits.min(62))))
        };
        assert!(p.is_probable_prime(8, &mut random));
        assert!(!p.mul(&m).is_probable_prime(8, &mut random));
    }

    #[test]
    fn bytes_round_trip() {
        let v = big("0102030405060708090a");
        assert_eq!(v.to_be(), vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(v.to_be_padded(12).unwrap()[..2], [0, 0]);
        assert_eq!(Big::from_be(&[0, 0, 0]), Big::zero());
    }
}
