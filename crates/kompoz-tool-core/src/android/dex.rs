//! Dex files written by the tool, what the Gradle-free build needs of Java's and no more (no JDK, javac or d8):
//!
//! - the R classes of every package of the app's bridges (KompozR's Android modules and the AndroidX libraries they
//!   use): `<package>.R$<type>` with a `public static final int` for each resource (its value the id aapt2's link
//!   gave it, in the class's static values) and, for `styleable`, the `int[]` arrays (filled by the class's
//!   `<clinit>`: `new-array`, `fill-array-data`, `sput-object`). The bridges' own dex has no R classes (an AAR's
//!   classes never have: the app's build makes them, once the ids are known);
//! - the app's activity where its manifest names one of its own (`kompoz new`'s `MainActivity`, a subclass of
//!   KompozActivity with nothing in it): a class whose constructor calls its superclass's.
//!
//! Version 035 (every Android). Classes are put in as many files as the 65,536 ids' limits need.

use std::collections::{BTreeMap, BTreeSet, HashMap};

pub const ACC_PUBLIC: u32 = 0x1;
pub const ACC_STATIC: u32 = 0x8;
pub const ACC_FINAL: u32 = 0x10;
pub const ACC_CONSTRUCTOR: u32 = 0x10000;

/// A class to write; types as descriptors (`Ldev/kompozr/R$string;`, `I`, `[I`).
#[derive(Clone, Debug)]
pub struct Class {
    pub name: String,
    pub superclass: String,
    pub access: u32,
    pub static_fields: Vec<Field>,
    pub direct_methods: Vec<Method>,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub access: u32,
    /// An `int` field's value (others: none, set by `<clinit>` or left null).
    pub value: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct Method {
    pub name: String,
    pub returns: String,
    pub access: u32,
    pub registers: u16,
    pub ins: u16,
    pub outs: u16,
    pub code: Vec<Insn>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FieldRef {
    pub class: String,
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MethodRef {
    pub class: String,
    pub name: String,
    pub returns: String,
}

/// The instructions written (registers below 256).
#[derive(Clone, Debug)]
pub enum Insn {
    /// `const vA, #value`
    Const(u8, i32),
    /// `new-array vA, vB, type` (vA, vB below 16)
    NewArray(u8, u8, String),
    /// `fill-array-data vA, <payload of ints>`
    FillIntArray(u8, Vec<i32>),
    /// `sput-object vA, field`
    SputObject(u8, FieldRef),
    /// `invoke-direct {vA}, method` (a method of no parameters)
    InvokeDirect(u8, MethodRef),
    ReturnVoid,
}

/// The descriptor of a class named with dots (`dev.kompozr.R$string` → `Ldev/kompozr/R$string;`).
pub fn descriptor(dotted: &str) -> String {
    format!("L{};", dotted.replace('.', "/"))
}

/// The R classes of `package` for `symbols` (an R.txt's lines as aapt2 writes them: `int string app_name 0x7f0e0001`,
/// `int[] styleable View { 0x0101, 0x0102 }`, `int styleable View_a 0`).
pub fn r_classes(package: &str, symbols: &[Symbol]) -> Vec<Class> {
    let mut by_type: BTreeMap<&str, Vec<&Symbol>> = BTreeMap::new();
    for s in symbols {
        by_type.entry(s.kind.as_str()).or_default().push(s);
    }
    let outer = format!("{package}.R");
    let mut classes = vec![Class {
        name: descriptor(&outer),
        superclass: "Ljava/lang/Object;".into(),
        access: ACC_PUBLIC | ACC_FINAL,
        static_fields: Vec::new(),
        direct_methods: Vec::new(),
    }];
    for (kind, list) in by_type {
        let class = descriptor(&format!("{outer}${kind}"));
        let mut fields = Vec::new();
        let mut clinit = Vec::new();
        let mut seen = BTreeSet::new();
        for s in list {
            if !seen.insert(s.name.clone()) {
                continue;
            }
            match &s.value {
                SymbolValue::Int(v) => fields.push(Field {
                    name: s.name.clone(),
                    ty: "I".into(),
                    access: ACC_PUBLIC | ACC_STATIC | ACC_FINAL,
                    value: Some(*v),
                }),
                SymbolValue::Array(values) => {
                    fields.push(Field {
                        name: s.name.clone(),
                        ty: "[I".into(),
                        access: ACC_PUBLIC | ACC_STATIC | ACC_FINAL,
                        value: None,
                    });
                    clinit.push(Insn::Const(1, values.len() as i32));
                    clinit.push(Insn::NewArray(0, 1, "[I".into()));
                    if !values.is_empty() {
                        clinit.push(Insn::FillIntArray(0, values.clone()));
                    }
                    clinit.push(Insn::SputObject(
                        0,
                        FieldRef { class: class.clone(), name: s.name.clone(), ty: "[I".into() },
                    ));
                }
            }
        }
        let mut methods = Vec::new();
        if !clinit.is_empty() {
            clinit.push(Insn::ReturnVoid);
            methods.push(Method {
                name: "<clinit>".into(),
                returns: "V".into(),
                access: ACC_STATIC | ACC_CONSTRUCTOR,
                registers: 2,
                ins: 0,
                outs: 0,
                code: clinit,
            });
        }
        classes.push(Class {
            name: class,
            superclass: "Ljava/lang/Object;".into(),
            access: ACC_PUBLIC | ACC_STATIC | ACC_FINAL,
            static_fields: fields,
            direct_methods: methods,
        });
    }
    classes
}

/// A class `name` (dotted) extending `superclass` (dotted) with only a constructor calling its superclass's.
pub fn subclass(name: &str, superclass: &str) -> Class {
    let sup = descriptor(superclass);
    Class {
        name: descriptor(name),
        superclass: sup.clone(),
        access: ACC_PUBLIC,
        static_fields: Vec::new(),
        direct_methods: vec![Method {
            name: "<init>".into(),
            returns: "V".into(),
            access: ACC_PUBLIC | ACC_CONSTRUCTOR,
            registers: 1,
            ins: 1,
            outs: 1,
            code: vec![
                Insn::InvokeDirect(0, MethodRef { class: sup, name: "<init>".into(), returns: "V".into() }),
                Insn::ReturnVoid,
            ],
        }],
    }
}

/// An R.txt symbol.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub kind: String,
    pub name: String,
    pub value: SymbolValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SymbolValue {
    Int(i32),
    Array(Vec<i32>),
}

/// An R.txt's symbols (aapt2's `--output-text-symbols`, an AAR's R.txt).
pub fn parse_r_txt(text: &str) -> Result<Vec<Symbol>, String> {
    let number = |s: &str| -> Result<i32, String> {
        let s = s.trim().trim_end_matches(',');
        let v = if let Some(hex) = s.strip_prefix("0x") { i64::from_str_radix(hex, 16) } else { s.parse::<i64>() };
        v.map(|v| v as i32).map_err(|_| format!("R.txt: `{s}` isn't a number"))
    };
    let mut out = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let mut parts = line.splitn(4, ' ');
        let (Some(java), Some(kind), Some(name), Some(rest)) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("R.txt: `{line}`"));
        };
        let value = match java {
            "int" => SymbolValue::Int(number(rest)?),
            "int[]" => {
                let inner = rest.trim().trim_start_matches('{').trim_end_matches('}');
                SymbolValue::Array(
                    inner.split(',').filter(|v| !v.trim().is_empty()).map(number).collect::<Result<_, _>>()?,
                )
            }
            other => return Err(format!("R.txt: a symbol of type {other}")),
        };
        out.push(Symbol { kind: kind.into(), name: name.into(), value });
    }
    Ok(out)
}

// ---- the file ----

struct Ids {
    strings: Vec<String>,
    types: Vec<String>,
    protos: Vec<String>,
    fields: Vec<FieldRef>,
    methods: Vec<MethodRef>,
}

fn refs(classes: &[Class]) -> Ids {
    let mut strings = BTreeSet::new();
    let mut types = BTreeSet::new();
    let mut protos = BTreeSet::new();
    let mut fields = BTreeSet::new();
    let mut methods = BTreeSet::new();
    let ty = |t: &str, types: &mut BTreeSet<String>, strings: &mut BTreeSet<String>| {
        types.insert(t.to_string());
        strings.insert(t.to_string());
    };
    for c in classes {
        ty(&c.name, &mut types, &mut strings);
        ty(&c.superclass, &mut types, &mut strings);
        for f in &c.static_fields {
            ty(&f.ty, &mut types, &mut strings);
            strings.insert(f.name.clone());
            fields.insert(FieldRef { class: c.name.clone(), name: f.name.clone(), ty: f.ty.clone() });
        }
        for m in &c.direct_methods {
            let r = MethodRef { class: c.name.clone(), name: m.name.clone(), returns: m.returns.clone() };
            for i in &m.code {
                match i {
                    Insn::NewArray(_, _, t) => ty(t, &mut types, &mut strings),
                    Insn::SputObject(_, f) => {
                        ty(&f.class, &mut types, &mut strings);
                        ty(&f.ty, &mut types, &mut strings);
                        strings.insert(f.name.clone());
                        fields.insert(f.clone());
                    }
                    Insn::InvokeDirect(_, m) => {
                        ty(&m.class, &mut types, &mut strings);
                        ty(&m.returns, &mut types, &mut strings);
                        strings.insert(m.name.clone());
                        strings.insert(shorty(&m.returns));
                        protos.insert(m.returns.clone());
                        methods.insert(m.clone());
                    }
                    _ => {}
                }
            }
            ty(&r.returns, &mut types, &mut strings);
            strings.insert(r.name.clone());
            strings.insert(shorty(&r.returns));
            protos.insert(r.returns.clone());
            methods.insert(r);
        }
    }
    let utf16 = |s: &String| s.encode_utf16().collect::<Vec<u16>>();
    let mut strings: Vec<String> = strings.into_iter().collect();
    strings.sort_by_key(utf16);
    let index = |s: &String| strings.binary_search_by_key(&utf16(s), utf16).unwrap();
    let mut types: Vec<String> = types.into_iter().collect();
    types.sort_by_key(index);
    let type_index = |t: &String| types.iter().position(|x| x == t).unwrap();
    let mut protos: Vec<String> = protos.into_iter().collect();
    protos.sort_by_key(type_index);
    let mut fields: Vec<FieldRef> = fields.into_iter().collect();
    fields.sort_by_key(|f| (type_index(&f.class), index(&f.name), type_index(&f.ty)));
    let mut methods: Vec<MethodRef> = methods.into_iter().collect();
    methods.sort_by_key(|m| (type_index(&m.class), index(&m.name), protos.iter().position(|p| *p == m.returns)));
    Ids { strings, types, protos, fields, methods }
}

fn shorty(returns: &str) -> String {
    match returns.as_bytes()[0] {
        b'L' | b'[' => "L".into(),
        _ => returns.to_string(),
    }
}

fn uleb(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
}

fn align(out: &mut Vec<u8>, to: usize) {
    while !out.len().is_multiple_of(to) {
        out.push(0);
    }
}

/// The classes as dex files, as few as the id limits allow (a class's ids all in its file).
pub fn write_files(classes: &[Class]) -> Result<Vec<Vec<u8>>, String> {
    let mut files = Vec::new();
    let mut start = 0;
    while start < classes.len() {
        // (as many classes as fit: grown while every id table stays within 16 bits)
        let mut end = start + 1;
        while end < classes.len() {
            let ids = refs(&classes[start..=end]);
            if ids.fields.len() > 0xffff || ids.methods.len() > 0xffff || ids.types.len() > 0xffff {
                break;
            }
            end += 1;
        }
        files.push(write(&classes[start..end])?);
        start = end;
    }
    Ok(files)
}

/// The classes as one dex file.
pub fn write(classes: &[Class]) -> Result<Vec<u8>, String> {
    let ids = refs(classes);
    if ids.fields.len() > 0xffff || ids.methods.len() > 0xffff || ids.types.len() > 0xffff {
        return Err("too many ids for one dex file".into());
    }
    let strings: HashMap<&str, u32> = ids.strings.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
    let types: HashMap<&str, u32> = ids.types.iter().enumerate().map(|(i, s)| (s.as_str(), i as u32)).collect();
    let fields: HashMap<&FieldRef, u32> = ids.fields.iter().enumerate().map(|(i, f)| (f, i as u32)).collect();
    let methods: HashMap<&MethodRef, u32> = ids.methods.iter().enumerate().map(|(i, m)| (m, i as u32)).collect();
    let string = |s: &str| strings[s];
    let ty = |t: &str| types[t];
    let field = |f: &FieldRef| fields[f];
    let method = |m: &MethodRef| methods[m];
    // (superclasses defined here first)
    let mut ordered: Vec<&Class> = Vec::new();
    let mut pending: Vec<&Class> = classes.iter().collect();
    while !pending.is_empty() {
        let before = pending.len();
        pending.retain(|c| {
            let waits =
                classes.iter().any(|o| o.name == c.superclass) && !ordered.iter().any(|o| o.name == c.superclass);
            if !waits {
                ordered.push(c);
            }
            waits
        });
        if pending.len() == before {
            return Err("classes whose superclasses form a cycle".into());
        }
    }

    let header = 0x70;
    let string_ids_off = header;
    let type_ids_off = string_ids_off + 4 * ids.strings.len();
    let proto_ids_off = type_ids_off + 4 * ids.types.len();
    let field_ids_off = proto_ids_off + 12 * ids.protos.len();
    let method_ids_off = field_ids_off + 8 * ids.fields.len();
    let class_defs_off = method_ids_off + 8 * ids.methods.len();
    let data_off = class_defs_off + 32 * ordered.len();

    let mut data = Vec::new();
    let at = |data: &Vec<u8>| (data_off + data.len()) as u32;
    let mut map: Vec<(u16, u32, u32)> = vec![(0x0000, 1, 0)];
    let mut push_map = |kind: u16, count: usize, off: usize| {
        if count > 0 {
            map.push((kind, count as u32, off as u32));
        }
    };
    push_map(0x0001, ids.strings.len(), string_ids_off);
    push_map(0x0002, ids.types.len(), type_ids_off);
    push_map(0x0003, ids.protos.len(), proto_ids_off);
    push_map(0x0004, ids.fields.len(), field_ids_off);
    push_map(0x0005, ids.methods.len(), method_ids_off);
    push_map(0x0006, ordered.len(), class_defs_off);

    // code items
    let mut code_offs: BTreeMap<(String, String), u32> = BTreeMap::new();
    let code_start = data.len();
    let mut code_count = 0;
    for c in &ordered {
        for m in &c.direct_methods {
            align(&mut data, 4);
            code_offs.insert((c.name.clone(), m.name.clone()), at(&data));
            let insns = encode(&m.code, &ty, &field, &method)?;
            for v in [m.registers, m.ins, m.outs, 0] {
                data.extend_from_slice(&v.to_le_bytes());
            }
            data.extend_from_slice(&0u32.to_le_bytes());
            data.extend_from_slice(&(insns.len() as u32).to_le_bytes());
            insns.iter().for_each(|u| data.extend_from_slice(&u.to_le_bytes()));
            code_count += 1;
        }
    }
    let code_off = data_off + code_start + if code_count > 0 { (4 - (data_off + code_start) % 4) % 4 } else { 0 };
    // string data
    let strings_start = data.len();
    let mut string_offs = Vec::new();
    for s in &ids.strings {
        string_offs.push(at(&data));
        uleb(&mut data, s.encode_utf16().count() as u32);
        data.extend_from_slice(&mutf8(s));
        data.push(0);
    }
    let strings_off = data_off + strings_start;
    // class data and static values
    let class_data_start = data.len();
    let mut class_data_offs = Vec::new();
    for c in &ordered {
        if c.static_fields.is_empty() && c.direct_methods.is_empty() {
            class_data_offs.push(0);
            continue;
        }
        class_data_offs.push(at(&data));
        let mut fields: Vec<(u32, &Field)> = c
            .static_fields
            .iter()
            .map(|f| (field(&FieldRef { class: c.name.clone(), name: f.name.clone(), ty: f.ty.clone() }), f))
            .collect();
        fields.sort_by_key(|(i, _)| *i);
        let mut methods: Vec<(u32, &Method)> = c
            .direct_methods
            .iter()
            .map(|m| {
                (method(&MethodRef { class: c.name.clone(), name: m.name.clone(), returns: m.returns.clone() }), m)
            })
            .collect();
        methods.sort_by_key(|(i, _)| *i);
        uleb(&mut data, fields.len() as u32);
        uleb(&mut data, 0);
        uleb(&mut data, methods.len() as u32);
        uleb(&mut data, 0);
        let mut last = 0;
        for (i, f) in &fields {
            uleb(&mut data, i - last);
            uleb(&mut data, f.access);
            last = *i;
        }
        last = 0;
        for (i, m) in &methods {
            uleb(&mut data, i - last);
            uleb(&mut data, m.access);
            uleb(&mut data, code_offs[&(c.name.clone(), m.name.clone())]);
            last = *i;
        }
    }
    let class_data_count = class_data_offs.iter().filter(|&&o| o != 0).count();
    let class_data_off = data_off + class_data_start;
    let values_start = data.len();
    let mut values_offs = Vec::new();
    for c in &ordered {
        let mut fields: Vec<(u32, &Field)> = c
            .static_fields
            .iter()
            .map(|f| (field(&FieldRef { class: c.name.clone(), name: f.name.clone(), ty: f.ty.clone() }), f))
            .collect();
        fields.sort_by_key(|(i, _)| *i);
        // (up to the last field with a value; the ones before it without are null)
        let Some(last) = fields.iter().rposition(|(_, f)| f.value.is_some()) else {
            values_offs.push(0);
            continue;
        };
        values_offs.push(at(&data));
        uleb(&mut data, (last + 1) as u32);
        for (_, f) in &fields[..=last] {
            match f.value {
                Some(v) => encoded_int(&mut data, v),
                None => data.push(0x1e),
            }
        }
    }
    let values_count = values_offs.iter().filter(|&&o| o != 0).count();
    let values_off = data_off + values_start;

    push_map(0x2001, code_count, code_off);
    push_map(0x2002, ids.strings.len(), strings_off);
    push_map(0x2000, class_data_count, class_data_off);
    push_map(0x2005, values_count, values_off);
    align(&mut data, 4);
    let map_off = at(&data);
    map.push((0x1000, 1, map_off));
    map.sort_by_key(|m| m.2);
    data.extend_from_slice(&(map.len() as u32).to_le_bytes());
    for (kind, count, off) in &map {
        data.extend_from_slice(&kind.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        data.extend_from_slice(&count.to_le_bytes());
        data.extend_from_slice(&off.to_le_bytes());
    }

    let mut out = Vec::with_capacity(data_off + data.len());
    out.extend_from_slice(b"dex\n035\0");
    out.extend_from_slice(&[0; 24]); // checksum, signature: last
    let file_size = (data_off + data.len()) as u32;
    for v in [
        file_size,
        header as u32,
        0x1234_5678,
        0,
        0,
        map_off,
        ids.strings.len() as u32,
        string_ids_off as u32,
        ids.types.len() as u32,
        type_ids_off as u32,
        ids.protos.len() as u32,
        if ids.protos.is_empty() { 0 } else { proto_ids_off as u32 },
        ids.fields.len() as u32,
        if ids.fields.is_empty() { 0 } else { field_ids_off as u32 },
        ids.methods.len() as u32,
        if ids.methods.is_empty() { 0 } else { method_ids_off as u32 },
        ordered.len() as u32,
        class_defs_off as u32,
        data.len() as u32,
        data_off as u32,
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for off in &string_offs {
        out.extend_from_slice(&off.to_le_bytes());
    }
    for t in &ids.types {
        out.extend_from_slice(&string(t).to_le_bytes());
    }
    for p in &ids.protos {
        out.extend_from_slice(&string(&shorty(p)).to_le_bytes());
        out.extend_from_slice(&ty(p).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    }
    for f in &ids.fields {
        out.extend_from_slice(&(ty(&f.class) as u16).to_le_bytes());
        out.extend_from_slice(&(ty(&f.ty) as u16).to_le_bytes());
        out.extend_from_slice(&string(&f.name).to_le_bytes());
    }
    for m in &ids.methods {
        out.extend_from_slice(&(ty(&m.class) as u16).to_le_bytes());
        let proto = ids.protos.iter().position(|p| *p == m.returns).unwrap() as u16;
        out.extend_from_slice(&proto.to_le_bytes());
        out.extend_from_slice(&string(&m.name).to_le_bytes());
    }
    for (i, c) in ordered.iter().enumerate() {
        for v in [ty(&c.name), c.access, ty(&c.superclass), 0, u32::MAX, 0, class_data_offs[i], values_offs[i]] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    debug_assert_eq!(out.len(), data_off);
    out.extend_from_slice(&data);
    let signature = super::crypto::sha1(&out[32..]);
    out[12..32].copy_from_slice(&signature);
    let checksum = adler32(&out[12..]);
    out[8..12].copy_from_slice(&checksum.to_le_bytes());
    Ok(out)
}

fn encoded_int(out: &mut Vec<u8>, v: i32) {
    // (the fewest bytes that sign-extend back to it)
    let bytes = v.to_le_bytes();
    let mut n = 4;
    while n > 1 {
        let top = bytes[n - 1];
        let below_sign = bytes[n - 2] & 0x80 != 0;
        if (top == 0 && !below_sign) || (top == 0xff && below_sign) {
            n -= 1;
        } else {
            break;
        }
    }
    out.push((((n - 1) as u8) << 5) | 0x04);
    out.extend_from_slice(&bytes[..n]);
}

fn mutf8(s: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for u in s.encode_utf16() {
        match u {
            0x01..=0x7f => out.push(u as u8),
            0 | 0x80..=0x7ff => {
                out.push(0xc0 | (u >> 6) as u8);
                out.push(0x80 | (u & 0x3f) as u8);
            }
            _ => {
                out.push(0xe0 | (u >> 12) as u8);
                out.push(0x80 | ((u >> 6) & 0x3f) as u8);
                out.push(0x80 | (u & 0x3f) as u8);
            }
        }
    }
    out
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

fn encode(
    code: &[Insn],
    ty: &dyn Fn(&str) -> u32,
    field: &dyn Fn(&FieldRef) -> u32,
    method: &dyn Fn(&MethodRef) -> u32,
) -> Result<Vec<u16>, String> {
    let index16 = |v: u32, what: &str| u16::try_from(v).map_err(|_| format!("a {what} index over 16 bits"));
    let mut out: Vec<u16> = Vec::new();
    // (fill-array-data's payloads after the code: (the instruction's position, its values))
    let mut payloads: Vec<(usize, &Vec<i32>)> = Vec::new();
    for i in code {
        match i {
            Insn::Const(a, v) => {
                out.push(0x14 | (*a as u16) << 8);
                out.push(*v as u32 as u16);
                out.push((*v as u32 >> 16) as u16);
            }
            Insn::NewArray(a, b, t) => {
                out.push(0x23 | ((*b as u16 & 0xf) << 12) | ((*a as u16 & 0xf) << 8));
                out.push(index16(ty(t), "type")?);
            }
            Insn::FillIntArray(a, values) => {
                payloads.push((out.len(), values));
                out.push(0x26 | (*a as u16) << 8);
                out.extend_from_slice(&[0, 0]);
            }
            Insn::SputObject(a, f) => {
                out.push(0x69 | (*a as u16) << 8);
                out.push(index16(field(f), "field")?);
            }
            Insn::InvokeDirect(a, m) => {
                out.push(0x70 | (1 << 12));
                out.push(index16(method(m), "method")?);
                out.push(*a as u16 & 0xf);
            }
            Insn::ReturnVoid => out.push(0x0e),
        }
    }
    for (at, values) in payloads {
        if out.len() % 2 == 1 {
            out.push(0); // nop: payloads are 4-byte aligned
        }
        let offset = (out.len() - at) as u32;
        out[at + 1] = offset as u16;
        out[at + 2] = (offset >> 16) as u16;
        out.push(0x0300);
        out.push(4);
        out.push(values.len() as u16);
        out.push((values.len() >> 16) as u16);
        for v in values {
            out.push(*v as u32 as u16);
            out.push((*v as u32 >> 16) as u16);
        }
    }
    Ok(out)
}

/// The classes a dex file defines (descriptors), read from its header's tables: what the bridges' duplicate check
/// and the tool's `--check` use.
pub fn defined_classes(dex: &[u8]) -> Result<Vec<String>, String> {
    let u32_at = |at: usize| -> Result<u32, String> {
        Ok(u32::from_le_bytes(dex.get(at..at + 4).ok_or("a dex file cut short")?.try_into().unwrap()))
    };
    if !dex.starts_with(b"dex\n") {
        return Err("not a dex file".into());
    }
    let string_ids = u32_at(60)? as usize;
    let type_ids = u32_at(68)? as usize;
    let classes = u32_at(96)? as usize;
    let classes_off = u32_at(100)? as usize;
    let mut out = Vec::new();
    for i in 0..classes {
        let ty = u32_at(classes_off + 32 * i)? as usize;
        let string = u32_at(type_ids + 4 * ty)? as usize;
        let mut at = u32_at(string_ids + 4 * string)? as usize;
        // (the UTF-16 length, then MUTF-8 to the zero)
        while dex.get(at).ok_or("a dex file cut short")? & 0x80 != 0 {
            at += 1;
        }
        at += 1;
        let end = dex[at..].iter().position(|&b| b == 0).ok_or("a dex string without its end")? + at;
        out.push(String::from_utf8_lossy(&dex[at..end]).into_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn r_txt_reads() {
        let symbols = parse_r_txt(
            "int string app_name 0x7f0e0001\nint[] styleable View { 0x0101, 0x7f010002 }\nint styleable View_a 1\n\
             int[] styleable Empty {  }\n",
        )
        .unwrap();
        assert_eq!(
            symbols[0],
            Symbol { kind: "string".into(), name: "app_name".into(), value: SymbolValue::Int(0x7f0e0001) }
        );
        assert_eq!(symbols[1].value, SymbolValue::Array(vec![0x0101, 0x7f010002]));
        assert_eq!(symbols[3].value, SymbolValue::Array(vec![]));
    }

    #[test]
    fn a_written_file_lists_its_classes_and_is_well_formed() {
        let symbols = parse_r_txt(
            "int string a 0x7f0e0001\nint string b -1\nint[] styleable S { 1, 2, 3 }\nint styleable S_x 0\n",
        )
        .unwrap();
        let mut classes = r_classes("dev.kompozr", &symbols);
        classes.push(subclass("dev.kompozr.app.MainActivity", "dev.kompozr.KompozActivity"));
        let dex = write(&classes).unwrap();
        let mut names = defined_classes(&dex).unwrap();
        names.sort();
        assert_eq!(
            names,
            [
                "Ldev/kompozr/R$string;",
                "Ldev/kompozr/R$styleable;",
                "Ldev/kompozr/R;",
                "Ldev/kompozr/app/MainActivity;"
            ]
        );
        assert_eq!(u32::from_le_bytes(dex[32..36].try_into().unwrap()) as usize, dex.len());
        assert_eq!(adler32(&dex[12..]), u32::from_le_bytes(dex[8..12].try_into().unwrap()));
        let mut v = Vec::new();
        encoded_int(&mut v, 0x7f0e0001);
        assert_eq!(v, [0x64, 0x01, 0x00, 0x0e, 0x7f]);
        v.clear();
        encoded_int(&mut v, -1);
        assert_eq!(v, [0x04, 0xff]);
        v.clear();
        encoded_int(&mut v, 128);
        assert_eq!(v, [0x24, 0x80, 0x00]);
    }
}
