//! Reference tables (index 255; RuneLite `index/IndexData.java`, BSD-2-Clause): the
//! group ids, their name hashes, their CRCs, and each group's file ids. Sizes and
//! revisions are skipped.

use crate::{format_err, Js5Error, Reader};

const NAMED: u8 = 1;
const SIZED: u8 = 4;

/// One group of an index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupInfo {
    pub id: u32,
    /// Only in named tables.
    pub name_hash: Option<i32>,
    /// The CRC-32 of its container (without the version trailer): a download is checked
    /// against it (`OpenRs2::group`).
    pub crc: u32,
    /// The ids of its files, ascending. A multi-file group stores them in this order.
    pub files: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefTable {
    pub groups: Vec<GroupInfo>,
}

impl RefTable {
    pub fn parse(b: &[u8]) -> Result<RefTable, Js5Error> {
        let mut r = Reader::new(b, "reference table");
        let protocol = r.u8()?;
        if !(5..=7).contains(&protocol) {
            return Err(format_err(format!("unknown reference table protocol {protocol}")));
        }
        if protocol >= 6 {
            r.i32()?; // revision
        }
        let flags = r.u8()?;
        if flags & !(NAMED | SIZED) != 0 {
            return Err(format_err(format!("unknown reference table flags {flags:#x}")));
        }
        let num = |r: &mut Reader| -> Result<u32, Js5Error> {
            if protocol >= 7 {
                r.big_smart()
            } else {
                r.u16()
            }
        };
        // Every count is bounded by the bytes left: each entry takes at least two.
        let bounded = |n: u32, r: &Reader| -> Result<usize, Js5Error> {
            let n = n as usize;
            if n > r.remaining() / 2 {
                return Err(r.truncated());
            }
            Ok(n)
        };
        let count = bounded(num(&mut r)?, &r)?;
        let mut groups = Vec::with_capacity(count);
        let mut id = 0u32;
        for _ in 0..count {
            id = id.wrapping_add(num(&mut r)?);
            groups.push(GroupInfo { id, name_hash: None, crc: 0, files: Vec::new() });
        }
        if flags & NAMED != 0 {
            for g in &mut groups {
                g.name_hash = Some(r.i32()?);
            }
        }
        for g in &mut groups {
            g.crc = r.i32()? as u32;
        }
        if flags & SIZED != 0 {
            r.skip(count * 8)?; // compressed and uncompressed sizes
        }
        r.skip(count * 4)?; // revisions
        let mut file_counts = Vec::with_capacity(count);
        for _ in 0..count {
            file_counts.push(num(&mut r)?);
        }
        for (g, n) in groups.iter_mut().zip(file_counts) {
            let n = bounded(n, &r)?;
            g.files.reserve_exact(n);
            let mut file = 0u32;
            for _ in 0..n {
                file = file.wrapping_add(num(&mut r)?);
                g.files.push(file);
            }
        }
        // File name hashes (named tables) follow; nothing here uses them.
        Ok(RefTable { groups })
    }

    pub fn group(&self, id: u32) -> Option<&GroupInfo> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// The id of the group named by `name_hash`, if the table is named and has one.
    pub fn find(&self, name_hash: i32) -> Option<u32> {
        self.groups.iter().find(|g| g.name_hash == Some(name_hash)).map(|g| g.id)
    }
}

/// The id of the group named by `name_hash`, if the table is named and has one.
pub fn find_group(reftable: &[u8], name_hash: i32) -> Result<Option<u32>, Js5Error> {
    Ok(RefTable::parse(reftable)?.find(name_hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::djb2;
    use crate::testutil::{reftable, reftable_with, TestGroup};

    #[test]
    fn find_group_by_name_protocol_6_and_7() {
        let hashes = [1, djb2("p11_full"), djb2("p12_full")];
        for protocol in [5, 6, 7] {
            let t = reftable(protocol, &[3, 494, 495], &hashes);
            assert_eq!(find_group(&t, djb2("p11_full")).unwrap(), Some(494), "protocol {protocol}");
            assert_eq!(find_group(&t, djb2("p12_full")).unwrap(), Some(495), "protocol {protocol}");
            assert_eq!(find_group(&t, djb2("q8_full")).unwrap(), None, "protocol {protocol}");
        }
        let mut old = reftable(6, &[3, 494, 495], &hashes);
        old[0] = 4;
        assert!(find_group(&old, 1).is_err(), "protocol 4");
        // Protocol 7 bigSmart ids above 0x7fff.
        let t = reftable(7, &[3, 40_000, 70_000], &hashes);
        assert_eq!(find_group(&t, djb2("p12_full")).unwrap(), Some(70_000));
        // Unnamed tables have no hashes to match.
        let mut unnamed = reftable(6, &[3], &[]);
        unnamed[5] = 0;
        assert_eq!(find_group(&unnamed, 1).unwrap(), None);
        // Truncated.
        assert!(find_group(&reftable(7, &[3, 494, 495], &hashes)[..12], 1).is_err());
    }

    #[test]
    fn file_ids_per_group_named_sized_and_not() {
        let groups = [
            TestGroup { id: 9, name_hash: 0, files: vec![0, 1, 2, 7] },
            TestGroup { id: 10, name_hash: 0, files: vec![0, 40_000, 70_000] },
            TestGroup { id: 12, name_hash: 0, files: vec![] },
        ];
        for protocol in [6, 7] {
            for flags in [0, 1, 4, 5] {
                let t = RefTable::parse(&reftable_with(protocol, flags, &groups)).unwrap();
                let ids: Vec<u32> = t.groups.iter().map(|g| g.id).collect();
                assert_eq!(ids, [9, 10, 12], "protocol {protocol} flags {flags}");
                assert_eq!(t.group(9).unwrap().files, [0, 1, 2, 7]);
                if protocol == 7 {
                    assert_eq!(t.group(10).unwrap().files, [0, 40_000, 70_000]);
                }
                assert!(t.group(12).unwrap().files.is_empty());
                assert!(t.group(11).is_none());
            }
        }
        assert!(RefTable::parse(&reftable_with(6, 2, &groups)).is_err(), "unknown flag");
        // Unnamed: every byte up to the end is read.
        let full = reftable_with(7, 0, &groups);
        for cut in [10, full.len() - 5, full.len() - 1] {
            assert!(RefTable::parse(&full[..cut]).is_err(), "cut at {cut}");
        }
        // A count far beyond the data is refused before anything is allocated.
        let mut huge = vec![7, 0, 0, 0, 1, 0];
        huge.extend(0xffff_ffffu32.to_be_bytes());
        assert!(RefTable::parse(&huge).is_err());
    }

    /// Each group's CRC is kept, for the download to be checked against.
    #[test]
    fn each_groups_crc_is_kept() {
        let groups = [TestGroup { id: 3, name_hash: 0, files: vec![0] }, TestGroup { id: 5, name_hash: 0, files: vec![0] }];
        let mut t = reftable_with(6, 0, &groups);
        // protocol, revision, flags, the count and two id deltas: the CRCs follow.
        let at = 1 + 4 + 1 + 2 + 2 * 2;
        t[at..at + 4].copy_from_slice(&0xdead_beefu32.to_be_bytes());
        t[at + 4..at + 8].copy_from_slice(&7u32.to_be_bytes());
        let t = RefTable::parse(&t).unwrap();
        assert_eq!(t.group(3).unwrap().crc, 0xdead_beef);
        assert_eq!(t.group(5).unwrap().crc, 7);
    }
}
