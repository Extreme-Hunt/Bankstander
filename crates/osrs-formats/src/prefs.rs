//! `preferences2.dat`: big-endian records, then a tail with hidden ground items.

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

#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    pub version: u8,
    pub records: Vec<Record>,
    pub tail_head: [u8; 4],
    pub hidden_ground_items: Vec<String>,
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
        let t = r.take(4)?;
        let tail_head = [t[0], t[1], t[2], t[3]];
        let items = r.u16()?;
        let mut hidden_ground_items = Vec::with_capacity(items as usize);
        for _ in 0..items {
            hidden_ground_items.push(r.string()?);
        }
        if r.pos != bytes.len() {
            return Err(FormatError::Truncated { offset: r.pos });
        }
        Ok(Prefs { version, records, tail_head, hidden_ground_items })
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
        out.extend_from_slice(&self.tail_head);
        out.extend_from_slice(&count(self.hidden_ground_items.len(), "hidden items")?.to_be_bytes());
        for name in &self.hidden_ground_items {
            put_string(&mut out, name)?;
        }
        Ok(out)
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
mod tests {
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
        assert_eq!(p.hidden_ground_items.len(), 96);
        assert_eq!(p.hidden_ground_items[0], "Gold ring");
        assert_eq!(p.tail_head, [0, 1, 0, 3]);
    }
    #[test]
    fn string_roundtrip_nbsp() {
        let p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        assert_eq!(p.get(0x0234), Some(&Value::Str("Test\u{a0}Main".into())));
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
    #[test]
    fn rejects_nul_in_string() {
        let mut p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        p.set(0x0580, Value::Str("a\0b".into()));
        assert!(matches!(p.to_bytes(), Err(FormatError::Unencodable { .. })));
    }
}
