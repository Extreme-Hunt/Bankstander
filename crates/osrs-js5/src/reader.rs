//! A big-endian cursor over cache data (RuneLite `io/InputStream.java`, BSD-2-Clause).
//! Every read past the end is an error, never a panic.

use crate::{format_err, Js5Error};

/// Bytes 0x80..0xa0 of the cache's CP-1252 strings; 0 marks a byte with no character
/// (read as `?`, as RuneLite does).
const CP1252_HIGH: [char; 32] = [
    '\u{20ac}', '\0', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02c6}', '\u{2030}',
    '\u{0160}', '\u{2039}', '\u{0152}', '\0', '\u{017d}', '\0', '\0', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}',
    '\u{2022}', '\u{2013}', '\u{2014}', '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}', '\u{0153}', '\0', '\u{017e}',
    '\u{0178}',
];

pub struct Reader<'a> {
    b: &'a [u8],
    at: usize,
    /// What is read, for error messages ("reference table", "item 4151", ...).
    what: &'a str,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8], what: &'a str) -> Reader<'a> {
        Reader { b, at: 0, what }
    }

    pub fn truncated(&self) -> Js5Error {
        format_err(format!("{} is truncated", self.what))
    }

    pub fn take<const N: usize>(&mut self) -> Result<[u8; N], Js5Error> {
        let s = self.b.get(self.at..self.at + N).ok_or_else(|| self.truncated())?;
        self.at += N;
        Ok(s.try_into().unwrap())
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Js5Error> {
        if self.b.len() - self.at < n {
            return Err(self.truncated());
        }
        self.at += n;
        Ok(())
    }

    /// Bytes not read yet.
    pub fn remaining(&self) -> usize {
        self.b.len() - self.at
    }

    pub fn u8(&mut self) -> Result<u8, Js5Error> {
        Ok(self.take::<1>()?[0])
    }

    pub fn u16(&mut self) -> Result<u32, Js5Error> {
        Ok(u16::from_be_bytes(self.take()?) as u32)
    }

    pub fn u24(&mut self) -> Result<u32, Js5Error> {
        let [a, b, c] = self.take()?;
        Ok(u32::from_be_bytes([0, a, b, c]))
    }

    pub fn i32(&mut self) -> Result<i32, Js5Error> {
        Ok(i32::from_be_bytes(self.take()?))
    }

    pub fn i64(&mut self) -> Result<i64, Js5Error> {
        Ok(i64::from_be_bytes(self.take()?))
    }

    fn peek(&self) -> Result<u8, Js5Error> {
        self.b.get(self.at).copied().ok_or_else(|| self.truncated())
    }

    /// `readBigSmart`: a u16, or an i32 with the top bit cleared when the first byte is
    /// 0x80 or more.
    pub fn big_smart(&mut self) -> Result<u32, Js5Error> {
        if self.peek()? >= 0x80 {
            Ok(self.i32()? as u32 & 0x7fff_ffff)
        } else {
            self.u16()
        }
    }

    /// `readUnsignedShortSmart` minus one, as `readUnsignedShortSmartMinusOne`: one byte
    /// below 0x80, else two.
    pub fn short_smart_minus_one(&mut self) -> Result<i32, Js5Error> {
        if self.peek()? < 0x80 {
            Ok(self.u8()? as i32 - 1)
        } else {
            Ok(self.u16()? as i32 - 0x8001)
        }
    }

    /// A 0-terminated CP-1252 string (`readString`).
    pub fn string(&mut self) -> Result<String, Js5Error> {
        let mut s = String::new();
        loop {
            match self.u8()? {
                0 => return Ok(s),
                c @ 0x80..0xa0 => {
                    let ch = CP1252_HIGH[c as usize - 0x80];
                    s.push(if ch == '\0' { '?' } else { ch });
                }
                c => s.push(c as char),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_smarts_and_strings() {
        let b = [
            0x01, 0x02, 0x03, 0x04, 0x05, 0x06, // u16, u24
            0x00, 0x05, 0x80, 0x01, 0x00, 0x00, // big smart 5, big smart 0x10000
            0x05, 0x80, 0x05, // short smart - 1: 4, 4
            b'A', 0x80, 0x81, 0xe9, 0, // "A€?é"
        ];
        let mut r = Reader::new(&b, "test");
        assert_eq!(r.u16().unwrap(), 0x0102);
        assert_eq!(r.u24().unwrap(), 0x030405);
        assert_eq!(r.u8().unwrap(), 6);
        assert_eq!(r.big_smart().unwrap(), 5);
        assert_eq!(r.big_smart().unwrap(), 0x10000);
        assert_eq!(r.short_smart_minus_one().unwrap(), 4);
        assert_eq!(r.short_smart_minus_one().unwrap(), 4);
        assert_eq!(r.string().unwrap(), "A\u{20ac}?\u{e9}");
        assert_eq!(r.remaining(), 0);
        let e = r.u8().unwrap_err();
        assert_eq!(e.to_string(), "test is truncated");
        assert!(Reader::new(b"abc", "s").string().is_err(), "unterminated string");
        assert!(Reader::new(b"ab", "s").skip(3).is_err());
    }
}
