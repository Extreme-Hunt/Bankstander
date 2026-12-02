//! Entry swap files (`entryswaps*.dat`): a `1` header line, then one
//! `Name,option,option,...` line per menu. Windows-1252 text.

use crate::FormatError;
use encoding_rs::WINDOWS_1252;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    BankWithdraw,
    BankDeposit,
    NpcObject,
    Item,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SwapLine {
    pub name: String,
    pub options: Vec<String>,
}

const NPC_OBJECT_OPTIONS: [&str; 10] = [
    "Talk-to",
    "Bank",
    "Trade",
    "Attack",
    "Pickpocket",
    "Climb-up",
    "Climb-down",
    "Enter",
    "Board",
    "Exchange",
];

impl SwapLine {
    pub fn from_csv(s: &str) -> SwapLine {
        let mut parts = s.split(',').map(str::to_owned);
        let name = parts.next().unwrap_or_default();
        SwapLine { name, options: parts.collect() }
    }

    fn to_csv(&self) -> String {
        let mut s = self.name.clone();
        for o in &self.options {
            s.push(',');
            s.push_str(o);
        }
        s
    }

    /// Same name and the same set of options, in any order. A leading `-`
    /// is part of the option, so `-a` and `a` differ.
    pub fn same_menu(&self, other: &SwapLine) -> bool {
        if self.name != other.name {
            return false;
        }
        fn sorted(l: &SwapLine) -> Vec<&str> {
            let mut v: Vec<&str> = l.options.iter().map(String::as_str).collect();
            v.sort_unstable();
            v
        }
        sorted(self) == sorted(other)
    }

    /// NPC/object markers win over bank prefixes, so a line like
    /// `Tool Leprechaun,Exchange,Talk-to,Deposit-all` is an NPC line.
    pub fn category(&self) -> Category {
        let o = &self.options;
        if o.iter().any(|x| x.starts_with('-') || NPC_OBJECT_OPTIONS.contains(&x.as_str())) {
            Category::NpcObject
        } else if o.iter().any(|x| x.starts_with("Withdraw-")) {
            Category::BankWithdraw
        } else if o.iter().any(|x| x.starts_with("Deposit-")) {
            Category::BankDeposit
        } else {
            Category::Item
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapFile {
    pub header: String,
    pub lines: Vec<SwapLine>,
}

impl SwapFile {
    pub fn parse(bytes: &[u8]) -> Result<SwapFile, FormatError> {
        let (text, _, _) = WINDOWS_1252.decode(bytes);
        let mut rows = text.split('\n').map(|l| l.trim_end_matches('\r'));
        let header = rows.next().unwrap_or("");
        if header != "1" {
            return Err(FormatError::UnknownVersion { found: header.to_owned() });
        }
        let lines = rows
            .filter(|l| !l.trim().is_empty())
            .map(SwapLine::from_csv)
            .collect();
        Ok(SwapFile { header: header.to_owned(), lines })
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let mut text = String::new();
        text.push_str(&self.header);
        text.push('\n');
        for l in &self.lines {
            text.push_str(&l.to_csv());
            text.push('\n');
        }
        let (bytes, _, had_errors) = WINDOWS_1252.encode(&text);
        if had_errors {
            return Err(FormatError::Unencodable { text });
        }
        Ok(bytes.into_owned())
    }

    /// Stable sort on the name only, ASCII case-folded, byte-wise; matches
    /// `LC_ALL=C sort -s -f -t, -k1,1`.
    pub fn sort_az(&mut self) {
        let key = |l: &SwapLine| l.name.bytes().map(|c| c.to_ascii_uppercase()).collect::<Vec<u8>>();
        self.lines.sort_by(|a, b| key(a).cmp(&key(b)));
    }

    /// Replace the first line with the same menu (dropping later copies), or append.
    pub fn upsert(&mut self, line: SwapLine) {
        match self.lines.iter().position(|l| l.same_menu(&line)) {
            Some(i) => {
                let mut idx = 0;
                self.lines.retain(|l| {
                    let keep = idx <= i || !l.same_menu(&line);
                    idx += 1;
                    keep
                });
                self.lines[i] = line;
            }
            None => self.lines.push(line),
        }
    }

    pub fn dedupe_exact(&mut self) {
        let mut seen = std::collections::HashSet::new();
        self.lines.retain(|l| seen.insert(l.clone()));
    }

    pub fn indices_for(&self, name: &str) -> Vec<usize> {
        (0..self.lines.len()).filter(|&i| self.lines[i].name == name).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test] fn roundtrip_fixture() {
        let b = include_bytes!("../tests/fixtures/swaps_u0.dat");
        assert_eq!(SwapFile::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
    }
    #[test] fn parse_crlf_blank_lines_no_final_newline() {
        let f = SwapFile::parse(b"1\r\nA,x,y\r\n\r\nB,z").unwrap();
        assert_eq!(f.lines.len(), 2);
        assert_eq!(f.to_bytes().unwrap(), b"1\nA,x,y\nB,z\n".to_vec());
    }
    #[test] fn rejects_unknown_header() {
        assert!(matches!(SwapFile::parse(b"2\nA,x\n"), Err(FormatError::UnknownVersion { .. })));
    }
    #[test] fn sort_matches_osrs_sync_sh() {
        let mut f = SwapFile::parse(b"1\nb,1\nA,2\na,3\nB,4\n").unwrap();
        f.sort_az();
        assert_eq!(f.to_bytes().unwrap(), b"1\nA,2\na,3\nb,1\nB,4\n".to_vec());
    }
    #[test] fn sorted_fixture_is_unchanged_by_sort() {
        let b = include_bytes!("../tests/fixtures/swaps_u0.dat");
        let mut f = SwapFile::parse(b).unwrap(); f.sort_az();
        assert_eq!(f.to_bytes().unwrap(), b.to_vec());
    }
    #[test] fn same_menu_is_name_plus_option_set_with_dash() {
        let l = |s: &str| SwapLine::from_csv(s);
        assert!(l("X,a,b").same_menu(&l("X,b,a")));
        assert!(!l("X,a").same_menu(&l("X,a,b")));
        assert!(!l("X,-a,b").same_menu(&l("X,a,b")));
    }
    #[test] fn upsert_replaces_same_menu_keeps_others() {
        let mut f = SwapFile::parse(b"1\nX,a,b\nX,a\n").unwrap();
        f.upsert(SwapLine::from_csv("X,b,a"));
        assert_eq!(f.to_bytes().unwrap(), b"1\nX,b,a\nX,a\n".to_vec());
    }
    #[test] fn dedupe_removes_only_exact_duplicates() {
        let mut f = SwapFile::parse(b"1\nX,a,b\nX,a,b\nX,b,a\n").unwrap();
        f.dedupe_exact();
        assert_eq!(f.lines.len(), 2);
    }
    #[test] fn categories() {
        assert_eq!(SwapLine::from_csv("Coins,Withdraw-All,Withdraw-5").category(), Category::BankWithdraw);
        assert_eq!(SwapLine::from_csv("Feather,Deposit-All").category(), Category::BankDeposit);
        assert_eq!(SwapLine::from_csv("Guard,-Attack,-Pickpocket").category(), Category::NpcObject);
        assert_eq!(SwapLine::from_csv("Banker,Bank,Talk-to,Collect").category(), Category::NpcObject);
        assert_eq!(SwapLine::from_csv("Battlestaff,Use,Wield,Drop").category(), Category::Item);
        assert_eq!(SwapLine::from_csv("Tool Leprechaun,Exchange,Talk-to,Deposit-all").category(), Category::NpcObject);
    }
    #[test] fn cp1252_roundtrip() {
        let b = b"1\nCaf\xe9,Use\n";
        assert_eq!(SwapFile::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
    }
}
