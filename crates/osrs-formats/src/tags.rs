//! Bank tags stored in `preferences2.dat` records.

use crate::prefs::{Prefs, Value};
use crate::FormatError;
use encoding_rs::WINDOWS_1252;

pub const MAX_TAGS: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub struct TagItem {
    pub id: i32,
    pub col: i32,
    pub row: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankTag {
    /// Storage slot; `None` for a tag not yet written.
    pub slot: Option<u8>,
    pub name: String,
    pub icon: i32,
    pub items: Vec<TagItem>,
}

const ORDER: u16 = 0x0565;
const NAME: u16 = 0x057a;
const ICON: u16 = 0x058e;
const IDS: u16 = 0x05a2;
const COLS: u16 = 0x05a3;
const ROWS: u16 = 0x05a4;

fn malformed(what: String) -> FormatError {
    FormatError::Malformed { offset: 0, what }
}

fn array(p: &Prefs, key: u16, what: &str, slot: u8) -> Result<Vec<i32>, FormatError> {
    match p.get(key) {
        None => Ok(Vec::new()),
        Some(Value::IntArray { values, .. }) => Ok(values.clone()),
        Some(_) => Err(malformed(format!("tag slot {slot}: {what} (key {key:#06x}) is not an int array"))),
    }
}

/// Reads the tags in display order.
pub fn read_tags(p: &Prefs) -> Result<Vec<BankTag>, FormatError> {
    let mut tags = Vec::new();
    let mut seen = [false; MAX_TAGS];
    for i in 0..MAX_TAGS as u16 {
        let slot = match p.get(ORDER + i) {
            None | Some(Value::Int(-1)) => continue,
            Some(Value::Int(v)) if (0..MAX_TAGS as i32).contains(v) => *v as u8,
            Some(v) => return Err(malformed(format!("order entry {i} has invalid value {v:?}"))),
        };
        if std::mem::replace(&mut seen[slot as usize], true) {
            return Err(malformed(format!("slot {slot} appears twice in the order list")));
        }
        let s = slot as u16;
        let name = match p.get(NAME + s) {
            Some(Value::Str(n)) => n.clone(),
            _ => return Err(malformed(format!("tag slot {slot} has no name record"))),
        };
        let icon = match p.get(ICON + s) {
            Some(Value::Int(v)) => *v,
            _ => return Err(malformed(format!("tag slot {slot} has no icon record"))),
        };
        let ids = array(p, IDS + 3 * s, "item ids", slot)?;
        let cols = array(p, COLS + 3 * s, "columns", slot)?;
        let rows = array(p, ROWS + 3 * s, "rows", slot)?;
        if ids.len() != cols.len() || ids.len() != rows.len() {
            return Err(malformed(format!(
                "tag slot {slot}: ids/columns/rows lengths differ ({}/{}/{})",
                ids.len(),
                cols.len(),
                rows.len()
            )));
        }
        let items = (0..ids.len())
            .map(|k| TagItem { id: ids[k], col: cols[k], row: rows[k] })
            .collect();
        tags.push(BankTag { slot: Some(slot), name, icon, items });
    }
    Ok(tags)
}

/// Writes `tags` (in display order). On error `p` is left unchanged.
pub fn write_tags(p: &mut Prefs, tags: &[BankTag]) -> Result<(), FormatError> {
    // Validate everything before touching `p`.
    if tags.len() > MAX_TAGS {
        return Err(malformed(format!("{} tags exceeds the maximum of {MAX_TAGS}", tags.len())));
    }
    let mut used = [false; MAX_TAGS];
    for t in tags {
        let (bytes, _, errors) = WINDOWS_1252.encode(&t.name);
        if errors || bytes.contains(&0) {
            return Err(FormatError::Unencodable { text: t.name.clone() });
        }
        if let Some(s) = t.slot {
            if s as usize >= MAX_TAGS {
                return Err(malformed(format!("slot {s} out of range")));
            }
            if std::mem::replace(&mut used[s as usize], true) {
                return Err(malformed(format!("slot {s} used by more than one tag")));
            }
        }
    }
    let mut slots = Vec::with_capacity(tags.len());
    for t in tags {
        slots.push(match t.slot {
            Some(s) => s,
            None => {
                let s = used.iter().position(|u| !u).expect("count <= MAX_TAGS") as u8;
                used[s as usize] = true;
                s
            }
        });
    }

    for s in (0..MAX_TAGS as u16).filter(|&s| !slots.contains(&(s as u8))) {
        for k in [NAME + s, ICON + s, IDS + 3 * s, COLS + 3 * s, ROWS + 3 * s] {
            p.remove(k);
        }
    }
    for (t, &slot) in tags.iter().zip(&slots) {
        let s = slot as u16;
        p.set(NAME + s, Value::Str(t.name.clone()));
        p.set(ICON + s, Value::Int(t.icon));
        let col = |f: fn(&TagItem) -> i32| t.items.iter().map(f).collect::<Vec<_>>();
        p.set(IDS + 3 * s, Value::IntArray { subtype: 1, values: col(|i| i.id) });
        p.set(COLS + 3 * s, Value::IntArray { subtype: 0, values: col(|i| i.col) });
        p.set(ROWS + 3 * s, Value::IntArray { subtype: 0, values: col(|i| i.row) });
    }
    // A fresh account has no order list (nor any tag record); writing no tags to it
    // leaves it that way. With tags, the full 20-entry list is written as in a file
    // that has tags, and `set` keeps every record in ascending key order.
    if slots.is_empty() && (0..MAX_TAGS as u16).all(|i| p.get(ORDER + i).is_none()) {
        return Ok(());
    }
    for i in 0..MAX_TAGS {
        let v = slots.get(i).map_or(-1, |&s| s as i32);
        p.set(ORDER + i as u16, Value::Int(v));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u0() -> Prefs {
        Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap()
    }
    #[test]
    fn reads_six_tags_in_order() {
        let t = read_tags(&u0()).unwrap();
        assert_eq!(
            t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["farming ", "bird house", "fishing", "Mining", "Woodcutting", "Thieving"]
        );
        assert_eq!(t[0].icon, 9811);
        assert_eq!(t[0].items.len(), 46);
        assert_eq!(t[0].items[0], TagItem { id: 7409, col: 0, row: 2 });
    }
    #[test]
    fn tags_roundtrip_duplicate_ids() {
        let mut p = u0();
        let mut t = read_tags(&p).unwrap();
        // The same id twice more, each copy its own entry with its own cell.
        t[1].items.push(TagItem { id: 995, col: 6, row: 7 });
        t[1].items.push(TagItem { id: 995, col: 7, row: 7 });
        write_tags(&mut p, &t).unwrap();
        let back = read_tags(&Prefs::parse(&p.to_bytes().unwrap()).unwrap()).unwrap();
        assert_eq!(back, t);
        let n = back[1].items.len();
        assert_eq!(back[1].items[n - 2..], [TagItem { id: 995, col: 6, row: 7 }, TagItem { id: 995, col: 7, row: 7 }]);
        // The fixture's farming tag already holds 7409 three times.
        assert_eq!(back[0].items.iter().filter(|i| i.id == 7409).count(), 3);
    }
    #[test]
    fn write_unchanged_is_byte_identical() {
        let mut p = u0();
        let before = p.to_bytes().unwrap();
        let t = read_tags(&p).unwrap();
        write_tags(&mut p, &t).unwrap();
        assert_eq!(p.to_bytes().unwrap(), before);
    }
    #[test]
    fn write_unchanged_is_byte_identical_other_fixtures() {
        for b in [
            &include_bytes!("../tests/fixtures/prefs_u10.dat")[..],
            &include_bytes!("../tests/fixtures/prefs_pc.dat")[..],
        ] {
            let mut p = Prefs::parse(b).unwrap();
            let t = read_tags(&p).unwrap();
            write_tags(&mut p, &t).unwrap();
            assert_eq!(p.to_bytes().unwrap(), b.to_vec());
        }
    }
    #[test]
    fn reorder_changes_only_order_list() {
        let mut p = u0();
        let orig = p.clone();
        let mut t = read_tags(&p).unwrap();
        t.swap(0, 1);
        write_tags(&mut p, &t).unwrap();
        assert_eq!(p.get(0x0565), Some(&Value::Int(1)));
        assert_eq!(p.get(0x0566), Some(&Value::Int(0)));
        for r in &orig.records {
            if !(0x0565..=0x0578).contains(&r.key) {
                assert_eq!(p.get(r.key), Some(&r.value));
            }
        }
    }
    #[test]
    fn add_uses_lowest_free_slot() {
        let mut p = u0();
        let mut t = read_tags(&p).unwrap();
        t.push(BankTag {
            slot: None,
            name: "herbs".into(),
            icon: 257,
            items: vec![TagItem { id: 257, col: 0, row: 0 }],
        });
        write_tags(&mut p, &t).unwrap();
        assert_eq!(p.get(0x0580), Some(&Value::Str("herbs".into()))); // slot 6
        assert_eq!(p.get(0x056b), Some(&Value::Int(6)));
    }
    #[test]
    fn delete_removes_records_and_compacts_order() {
        let mut p = u0();
        let mut t = read_tags(&p).unwrap();
        t.remove(0);
        write_tags(&mut p, &t).unwrap();
        assert_eq!(p.get(0x057a), None);
        assert_eq!(p.get(0x05a2), None);
        assert_eq!(p.get(0x0565), Some(&Value::Int(1)));
        assert_eq!(p.get(0x056a), Some(&Value::Int(-1)));
    }
    #[test]
    fn rename_rejects_unencodable() {
        let mut p = u0();
        let before = p.clone();
        let mut t = read_tags(&p).unwrap();
        t[0].name = "farm 🌱".into();
        assert!(matches!(write_tags(&mut p, &t), Err(FormatError::Unencodable { .. })));
        assert_eq!(p, before);
    }
    #[test]
    fn rejects_twenty_first_tag() {
        let mut p = u0();
        let before = p.clone();
        let t: Vec<BankTag> = (0..21)
            .map(|i| BankTag { slot: None, name: format!("t{i}"), icon: 1, items: vec![] })
            .collect();
        assert!(matches!(write_tags(&mut p, &t), Err(FormatError::Malformed { .. })));
        assert_eq!(p, before);
    }
    fn fresh() -> Prefs {
        Prefs::parse(&crate::prefs::tests::fresh_bytes()).unwrap()
    }
    #[test]
    fn fresh_file_has_no_tags() {
        let mut p = fresh();
        let before = p.clone();
        assert!(read_tags(&p).unwrap().is_empty());
        // Writing no tags back adds nothing (no empty order list).
        write_tags(&mut p, &[]).unwrap();
        assert_eq!(p, before);
    }
    #[test]
    fn first_tag_on_fresh_file_roundtrips_and_reads_back() {
        let mut p = fresh();
        let tag = BankTag {
            slot: None,
            name: "herbs".into(),
            icon: 257,
            items: vec![TagItem { id: 257, col: 0, row: 0 }, TagItem { id: 199, col: 1, row: 0 }],
        };
        write_tags(&mut p, std::slice::from_ref(&tag)).unwrap();
        let bytes = p.to_bytes().unwrap();
        let q = Prefs::parse(&bytes).unwrap();
        assert_eq!(q.to_bytes().unwrap(), bytes);
        assert_eq!(read_tags(&q).unwrap(), vec![BankTag { slot: Some(0), ..tag }]);
        // Same keys, types and shapes as the u0 fixture's slot 0.
        let u0 = u0();
        let shape = |v: &Value| match v {
            Value::Int(_) => (0, 0),
            Value::Str(_) => (2, 0),
            Value::IntArray { subtype, .. } => (5, *subtype),
        };
        let keys: Vec<u16> = (0x0565..=0x0578).chain([0x057a, 0x058e, 0x05a2, 0x05a3, 0x05a4]).collect();
        for k in &keys {
            assert_eq!(q.get(*k).map(shape), u0.get(*k).map(shape), "key {k:#06x}");
        }
        assert_eq!(q.get(0x0565), Some(&Value::Int(0)));
        assert_eq!(q.get(0x0566), Some(&Value::Int(-1)));
        // Nothing else was added, the old records are kept, and keys stay ascending.
        assert_eq!(q.records.len(), 2 + keys.len());
        assert!(q.records.windows(2).all(|w| w[0].key < w[1].key));
        assert_eq!(q.tail, fresh().tail);
    }
    #[test]
    fn read_rejects_inconsistent_lengths() {
        let mut p = u0();
        p.set(0x05a3, Value::IntArray { subtype: 0, values: vec![0] });
        assert!(matches!(read_tags(&p), Err(FormatError::Malformed { .. })));
    }
}
