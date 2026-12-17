//! The JS5 cache pieces shared by `osrs-fonts` and `osrs-menus`: container decode,
//! reference tables, a big-endian byte reader, and downloads from the OpenRS2 archive.
//! Formats follow RuneLite's `cache` module (BSD-2-Clause); each file cites its source.
//! So do osrs-menus' archive and definition loaders and osrs-fonts' sprite reader.
//! RuneLite's notice (also in THIRD-PARTY-NOTICES.txt, which the app shows):
//!
//! Copyright (c) 2016-2017, Adam <Adam@sigterm.info>
//! All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without modification,
//! are permitted provided that the following conditions are met:
//!
//! 1. Redistributions of source code must retain the above copyright notice, this
//!    list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright notice, this
//!    list of conditions and the following disclaimer in the documentation and/or
//!    other materials provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY
//! EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
//! OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
//! SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
//! INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
//! TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR
//! BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
//! CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN
//! ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH
//! DAMAGE.

mod container;
mod openrs2;
mod reader;
mod reftable;

use std::fmt;

pub use container::{decode_container, MAX_GROUP};
pub use openrs2::{check_crc, latest_cache, latest_cache_id, CacheInfo, CachesJson, OpenRs2, Validators};
pub use reader::Reader;
pub use reftable::{find_group, GroupInfo, RefTable};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Js5Error {
    /// A download failed.
    Http(String),
    /// Data was not in the expected shape.
    Format(String),
    /// A downloaded group's bytes don't match its CRC in the reference table.
    Crc { group: u32 },
}

impl fmt::Display for Js5Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Js5Error::Http(m) => write!(f, "download failed: {m}"),
            Js5Error::Format(m) => write!(f, "{m}"),
            Js5Error::Crc { group } => write!(f, "group {group} does not match its checksum in the reference table"),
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
mod no_panic_tests;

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
