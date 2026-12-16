//! Entry swap files (`entryswaps*.dat`): a `1` header line, then one
//! `Name,option,option,...` line per menu. Windows-1252 text.

use crate::FormatError;
use encoding_rs::WINDOWS_1252;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    BankWithdraw,
    BankDeposit,
    /// A shop's Buy menu, or the inventory's Sell menu while a shop is open.
    Shop,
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

    /// NPC/object markers win over bank and shop options, so a line like
    /// `Tool Leprechaun,Exchange,Talk-to,Deposit-all` is an NPC line. Bank and shop
    /// lines are recognised by a real amount ([`is_withdraw`], [`is_deposit`],
    /// [`is_shop_buy`], [`is_shop_sell`]): an object's `Deposit-box` is not one.
    pub fn category(&self) -> Category {
        let o = || self.options.iter().map(String::as_str);
        if o().any(|x| x.starts_with('-') || NPC_OBJECT_OPTIONS.contains(&x)) {
            Category::NpcObject
        } else if o().any(is_withdraw) {
            Category::BankWithdraw
        } else if o().any(is_deposit) {
            Category::BankDeposit
        } else if o().any(|x| is_shop_buy(x) || is_shop_sell(x)) {
            Category::Shop
        } else {
            Category::Item
        }
    }
}

/// A bank amount after "Withdraw-" / "Deposit-": 1, 5, 10, X, All, All-but-1 or a
/// custom number.
fn bank_amount(rest: &str) -> bool {
    matches!(rest, "X" | "All" | "All-but-1") || number(rest)
}

/// A shop amount after "Buy " / "Sell ": a number or X.
fn shop_amount(rest: &str) -> bool {
    rest == "X" || number(rest)
}

fn number(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `Withdraw-<amount>`, e.g. `Withdraw-1`, `Withdraw-14`, `Withdraw-All-but-1`.
pub fn is_withdraw(o: &str) -> bool {
    o.strip_prefix("Withdraw-").is_some_and(bank_amount)
}

/// `Deposit-<amount>`, e.g. `Deposit-All`, `Deposit-14` (not an object's `Deposit-box`).
pub fn is_deposit(o: &str) -> bool {
    o.strip_prefix("Deposit-").is_some_and(bank_amount)
}

/// A shop's stock option: `Buy <n>` or `Buy X` (a space, not a hyphen).
pub fn is_shop_buy(o: &str) -> bool {
    o.strip_prefix("Buy ").is_some_and(shop_amount)
}

/// The inventory's option while a shop is open: `Sell <n>` or `Sell X`.
pub fn is_shop_sell(o: &str) -> bool {
    o.strip_prefix("Sell ").is_some_and(shop_amount)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwapFile {
    pub header: String,
    pub lines: Vec<SwapLine>,
}

impl SwapFile {
    /// The version this crate reads and writes: the header line.
    pub const VERSION: &'static str = "1";

    /// Reads a file of [`Self::VERSION`]; any other header is an unknown version.
    pub fn parse(bytes: &[u8]) -> Result<SwapFile, FormatError> {
        let f = Self::read(bytes);
        if f.header != Self::VERSION {
            return Err(FormatError::UnknownVersion { found: f.header });
        }
        Ok(f)
    }

    /// Reads a file whatever version its header says, with the known layout. A file of
    /// [`Self::VERSION`] reads as [`Self::parse`] reads it. Another version is read only
    /// when its header is a number and the file writes back to exactly its bytes; else it
    /// is an unknown version, as `parse` says. A header that isn't a number (a BOM before
    /// it, a space after it) is no version.
    pub fn parse_any_version(bytes: &[u8]) -> Result<SwapFile, FormatError> {
        let f = Self::read(bytes);
        if f.header == Self::VERSION {
            return Ok(f);
        }
        let number = !f.header.is_empty() && f.header.bytes().all(|b| b.is_ascii_digit());
        if number && f.to_bytes().as_deref() == Ok(bytes) {
            return Ok(f);
        }
        Err(FormatError::UnknownVersion { found: f.header })
    }

    /// The version, when it isn't [`Self::VERSION`].
    pub fn unknown_version(&self) -> Option<&str> {
        (self.header != Self::VERSION).then_some(self.header.as_str())
    }

    /// The version `bytes` say they are, as `parse` reads the header; nothing else is read.
    pub fn version_of(bytes: &[u8]) -> String {
        let first = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
        let (text, _) = WINDOWS_1252.decode_without_bom_handling(first);
        text.trim_end_matches('\r').to_owned()
    }

    /// The header and the lines, whatever the header says.
    fn read(bytes: &[u8]) -> SwapFile {
        // Never BOM-sniffed: a file starting with one has no `1` header (as the sync's
        // damage check says), and every byte is Windows-1252.
        let (text, _) = WINDOWS_1252.decode_without_bom_handling(bytes);
        let mut rows = text.split('\n').map(|l| l.trim_end_matches('\r'));
        let header = rows.next().unwrap_or("").to_owned();
        let lines = rows
            .filter(|l| !l.trim().is_empty())
            .map(SwapLine::from_csv)
            .collect();
        SwapFile { header, lines }
    }

    /// The file's bytes. Fails, rather than change the file's structure, when the header
    /// has a line break, or a name or option has a comma or line break; and when some text
    /// isn't Windows-1252.
    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let breaks = |s: &str| s.contains(['\n', '\r']);
        let mut text = String::new();
        if breaks(&self.header) {
            return Err(FormatError::Malformed { offset: 0, what: format!("the header has a line break: {:?}", self.header) });
        }
        text.push_str(&self.header);
        text.push('\n');
        for l in &self.lines {
            let fields = || std::iter::once(&l.name).chain(&l.options);
            if let Some(bad) = fields().find(|f| f.contains(',') || breaks(f)) {
                let what = format!("a name or option has a comma or line break: {bad:?}");
                return Err(FormatError::Malformed { offset: text.len(), what });
            }
            // Named alone: the whole file's text would be an unreadable error.
            if let Some(bad) = fields().find(|f| !crate::encodable(f)) {
                return Err(FormatError::Unencodable { text: bad.clone() });
            }
            text.push_str(&l.to_csv());
            text.push('\n');
        }
        let (bytes, _, had_errors) = WINDOWS_1252.encode(&text);
        if had_errors {
            // Every name and option was checked above: only the header is left.
            return Err(FormatError::Unencodable { text: self.header.clone() });
        }
        Ok(bytes.into_owned())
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

    /// Three-way merge by menu (see `same_menu`): `theirs` (the file on disk now) with the
    /// lines the user changed, added or removed from `base` to `mine`. A menu both changed
    /// differently is a clash, named for the user; `mine`'s lines of it are taken. The
    /// header is `theirs`'.
    pub fn merge(base: &SwapFile, mine: &SwapFile, theirs: &SwapFile) -> crate::Merged<SwapFile> {
        let (b, m, t) = (menus(base), menus(mine), menus(theirs));
        let mut keys = t.0.clone();
        keys.extend(m.0.iter().filter(|k| !t.1.contains_key(*k)).cloned());
        let none = Vec::new();
        let mut lines = Vec::new();
        let mut clashes = Vec::new();
        for k in &keys {
            let [b, m, t] = [&b, &m, &t].map(|g| g.1.get(k).unwrap_or(&none));
            let take = if m == b {
                t
            } else {
                if t != b && t != m {
                    let clash = format!("the swap for \"{}\"", k.0);
                    if !clashes.contains(&clash) {
                        clashes.push(clash);
                    }
                }
                m
            };
            lines.extend(take.iter().cloned());
        }
        crate::Merged { value: SwapFile { header: theirs.header.clone(), lines }, clashes }
    }
}

/// A menu: a line's name and its options in sorted order (see `SwapLine::same_menu`).
type MenuKey = (String, Vec<String>);

/// `f`'s menus in the order each first appears, and the lines of each.
fn menus(f: &SwapFile) -> (Vec<MenuKey>, std::collections::HashMap<MenuKey, Vec<SwapLine>>) {
    let mut order = Vec::new();
    let mut lines: std::collections::HashMap<MenuKey, Vec<SwapLine>> = std::collections::HashMap::new();
    for l in &f.lines {
        let mut options = l.options.clone();
        options.sort_unstable();
        let key = (l.name.clone(), options);
        let v = lines.entry(key.clone()).or_default();
        if v.is_empty() {
            order.push(key);
        }
        v.push(l.clone());
    }
    (order, lines)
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
    /// A UTF-8 BOM is not decoded away: the header is not `1`, as the sync's damage
    /// check says too.
    #[test] fn rejects_a_bom() {
        assert!(matches!(SwapFile::parse(b"\xef\xbb\xbf1\nA,x\n"), Err(FormatError::UnknownVersion { .. })));
    }
    fn file(text: &str) -> SwapFile {
        SwapFile::parse(text.as_bytes()).unwrap()
    }
    fn text(f: &SwapFile) -> String {
        String::from_utf8(f.to_bytes().unwrap()).unwrap()
    }
    /// Menus each side changed apply; untouched ones come from theirs.
    #[test] fn merge_by_menu() {
        let base = file("1\nA,x,y\nB,y\nD,z\n");
        // Mine: A reordered, D removed, E added. Theirs: C added.
        let mine = file("1\nA,y,x\nB,y\nE,q\n");
        let theirs = file("1\nA,x,y\nB,y\nC,w\nD,z\n");
        let m = SwapFile::merge(&base, &mine, &theirs);
        assert!(m.clashes.is_empty(), "{:?}", m.clashes);
        assert_eq!(text(&m.value), "1\nA,y,x\nB,y\nC,w\nE,q\n");
        // Theirs removed one mine left alone: removed.
        let theirs = file("1\nA,x,y\nD,z\n");
        assert_eq!(text(&SwapFile::merge(&base, &mine, &theirs).value), "1\nA,y,x\nE,q\n");
    }
    /// The same menu changed both ways: a clash by its name, mine taken. The same change
    /// on both sides is none.
    #[test] fn merge_clash_on_the_same_menu() {
        let base = file("1\nA,x,y,z\nB,y\n");
        let mine = file("1\nA,y,x,z\nB,y\n");
        let theirs = file("1\nA,z,x,y\nB,y\nC,w\n");
        let m = SwapFile::merge(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["the swap for \"A\"".to_string()]);
        assert_eq!(text(&m.value), "1\nA,y,x,z\nB,y\nC,w\n");
        assert!(SwapFile::merge(&base, &mine, &mine).clashes.is_empty());
        // Both added the same menu differently.
        let mine = file("1\nA,x,y,z\nB,y\nN,a,b\n");
        let theirs = file("1\nA,x,y,z\nB,y\nN,b,a\n");
        let m = SwapFile::merge(&base, &mine, &theirs);
        assert_eq!(m.clashes, vec!["the swap for \"N\"".to_string()]);
        assert_eq!(text(&m.value), "1\nA,x,y,z\nB,y\nN,a,b\n");
    }
    #[test] fn rejects_unknown_header() {
        assert!(matches!(SwapFile::parse(b"2\nA,x\n"), Err(FormatError::UnknownVersion { .. })));
    }
    /// Another version that reads cleanly with the known layout (it writes back to exactly
    /// its bytes) is read, and keeps its version.
    #[test] fn any_version_reads_a_clean_unknown_version() {
        let b = b"2\nA,x,y\nB,z\n";
        let f = SwapFile::parse_any_version(b).unwrap();
        assert_eq!((f.header.as_str(), f.lines.len()), ("2", 2));
        assert_eq!(f.unknown_version(), Some("2"));
        assert_eq!(f.to_bytes().unwrap(), b.to_vec());
        let mut edited = f.clone();
        edited.upsert(SwapLine::from_csv("C,w"));
        assert_eq!(edited.to_bytes().unwrap(), b"2\nA,x,y\nB,z\nC,w\n".to_vec(), "saved in its own version");
        // The known version reads as `parse` reads it (a CRLF file too) and is not unknown.
        let known = SwapFile::parse_any_version(b"1\r\nA,x\r\n").unwrap();
        assert_eq!((known.unknown_version(), known.lines.len()), (None, 1));
    }
    /// Another version that doesn't write back to exactly its bytes is refused, naming it:
    /// CRLF, a blank line, no final newline.
    #[test] fn any_version_refuses_an_unknown_version_that_does_not_round_trip() {
        for b in [&b"2\r\nA,x\r\n"[..], b"2\nA,x\n\nB,y\n", b"2\nA,x"] {
            assert_eq!(SwapFile::parse_any_version(b), Err(FormatError::UnknownVersion { found: "2".into() }), "{b:?}");
        }
    }
    /// A first line that isn't a number is no version: damage, refused as before.
    #[test] fn any_version_refuses_a_first_line_that_is_not_a_number() {
        for b in [&b"\xef\xbb\xbf1\nA,x\n"[..], b"1 \nA,x\n", b"\nA,x\n", b"v2\nA,x\n", b""] {
            assert!(matches!(SwapFile::parse_any_version(b), Err(FormatError::UnknownVersion { .. })), "{b:?}");
        }
        assert_eq!(SwapFile::version_of(b"2\r\nA,x\r\n"), "2");
        assert_eq!(SwapFile::version_of(b""), "");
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
    /// 12e Minor M1: an object's "Deposit-box" is not a bank amount.
    #[test] fn category_bank_booth_deposit_box_is_not_deposit() {
        assert_eq!(SwapLine::from_csv("Bank booth,Deposit-box").category(), Category::Item);
        assert_eq!(SwapLine::from_csv("Chest,Withdraw-items").category(), Category::Item);
        assert_eq!(SwapLine::from_csv("Coal,Deposit-14").category(), Category::BankDeposit, "custom-X amount");
        assert_eq!(SwapLine::from_csv("Coal,Withdraw-All-but-1").category(), Category::BankWithdraw);
    }
    #[test] fn category_shop() {
        assert_eq!(SwapLine::from_csv("Battlestaff,Buy 50,Buy 1,Buy 5,Buy 10,Value").category(), Category::Shop);
        assert_eq!(SwapLine::from_csv("Battlestaff,Sell 1,Value").category(), Category::Shop);
        assert_eq!(SwapLine::from_csv("Battlestaff,Buy X").category(), Category::Shop);
        assert_eq!(SwapLine::from_csv("Battlestaff,Value").category(), Category::Item, "Value alone is not a shop line");
        assert_eq!(SwapLine::from_csv("Battlestaff,Buy-1").category(), Category::Item, "shop options use a space");
        assert_eq!(SwapLine::from_csv("Battlestaff,Buy lots").category(), Category::Item);
    }
    /// A comma or line break inside a field would change the file's structure (a line
    /// splits, an option moves into another field): writing it is refused.
    #[test] fn to_bytes_rejects_commas_and_line_breaks() {
        let file = |header: &str, name: &str, option: &str| SwapFile {
            header: header.into(),
            lines: vec![SwapLine { name: name.into(), options: vec!["Use".into(), option.into()] }],
        };
        for (header, name, option) in
            [("1", "A,B", "x"), ("1", "A", "x,y"), ("1", "A\nB", "x"), ("1", "A", "x\r"), ("1", "A\r\nB", "x"), ("1\n", "A", "x")]
        {
            let r = file(header, name, option).to_bytes();
            assert!(matches!(r, Err(FormatError::Malformed { .. })), "{header:?} {name:?} {option:?}: {r:?}");
        }
        assert_eq!(file("1", "A b-c", "x y").to_bytes().unwrap(), b"1\nA b-c,Use,x y\n".to_vec());
    }
    #[test] fn cp1252_roundtrip() {
        let b = b"1\nCaf\xe9,Use\n";
        assert_eq!(SwapFile::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
    }
    /// Text Windows-1252 can't hold fails with just that name or option, never the
    /// whole file.
    #[test] fn unencodable_names_only_the_bad_text() {
        let mut f = SwapFile::parse(b"1\nBanker,Bank\nZaff,Trade\n").unwrap();
        f.lines[1].options.push("Wield\u{2192}".into());
        assert_eq!(f.to_bytes(), Err(FormatError::Unencodable { text: "Wield\u{2192}".into() }));
        f.lines[1].options.pop();
        f.lines[0].name = "\u{1f600}".into();
        assert_eq!(f.to_bytes(), Err(FormatError::Unencodable { text: "\u{1f600}".into() }));
        f.lines[0].name = "Banker".into();
        f.header = "1\u{2192}".into();
        assert_eq!(f.to_bytes(), Err(FormatError::Unencodable { text: "1\u{2192}".into() }), "the header alone");
    }
}
