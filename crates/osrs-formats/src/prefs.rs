//! `preferences2.dat`: big-endian records, then a tail of name-list sections (kind 3:
//! hidden ground items).

use crate::FormatError;
use encoding_rs::WINDOWS_1252;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i32),
    Str(String),
    IntArray { subtype: u8, values: Vec<i32> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub key: u16,
    pub value: Value,
}

/// The tail section kind that holds the hidden ground item names.
pub const HIDDEN_GROUND_ITEMS: u16 = 3;

/// One section of the tail: `u16 kind, u16 n, n × NUL-terminated string`.
#[derive(Debug, Clone, PartialEq)]
pub struct TailSection {
    pub kind: u16,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    pub version: u8,
    pub records: Vec<Record>,
    /// After the records: `u16 section_count`, then the sections in file order.
    /// A fresh account has none (`00 00`); others have one, kind 3.
    pub tail: Vec<TailSection>,
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], FormatError> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.b.len());
        let end = end.ok_or(FormatError::Truncated { offset: self.pos })?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, FormatError> {
        let s = self.take(2)?;
        Ok(u16::from_be_bytes([s[0], s[1]]))
    }
    fn i32(&mut self) -> Result<i32, FormatError> {
        let s = self.take(4)?;
        Ok(i32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn string(&mut self) -> Result<String, FormatError> {
        let rest = &self.b[self.pos..];
        let len = rest
            .iter()
            .position(|&c| c == 0)
            .ok_or(FormatError::Truncated { offset: self.b.len() })?;
        let (text, _) = WINDOWS_1252.decode_without_bom_handling(&rest[..len]);
        self.pos += len + 1;
        Ok(text.into_owned())
    }
}

fn put_string(out: &mut Vec<u8>, s: &str) -> Result<(), FormatError> {
    let (bytes, _, errors) = WINDOWS_1252.encode(s);
    if errors || bytes.contains(&0) {
        return Err(FormatError::Unencodable { text: s.to_string() });
    }
    out.extend_from_slice(&bytes);
    out.push(0);
    Ok(())
}

fn count(n: usize, what: &str) -> Result<u16, FormatError> {
    u16::try_from(n).map_err(|_| FormatError::Unencodable { text: format!("too many {what}: {n}") })
}

impl Prefs {
    pub fn parse(bytes: &[u8]) -> Result<Prefs, FormatError> {
        let mut r = Reader { b: bytes, pos: 0 };
        let version = r.u8()?;
        if version != 5 {
            return Err(FormatError::UnknownVersion { found: version.to_string() });
        }
        let n = r.u16()?;
        let mut records = Vec::with_capacity(n as usize);
        for _ in 0..n {
            let key_offset = r.pos;
            let key = r.u16()?;
            let ty_offset = r.pos;
            let value = match r.u8()? {
                0 => Value::Int(r.i32()?),
                2 => Value::Str(r.string()?),
                5 => {
                    let len = r.u16()? as usize;
                    let subtype = r.u8()?;
                    let mut values = Vec::with_capacity(len);
                    for _ in 0..len {
                        values.push(r.i32()?);
                    }
                    Value::IntArray { subtype, values }
                }
                ty => return Err(FormatError::UnknownRecordType { key, offset: ty_offset, ty }),
            };
            if let Some(prev) = records.last().map(|r: &Record| r.key) {
                if key <= prev {
                    return Err(FormatError::Malformed {
                        offset: key_offset,
                        what: format!("record key {key} is not greater than previous key {prev}"),
                    });
                }
            }
            records.push(Record { key, value });
        }
        let sections = r.u16()?;
        let mut tail = Vec::with_capacity(sections as usize);
        for _ in 0..sections {
            let kind = r.u16()?;
            let n = r.u16()?;
            let mut names = Vec::with_capacity(n as usize);
            for _ in 0..n {
                names.push(r.string()?);
            }
            tail.push(TailSection { kind, names });
        }
        if r.pos != bytes.len() {
            let what = format!("{} bytes after the end of the data", bytes.len() - r.pos);
            return Err(FormatError::Malformed { offset: r.pos, what });
        }
        Ok(Prefs { version, records, tail })
    }

    /// The hidden ground item names (empty if the file has no kind-3 section).
    pub fn hidden_ground_items(&self) -> &[String] {
        self.tail.iter().find(|s| s.kind == HIDDEN_GROUND_ITEMS).map_or(&[], |s| &s.names)
    }

    /// The hidden ground item names, for editing. Adds an empty kind-3 section at the
    /// end of the tail if there is none, so only call it to make an edit.
    pub fn hidden_ground_items_mut(&mut self) -> &mut Vec<String> {
        let i = match self.tail.iter().position(|s| s.kind == HIDDEN_GROUND_ITEMS) {
            Some(i) => i,
            None => {
                self.tail.push(TailSection { kind: HIDDEN_GROUND_ITEMS, names: Vec::new() });
                self.tail.len() - 1
            }
        };
        &mut self.tail[i].names
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let mut out = vec![self.version];
        out.extend_from_slice(&count(self.records.len(), "records")?.to_be_bytes());
        for rec in &self.records {
            out.extend_from_slice(&rec.key.to_be_bytes());
            match &rec.value {
                Value::Int(v) => {
                    out.push(0);
                    out.extend_from_slice(&v.to_be_bytes());
                }
                Value::Str(s) => {
                    out.push(2);
                    put_string(&mut out, s)?;
                }
                Value::IntArray { subtype, values } => {
                    out.push(5);
                    out.extend_from_slice(&count(values.len(), "array values")?.to_be_bytes());
                    out.push(*subtype);
                    for v in values {
                        out.extend_from_slice(&v.to_be_bytes());
                    }
                }
            }
        }
        out.extend_from_slice(&count(self.tail.len(), "tail sections")?.to_be_bytes());
        for s in &self.tail {
            out.extend_from_slice(&s.kind.to_be_bytes());
            out.extend_from_slice(&count(s.names.len(), "tail names")?.to_be_bytes());
            for name in &s.names {
                put_string(&mut out, name)?;
            }
        }
        Ok(out)
    }

    /// The string record at `key`, read straight from the file's bytes: stops at the
    /// key (records are in ascending order) without parsing the rest. `None` if the
    /// key is missing, isn't a string, or the file isn't understood up to it.
    pub fn read_str(bytes: &[u8], key: u16) -> Option<String> {
        let mut r = Reader { b: bytes, pos: 0 };
        if r.u8().ok()? != 5 {
            return None;
        }
        for _ in 0..r.u16().ok()? {
            let k = r.u16().ok()?;
            if k > key {
                return None;
            }
            let value = match r.u8().ok()? {
                0 => {
                    r.take(4).ok()?;
                    None
                }
                2 => Some(r.string().ok()?),
                5 => {
                    let len = r.u16().ok()? as usize;
                    r.take(1 + len.checked_mul(4)?).ok()?;
                    None
                }
                _ => return None,
            };
            if k == key {
                return value;
            }
        }
        None
    }

    pub fn get(&self, key: u16) -> Option<&Value> {
        self.records
            .binary_search_by_key(&key, |r| r.key)
            .ok()
            .map(|i| &self.records[i].value)
    }

    /// Inserts or replaces, keeping records in ascending key order.
    pub fn set(&mut self, key: u16, value: Value) {
        match self.records.binary_search_by_key(&key, |r| r.key) {
            Ok(i) => self.records[i].value = value,
            Err(i) => self.records.insert(i, Record { key, value }),
        }
    }

    pub fn remove(&mut self, key: u16) -> Option<Value> {
        let i = self.records.binary_search_by_key(&key, |r| r.key).ok()?;
        Some(self.records.remove(i).value)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::FormatError;

    #[test]
    fn roundtrip_all_fixtures() {
        for b in [
            &include_bytes!("../tests/fixtures/prefs_u0.dat")[..],
            &include_bytes!("../tests/fixtures/prefs_u10.dat")[..],
            &include_bytes!("../tests/fixtures/prefs_pc.dat")[..],
        ] {
            assert_eq!(Prefs::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
        }
    }
    #[test]
    fn decodes_known_values() {
        let p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        assert_eq!(p.version, 5);
        assert_eq!(p.records.len(), 493);
        assert_eq!(p.get(0x057a), Some(&Value::Str("farming ".into())));
        assert_eq!(p.hidden_ground_items().len(), 96);
        assert_eq!(p.hidden_ground_items()[0], "Gold ring");
        assert_eq!((p.tail.len(), p.tail[0].kind), (1, HIDDEN_GROUND_ITEMS));
    }
    #[test]
    fn string_roundtrip_nbsp() {
        let p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        assert_eq!(p.get(0x0234), Some(&Value::Str("Test\u{a0}Main".into())));
    }
    #[test]
    fn read_str_matches_full_parse() {
        let u0 = include_bytes!("../tests/fixtures/prefs_u0.dat");
        assert_eq!(Prefs::read_str(u0, 0x0234).as_deref(), Some("Test\u{a0}Main"));
        assert_eq!(Prefs::read_str(include_bytes!("../tests/fixtures/prefs_u10.dat"), 0x0234).as_deref(), Some("Test Alt"));
        assert_eq!(Prefs::read_str(u0, 0x057a).as_deref(), Some("farming "));
        // An int record, a key that isn't there, and files that aren't understood.
        let p = Prefs::parse(u0).unwrap();
        let int_key = p.records.iter().find(|r| matches!(r.value, Value::Int(_))).unwrap().key;
        assert_eq!(Prefs::read_str(u0, int_key), None);
        assert_eq!(Prefs::read_str(u0, 0x0235), None);
        assert_eq!(Prefs::read_str(&u0[..103], 0x0234), None);
        assert_eq!(Prefs::read_str(b"\x06", 0x0234), None);
        assert_eq!(Prefs::read_str(b"", 0x0234), None);
    }
    #[test]
    fn rejects_unknown_version() {
        let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        b[0] = 6;
        assert!(matches!(Prefs::parse(&b), Err(FormatError::UnknownVersion { .. })));
    }
    #[test]
    fn rejects_unknown_record_type() {
        // first record type byte is at offset 5
        let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        b[5] = 9;
        assert!(matches!(
            Prefs::parse(&b),
            Err(FormatError::UnknownRecordType { ty: 9, .. })
        ));
    }
    #[test]
    fn rejects_unsorted_keys() {
        let orig = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        let mut dup = orig.clone();
        dup.records[1].key = dup.records[0].key;
        assert!(matches!(
            Prefs::parse(&dup.to_bytes().unwrap()),
            Err(FormatError::Malformed { .. })
        ));
        let mut swapped = orig;
        swapped.records.swap(0, 1);
        assert!(matches!(
            Prefs::parse(&swapped.to_bytes().unwrap()),
            Err(FormatError::Malformed { .. })
        ));
    }
    #[test]
    fn rejects_bytes_after_the_end() {
        let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        let end = b.len();
        b.extend_from_slice(b"xyz");
        assert_eq!(Prefs::parse(&b), Err(FormatError::Malformed { offset: end, what: "3 bytes after the end of the data".into() }));
    }
    #[test]
    fn rejects_truncated() {
        let b = include_bytes!("../tests/fixtures/prefs_u0.dat");
        assert!(matches!(
            Prefs::parse(&b[..b.len() - 3]),
            Err(FormatError::Truncated { .. })
        ));
    }
    #[test]
    fn set_keeps_keys_sorted_and_updates_count() {
        let mut p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        p.set(0x0580, Value::Str("new".into()));
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.records.len(), 494);
        assert!(again.records.windows(2).all(|w| w[0].key < w[1].key));
    }
    /// A fresh account's layout: two records, then a tail with no sections (`00 00`).
    pub(crate) fn fresh_bytes() -> Vec<u8> {
        let mut b = vec![5, 0, 2];
        b.extend_from_slice(&[0x00, 0x10, 0, 0, 0, 0, 1]);
        b.extend_from_slice(&[0x02, 0x34, 2]);
        b.extend_from_slice(b"Alt\0");
        b.extend_from_slice(&[0, 0]);
        b
    }
    #[test]
    fn parses_zero_section_tail() {
        let p = Prefs::parse(&fresh_bytes()).unwrap();
        assert_eq!(p.records.len(), 2);
        assert_eq!(p.get(0x0234), Some(&Value::Str("Alt".into())));
        assert!(p.tail.is_empty());
        assert!(p.hidden_ground_items().is_empty());
    }
    #[test]
    fn zero_section_roundtrip_exact() {
        let b = fresh_bytes();
        assert_eq!(Prefs::parse(&b).unwrap().to_bytes().unwrap(), b);
    }
    #[test]
    fn existing_fixtures_still_roundtrip() {
        for b in [
            &include_bytes!("../tests/fixtures/prefs_u0.dat")[..],
            &include_bytes!("../tests/fixtures/prefs_u10.dat")[..],
        ] {
            let p = Prefs::parse(b).unwrap();
            assert_eq!(p.tail.len(), 1);
            assert_eq!(p.tail[0].kind, HIDDEN_GROUND_ITEMS);
            assert_eq!(p.hidden_ground_items().len(), 96);
            assert_eq!(p.to_bytes().unwrap(), b.to_vec());
        }
    }
    #[test]
    fn first_hidden_ground_item_creates_section() {
        let mut p = Prefs::parse(&fresh_bytes()).unwrap();
        p.hidden_ground_items_mut().push("Bones".into());
        let out = p.to_bytes().unwrap();
        let mut expect = fresh_bytes();
        expect.truncate(expect.len() - 2);
        expect.extend_from_slice(&[0, 1, 0, 3, 0, 1]);
        expect.extend_from_slice(b"Bones\0");
        assert_eq!(out, expect);
        assert_eq!(Prefs::parse(&out).unwrap().hidden_ground_items(), ["Bones".to_string()]);
    }
    #[test]
    fn unknown_tail_section_kept() {
        let mut b = fresh_bytes();
        b.truncate(b.len() - 2);
        b.extend_from_slice(&[0, 2, 0, 7, 0, 2]);
        b.extend_from_slice(b"x\0y\0");
        b.extend_from_slice(&[0, 3, 0, 1]);
        b.extend_from_slice(b"Bones\0");
        let mut p = Prefs::parse(&b).unwrap();
        assert_eq!(p.tail[0], TailSection { kind: 7, names: vec!["x".into(), "y".into()] });
        assert_eq!(p.hidden_ground_items(), ["Bones".to_string()]);
        assert_eq!(p.to_bytes().unwrap(), b);
        p.hidden_ground_items_mut().push("Ashes".into());
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.tail[0], TailSection { kind: 7, names: vec!["x".into(), "y".into()] });
        assert_eq!(again.hidden_ground_items(), ["Bones".to_string(), "Ashes".to_string()]);
    }
    /// One-off check against a real file that is not in the repo: set
    /// `OSRS_PREFS_CHECK` to its path and run with `--ignored`.
    #[test]
    #[ignore]
    fn local_file_roundtrips() {
        let path = std::env::var("OSRS_PREFS_CHECK").expect("OSRS_PREFS_CHECK");
        let b = std::fs::read(path).unwrap();
        let p = Prefs::parse(&b).unwrap();
        eprintln!("records {}, tail sections {}, hidden {}", p.records.len(), p.tail.len(), p.hidden_ground_items().len());
        assert_eq!(p.to_bytes().unwrap(), b);
        // Its tags read, and a first tag (or ground item) writes and reads back.
        let mut tags = crate::read_tags(&p).unwrap();
        eprintln!("tags {}", tags.len());
        tags.push(crate::BankTag { slot: None, name: "check".into(), icon: 1, items: vec![] });
        let mut q = p.clone();
        crate::write_tags(&mut q, &tags).unwrap();
        q.hidden_ground_items_mut().push("Check".into());
        let again = Prefs::parse(&q.to_bytes().unwrap()).unwrap();
        assert_eq!(crate::read_tags(&again).unwrap().len(), tags.len());
        assert_eq!(again.hidden_ground_items().last().map(String::as_str), Some("Check"));
    }
    #[test]
    fn rejects_nul_in_string() {
        let mut p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        p.set(0x0580, Value::Str("a\0b".into()));
        assert!(matches!(p.to_bytes(), Err(FormatError::Unencodable { .. })));
    }
}
