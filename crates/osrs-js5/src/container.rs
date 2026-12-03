//! JS5 containers (RuneLite `fs/Container.java`, BSD-2-Clause): `type u8, clen i32`,
//! then `ulen i32` when compressed, then `clen` bytes. An optional trailing revision is
//! ignored.

use std::io::Read;

use crate::{format_err, Js5Error};

fn i32_at(b: &[u8], at: usize) -> Result<i32, Js5Error> {
    b.get(at..at + 4)
        .map(|s| i32::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| format_err("container is truncated"))
}

fn len(v: i32, what: &str) -> Result<usize, Js5Error> {
    usize::try_from(v).map_err(|_| format_err(format!("container has a negative {what}")))
}

/// The largest group accepted, compressed or not. Font groups are tens of KB and the
/// item definitions a few MB; the cap keeps a hostile download from making us allocate
/// or inflate gigabytes.
pub const MAX_GROUP: usize = 16 << 20;

/// The decompressed contents of a container (types 0 none, 1 bzip2, 2 gzip).
pub fn decode_container(b: &[u8]) -> Result<Vec<u8>, Js5Error> {
    let kind = *b.first().ok_or_else(|| format_err("container is empty"))?;
    let clen = len(i32_at(b, 1)?, "length")?;
    if clen > MAX_GROUP {
        return Err(format_err(format!("container length {clen} is over the {MAX_GROUP}-byte limit")));
    }
    if kind == 0 {
        return b.get(5..5 + clen).map(<[u8]>::to_vec).ok_or_else(|| format_err("container is truncated"));
    }
    let ulen = len(i32_at(b, 5)?, "uncompressed length")?;
    if ulen > MAX_GROUP {
        return Err(format_err(format!("container size {ulen} is over the {MAX_GROUP}-byte limit")));
    }
    let body = b.get(9..9 + clen).ok_or_else(|| format_err("container is truncated"))?;
    let mut out = Vec::with_capacity(ulen);
    // One byte past `ulen` is enough to see an overrun; the length check below rejects it.
    let limit = ulen as u64 + 1;
    let read = match kind {
        // The stored stream lacks the "BZh1" magic and block size.
        1 => bzip2::read::BzDecoder::new(b"BZh1".chain(body)).take(limit).read_to_end(&mut out),
        2 => flate2::read::GzDecoder::new(body).take(limit).read_to_end(&mut out),
        k => return Err(format_err(format!("unknown container compression {k}"))),
    };
    read.map_err(|e| format_err(format!("decompressing a container: {e}")))?;
    if out.len() != ulen {
        return Err(format_err(format!("container decompressed to {} bytes, expected {ulen}", out.len())));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::{container, container_with_ulen};

    #[test]
    fn container_none_gzip_bzip2_roundtrip() {
        for kind in [0, 2, 1] {
            assert_eq!(decode_container(&container(kind, b"hello")).unwrap(), b"hello", "type {kind}");
        }
        for kind in [1, 2] {
            assert!(decode_container(&container_with_ulen(kind, b"hello", 6)).is_err(), "wrong ulen, type {kind}");
        }
        let mut cut = container(2, b"hello");
        cut.truncate(cut.len() - 3);
        assert!(decode_container(&cut).is_err(), "truncated");
        assert!(decode_container(&[3, 0, 0, 0, 0, 0, 0, 0, 0]).is_err(), "LZMA is not used");
    }

    #[test]
    fn container_rejects_huge_ulen_and_overruns() {
        for kind in [1, 2] {
            let huge = container_with_ulen(kind, b"hello", i32::MAX);
            let e = decode_container(&huge).unwrap_err();
            assert!(e.to_string().contains("limit"), "type {kind}: {e}");
            // A small `ulen` with a much larger output (a bomb in miniature): only
            // `ulen + 1` bytes are inflated, then the length check fails.
            let bomb = container_with_ulen(kind, &vec![0u8; 1 << 20], 10);
            let e = decode_container(&bomb).unwrap_err();
            assert!(e.to_string().contains("11 bytes, expected 10"), "type {kind}: {e}");
        }
        let mut big = vec![0u8; 5];
        big[1..5].copy_from_slice(&((MAX_GROUP + 1) as i32).to_be_bytes());
        assert!(decode_container(&big).is_err(), "clen over the cap");
    }
}
