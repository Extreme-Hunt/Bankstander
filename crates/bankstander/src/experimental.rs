//! Which `preferences2.dat` writes have been checked in the game. A feature whose
//! flag is `false` is shown with an "experimental" badge and asks for confirmation
//! before it is used.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Experimental {
    /// Item columns/rows (`0x05a3`/`0x05a4`) are written as the game reads them.
    pub positions: bool,
    /// The game accepts a tag in a slot that had no records before.
    pub add_tag: bool,
    /// Deleting = removing the slot's records and setting its order entry to `-1`.
    pub delete_tag: bool,
}

impl Experimental {
    /// The verified state. Positions: confirmed on the phone at the Task 8 checkpoint
    /// (col/row layouts match the game). Adding and deleting tags: checked in game on
    /// the phone (u10, APK v14) on 2026-12-03 (Task 13).
    pub const fn current() -> Experimental {
        Experimental { positions: true, add_tag: true, delete_tag: true }
    }
}
