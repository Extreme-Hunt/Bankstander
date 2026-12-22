//! The bank editor's view of the tags: what is shown and edited, derived from
//! `preferences2.dat` and written back with [`BankState::apply`], and the edits to them
//! ([`Op`], made through [`commit`]). No UI.

use osrs_formats::{read_tags, write_tags, BankTag, FormatError, Prefs, TagItem, LAYOUT_COLS, LAYOUT_ROWS, MAX_TAGS};

use crate::session::{Area, Session};

/// Columns of the bank grid.
pub const GRID_COLS: i32 = LAYOUT_COLS;

/// Rows an item may be stored at and shown in (below row [`LAYOUT_ROWS`] in a list): far
/// more than a full bank fills (about 180). An item stored at a row past them (a
/// damaged file) is placed as one outside the grid.
pub const MAX_ROWS: i32 = 1000;

/// Why an item can't be added to a tag whose cells are all taken.
pub const FULL: &str = "This tag is full: the game shows 10 rows of 8. Remove an item first.";

/// Why an edit of the tags was not made, as said to the user (`Display`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The open tag has no free cell in the game's rows ([`FULL`]).
    Full,
    /// Any other reason.
    Other(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refusal::Full => FULL,
            Refusal::Other(why) => why,
        })
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Refusal {
        Refusal::Other(why)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BankState {
    /// In display order.
    pub tags: Vec<BankTag>,
    /// Index of the open tag (0 when there are none).
    pub open: usize,
}

impl BankState {
    /// The tags of `p`, with the first one open.
    pub fn from_prefs(p: &Prefs) -> Result<BankState, FormatError> {
        Ok(BankState { tags: read_tags(p)?, open: 0 })
    }

    /// Writes the tags into `p`; on error `p` is unchanged (see `write_tags`).
    pub fn apply(&self, p: &mut Prefs) -> Result<(), FormatError> {
        write_tags(p, &self.tags)
    }

    /// The open tag, if there is one.
    pub fn open_tag(&self) -> Option<&BankTag> {
        self.tags.get(self.open)
    }

    fn open_items(&mut self) -> Option<&mut Vec<TagItem>> {
        self.tags.get_mut(self.open).map(|t| &mut t.items)
    }

    /// Moves tag `from` to position `to` (the others shift); the open tag stays open.
    pub fn move_tag(&mut self, from: usize, to: usize) {
        let n = self.tags.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let open = self.open;
        let t = self.tags.remove(from);
        self.tags.insert(to, t);
        self.open = if open == from {
            to
        } else if from < open && open <= to {
            open - 1
        } else if to <= open && open < from {
            open + 1
        } else {
            open
        };
    }

    /// Appends an empty tag and opens it; fails when there are already [`MAX_TAGS`].
    pub fn add_tag(&mut self, name: String, icon: i32) -> Result<(), String> {
        if self.tags.len() >= MAX_TAGS {
            return Err(format!("There can be at most {MAX_TAGS} bank tags."));
        }
        self.tags.push(BankTag { slot: None, name, icon, items: Vec::new() });
        self.open = self.tags.len() - 1;
        Ok(())
    }

    pub fn delete_tag(&mut self, idx: usize) {
        if idx >= self.tags.len() {
            return;
        }
        self.tags.remove(idx);
        if self.open > idx || self.open >= self.tags.len() {
            self.open = self.open.saturating_sub(1);
        }
    }

    /// Renames tag `idx`; the name is kept exactly (trailing spaces included).
    pub fn rename(&mut self, idx: usize, name: String) {
        if let Some(t) = self.tags.get_mut(idx) {
            t.name = name;
        }
    }

    pub fn set_icon(&mut self, idx: usize, id: i32) {
        if let Some(t) = self.tags.get_mut(idx) {
            t.icon = id;
        }
    }

    /// Moves item `item_idx` of the open tag to (`col`, `row`), in the game's rows; an
    /// item already in that cell takes the moved item's old cell, or the first free one
    /// when the old cell is below the game's rows. In a full tag there is none: the two
    /// swap, and the item that was there goes below row 10 (nothing is lost, the count
    /// below stays the same, and the Undo toast names the swap: see [`Op::snack`]).
    pub fn place(&mut self, item_idx: usize, col: i32, row: i32) {
        let free = self.first_free_cell();
        let Some(items) = self.open_items() else { return };
        if item_idx >= items.len() || !in_layout(col, row) {
            return;
        }
        let cells = placements(items);
        let from = cells[item_idx];
        if from == (col, row) {
            return;
        }
        if let Some(other) = cells.iter().position(|&c| c == (col, row)) {
            let to = match free {
                Some(f) if from.1 >= LAYOUT_ROWS => f,
                _ => from,
            };
            items[other].col = to.0;
            items[other].row = to.1;
        }
        items[item_idx].col = col;
        items[item_idx].row = row;
    }

    /// Adds item `id` to the open tag at (`col`, `row`), in the game's rows; an item
    /// already in that cell moves to the first free cell (refused, [`FULL`], when there is
    /// none). A tag may hold the same id more than once: each copy is its own entry with
    /// its own cell.
    pub fn add_item(&mut self, id: i32, col: i32, row: i32) -> Result<(), Refusal> {
        let free = self.first_free_cell();
        let Some(items) = self.open_items() else { return Err("No tag is open.".to_string().into()) };
        if !in_layout(col, row) {
            return Err(format!("Cell ({col}, {row}) is outside the grid.").into());
        }
        let cells = placements(items);
        if let Some(other) = cells.iter().position(|&c| c == (col, row)) {
            let free = free.ok_or(Refusal::Full)?;
            items[other].col = free.0;
            items[other].row = free.1;
        }
        items.push(TagItem { id, col, row });
        Ok(())
    }

    pub fn remove_item(&mut self, item_idx: usize) {
        if let Some(items) = self.open_items() {
            if item_idx < items.len() {
                items.remove(item_idx);
            }
        }
    }

    /// The first free cell of the open tag in the game's rows, row by row; `None` when
    /// all are taken.
    pub fn first_free_cell(&self) -> Option<(i32, i32)> {
        let cells = self.open_tag().map(|t| placements(&t.items)).unwrap_or_default();
        (0..LAYOUT_ROWS * GRID_COLS).map(|n| (n % GRID_COLS, n / GRID_COLS)).find(|c| !cells.contains(c))
    }

    /// The free cell of the open tag after (`col`, `row`) in the game's rows, reading on
    /// along its row and then the rows below; with none after it, [`Self::first_free_cell`].
    /// `None` when all are taken.
    pub fn next_free_after(&self, col: i32, row: i32) -> Option<(i32, i32)> {
        let cells = self.open_tag().map(|t| placements(&t.items)).unwrap_or_default();
        let from = (row * GRID_COLS + col + 1).max(0);
        (from..LAYOUT_ROWS * GRID_COLS).map(|n| (n % GRID_COLS, n / GRID_COLS)).find(|c| !cells.contains(c)).or_else(|| self.first_free_cell())
    }

    /// The open tag's items shown below the game's rows, in item order.
    pub fn below(&self) -> Vec<usize> {
        let cells = self.open_tag().map(|t| placements(&t.items)).unwrap_or_default();
        cells.iter().enumerate().filter(|(_, c)| c.1 >= LAYOUT_ROWS).map(|(i, _)| i).collect()
    }

    /// The open tag's free cells in the game's rows.
    pub fn room(&self) -> usize {
        let cells = self.open_tag().map(|t| placements(&t.items)).unwrap_or_default();
        (LAYOUT_ROWS * GRID_COLS) as usize - cells.iter().filter(|c| c.1 < LAYOUT_ROWS).count()
    }
}

/// Whether (`col`, `row`) is a cell an item may be stored at.
fn in_grid(col: i32, row: i32) -> bool {
    (0..GRID_COLS).contains(&col) && (0..MAX_ROWS).contains(&row)
}

/// Whether (`col`, `row`) is a cell of the game's rows: where moves and adds land.
fn in_layout(col: i32, row: i32) -> bool {
    (0..GRID_COLS).contains(&col) && (0..LAYOUT_ROWS).contains(&row)
}

/// Grid cell of each item, in item order. Items keep their stored cell when it is
/// valid and not already taken; any others fill the first free cells: in the game's
/// rows, or below them for one stored below them (the game can't show it either).
pub fn placements(items: &[TagItem]) -> Vec<(i32, i32)> {
    let mut taken = std::collections::HashSet::new();
    let mut out: Vec<Option<(i32, i32)>> = vec![None; items.len()];
    for (i, it) in items.iter().enumerate() {
        let cell = (it.col, it.row);
        if in_grid(it.col, it.row) && taken.insert(cell) {
            out[i] = Some(cell);
        }
    }
    let (mut next, mut next_below) = (0, LAYOUT_ROWS * GRID_COLS);
    for (slot, it) in out.iter_mut().zip(items).filter(|(s, _)| s.is_none()) {
        let next = if it.row >= LAYOUT_ROWS { &mut next_below } else { &mut next };
        while taken.contains(&(*next % GRID_COLS, *next / GRID_COLS)) {
            *next += 1;
        }
        let cell = (*next % GRID_COLS, *next / GRID_COLS);
        taken.insert(cell);
        *slot = Some(cell);
    }
    out.into_iter().map(|c| c.expect("every item placed")).collect()
}

/// One change to the tags.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    MoveTag(usize, usize),
    AddTag(String, i32),
    DeleteTag(usize),
    Rename(usize, String),
    SetIcon(usize, i32),
    Place(usize, i32, i32),
    /// Into the open tag, at its first free cell.
    AddItem(i32),
    /// Item id into the open tag at (column, row); an item there moves to the first
    /// free cell.
    AddItemAt(i32, i32, i32),
    RemoveItem(usize),
    /// The open tag's items below the game's rows into its first free cells, as many as
    /// fit (see `BankTag::move_up`).
    MoveUp,
}

impl Op {
    pub(crate) fn apply(self, s: &mut BankState) -> Result<(), Refusal> {
        // A character the game can't store, said as Swaps and Ground items say it.
        if let Op::AddTag(name, _) | Op::Rename(_, name) = &self {
            if let Some(note) = crate::swaps_state::unencodable_note(name) {
                return Err(note.into());
            }
        }
        match self {
            Op::MoveTag(from, to) => s.move_tag(from, to),
            Op::AddTag(name, icon) => return s.add_tag(name, icon).map_err(Refusal::from),
            Op::DeleteTag(i) => s.delete_tag(i),
            Op::Rename(i, name) => s.rename(i, name),
            Op::SetIcon(i, id) => s.set_icon(i, id),
            Op::Place(i, c, r) => s.place(i, c, r),
            Op::AddItem(id) => {
                let (c, r) = s.first_free_cell().ok_or(Refusal::Full)?;
                return s.add_item(id, c, r);
            }
            Op::AddItemAt(id, c, r) => return s.add_item(id, c, r),
            Op::RemoveItem(i) => s.remove_item(i),
            Op::MoveUp => {
                if let Some(t) = s.tags.get_mut(s.open) {
                    t.move_up();
                }
            }
        }
        Ok(())
    }

    /// The Undo toast's text for this op on `s` (before it is made): a remove or a move
    /// names what went or moved (a move up from below row 10 onto an item of a full tag
    /// names the swap, as that item goes below row 10); Move up says how many it moves;
    /// the other ops have none.
    pub(crate) fn snack(&self, s: &BankState, label: &dyn Fn(i32) -> String) -> Option<String> {
        let tag = |i: usize| s.tags.get(i).map(|t| t.name.trim_end().to_owned());
        let item = |i: usize| s.open_tag()?.items.get(i).map(|it| label(it.id));
        match *self {
            Op::RemoveItem(i) => item(i).map(|n| format!("Removed \"{n}\"")),
            Op::Place(i, c, r) => {
                let n = item(i)?;
                let cells = s.open_tag().map(|t| placements(&t.items)).unwrap_or_default();
                let up = cells.get(i).is_some_and(|from| from.1 >= LAYOUT_ROWS) && s.first_free_cell().is_none();
                match cells.iter().position(|&x| x == (c, r)).filter(|_| up).and_then(item) {
                    Some(m) => Some(format!("Swapped \"{n}\" with \"{m}\", now below row 10")),
                    None => Some(format!("Moved \"{n}\"")),
                }
            }
            Op::DeleteTag(i) => tag(i).map(|n| format!("Deleted tag \"{n}\"")),
            Op::MoveTag(i, _) => tag(i).map(|n| format!("Moved \"{n}\"")),
            // A drop onto a cell, as a Place is: said, since an item there may move.
            Op::AddItemAt(id, ..) => Some(format!("Added \"{}\"", label(id))),
            Op::MoveUp => {
                // Counted from what it does (`BankTag::move_up`, on the stored cells).
                let mut t = s.open_tag()?.clone();
                let n = t.below_layout().len() - t.move_up();
                (n > 0).then(|| if n == 1 { "Moved 1 item up".to_owned() } else { format!("Moved {n} items up") })
            }
            Op::AddTag(..) | Op::Rename(..) | Op::SetIcon(..) | Op::AddItem(_) => None,
        }
    }
}

/// Applies `op` to `next` (a copy of the tags as shown) and writes them to a copy of the
/// prefs; only if both work and the file really changes is it written to the session,
/// through [`Session::commit`]. `label`: an item's name, for the Undo toast. Returns the
/// tags as changed, or why nothing was.
pub(crate) fn commit(session: &mut Session, mut next: BankState, op: Op, label: &dyn Fn(i32) -> String) -> Result<BankState, Refusal> {
    let snack = op.snack(&next, label);
    op.apply(&mut next)?;
    session.commit(Area::BankTags, |_, trial: &mut Prefs| match next.apply(trial) {
        Ok(()) => Ok(snack),
        Err(e) => Err(Refusal::Other(format!("Not changed: {e}"))),
    })?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_formats::Value;

    const U0: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");

    fn u0() -> Prefs {
        Prefs::parse(U0).unwrap()
    }

    fn ti(id: i32, col: i32, row: i32) -> TagItem {
        TagItem { id, col, row }
    }

    fn one_tag(items: Vec<TagItem>) -> BankState {
        BankState { tags: vec![BankTag { slot: Some(0), name: "t".into(), icon: 1, items }], open: 0 }
    }

    #[test]
    fn place_swaps_occupied_cell() {
        let mut s = one_tag(vec![ti(1, 0, 0), ti(2, 1, 0)]);
        s.place(0, 1, 0);
        assert_eq!(s.tags[0].items, vec![ti(1, 1, 0), ti(2, 0, 0)]);
    }

    #[test]
    fn place_into_empty_cell_moves() {
        let mut s = one_tag(vec![ti(1, 0, 0)]);
        s.place(0, 3, 2);
        assert_eq!(s.tags[0].items, vec![ti(1, 3, 2)]);
    }

    #[test]
    fn add_item_allows_duplicate() {
        let mut s = BankState::from_prefs(&u0()).unwrap();
        assert_eq!(s.tags[0].name, "farming ");
        let n = s.tags[0].items.len();
        s.add_item(7409, 7, 9).unwrap();
        let items = &s.tags[0].items;
        assert_eq!(items.len(), n + 1);
        assert_eq!(items[n], ti(7409, 7, 9));
        assert_eq!(items.iter().filter(|i| i.id == 7409).count(), 4);
    }

    #[test]
    fn remove_removes_only_tapped_copy() {
        let mut s = one_tag(vec![ti(5, 0, 0), ti(5, 1, 0), ti(5, 2, 0)]);
        s.remove_item(1);
        assert_eq!(s.tags[0].items, vec![ti(5, 0, 0), ti(5, 2, 0)]);
        // Moving a copy moves that copy only.
        s.place(1, 4, 4);
        assert_eq!(s.tags[0].items, vec![ti(5, 0, 0), ti(5, 4, 4)]);
    }

    #[test]
    fn add_tag_stops_at_twenty() {
        let mut s = BankState { tags: Vec::new(), open: 0 };
        for i in 0..MAX_TAGS {
            s.add_tag(format!("t{i}"), 995).unwrap();
        }
        assert!(s.add_tag("one more".into(), 995).is_err());
        assert_eq!(s.tags.len(), MAX_TAGS);
    }

    #[test]
    fn apply_roundtrip_unchanged_is_identical() {
        let mut p = u0();
        BankState::from_prefs(&p).unwrap().apply(&mut p).unwrap();
        assert_eq!(p.to_bytes().unwrap(), U0.to_vec());
    }

    #[test]
    fn move_tag_then_apply_changes_only_order() {
        let mut p = u0();
        let orig = p.clone();
        let mut s = BankState::from_prefs(&p).unwrap();
        s.move_tag(0, 2); // farming ends up third
        let names: Vec<&str> = s.tags.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names[..3], ["bird house", "fishing", "farming "]);
        s.apply(&mut p).unwrap();
        assert_eq!(p.get(0x0565), Some(&Value::Int(1)));
        assert_eq!(p.get(0x0566), Some(&Value::Int(2)));
        assert_eq!(p.get(0x0567), Some(&Value::Int(0)));
        for r in &orig.records {
            if !(0x0565..=0x0578).contains(&r.key) {
                assert_eq!(p.get(r.key), Some(&r.value), "key {:#06x}", r.key);
            }
        }
        assert_eq!(p.records.len(), orig.records.len());
        assert_eq!(p.tail, orig.tail);
    }

    #[test]
    fn move_tag_keeps_the_open_tag_open() {
        let mut s = BankState::from_prefs(&u0()).unwrap();
        s.open = 1; // bird house
        s.move_tag(1, 4);
        assert_eq!(s.tags[s.open].name, "bird house");
        s.move_tag(0, 5); // farming moves past it
        assert_eq!(s.tags[s.open].name, "bird house");
    }

    #[test]
    fn delete_tag_keeps_open_in_range() {
        let mut s = BankState::from_prefs(&u0()).unwrap();
        s.open = 5;
        s.delete_tag(5);
        assert_eq!(s.tags.len(), 5);
        assert_eq!(s.open, 4);
        s.delete_tag(99); // out of range: nothing
        assert_eq!(s.tags.len(), 5);
    }

    #[test]
    fn add_item_takes_the_cell_and_moves_an_occupant_to_the_first_free_one() {
        let mut s = one_tag(vec![ti(1, 0, 0), ti(2, 2, 0)]);
        s.add_item(3, 5, 1).unwrap();
        assert_eq!(s.tags[0].items[2], ti(3, 5, 1));
        s.add_item(4, 0, 0).unwrap();
        assert_eq!(s.tags[0].items[0], ti(1, 1, 0), "occupant moved to the first free cell");
        assert_eq!(s.tags[0].items[3], ti(4, 0, 0));
    }

    #[test]
    fn first_free_cell_skips_taken_cells() {
        let s = one_tag(vec![ti(1, 0, 0), ti(2, 1, 0), ti(3, 3, 0)]);
        assert_eq!(s.first_free_cell(), Some((2, 0)));
        let full: Vec<TagItem> = (0..8).map(|c| ti(c + 10, c, 0)).collect();
        assert_eq!(one_tag(full).first_free_cell(), Some((0, 1)));
    }

    /// After a cell, the next free one reads on along its row and then the rows below;
    /// with none after it, the first free one before it; none in a full tag.
    #[test]
    fn next_free_after_reads_on_in_row_order() {
        let s = one_tag(vec![ti(1, 0, 0), ti(2, 6, 3), ti(3, 7, 3), ti(4, 0, 4)]);
        assert_eq!(s.next_free_after(4, 3), Some((5, 3)), "on along the row");
        assert_eq!(s.next_free_after(5, 3), Some((1, 4)), "past taken cells, into the next row");
        let mut tail: Vec<TagItem> = (72..80).map(|n| ti(n, n % 8, n / 8)).collect();
        tail.push(ti(99, 1, 0));
        assert_eq!(one_tag(tail).next_free_after(7, 8), Some((0, 0)), "none after it: the first free one");
        let full: Vec<TagItem> = (0..80).map(|n| ti(n, n % 8, n / 8)).collect();
        assert_eq!(one_tag(full).next_free_after(0, 0), None);
    }

    #[test]
    fn remove_rename_and_icon() {
        let mut s = one_tag(vec![ti(1, 0, 0), ti(2, 1, 0)]);
        s.remove_item(0);
        assert_eq!(s.tags[0].items, vec![ti(2, 1, 0)]);
        s.remove_item(5); // out of range: nothing
        s.rename(0, "herbs ".into());
        s.set_icon(0, 257);
        assert_eq!((s.tags[0].name.as_str(), s.tags[0].icon), ("herbs ", 257));
    }

    /// A damaged file's absurd row neither overflows nor lands in the game's rows: such
    /// an item fills a free cell below them, as the game can't show it either.
    #[test]
    fn huge_tag_row_does_not_overflow() {
        let items = vec![ti(1, 0, i32::MAX), ti(2, 3, 10_000_000), ti(3, 1, 0)];
        assert_eq!(placements(&items), vec![(0, LAYOUT_ROWS), (1, LAYOUT_ROWS), (1, 0)]);
        let mut b = one_tag(items);
        assert_eq!(b.below(), vec![0, 1]);
        b.place(2, 0, MAX_ROWS);
        assert_eq!(b.tags[0].items[2], ti(3, 1, 0), "no move past the last row");
        assert!(b.add_item(4, 0, MAX_ROWS).is_err());
    }

    /// Only the game's rows (0 to 9) take a move or an added item.
    #[test]
    fn moves_and_adds_land_only_in_the_games_rows() {
        let mut s = one_tag(vec![ti(1, 0, 0)]);
        s.place(0, 3, LAYOUT_ROWS);
        assert_eq!(s.tags[0].items, vec![ti(1, 0, 0)], "row 10 refused");
        s.place(0, 3, LAYOUT_ROWS - 1);
        assert_eq!(s.tags[0].items, vec![ti(1, 3, 9)]);
        assert!(s.add_item(2, 0, LAYOUT_ROWS).is_err());
        assert_eq!(s.tags[0].items.len(), 1);
    }

    fn full() -> Vec<TagItem> {
        (0..LAYOUT_ROWS * GRID_COLS).map(|n| ti(100 + n, n % GRID_COLS, n / GRID_COLS)).collect()
    }

    /// With all 80 cells taken, adding is refused with why; no item moves or goes.
    #[test]
    fn a_full_tag_refuses_more_items() {
        let mut s = one_tag(full());
        assert_eq!(s.first_free_cell(), None);
        let before = s.clone();
        assert_eq!(Op::AddItem(5).apply(&mut s), Err(Refusal::Full));
        assert_eq!(Op::AddItemAt(5, 2, 3).apply(&mut s), Err(Refusal::Full), "its item would have nowhere to go");
        assert_eq!(s, before);
        assert_eq!(FULL, "This tag is full: the game shows 10 rows of 8. Remove an item first.");
        assert_eq!(Refusal::Full.to_string(), FULL, "said as it is");
    }

    /// An item dragged up from below row 10 onto a taken cell: the item there goes to the
    /// first free cell, not below row 10.
    #[test]
    fn a_move_up_onto_an_item_puts_that_item_in_a_free_cell() {
        let mut s = one_tag(vec![ti(1, 0, 0), ti(2, 4, 12)]);
        s.place(1, 0, 0);
        assert_eq!(s.tags[0].items, vec![ti(1, 1, 0), ti(2, 0, 0)]);
        // Full: the two swap, so nothing is lost.
        let mut items = full();
        items.push(ti(3, 4, 12));
        let mut s = one_tag(items);
        let label = |id: i32| format!("Item {id}");
        // Task 1 review M1: the toast names the swap, as the item there goes below row 10.
        assert_eq!(Op::Place(80, 0, 0).snack(&s, &label).as_deref(), Some("Swapped \"Item 3\" with \"Item 100\", now below row 10"));
        s.place(80, 0, 0);
        assert_eq!((s.tags[0].items[0].clone(), s.tags[0].items[80].clone()), (ti(100, 4, 12), ti(3, 0, 0)));
        // With a free cell, or onto a free cell, or between the game's rows: a plain move.
        let s = one_tag(vec![ti(1, 0, 0), ti(2, 4, 12)]);
        assert_eq!(Op::Place(1, 0, 0).snack(&s, &label).as_deref(), Some("Moved \"Item 2\""));
        let mut items = full();
        items.push(ti(3, 4, 12));
        let s = one_tag(items);
        assert_eq!(Op::Place(0, 1, 0).snack(&s, &label).as_deref(), Some("Moved \"Item 100\""), "a swap within the rows");
    }

    /// Task 1 review M2 (accepted for damaged files, pinned here): an item stored at a cell
    /// that is not one (col 9, row -1) in a full tag is shown below row 10 and counted
    /// there, but its stored row is not below row 10, so Move up leaves it, and says so
    /// (no toast: nothing moved, M3).
    #[test]
    fn a_damaged_cell_in_a_full_tag_is_shown_below_but_not_moved_up() {
        let mut items = full();
        items.pop();
        items.extend([ti(1, 9, -1), ti(2, 7, 9)]);
        let mut s = one_tag(items);
        assert_eq!(s.below(), vec![79], "shown and counted below row 10");
        assert_eq!(placements(&s.tags[0].items)[79], (0, LAYOUT_ROWS));
        assert_eq!(s.tags[0].below_layout(), Vec::<usize>::new(), "not stored below");
        assert_eq!(Op::MoveUp.snack(&s, &|_| String::new()), None, "nothing moves, so no toast");
        let before = s.clone();
        Op::MoveUp.apply(&mut s).unwrap();
        assert_eq!(s, before, "Move up leaves it");
    }

    #[test]
    fn below_and_room_count_the_games_rows() {
        let s = one_tag(vec![ti(1, 0, 0), ti(2, 4, 12), ti(3, 7, 9), ti(4, 0, 10)]);
        assert_eq!((s.below(), s.room()), (vec![1, 3], 78));
        let mut items = full();
        items.push(ti(5, 0, 11));
        assert_eq!((one_tag(items).below(), one_tag(full()).room()), (vec![80], 0));
    }

    /// "Move them up": one edit, said in its Undo toast; with too little room as many as
    /// fit move.
    #[test]
    fn move_up_op_moves_what_fits() {
        let mut s = one_tag(vec![ti(1, 0, 0), ti(2, 4, 12), ti(3, 0, 10)]);
        assert_eq!(Op::MoveUp.snack(&s, &|_| String::new()).as_deref(), Some("Moved 2 items up"));
        Op::MoveUp.apply(&mut s).unwrap();
        assert_eq!(s.tags[0].items, vec![ti(1, 0, 0), ti(2, 1, 0), ti(3, 2, 0)]);
        let mut items: Vec<TagItem> = full().into_iter().take(79).collect();
        items.extend([ti(1, 0, 10), ti(2, 1, 10)]);
        let mut s = one_tag(items);
        assert_eq!(Op::MoveUp.snack(&s, &|_| String::new()).as_deref(), Some("Moved 1 item up"));
        Op::MoveUp.apply(&mut s).unwrap();
        assert_eq!(&s.tags[0].items[79..], [ti(1, 7, 9), ti(2, 1, 10)]);
        // M3: counted from what Move up does: one item stored on a taken cell of the game's
        // rows is placed (shown) in the free cell, so `room` says 0 there, yet the stored
        // cells leave that cell free and Move up fills it.
        let mut items: Vec<TagItem> = full().into_iter().take(79).collect();
        items.extend([ti(1, 0, 0), ti(2, 1, 10)]);
        let mut s = one_tag(items);
        assert_eq!((s.below(), s.room()), (vec![80], 0));
        assert_eq!(Op::MoveUp.snack(&s, &|_| String::new()).as_deref(), Some("Moved 1 item up"));
        Op::MoveUp.apply(&mut s).unwrap();
        assert_eq!(s.tags[0].items[80], ti(2, 7, 9));
    }

    #[test]
    fn placements_keep_valid_cells_and_fill_conflicts() {
        let items = [ti(1, 0, 0), ti(2, 0, 0), ti(3, 9, 0), ti(4, 2, 1), ti(5, 1, -1)];
        assert_eq!(placements(&items), vec![(0, 0), (1, 0), (2, 0), (2, 1), (3, 0)]);
    }

    #[test]
    fn real_tags_have_no_conflicting_cells() {
        for t in BankState::from_prefs(&u0()).unwrap().tags {
            let stored: Vec<(i32, i32)> = t.items.iter().map(|i| (i.col, i.row)).collect();
            assert_eq!(placements(&t.items), stored, "tag {:?}", t.name);
        }
    }

    #[test]
    fn added_tag_gets_a_slot_after_apply_and_reload() {
        let mut p = u0();
        let mut s = BankState::from_prefs(&p).unwrap();
        s.add_tag("herbs".into(), 257).unwrap();
        assert_eq!(s.open, 6, "the new tag opens");
        s.add_item(257, 0, 0).unwrap();
        s.apply(&mut p).unwrap();
        let back = BankState::from_prefs(&p).unwrap();
        assert_eq!(back.tags[6].slot, Some(6));
        assert_eq!(back.tags[6].items, vec![ti(257, 0, 0)]);
    }

    /// What an empty new tag writes (parked for the Task 13 game check): five new
    /// records for slot 6, with empty arrays, and order entry 6 set to the slot.
    #[test]
    fn empty_tag_bytes() {
        let mut p = u0();
        let mut s = BankState::from_prefs(&p).unwrap();
        s.add_tag("herbs".into(), 5341).unwrap();
        s.apply(&mut p).unwrap();
        let after = p.to_bytes().unwrap();
        assert_eq!(after.len(), U0.len() + 9 + 7 + 3 * 6, "five new records");
        assert_eq!(u16::from_be_bytes([after[1], after[2]]), u16::from_be_bytes([U0[1], U0[2]]) + 5, "record count");
        let has = |b: &[u8]| after.windows(b.len()).any(|w| w == b);
        assert!(has(&[0x05, 0x6b, 0x00, 0x00, 0x00, 0x00, 0x06]), "order entry 6 -> slot 6");
        assert!(has(&[0x05, 0x80, 0x02, b'h', b'e', b'r', b'b', b's', 0x00]), "name");
        assert!(has(&[0x05, 0x94, 0x00, 0x00, 0x00, 0x14, 0xdd]), "icon 5341");
        assert!(has(&[0x05, 0xb4, 0x05, 0x00, 0x00, 0x01]), "ids: n=0, subtype 1");
        assert!(has(&[0x05, 0xb5, 0x05, 0x00, 0x00, 0x00, 0x05, 0xb6, 0x05, 0x00, 0x00, 0x00]), "columns, rows: n=0, subtype 0");
        assert!(U0.windows(7).any(|w| w == [0x05, 0x6b, 0x00, 0xff, 0xff, 0xff, 0xff]), "was -1");
    }
}
