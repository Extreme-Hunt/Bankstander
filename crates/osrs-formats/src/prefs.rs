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
    /// The version this crate reads and writes: the first byte.
    pub const VERSION: u8 = 5;

    /// Reads a file of [`Self::VERSION`]; any other first byte is an unknown version.
    pub fn parse(bytes: &[u8]) -> Result<Prefs, FormatError> {
        match bytes.first() {
            Some(&v) if v != Self::VERSION => Err(FormatError::UnknownVersion { found: v.to_string() }),
            _ => Self::parse_layout(bytes),
        }
    }

    /// Reads a file whatever version its first byte says, with the known layout. A file
    /// of [`Self::VERSION`] reads as [`Self::parse`] reads it. Another version is read
    /// only when it parses without an error and writes back to exactly its bytes; else it
    /// is an unknown version, as `parse` says.
    pub fn parse_any_version(bytes: &[u8]) -> Result<Prefs, FormatError> {
        let read = Self::parse_layout(bytes);
        match bytes.first() {
            Some(&v) if v != Self::VERSION => match read {
                Ok(p) if p.to_bytes().as_deref() == Ok(bytes) => Ok(p),
                _ => Err(FormatError::UnknownVersion { found: v.to_string() }),
            },
            _ => read,
        }
    }

    /// The version, when it isn't [`Self::VERSION`].
    pub fn unknown_version(&self) -> Option<u8> {
        (self.version != Self::VERSION).then_some(self.version)
    }

    /// The version `bytes` say they are (`None`: empty); nothing else is read.
    pub fn version_of(bytes: &[u8]) -> Option<u8> {
        bytes.first().copied()
    }

    /// The known layout, whatever the version byte says.
    fn parse_layout(bytes: &[u8]) -> Result<Prefs, FormatError> {
        let mut r = Reader { b: bytes, pos: 0 };
        let version = r.u8()?;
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
        if r.u8().ok()? != Self::VERSION {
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

    /// Three-way merge: `theirs` (the file on disk now) with the user's changes from `base`
    /// to `mine` in the parts the editor edits: the bank tags (per tag, and their order;
    /// see `tags::merge_tags`) and the hidden ground items (the user's adds and removes
    /// apply to the game's list). Everything else is `theirs`'. A tag or the order both
    /// changed differently is a clash, where `mine`'s is taken.
    pub fn merge(base: &Prefs, mine: &Prefs, theirs: &Prefs) -> crate::Merged<Prefs> {
        let mut out = theirs.clone();
        let clashes = crate::tags::merge_tags(base, mine, theirs, &mut out);
        let (b, m) = (base.hidden_ground_items(), mine.hidden_ground_items());
        if b != m {
            let mut list: Vec<String> = out.hidden_ground_items().iter().filter(|n| m.contains(n) || !b.contains(n)).cloned().collect();
            for n in m.iter().filter(|n| !b.contains(n)) {
                if !list.contains(n) {
                    list.push(n.clone());
                }
            }
            if list != out.hidden_ground_items() {
                *out.hidden_ground_items_mut() = list;
            }
        }
        crate::Merged { value: out, clashes }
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
    /// Another version byte with the known layout (it writes back to exactly its bytes) is
    /// read, and keeps its version when edited.
    #[test]
    fn any_version_reads_a_clean_unknown_version() {
        let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        b[0] = 6;
        let mut p = Prefs::parse_any_version(&b).unwrap();
        assert_eq!((p.version, p.unknown_version(), p.records.len()), (6, Some(6), 493));
        assert_eq!(p.to_bytes().unwrap(), b);
        p.hidden_ground_items_mut().push("Bones".into());
        assert_eq!(p.to_bytes().unwrap()[0], 6, "saved in its own version");
        assert_eq!(Prefs::parse_any_version(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap().unknown_version(), None);
        // A lower version is unknown too.
        b[0] = 4;
        assert_eq!(Prefs::parse_any_version(&b).unwrap().unknown_version(), Some(4));
        assert_eq!((Prefs::version_of(&b), Prefs::version_of(b"")), (Some(4), None));
    }
    /// Another version whose layout differs (more after the end, a record type the known
    /// layout doesn't have, cut short) is refused, naming the version.
    #[test]
    fn any_version_refuses_an_unknown_version_that_does_not_read_cleanly() {
        let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        b[0] = 6;
        let mut longer = b.clone();
        longer.extend_from_slice(&[0, 1, 0, 9]);
        let mut other_type = b.clone();
        other_type[5] = 9;
        let short = b[..b.len() - 3].to_vec();
        for bad in [longer, other_type, short] {
            assert_eq!(Prefs::parse_any_version(&bad), Err(FormatError::UnknownVersion { found: "6".into() }));
        }
        // The known version's own errors stay as they are.
        let mut five = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec();
        five.extend_from_slice(b"xyz");
        assert!(matches!(Prefs::parse_any_version(&five), Err(FormatError::Malformed { .. })));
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
    #[ignore = "needs OSRS_PREFS_CHECK=<path of a real preferences2.dat>"]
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
    /// An int record outside the bank tag keys, from the fixture.
    fn other_setting(p: &Prefs) -> u16 {
        p.records.iter().find(|r| matches!(r.value, Value::Int(_)) && r.key < 0x0565).unwrap().key
    }

    fn tag_names(p: &Prefs) -> Vec<String> {
        crate::read_tags(p).unwrap().into_iter().map(|t| t.name).collect()
    }

    fn renamed(p: &Prefs, i: usize, name: &str) -> Prefs {
        let mut p = p.clone();
        let mut t = crate::read_tags(&p).unwrap();
        t[i].name = name.into();
        crate::write_tags(&mut p, &t).unwrap();
        p
    }

    fn u0() -> Prefs {
        Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap()
    }

    /// The game's other settings and hidden items stay; the user's tag edit goes in.
    #[test]
    fn merge_keeps_theirs_other_changes() {
        let base = u0();
        let mine = renamed(&base, 0, "mine");
        let mut theirs = base.clone();
        let key = other_setting(&base);
        theirs.set(key, Value::Int(424242));
        theirs.hidden_ground_items_mut().push("From the game".into());
        let m = Prefs::merge(&base, &mine, &theirs);
        assert!(m.clashes.is_empty(), "{:?}", m.clashes);
        assert_eq!(m.value.get(key), Some(&Value::Int(424242)));
        assert_eq!(m.value.hidden_ground_items().last().map(String::as_str), Some("From the game"));
        assert_eq!(tag_names(&m.value)[0], "mine");
        assert_eq!(Prefs::parse(&m.value.to_bytes().unwrap()).unwrap(), m.value);
        // Nothing of mine changed: theirs as it is.
        assert_eq!(Prefs::merge(&base, &base, &theirs).value, theirs);
        // Nothing of theirs changed: mine as it is.
        assert_eq!(Prefs::merge(&base, &mine, &base).value, mine);
    }

    /// The same tag changed both ways: a clash named by the user's name for it, where the
    /// user's version is taken; the game's other changes stay.
    #[test]
    fn merge_clash_on_the_same_tag_takes_mine() {
        let base = u0();
        let mine = renamed(&base, 0, "mine");
        let mut theirs = renamed(&base, 0, "theirs");
        let key = other_setting(&base);
        theirs.set(key, Value::Int(7));
        let m = Prefs::merge(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["bank tag \"mine\" (the game's: \"theirs\")".to_string()]);
        assert_eq!(tag_names(&m.value)[0], "mine");
        assert_eq!(m.value.get(key), Some(&Value::Int(7)));
        // The same change on both sides is no clash.
        assert!(Prefs::merge(&base, &mine, &mine).clashes.is_empty());
        // Different tags changed on each side: both kept.
        let theirs = renamed(&base, 1, "theirs");
        let m = Prefs::merge(&base, &mine, &theirs);
        assert!(m.clashes.is_empty(), "{:?}", m.clashes);
        assert_eq!(tag_names(&m.value)[..2], ["mine".to_string(), "theirs".to_string()]);
    }

    /// The tags of `p`, edited by `f` and written back.
    fn with_tags(p: &Prefs, f: impl FnOnce(&mut Vec<crate::BankTag>)) -> Prefs {
        let mut p = p.clone();
        let mut t = crate::read_tags(&p).unwrap();
        f(&mut t);
        crate::write_tags(&mut p, &t).unwrap();
        p
    }

    fn added(name: &str) -> crate::BankTag {
        crate::BankTag { slot: None, name: name.into(), icon: 1, items: vec![] }
    }

    /// After any merge: every slot with tag records is listed once, and every listed
    /// slot has them (no hidden tag, none half there).
    fn assert_tags_whole(p: &Prefs) {
        let listed: Vec<u16> = (0..20u16)
            .filter_map(|i| match p.get(0x0565 + i) {
                Some(Value::Int(v)) if *v >= 0 => Some(*v as u16),
                _ => None,
            })
            .collect();
        for s in 0..20u16 {
            let has = p.get(0x057a + s).is_some();
            let n = listed.iter().filter(|&&x| x == s).count();
            assert_eq!(n, usize::from(has), "slot {s}: records {has}, listed {n} times");
        }
        crate::read_tags(p).unwrap();
    }

    fn merged(base: &Prefs, mine: &Prefs, theirs: &Prefs) -> crate::Merged<Prefs> {
        let m = Prefs::merge(base, mine, theirs);
        assert_tags_whole(&m.value);
        m
    }

    /// Mine moves a tag while theirs deletes another: both happen, no question.
    #[test]
    fn merge_reorder_vs_delete() {
        let base = u0();
        let mine = with_tags(&base, |t| t.swap(0, 1));
        let theirs = with_tags(&base, |t| drop(t.remove(2)));
        let m = merged(&base, &mine, &theirs);
        assert!(m.clashes.is_empty(), "{:?}", m.clashes);
        let mut want = tag_names(&mine);
        want.remove(2);
        assert_eq!(tag_names(&m.value), want);
    }

    /// Both moved tags differently: a clash, and mine's order.
    #[test]
    fn merge_reorder_vs_reorder_asks() {
        let base = u0();
        let mine = with_tags(&base, |t| t.swap(0, 1));
        let theirs = with_tags(&base, |t| t.swap(3, 4));
        let m = merged(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["the order of bank tags".to_string()]);
        assert_eq!(tag_names(&m.value), tag_names(&mine));
    }

    /// Mine edits a tag the game deleted: asked; Keep mine keeps it listed, where it was.
    #[test]
    fn merge_edit_vs_game_delete_keeps_mine_listed() {
        let base = u0();
        let mine = renamed(&base, 2, "mine");
        let theirs = with_tags(&base, |t| drop(t.remove(2)));
        let m = merged(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["bank tag \"mine\" (the game removed it)".to_string()]);
        assert_eq!(tag_names(&m.value), tag_names(&mine));
    }

    /// The game edits a tag mine deleted: asked, naming the game's tag; mine (deleted) is
    /// taken, and nothing of it is left.
    #[test]
    fn merge_delete_vs_game_edit() {
        let base = u0();
        let slot = crate::read_tags(&base).unwrap()[2].slot.unwrap() as u16;
        let mine = with_tags(&base, |t| drop(t.remove(2)));
        let theirs = renamed(&base, 2, "theirs");
        let m = merged(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["bank tag \"theirs\" (you removed it; the game changed it)".to_string()]);
        assert_eq!(tag_names(&m.value), tag_names(&mine));
        assert_eq!(m.value.get(0x057a + slot), None);
    }

    /// The game adds a tag while mine moves or deletes tags: the game's tag is listed
    /// (at the end, as the game put it), with mine's changes.
    #[test]
    fn merge_reorder_or_delete_vs_game_add() {
        let base = u0();
        let theirs = with_tags(&base, |t| t.push(added("From the game")));
        for mine in [with_tags(&base, |t| t.swap(0, 1)), with_tags(&base, |t| drop(t.remove(0)))] {
            let m = merged(&base, &mine, &theirs);
            assert!(m.clashes.is_empty(), "{:?}", m.clashes);
            let mut want = tag_names(&mine);
            want.push("From the game".into());
            assert_eq!(tag_names(&m.value), want);
        }
    }

    /// Both added a tag (in the same free slot): the game's moves to another slot, both
    /// are listed, nothing is asked.
    #[test]
    fn merge_both_added_a_tag_keeps_both() {
        let base = u0();
        let mine = with_tags(&base, |t| t.push(added("mine")));
        let theirs = with_tags(&base, |t| t.push(added("From the game")));
        let m = merged(&base, &mine, &theirs);
        assert!(m.clashes.is_empty(), "{:?}", m.clashes);
        let mut want = tag_names(&mine);
        want.push("From the game".into());
        assert_eq!(tag_names(&m.value), want);
    }

    /// The same tag renamed both ways names both names.
    #[test]
    fn merge_clash_names_the_games_version_too() {
        let base = u0();
        let m = merged(&base, &renamed(&base, 0, "mine"), &renamed(&base, 0, "theirs"));
        assert_eq!(m.clashes, vec!["bank tag \"mine\" (the game's: \"theirs\")".to_string()]);
    }

    /// Hidden ground items merge as a list: the user's adds and removes apply to the
    /// game's list.
    #[test]
    fn merge_hidden_ground_items_applies_my_adds_and_removes() {
        let mut base = Prefs::parse(&fresh_bytes()).unwrap();
        *base.hidden_ground_items_mut() = vec!["a".into(), "b".into()];
        let mut mine = base.clone();
        *mine.hidden_ground_items_mut() = vec!["b".into(), "x".into()];
        let mut theirs = base.clone();
        theirs.hidden_ground_items_mut().push("y".into());
        let m = Prefs::merge(&base, &mine, &theirs);
        assert!(m.clashes.is_empty());
        assert_eq!(m.value.hidden_ground_items(), ["b", "y", "x"].map(String::from));
        // A fresh file, an item hidden and shown again: no section is added to theirs.
        let fresh = Prefs::parse(&fresh_bytes()).unwrap();
        let mut mine = fresh.clone();
        mine.hidden_ground_items_mut().push("Bones".into());
        mine.hidden_ground_items_mut().clear();
        assert_eq!(Prefs::merge(&fresh, &mine, &fresh).value.tail, Vec::new());
    }

    #[test]
    fn rejects_nul_in_string() {
        let mut p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
        p.set(0x0580, Value::Str("a\0b".into()));
        assert!(matches!(p.to_bytes(), Err(FormatError::Unencodable { .. })));
    }
}
