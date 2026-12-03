//! Tiny encoders for synthetic test inputs. No Jagex data is used in tests.

use std::io::Write;

/// A JS5 container of `kind` (0 none, 1 bzip2, 2 gzip) with an explicit `ulen`.
pub fn container_with_ulen(kind: u8, data: &[u8], ulen: i32) -> Vec<u8> {
    let body = match kind {
        0 => data.to_vec(),
        1 => {
            let mut e = bzip2::write::BzEncoder::new(Vec::new(), bzip2::Compression::new(1));
            e.write_all(data).unwrap();
            let full = e.finish().unwrap();
            assert_eq!(&full[..4], b"BZh1");
            full[4..].to_vec()
        }
        2 => {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(data).unwrap();
            e.finish().unwrap()
        }
        _ => unreachable!(),
    };
    let mut out = vec![kind];
    out.extend((body.len() as i32).to_be_bytes());
    if kind != 0 {
        out.extend(ulen.to_be_bytes());
    }
    out.extend(body);
    out
}

pub fn container(kind: u8, data: &[u8]) -> Vec<u8> {
    container_with_ulen(kind, data, data.len() as i32)
}

fn count_or_delta(out: &mut Vec<u8>, protocol: u8, v: u32) {
    if protocol >= 7 && v >= 0x8000 {
        out.extend((v | 0x8000_0000).to_be_bytes());
    } else {
        out.extend((v as u16).to_be_bytes());
    }
}

/// A group in a synthetic reference table.
pub struct TestGroup {
    pub id: u32,
    pub name_hash: i32,
    pub files: Vec<u32>,
}

/// A whole reference table with `flags` (1 named, 4 sized), as RuneLite's
/// `IndexData.writeIndexData` writes it (CRCs, sizes and revisions are zero).
pub fn reftable_with(protocol: u8, flags: u8, groups: &[TestGroup]) -> Vec<u8> {
    let mut out = vec![protocol];
    if protocol >= 6 {
        out.extend(42i32.to_be_bytes());
    }
    out.push(flags);
    count_or_delta(&mut out, protocol, groups.len() as u32);
    let mut prev = 0;
    for g in groups {
        count_or_delta(&mut out, protocol, g.id - prev);
        prev = g.id;
    }
    if flags & 1 != 0 {
        for g in groups {
            out.extend(g.name_hash.to_be_bytes());
        }
    }
    let per_group = 4 + if flags & 4 != 0 { 8 } else { 0 } + 4; // CRC, sizes, revision
    out.extend(vec![0u8; groups.len() * per_group]);
    for g in groups {
        count_or_delta(&mut out, protocol, g.files.len() as u32);
    }
    for g in groups {
        let mut prev = 0;
        for &f in &g.files {
            count_or_delta(&mut out, protocol, f - prev);
            prev = f;
        }
    }
    if flags & 1 != 0 {
        let files: usize = groups.iter().map(|g| g.files.len()).sum();
        out.extend(vec![0u8; files * 4]);
    }
    out
}

/// A named reference table of one-file groups `groups` with `hashes`; no hashes makes
/// it unnamed.
pub fn reftable(protocol: u8, groups: &[u32], hashes: &[i32]) -> Vec<u8> {
    let named = !hashes.is_empty();
    let groups: Vec<TestGroup> = groups
        .iter()
        .enumerate()
        .map(|(i, &id)| TestGroup { id, name_hash: hashes.get(i).copied().unwrap_or(0), files: vec![0] })
        .collect();
    reftable_with(protocol, u8::from(named), &groups)
}

/// A multi-file group (RuneLite `ArchiveFiles.saveContents`, generalised to `chunks`
/// chunks): each file is cut into `chunks` near-equal pieces, stored chunk by chunk,
/// then per chunk the delta-encoded piece sizes, then the chunk count.
pub fn group(files: &[&[u8]], chunks: usize) -> Vec<u8> {
    let piece = |f: &[u8], c: usize| {
        let (start, end) = (f.len() * c / chunks, f.len() * (c + 1) / chunks);
        (start, end)
    };
    let mut out = Vec::new();
    for c in 0..chunks {
        for f in files {
            let (s, e) = piece(f, c);
            out.extend(&f[s..e]);
        }
    }
    for c in 0..chunks {
        let mut prev = 0i32;
        for f in files {
            let (s, e) = piece(f, c);
            let size = (e - s) as i32;
            out.extend((size - prev).to_be_bytes());
            prev = size;
        }
    }
    out.push(chunks as u8);
    out
}
