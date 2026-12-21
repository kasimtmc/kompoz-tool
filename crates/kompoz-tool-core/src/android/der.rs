//! ASN.1's DER, read and written: what certificates, PKCS #8 keys, PKCS #12 stores and PKCS #7 signatures are made of.

/// A value read: its tag byte, its contents, and its whole encoding.
#[derive(Clone, Copy, Debug)]
pub struct Value<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    pub raw: &'a [u8],
}

pub const INTEGER: u8 = 0x02;
pub const BIT_STRING: u8 = 0x03;
pub const OCTET_STRING: u8 = 0x04;
pub const NULL: u8 = 0x05;
pub const OID: u8 = 0x06;
pub const UTF8_STRING: u8 = 0x0c;
pub const PRINTABLE_STRING: u8 = 0x13;
pub const UTC_TIME: u8 = 0x17;
pub const GENERALIZED_TIME: u8 = 0x18;
pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;

/// The first value of `bytes`, and what follows it.
pub fn read(bytes: &[u8]) -> Result<(Value<'_>, &[u8]), String> {
    let bad = || "malformed DER".to_string();
    let tag = *bytes.first().ok_or_else(bad)?;
    if tag & 0x1f == 0x1f {
        return Err("DER with a multi-byte tag".into());
    }
    let first = *bytes.get(1).ok_or_else(bad)?;
    let (len, header) = if first < 0x80 {
        (first as usize, 2)
    } else {
        let n = (first & 0x7f) as usize;
        if n == 0 || n > 4 {
            return Err("DER with an indefinite or huge length".into());
        }
        let len = bytes.get(2..2 + n).ok_or_else(bad)?.iter().fold(0usize, |a, &b| (a << 8) | b as usize);
        (len, 2 + n)
    };
    let end = header.checked_add(len).filter(|&e| e <= bytes.len()).ok_or_else(bad)?;
    Ok((Value { tag, content: &bytes[header..end], raw: &bytes[..end] }, &bytes[end..]))
}

/// The one value `bytes` is (nothing after it).
pub fn parse(bytes: &[u8]) -> Result<Value<'_>, String> {
    let (v, rest) = read(bytes)?;
    if !rest.is_empty() {
        return Err("DER with bytes after its value".into());
    }
    Ok(v)
}

impl<'a> Value<'a> {
    /// Its children (a SEQUENCE's, a SET's, a constructed context tag's).
    pub fn children(&self) -> Result<Vec<Value<'a>>, String> {
        let mut out = Vec::new();
        let mut rest = self.content;
        while !rest.is_empty() {
            let (v, r) = read(rest)?;
            out.push(v);
            rest = r;
        }
        Ok(out)
    }

    /// Its children, checking its tag first.
    pub fn expect(&self, tag: u8, what: &str) -> Result<Vec<Value<'a>>, String> {
        if self.tag != tag {
            return Err(format!("{what}: tag {:#04x}, not {tag:#04x}", self.tag));
        }
        self.children()
    }

    /// An OBJECT IDENTIFIER's dotted text.
    pub fn oid(&self) -> Result<String, String> {
        if self.tag != OID || self.content.is_empty() {
            return Err("not an OBJECT IDENTIFIER".into());
        }
        let mut parts = vec![(self.content[0] / 40) as u64, (self.content[0] % 40) as u64];
        let mut n = 0u64;
        for &b in &self.content[1..] {
            n = (n << 7) | (b & 0x7f) as u64;
            if b & 0x80 == 0 {
                parts.push(n);
                n = 0;
            }
        }
        Ok(parts.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
    }

    /// An INTEGER's value as an unsigned number (big-endian bytes, no sign byte).
    pub fn unsigned(&self) -> Result<&'a [u8], String> {
        if self.tag != INTEGER {
            return Err("not an INTEGER".into());
        }
        let mut c = self.content;
        while c.len() > 1 && c[0] == 0 {
            c = &c[1..];
        }
        Ok(c)
    }

    pub fn small_int(&self) -> Result<u64, String> {
        let bytes = self.unsigned()?;
        if bytes.len() > 8 {
            return Err("an INTEGER too large".into());
        }
        Ok(bytes.iter().fold(0, |a, &b| (a << 8) | b as u64))
    }
}

pub fn tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = content.len();
    if len < 0x80 {
        out.push(len as u8);
    } else {
        let bytes: Vec<u8> = len.to_be_bytes().into_iter().skip_while(|&b| b == 0).collect();
        out.push(0x80 | bytes.len() as u8);
        out.extend_from_slice(&bytes);
    }
    out.extend_from_slice(content);
    out
}

pub fn seq(children: &[Vec<u8>]) -> Vec<u8> {
    tlv(SEQUENCE, &children.concat())
}

/// A SET OF, its elements in DER's order (by their encodings).
pub fn set(children: &[Vec<u8>]) -> Vec<u8> {
    let mut sorted = children.to_vec();
    sorted.sort();
    tlv(SET, &sorted.concat())
}

/// An unsigned number (big-endian bytes) as an INTEGER.
pub fn uint(bytes: &[u8]) -> Vec<u8> {
    let mut b: Vec<u8> = bytes.iter().copied().skip_while(|&b| b == 0).collect();
    if b.is_empty() || b[0] & 0x80 != 0 {
        b.insert(0, 0);
    }
    tlv(INTEGER, &b)
}

pub fn small(v: u64) -> Vec<u8> {
    uint(&v.to_be_bytes())
}

pub fn oid(dotted: &str) -> Vec<u8> {
    let parts: Vec<u64> = dotted.split('.').map(|p| p.parse().expect("an OID's part")).collect();
    let mut content = vec![(parts[0] * 40 + parts[1]) as u8];
    for &p in &parts[2..] {
        let mut groups = vec![(p & 0x7f) as u8];
        let mut v = p >> 7;
        while v > 0 {
            groups.push(0x80 | (v & 0x7f) as u8);
            v >>= 7;
        }
        content.extend(groups.iter().rev());
    }
    tlv(OID, &content)
}

pub fn null() -> Vec<u8> {
    vec![NULL, 0]
}

pub fn octets(bytes: &[u8]) -> Vec<u8> {
    tlv(OCTET_STRING, bytes)
}

pub fn bits(bytes: &[u8]) -> Vec<u8> {
    let mut content = vec![0];
    content.extend_from_slice(bytes);
    tlv(BIT_STRING, &content)
}

/// `[n]` EXPLICIT (constructed, context-specific).
pub fn explicit(n: u8, inner: &[u8]) -> Vec<u8> {
    tlv(0xa0 | n, inner)
}

/// `[n]` IMPLICIT of a constructed value: its tag replaced.
pub fn implicit_constructed(n: u8, value: &[u8]) -> Vec<u8> {
    let (v, _) = read(value).expect("a DER value");
    tlv(0xa0 | n, v.content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let encoded = seq(&[oid("1.2.840.113549.1.1.11"), null(), uint(&[0x80, 1]), small(0), octets(&[0; 200])]);
        let v = parse(&encoded).unwrap();
        let c = v.expect(SEQUENCE, "test").unwrap();
        assert_eq!(c[0].oid().unwrap(), "1.2.840.113549.1.1.11");
        assert_eq!(c[1].tag, NULL);
        assert_eq!(c[2].content, &[0, 0x80, 1]);
        assert_eq!(c[2].unsigned().unwrap(), &[0x80, 1]);
        assert_eq!(c[3].small_int().unwrap(), 0);
        assert_eq!(c[4].content.len(), 200);
        assert_eq!(oid("2.5.4.3"), vec![6, 3, 0x55, 4, 3]);
    }
}
