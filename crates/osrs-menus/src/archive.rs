//! Multi-file JS5 groups (RuneLite `fs/ArchiveFiles.loadContents`, BSD-2-Clause).
//!
//! A group of more than one file ends in a trailer: the last byte is the chunk count;
//! before it, per chunk, one big-endian i32 per file: the delta from the previous
//! file's piece size in that chunk (the running sum is the piece size). The file data
//! comes first, chunk by chunk, each chunk holding one piece of every file in order.
//! A group of one file is that file, with no trailer. File ids come from the
//! reference table, in the same order.

use crate::MenuError;
use osrs_js5::format_err;

pub fn split_group(data: &[u8], file_count: usize) -> Result<Vec<Vec<u8>>, MenuError> {
    match file_count {
        0 => return Err(format_err("group has no files")),
        1 => return Ok(vec![data.to_vec()]),
        _ => {}
    }
    let chunks = *data.last().ok_or_else(|| format_err("group is empty"))? as usize;
    // The trailer (and so the file count) must fit in the data.
    let trailer = file_count
        .checked_mul(chunks * 4)
        .and_then(|n| n.checked_add(1))
        .filter(|&n| n <= data.len())
        .ok_or_else(|| format_err(format!("group trailer for {file_count} files in {chunks} chunks is past its end")))?;
    let body = data.len() - trailer;
    let mut sizes = data[body..data.len() - 1].chunks_exact(4).map(|b| i32::from_be_bytes(b.try_into().unwrap()));
    // piece[chunk][file]; the running sum of the deltas is each piece's size.
    let mut pieces = Vec::with_capacity(chunks);
    let mut total = 0usize;
    for _ in 0..chunks {
        let mut size = 0i32;
        let mut row = Vec::with_capacity(file_count);
        for _ in 0..file_count {
            size = size.wrapping_add(sizes.next().unwrap());
            let n = usize::try_from(size).map_err(|_| format_err("group has a negative file size"))?;
            total = total.saturating_add(n);
            row.push(n);
        }
        pieces.push(row);
    }
    if total > body {
        return Err(format_err(format!("group files take {total} bytes, it holds {body}")));
    }
    let mut files = vec![Vec::new(); file_count];
    let mut at = 0;
    for row in pieces {
        for (file, n) in files.iter_mut().zip(row) {
            file.extend_from_slice(&data[at..at + n]);
            at += n;
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_js5::testutil::group;

    #[test]
    fn split_group_two_chunks() {
        let files: [&[u8]; 3] = [b"first file", b"", b"the third one"];
        for chunks in [1, 2] {
            let g = group(&files, chunks);
            let out = split_group(&g, 3).unwrap();
            assert_eq!(out, files.map(<[u8]>::to_vec), "{chunks} chunks");
        }
        // One file: the group is the file.
        assert_eq!(split_group(b"only", 1).unwrap(), [b"only".to_vec()]);
        assert!(split_group(b"", 0).is_err(), "no files");
        // A trailer claiming more than the data holds.
        let g = group(&files, 2);
        assert!(split_group(&g, 40).is_err(), "too many files for the trailer");
        let mut big = g.clone();
        let at = big.len() - 1 - 2 * 3 * 4; // first chunk's first size delta
        big[at..at + 4].copy_from_slice(&1_000_000i32.to_be_bytes());
        assert!(split_group(&big, 3).is_err(), "sizes past the data");
        let mut neg = g.clone();
        neg[at..at + 4].copy_from_slice(&(-5i32).to_be_bytes());
        assert!(split_group(&neg, 3).is_err(), "negative size");
        assert!(split_group(&[], 3).is_err(), "empty");
    }
}
