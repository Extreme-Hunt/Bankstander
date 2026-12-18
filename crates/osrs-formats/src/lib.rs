//! Readers and writers for the OSRS client's files.

use std::fmt;

pub mod prefs;
pub mod swaps;
pub mod tags;

pub use prefs::{Prefs, Record, TailSection, Value, HIDDEN_GROUND_ITEMS};
pub use swaps::{is_deposit, is_shop_buy, is_shop_sell, is_withdraw, Category, SwapFile, SwapLine};
pub use tags::{read_tags, write_tags, BankTag, TagItem, LAYOUT_COLS, LAYOUT_ROWS, MAX_TAGS};

/// A three-way merge's result (see `Prefs::merge`, `SwapFile::merge`): the file as on
/// disk now with the user's changes applied, and what both sides changed differently
/// (named for the user), where the user's version was taken.
#[derive(Debug, Clone, PartialEq)]
pub struct Merged<T> {
    pub value: T,
    pub clashes: Vec<String>,
}

/// Whether the game's files can hold `s`: they are Windows-1252 text.
pub fn encodable(s: &str) -> bool {
    first_unencodable(s).is_none()
}

/// The first character of `s` that Windows-1252 can't hold, if any.
pub fn first_unencodable(s: &str) -> Option<char> {
    s.chars().find(|c| encoding_rs::WINDOWS_1252.encode(c.encode_utf8(&mut [0; 4])).2)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    UnknownVersion { found: String },
    UnknownRecordType { key: u16, offset: usize, ty: u8 },
    Truncated { offset: usize },
    Unencodable { text: String },
    Malformed { offset: usize, what: String },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormatError::UnknownVersion { found } => {
                write!(f, "unknown file version {found:?}")
            }
            FormatError::UnknownRecordType { key, offset, ty } => {
                write!(f, "unknown record type {ty} for key {key} at offset {offset}")
            }
            FormatError::Truncated { offset } => write!(f, "file truncated at offset {offset}"),
            FormatError::Malformed { offset, what } => {
                write!(f, "malformed data at offset {offset}: {what}")
            }
            FormatError::Unencodable { text } => {
                write!(f, "text cannot be written as Windows-1252: {text:?}")
            }
        }
    }
}

impl std::error::Error for FormatError {}
