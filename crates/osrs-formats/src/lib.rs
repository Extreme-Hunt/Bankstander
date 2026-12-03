//! Readers and writers for the OSRS client's files.

use std::fmt;

pub mod prefs;
pub mod swaps;
pub mod tags;

pub use prefs::{Prefs, Record, TailSection, Value, HIDDEN_GROUND_ITEMS};
pub use swaps::{is_deposit, is_shop_buy, is_shop_sell, is_withdraw, Category, SwapFile, SwapLine};
pub use tags::{read_tags, write_tags, BankTag, TagItem, MAX_TAGS};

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
