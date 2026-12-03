//! The JS5 cache pieces shared by `osrs-fonts` and `osrs-menus`: container decode,
//! reference tables, a big-endian byte reader, and downloads from the OpenRS2 archive.
//! Formats follow RuneLite's `cache` module (BSD-2-Clause); each file cites its source.

mod container;
mod openrs2;
mod reader;
mod reftable;

use std::fmt;

pub use container::{decode_container, MAX_GROUP};
pub use openrs2::{latest_cache, latest_cache_id, CacheInfo, OpenRs2};
pub use reader::Reader;
pub use reftable::{find_group, GroupInfo, RefTable};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Js5Error {
    /// A download failed.
    Http(String),
    /// Data was not in the expected shape.
    Format(String),
}

impl fmt::Display for Js5Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Js5Error::Http(m) => write!(f, "download failed: {m}"),
            Js5Error::Format(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Js5Error {}

/// A [`Js5Error::Format`].
pub fn format_err(m: impl Into<String>) -> Js5Error {
    Js5Error::Format(m.into())
}

/// Java's `String.hashCode`-style djb2 over chars, as the cache's name hashes use.
pub fn djb2(name: &str) -> i32 {
    name.chars().fold(0i32, |h, c| (c as i32).wrapping_add(h.wrapping_shl(5).wrapping_sub(h)))
}

#[cfg(any(test, feature = "testutil"))]
pub mod testutil;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn djb2_known_values() {
        assert_eq!(djb2("p11_full"), -342013218);
        assert_eq!(djb2("p12_full"), -313384067);
        assert_eq!(djb2("b12_full"), 1057075019);
        assert_eq!(djb2("q8_full"), -1097177625);
    }
}
