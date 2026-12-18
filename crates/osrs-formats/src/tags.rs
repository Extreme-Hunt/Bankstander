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

/// Columns of a tag's layout in the bank.
pub const LAYOUT_COLS: i32 = 8;

/// Rows of a tag's layout the game shows: rows 0 to 9, 80 cells of [`LAYOUT_COLS`].
///
/// Tested in the game (2026-12-18, bank 1149/1160): a game-made tag with its lowest
/// item in row 9 scrolls fully. One item moved to row 10 (in this editor) made the game
/// show the tab titled "The Bank of Gielinor" and scroll only to row 5; a tag with items
/// at row 10 likewise stopped scrolling at row 7. Older tags the game wrote reach row 9
/// at most.
pub const LAYOUT_ROWS: i32 = 10;

impl BankTag {
    /// The indices of the items at row [`LAYOUT_ROWS`] or below, where the game can't
    /// show them, in item order.
    pub fn below_layout(&self) -> Vec<usize> {
        self.items.iter().enumerate().filter(|(_, it)| it.row >= LAYOUT_ROWS).map(|(i, _)| i).collect()
    }

    /// Moves the items below the layout (see [`Self::below_layout`]) into its first
    /// free cells, row by row, in item order: as many as fit. A cell is taken by an item
    /// in it; one outside the columns takes none. Returns how many are left below.
    pub fn move_up(&mut self) -> usize {
        let taken: std::collections::HashSet<(i32, i32)> = self.items.iter().map(|it| (it.col, it.row)).collect();
        let mut free = (0..LAYOUT_ROWS * LAYOUT_COLS).map(|n| (n % LAYOUT_COLS, n / LAYOUT_COLS)).filter(|c| !taken.contains(c));
        let mut left = 0;
        for i in self.below_layout() {
            match free.next() {
                Some((col, row)) => (self.items[i].col, self.items[i].row) = (col, row),
                None => left += 1,
            }
        }
        left
    }
}

const ORDER: u16 = 0x0565;
const NAME: u16 = 0x057a;
const ICON: u16 = 0x058e;
const IDS: u16 = 0x05a2;
const COLS: u16 = 0x05a3;
const ROWS: u16 = 0x05a4;

/// The records of tag slot `s`: name, icon, and the item ids, columns and rows.
fn slot_keys(s: u16) -> [u16; 5] {
    [NAME + s, ICON + s, IDS + 3 * s, COLS + 3 * s, ROWS + 3 * s]
}

/// The values at `keys` (`None`: no record).
fn values<'a>(p: &'a Prefs, keys: &[u16]) -> Vec<Option<&'a Value>> {
    keys.iter().map(|&k| p.get(k)).collect()
}

/// Puts `from`'s records at `keys` into `out` (removing those `from` doesn't have).
fn copy_records(out: &mut Prefs, from: &Prefs, keys: &[u16]) {
    for &k in keys {
        match from.get(k) {
            Some(v) => out.set(k, v.clone()),
            None => {
                out.remove(k);
            }
        }
    }
}

/// The slots `p`'s order list names, in order (empty entries and bad values left out).
fn order_of(p: &Prefs) -> Vec<u16> {
    (0..MAX_TAGS as u16)
        .filter_map(|i| match p.get(ORDER + i) {
            Some(Value::Int(v)) if (0..MAX_TAGS as i32).contains(v) => Some(*v as u16),
            _ => None,
        })
        .collect()
}

/// `order` with only the slots in `keep`.
fn only(order: &[u16], keep: &[u16]) -> Vec<u16> {
    order.iter().copied().filter(|s| keep.contains(s)).collect()
}

/// The bank tag part of a three-way merge (see `Prefs::merge`): `out` starts as `theirs`
/// and takes the user's changes from `base` to `mine`. Returns the clashes, where
/// `mine`'s is taken.
///
/// - Each tag slot's records (name, icon, items) are one unit: changed on one side, that
///   side's; changed both ways, a clash. Both sides adding a tag in the same free slot is
///   no clash: the game's moves to a slot no one uses.
/// - The order is merged as a list. The arrangement of the tags all three list is
///   `mine`'s if the user moved any, else `theirs`'; both moved differently is a clash.
///   Then a tag whose records went is taken out, and one with records that either side
///   lists is put in after the tag before it on that side (the user's first). So every
///   tag with records is listed once and every listed tag has records: none is hidden.
pub(crate) fn merge_tags(base: &Prefs, mine: &Prefs, theirs: &Prefs, out: &mut Prefs) -> Vec<String> {
    let order_keys: Vec<u16> = (0..MAX_TAGS as u16).map(|i| ORDER + i).collect();
    let all: Vec<u16> = (0..MAX_TAGS as u16).flat_map(slot_keys).chain(order_keys.iter().copied()).collect();
    if values(mine, &all) == values(base, &all) {
        return Vec::new();
    }
    let mut clashes = Vec::new();
    let name = |p: &Prefs, s: u16| match p.get(NAME + s) {
        Some(Value::Str(n)) => Some(n.clone()),
        _ => None,
    };
    let any = |v: &[Option<&Value>]| v.iter().any(Option::is_some);
    // Where a tag the game added in the slot the user also took went.
    let mut moved: Vec<(u16, u16)> = Vec::new();
    for s in 0..MAX_TAGS as u16 {
        let keys = slot_keys(s);
        let (b, m, t) = (values(base, &keys), values(mine, &keys), values(theirs, &keys));
        if m == b {
            continue;
        }
        if t != b && t != m {
            let listed = |p: &Prefs, s: u16| order_of(p).contains(&s);
            let free = (0..MAX_TAGS as u16).find(|&f| {
                [base, mine, theirs, &*out].iter().all(|p| !any(&values(p, &slot_keys(f))) && !listed(p, f)) && !moved.iter().any(|&(_, to)| to == f)
            });
            match (any(&b), any(&m), any(&t), free) {
                (false, true, true, Some(f)) => {
                    let theirs_keys = slot_keys(s);
                    for (from, to) in theirs_keys.iter().zip(slot_keys(f)) {
                        if let Some(v) = theirs.get(*from) {
                            out.set(to, v.clone());
                        }
                    }
                    moved.push((s, f));
                }
                (_, true, true, _) => {
                    let (m, t) = (name(mine, s).unwrap_or_default(), name(theirs, s).unwrap_or_default());
                    clashes.push(if m == t { format!("bank tag \"{m}\"") } else { format!("bank tag \"{m}\" (the game's: \"{t}\")") });
                }
                (_, true, false, _) => clashes.push(format!("bank tag \"{}\" (the game removed it)", name(mine, s).unwrap_or_default())),
                _ => clashes.push(format!("bank tag \"{}\" (you removed it; the game changed it)", name(theirs, s).unwrap_or_default())),
            }
        }
        copy_records(out, mine, &keys);
    }

    let (ob, om) = (order_of(base), order_of(mine));
    let ot: Vec<u16> = order_of(theirs).into_iter().map(|s| moved.iter().find(|&&(from, _)| from == s).map_or(s, |&(_, to)| to)).collect();
    let common: Vec<u16> = ob.iter().copied().filter(|s| om.contains(s) && ot.contains(s)).collect();
    let (rb, rm, rt) = (only(&ob, &common), only(&om, &common), only(&ot, &common));
    if rm != rb && rt != rb && rm != rt {
        clashes.push("the order of bank tags".into());
    }
    let mut fin = if rm != rb { om.clone() } else { ot.clone() };
    let has = |out: &Prefs, s: u16| out.get(NAME + s).is_some();
    fin.retain(|&s| has(out, s));
    for side in [&om, &ot] {
        for (i, &s) in side.iter().enumerate() {
            if fin.contains(&s) || !has(out, s) {
                continue;
            }
            let at = side[..i].iter().rev().find_map(|p| fin.iter().position(|x| x == p)).map_or(0, |p| p + 1);
            fin.insert(at, s);
        }
    }
    if fin != order_of(out) {
        for (i, k) in order_keys.iter().enumerate() {
            out.set(*k, Value::Int(fin.get(i).map_or(-1, |&s| s as i32)));
        }
    }
    // The above keeps the file readable whenever `mine` and `theirs` are; should it not,
    // the user's tags are taken whole rather than leave a file the game can't read.
    if read_tags(out).is_err() && read_tags(mine).is_ok() {
        copy_records(out, mine, &all);
        clashes.push("bank tags".into());
    }
    clashes
}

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
    // The slots the order list names now: those of them not passed in are tags taken out.
    // A slot it doesn't name keeps its records (the game may keep such a slot); a new tag
    // takes one only when no other slot is free.
    let listed: Vec<u8> = (0..MAX_TAGS as u16)
        .filter_map(|i| match p.get(ORDER + i) {
            Some(Value::Int(v)) if (0..MAX_TAGS as i32).contains(v) => Some(*v as u8),
            _ => None,
        })
        .collect();
    let unlisted = |s: usize| !listed.contains(&(s as u8)) && slot_keys(s as u16).iter().any(|&k| p.get(k).is_some());
    let mut slots = Vec::with_capacity(tags.len());
    for t in tags {
        slots.push(match t.slot {
            Some(s) => s,
            None => {
                let free = (0..MAX_TAGS).filter(|&s| !used[s]);
                let s = free.clone().find(|&s| !unlisted(s)).or_else(|| free.min()).expect("count <= MAX_TAGS") as u8;
                used[s as usize] = true;
                s
            }
        });
    }

    for &s in listed.iter().filter(|s| !slots.contains(s)) {
        for k in slot_keys(s as u16) {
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

    fn ti(id: i32, col: i32, row: i32) -> TagItem {
        TagItem { id, col, row }
    }

    fn tag(items: Vec<TagItem>) -> BankTag {
        BankTag { slot: Some(0), name: "t".into(), icon: 1, items }
    }

    #[test]
    fn below_layout_lists_items_from_row_10_down_in_order() {
        let t = tag(vec![ti(1, 0, 9), ti(2, 3, 10), ti(3, 0, 0), ti(4, 7, 250), ti(5, 2, i32::MAX)]);
        assert_eq!(t.below_layout(), vec![1, 3, 4]);
        assert!(tag(vec![ti(1, 7, 9)]).below_layout().is_empty(), "row 9 is the last the game shows");
    }

    #[test]
    fn move_up_fills_the_first_free_cells_in_order() {
        let mut t = tag(vec![ti(1, 0, 0), ti(2, 4, 12), ti(3, 2, 0), ti(4, 0, 10), ti(5, 5, 9)]);
        assert_eq!(t.move_up(), 0);
        assert_eq!(t.items, vec![ti(1, 0, 0), ti(2, 1, 0), ti(3, 2, 0), ti(4, 3, 0), ti(5, 5, 9)], "row by row, the items' order kept");
        assert!(t.below_layout().is_empty());
        let mut same = t.clone();
        assert_eq!(same.move_up(), 0);
        assert_eq!(same, t, "nothing below: nothing moves");
    }

    #[test]
    fn move_up_moves_as_many_as_fit_and_says_how_many_are_left() {
        // 78 of the 80 cells taken: two free, at (6, 9) and (7, 9).
        let mut items: Vec<TagItem> = (0..78).map(|n| ti(100 + n, n % LAYOUT_COLS, n / LAYOUT_COLS)).collect();
        items.extend([ti(1, 0, 10), ti(2, 1, 10), ti(3, 2, 11)]);
        let mut t = tag(items);
        assert_eq!(t.move_up(), 1);
        assert_eq!(&t.items[78..], [ti(1, 6, 9), ti(2, 7, 9), ti(3, 2, 11)]);
        assert_eq!(t.move_up(), 1, "full: nothing more moves");
        assert_eq!(t.items[80], ti(3, 2, 11));
    }

    /// A cell outside the 8 columns takes no room: such an item is not the game's to
    /// place, and its cell is not taken.
    #[test]
    fn move_up_counts_only_cells_inside_the_layout_as_taken() {
        let mut t = tag(vec![ti(1, 9, 0), ti(2, -1, 0), ti(3, 0, 10)]);
        assert_eq!(t.move_up(), 0);
        assert_eq!(t.items[2], ti(3, 0, 0));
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
    /// Records of a slot the order list doesn't name (kept by the game, maybe) survive a
    /// write: only the slots of tags taken out go. A new tag doesn't take such a slot.
    #[test]
    fn write_tags_keeps_unlisted_slots() {
        let mut p = u0();
        p.set(NAME + 10, Value::Str("hidden".into()));
        p.set(ICON + 10, Value::Int(1));
        let mut t = read_tags(&p).unwrap();
        assert_eq!(t.len(), 6, "slot 10 is not listed");
        t.remove(0);
        t.push(BankTag { slot: None, name: "new".into(), icon: 2, items: vec![] });
        write_tags(&mut p, &t).unwrap();
        assert_eq!(p.get(NAME + 10), Some(&Value::Str("hidden".into())), "kept");
        assert_eq!(p.get(ICON + 10), Some(&Value::Int(1)));
        assert_eq!(read_tags(&p).unwrap().last().unwrap().slot, Some(0), "the freed slot, not slot 10");
    }
    #[test]
    fn read_rejects_inconsistent_lengths() {
        let mut p = u0();
        p.set(0x05a3, Value::IntArray { subtype: 0, values: vec![0] });
        assert!(matches!(read_tags(&p), Err(FormatError::Malformed { .. })));
    }
}
