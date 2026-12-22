//! Editing operations for the swaps view. UI-independent so the bank-swaps editor can
//! reuse them. Lines are only ever removed when they are exact duplicates of another
//! line; same name with a different option set is a different menu and is kept.
// Clippy 1.100.1 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use osrs_formats::{is_deposit, is_shop_buy, is_shop_sell, is_withdraw, Category, SwapFile, SwapLine};
use osrs_menus::{ItemMenus, MenuIndex, REMOVE, USE};

use crate::session::{Area, Session};

/// A withdraw line's menu in the bank (spec addendum 2, "Bank swaps panel"), in the
/// game's order. Its "Placeholder" and "Examine" ([`WITHDRAW_MORE`]) are offered but
/// never preselected: the client's own lines don't name them.
const WITHDRAW: [&str; 6] = ["Withdraw-1", "Withdraw-5", "Withdraw-10", "Withdraw-X", "Withdraw-All", "Withdraw-All-but-1"];
const WITHDRAW_MORE: [&str; 2] = ["Placeholder", "Examine"];
/// A deposit line's menu starts with these; the item's own options 1..4 follow.
const DEPOSIT: [&str; 5] = ["Deposit-1", "Deposit-5", "Deposit-10", "Deposit-X", "Deposit-All"];
/// In every menu, never in a line the client writes; offered, not preselected.
const EXAMINE: &str = "Examine";

/// A name as the menu index keys it (`osrs_menus`: trimmed, lower case).
pub fn name_key(name: &str) -> String {
    #[cfg(test)]
    tests::KEYS_MADE.with(|n| n.set(n.get() + 1));
    name.trim().to_lowercase()
}

/// Sorts the lines A-Z by trimmed name, ASCII case-folded, byte-wise (otherwise as
/// `LC_ALL=C sort -s -f -t, -k1,1`). Stable: lines of one name keep their order, which the client
/// relies on (it falls back to any saved order for a name). Applied at load and save.
pub fn sort_lines(f: &mut SwapFile) {
    f.lines.sort_by_cached_key(sort_key);
}

fn sort_key(l: &SwapLine) -> Vec<u8> {
    l.name.trim().to_ascii_uppercase().into_bytes()
}

/// A shop's stock menu and the inventory's menu while a shop is open (spec theme
/// addendum 5), in the game's order. "Examine" is offered, not preselected.
const SHOP_BUY: [&str; 5] = ["Value", "Buy 1", "Buy 5", "Buy 10", "Buy 50"];
const SHOP_SELL: [&str; 5] = ["Value", "Sell 1", "Sell 5", "Sell 10", "Sell 50"];

/// An option only the bank's menus have: never offered off the bank.
fn is_bank_option(o: &str) -> bool {
    is_withdraw(o) || is_deposit(o) || o == WITHDRAW_MORE[0]
}

/// An option only a shop's menus have: never offered off the shop.
fn is_shop_option(o: &str) -> bool {
    is_shop_buy(o) || is_shop_sell(o)
}

/// Which menu a line's options come from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum OptionsKind {
    /// The item's inventory menu, or the NPC's or object's menu.
    #[default]
    Any,
    /// The item's menu when worn (equipment): "Remove" and its worn options.
    Worn,
    BankWithdraw,
    BankDeposit,
    /// A shop's stock menu: "Value", "Buy 1", ...
    ShopBuy,
    /// The inventory's menu while a shop is open: "Value", "Sell 1", ...
    ShopSell,
}

fn bare(o: &str) -> &str {
    o.strip_prefix('-').unwrap_or(o)
}

impl OptionsKind {
    /// The menu line `l` reorders:
    /// - a line naming a bank amount (`Withdraw-14`, `Deposit-All`) is a bank line, also
    ///   when some options are hidden ("-") (which makes its category NPC/object);
    /// - a line naming a shop amount (`Buy 50`, `Sell X`) is a shop line;
    /// - a line naming "Remove", or (with `index`) only options of the item's worn menu
    ///   and some not in its inventory menu, is a worn line;
    /// - otherwise the item's, NPC's or object's own menu (`Any`).
    pub fn of_line(l: &SwapLine, index: Option<&MenuIndex>) -> OptionsKind {
        if let Some(k) = bank_kind(&l.options) {
            return k;
        }
        let opts = || l.options.iter().map(|o| bare(o));
        if opts().any(is_shop_buy) {
            return OptionsKind::ShopBuy;
        }
        if opts().any(is_shop_sell) {
            return OptionsKind::ShopSell;
        }
        if opts().any(|o| o == REMOVE) {
            return OptionsKind::Worn;
        }
        if let Some(m) = index.and_then(|ix| ix.item(&l.name)) {
            let (worn, inv) = (m.worn_menu(), m.inventory_menu());
            let in_worn = |o: &str| worn.iter().any(|w| w == o);
            let in_inv = |o: &str| inv.iter().any(|w| w == o);
            if !worn.is_empty() && opts().all(in_worn) && opts().any(|o| !in_inv(o)) {
                return OptionsKind::Worn;
            }
        }
        // Not a bank amount above (e.g. an object's "Deposit-box"): the line's own menu,
        // whatever its category says.
        OptionsKind::Any
    }
}

/// The bank menu a line with `options` reorders: withdraw if it names a withdraw amount
/// (`Withdraw-14`), else deposit if it names a deposit amount, else `None`. As
/// [`OptionsKind::of_line`] says.
pub fn bank_kind<S: AsRef<str>>(options: &[S]) -> Option<OptionsKind> {
    let opts = || options.iter().map(|o| bare(o.as_ref()));
    if opts().any(is_withdraw) {
        Some(OptionsKind::BankWithdraw)
    } else if opts().any(is_deposit) {
        Some(OptionsKind::BankDeposit)
    } else {
        None
    }
}

/// The bank menu option `option` (with or without its `-`) is in: `Withdraw-*` the
/// withdraw menu, `Deposit-*` the deposit menu, anything else neither.
pub fn bank_group(option: &str) -> Option<OptionsKind> {
    let o = bare(option);
    if is_withdraw(o) {
        Some(OptionsKind::BankWithdraw)
    } else if is_deposit(o) {
        Some(OptionsKind::BankDeposit)
    } else {
        None
    }
}

/// Does a line with `options` name both a withdraw and a deposit amount (hidden ones
/// too)? Such a line (the user's `Bird nest,Deposit-All,…,Withdraw-14,…`) orders both
/// bank menus, each by its own options; it is shown as such and never rewritten.
pub fn is_mixed_bank<S: AsRef<str>>(options: &[S]) -> bool {
    bank_groups(options).len() == 2
}

/// "withdraw" or "deposit", for notes.
pub fn bank_word(kind: OptionsKind) -> &'static str {
    if kind == OptionsKind::BankDeposit {
        "deposit"
    } else {
        "withdraw"
    }
}

/// The bank menus a line with `options` orders: each of withdraw and deposit it names
/// an amount of (hidden ones too), withdraw first; both for a mixed line.
fn bank_groups<S: AsRef<str>>(options: &[S]) -> Vec<OptionsKind> {
    [OptionsKind::BankWithdraw, OptionsKind::BankDeposit].into_iter().filter(|&k| options.iter().any(|o| bank_group(o.as_ref()) == Some(k))).collect()
}

/// The bank menus `name` (any case) has a line of in `f`, leaving out line `except`:
/// a mixed line is one of both.
pub fn bank_kinds(f: &SwapFile, name: &str, except: Option<usize>) -> Vec<OptionsKind> {
    let key = name_key(name);
    let mut out = Vec::new();
    for (i, l) in f.lines.iter().enumerate() {
        if Some(i) == except || name_key(&l.name) != key {
            continue;
        }
        for k in bank_groups(&l.options) {
            if !out.contains(&k) {
                out.push(k);
            }
        }
    }
    out
}

/// One bank swap per kind (2026-12-15): the editor never makes a second withdraw or
/// deposit line of a name. Returns the bank menu that a line for `name` with `options`
/// would be a second line of: added to `f` (`changing: None`), or line `changing`
/// changed to them. A line that only replaces one of the same options, or keeps its
/// line's kinds, is fine. A mixed line ([`is_mixed_bank`]) is a line of both kinds.
/// Files that already hold several lines of a kind keep them (the game writes one per
/// custom amount); they are only never made here.
pub fn second_bank_line(f: &SwapFile, name: &str, options: &[String], changing: Option<usize>) -> Option<OptionsKind> {
    let kinds = bank_groups(options);
    let own = match changing {
        Some(i) => f.lines.get(i).map(|l| bank_groups(&l.options)).unwrap_or_default(),
        None => {
            let line = SwapLine { name: name.trim().to_owned(), options: options.iter().map(|o| o.trim().to_owned()).collect() };
            if f.lines.iter().any(|l| l.same_menu(&line)) {
                return None;
            }
            Vec::new()
        }
    };
    let taken = bank_kinds(f, name, changing);
    kinds.into_iter().find(|k| !own.contains(k) && taken.contains(k))
}

/// The line of `name` (any case) in `f` that already orders its `kind` bank menu (a mixed
/// line orders both), if one does: the line [`second_bank_line`] refuses a second of.
pub fn bank_line_of(f: &SwapFile, name: &str, kind: OptionsKind) -> Option<usize> {
    indices_named(f, name).into_iter().find(|&i| bank_groups(&f.lines[i].options).contains(&kind))
}

/// Does `after` have more withdraw (or deposit) lines of some name (any case; a mixed
/// line counts as one of each) than `before`, and more than one? Then an edit made a second line of a kind, which the
/// editor refuses (see [`second_bank_line`]).
pub fn adds_second_bank_line(before: &SwapFile, after: &SwapFile) -> bool {
    use std::collections::HashMap;
    fn counts(f: &SwapFile) -> HashMap<(String, OptionsKind), usize> {
        let mut m = HashMap::new();
        for l in &f.lines {
            for k in bank_groups(&l.options) {
                *m.entry((name_key(&l.name), k)).or_insert(0) += 1;
            }
        }
        m
    }
    let old = counts(before);
    counts(after).into_iter().any(|(key, n)| n > 1 && n > old.get(&key).copied().unwrap_or(0))
}

/// Does line `l` name an item, so its inventory sprite is shown? Bank, shop and worn
/// lines do; an NPC or object line (an option the NPC/object menus own, or a
/// hidden one) does not, even if an item has the same name. Otherwise the game's
/// menus decide when they know the name, and a name they don't know counts as an item
/// (the caller still needs the item list to know it).
pub fn names_item(l: &SwapLine, index: Option<&MenuIndex>) -> bool {
    if OptionsKind::of_line(l, index) != OptionsKind::Any {
        return true;
    }
    if l.category() == Category::NpcObject {
        return false;
    }
    match index {
        Some(ix) if ix.item(&l.name).is_none() => ix.npc(&l.name).is_none() && ix.object(&l.name).is_none(),
        _ => true,
    }
}

/// What New swap and Ground's add dialog say under a name [`known_name`] doesn't know.
pub const UNKNOWN_NAME: &str = "Not a known item, NPC or object: check the spelling.";

/// Does the game know `name` (any case): an item (the item list's or the menus'), an
/// NPC or an object? Without the menus only the item list is asked, so an NPC or
/// object name is unknown then: callers warn only when the menus are loaded.
pub fn known_name(index: Option<&MenuIndex>, db: &osrs_items::ItemDb, name: &str) -> bool {
    if db.id_for_name_folded(name).is_some() {
        return true;
    }
    index.is_some_and(|ix| ix.item(name).is_some() || ix.npc(name).is_some() || ix.object(name).is_some())
}

/// The deposit side's options of an item: options 1..4 (the drop slot and the
/// client's "Use" are not shown in the bank).
fn bank_side(m: &ItemMenus) -> Vec<String> {
    m.bank_side_ops().into_iter().filter(|o| o != USE).collect()
}

/// The options of the NPC and of the object named `name`, the NPC's first, each once
/// (spec addendum 4: a name both have gets both lists). `None` when neither is known.
pub fn npc_object_menu(index: Option<&MenuIndex>, name: &str) -> Option<Vec<String>> {
    let ix = index?;
    let (npc, object) = (ix.npc(name), ix.object(name));
    if npc.is_none() && object.is_none() {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for o in npc.into_iter().chain(object).flatten() {
        if !out.contains(o) {
            out.push(o.clone());
        }
    }
    Some(out)
}

/// The game's own menu `kind` for `name`, in the game's order, as "+ New swap" preselects
/// it: the inventory menu (options 1..3, "Use", options 4..5), or else the NPC's and
/// object's options; "Remove" and the worn options; the bank's Withdraw-* or Deposit-*
/// and the item's options 1..4; the shop's Value and Buy-* or Sell-* amounts. `None`
/// when the game menus don't know it. Never
/// "Examine", sub-options or the swap file's extras: those are offered by
/// [`options_for`].
pub fn default_menu(index: Option<&MenuIndex>, name: &str, kind: OptionsKind) -> Option<Vec<String>> {
    let item = index.and_then(|ix| ix.item(name));
    let owned = |v: &[&str]| v.iter().map(|o| o.to_string()).collect::<Vec<_>>();
    match kind {
        OptionsKind::Any => item.map(ItemMenus::inventory_menu).or_else(|| npc_object_menu(index, name)),
        OptionsKind::Worn => item.map(ItemMenus::worn_menu).filter(|w| !w.is_empty()),
        OptionsKind::BankWithdraw => Some(owned(&WITHDRAW)),
        OptionsKind::BankDeposit => Some([owned(&DEPOSIT), item.map(bank_side).unwrap_or_default()].concat()),
        OptionsKind::ShopBuy => Some(owned(&SHOP_BUY)),
        OptionsKind::ShopSell => Some(owned(&SHOP_SELL)),
    }
}

/// Every option `name` has in the menu `kind`: its [`default_menu`], then "Examine"
/// (and the bank's "Placeholder"), the item's sub-options (destinations under "Rub" and
/// the like, which a line may name as main entries), any NPC or object options of the
/// same name, then what the swap file already has for this menu. The bank's options
/// (Withdraw-*, Deposit-*, Placeholder) belong to the bank kinds only, and the shop's
/// (Buy n, Sell n) to the shop kinds only; a name the game menus don't know gets only
/// the file's options. See the spec's "Bank swaps panel", "Where the options come
/// from" and theme addenda 4 and 5.
pub fn options_for(index: Option<&MenuIndex>, swaps: &SwapFile, name: &str, kind: OptionsKind) -> Vec<String> {
    let item = index.and_then(|ix| ix.item(name));
    let npc_object = npc_object_menu(index, name);
    let mut out: Vec<String> = Vec::new();
    let mut add = |o: &str| {
        if !out.iter().any(|x| x == o) {
            out.push(o.to_owned());
        }
    };
    default_menu(index, name, kind).unwrap_or_default().iter().for_each(|o| add(o));
    let bank = matches!(kind, OptionsKind::BankWithdraw | OptionsKind::BankDeposit);
    let shop = matches!(kind, OptionsKind::ShopBuy | OptionsKind::ShopSell);
    match kind {
        OptionsKind::Any | OptionsKind::Worn => {
            let known = item.is_some() || (kind == OptionsKind::Any && npc_object.is_some());
            if known {
                add(EXAMINE);
            }
            item.map(ItemMenus::sub_op_list).unwrap_or_default().iter().for_each(|o| add(o));
            if kind == OptionsKind::Any {
                npc_object.unwrap_or_default().iter().for_each(|o| add(o));
            }
        }
        OptionsKind::BankWithdraw => WITHDRAW_MORE.iter().for_each(|o| add(o)),
        OptionsKind::BankDeposit | OptionsKind::ShopBuy | OptionsKind::ShopSell => add(EXAMINE),
    }
    // What the file already has for this menu (custom Withdraw-N among them).
    let key = name_key(name);
    let lines = swaps.lines.iter().filter(|l| name_key(&l.name) == key && OptionsKind::of_line(l, index) == kind);
    for o in lines.flat_map(|l| &l.options) {
        let o = bare(o);
        if !o.trim().is_empty() && (bank || !is_bank_option(o)) && (shop || !is_shop_option(o)) {
            add(o);
        }
    }
    out
}

/// The indices of the lines of `f` for `name` (any case, as the menus key names).
pub fn indices_named(f: &SwapFile, name: &str) -> Vec<usize> {
    let key = name_key(name);
    (0..f.lines.len()).filter(|&i| name_key(&f.lines[i].name) == key).collect()
}

/// How many lines of `f` are for `name` (any case).
pub fn lines_named(f: &SwapFile, name: &str) -> usize {
    indices_named(f, name).len()
}

/// Names for the "+ New swap" name field that contain `q` (any case): the swap file's own
/// names first (those starting with `q` before the rest), then item names. At most
/// `limit`, and none once `q` is one of them.
pub fn name_suggestions(f: &SwapFile, db: &osrs_items::ItemDb, q: &str, limit: usize) -> Vec<String> {
    let q = name_key(q);
    if q.is_empty() {
        return Vec::new();
    }
    // Each name's key is made once, and a set finds the ones already taken.
    let keys: Vec<(String, &str)> = f.lines.iter().map(|l| (name_key(&l.name), l.name.as_str())).collect();
    let prefix = keys.iter().filter(|(k, _)| k.starts_with(&q));
    let inside = keys.iter().filter(|(k, _)| !k.starts_with(&q) && k.contains(&q));
    let items = db.search(&q, limit).into_iter().map(|it| (name_key(&it.name), it.name.as_str())).collect::<Vec<_>>();
    let mut taken = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for (k, n) in prefix.chain(inside).chain(&items) {
        if *k == q {
            return Vec::new();
        }
        if out.len() < limit && taken.insert(k.as_str()) {
            out.push(n.trim().to_owned());
        }
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwapsState {
    pub filter: String,
    pub category: Option<LineFilter>,
}

/// What the Swaps screen's filter picks: the menu a line is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineFilter {
    Item,
    Worn,
    Withdraw,
    Deposit,
    Buy,
    Sell,
    NpcObject,
}

impl LineFilter {
    /// The filter's name, on its pill and in the list's "No lines in …".
    pub const fn word(self) -> &'static str {
        match self {
            LineFilter::Item => "Item",
            LineFilter::Worn => "Worn",
            LineFilter::Withdraw => "Withdraw",
            LineFilter::Deposit => "Deposit",
            LineFilter::Buy => "Buy",
            LineFilter::Sell => "Sell",
            LineFilter::NpcObject => "NPC/object",
        }
    }

    /// Whether line `l` is one of these (by its category and menu, as [`context_label`] says).
    pub fn matches(self, l: &SwapLine, index: Option<&MenuIndex>) -> bool {
        // The menu decides, also for a line with moved-to-bottom ("-") options, which make
        // its category NPC/object; only a line of the item/NPC menu goes by its category.
        let (c, kind) = (l.category(), OptionsKind::of_line(l, index));
        let own = kind == OptionsKind::Any;
        match self {
            LineFilter::Item => own && c != Category::NpcObject,
            LineFilter::Worn => kind == OptionsKind::Worn,
            LineFilter::Withdraw => kind == OptionsKind::BankWithdraw,
            // A mixed line is a withdraw line by its kind, and a deposit line too.
            LineFilter::Deposit => kind == OptionsKind::BankDeposit || is_mixed_bank(&l.options),
            LineFilter::Buy => kind == OptionsKind::ShopBuy,
            LineFilter::Sell => kind == OptionsKind::ShopSell,
            LineFilter::NpcObject => own && c == Category::NpcObject,
        }
    }
}

/// What the Swaps list says when it shows no line: the search's text and the filter's.
pub(crate) fn no_match_text(query: &str, filter: Option<LineFilter>) -> String {
    let query = query.trim();
    let named = if query.is_empty() { String::new() } else { format!(" match \"{query}\"") };
    let within = filter.map_or(String::new(), |f| format!(" in {}", f.word()));
    format!("No lines{named}{within}.")
}

/// Where a line applies, shown after its name.
pub fn context_label(c: Category, kind: Option<OptionsKind>) -> &'static str {
    // The line's menu first: a moved-to-bottom option makes the category NPC/object.
    match kind {
        Some(OptionsKind::BankWithdraw) => "Bank \u{b7} Withdraw",
        Some(OptionsKind::BankDeposit) => "Bank \u{b7} Deposit",
        Some(OptionsKind::ShopBuy) => "Shop \u{b7} Buy",
        Some(OptionsKind::ShopSell) => "Shop \u{b7} Sell",
        Some(OptionsKind::Worn) => "Worn",
        Some(OptionsKind::Any) | None => match c {
            Category::BankWithdraw => "Bank \u{b7} Withdraw",
            Category::BankDeposit => "Bank \u{b7} Deposit",
            Category::Shop => "Shop",
            Category::NpcObject => "NPC/object",
            Category::Item => "Item",
        },
    }
}

/// Where line `l` applies, shown after its name: [`context_label`] of its category and
/// menu, or "Bank · Deposit + Withdraw" for a line ordering both bank menus.
pub fn line_context(l: &SwapLine, index: Option<&MenuIndex>) -> &'static str {
    if is_mixed_bank(&l.options) {
        "Bank \u{b7} Deposit + Withdraw"
    } else {
        context_label(l.category(), Some(OptionsKind::of_line(l, index)))
    }
}

impl SwapsState {
    /// Indices of the lines matching the name filter (case-insensitive substring) and
    /// the category, in file order.
    pub fn visible(&self, f: &SwapFile, index: Option<&MenuIndex>) -> Vec<usize> {
        let needle = self.filter.trim().to_lowercase();
        (0..f.lines.len())
            .filter(|&i| {
                let l = &f.lines[i];
                (needle.is_empty() || l.name.to_lowercase().contains(&needle))
                    && self.category.is_none_or(|c| c.matches(l, index))
            })
            .collect()
    }
}

/// Moves option `from` so it ends up at position `to` (the others shift).
pub fn move_option(f: &mut SwapFile, line: usize, from: usize, to: usize) {
    let Some(l) = f.lines.get_mut(line) else { return };
    if from >= l.options.len() || to >= l.options.len() || from == to {
        return;
    }
    let o = l.options.remove(from);
    l.options.insert(to, o);
    drop_duplicate(f, line);
}

/// If `line` is now an exact copy of another line, drops the later of the two.
fn drop_duplicate(f: &mut SwapFile, line: usize) {
    if let Some(other) = (0..f.lines.len()).find(|&j| j != line && f.lines[j] == f.lines[line]) {
        f.lines.remove(line.max(other));
    }
}

/// Adds or removes the `-` prefix (the option hidden from the game's menu). If the line becomes an exact copy
/// of another line, the later of the two is dropped.
pub fn toggle_dash(f: &mut SwapFile, line: usize, opt: usize) {
    let Some(o) = f.lines.get_mut(line).and_then(|l| l.options.get_mut(opt)) else { return };
    *o = match o.strip_prefix('-') {
        Some(rest) => rest.to_owned(),
        None => format!("-{o}"),
    };
    drop_duplicate(f, line);
}

/// Why `text` can't be a swap's name or option, a bank tag or a hidden ground item: it
/// has a character the game's files can't hold (they are Windows-1252, which the user
/// needn't know). `None` if it can.
pub fn unencodable_note(text: &str) -> Option<String> {
    let c = osrs_formats::first_unencodable(text)?;
    Some(format!("\u{201c}{c}\u{201d} can't be used: the game can't store this character (letters, digits and common punctuation only)."))
}

/// Appends an option, ignoring blanks, commas, text the file can't hold and options the
/// line already has (with or without a `-`).
pub fn add_option(f: &mut SwapFile, line: usize, opt: String) {
    let opt = opt.trim().to_owned();
    if opt.is_empty() || opt.contains(',') || !osrs_formats::encodable(&opt) {
        return;
    }
    let bare = |o: &str| o.strip_prefix('-').unwrap_or(o).to_owned();
    if let Some(l) = f.lines.get_mut(line) {
        if !l.options.iter().any(|o| bare(o) == bare(&opt)) {
            l.options.push(opt);
            drop_duplicate(f, line);
        }
    }
}

pub fn remove_option(f: &mut SwapFile, line: usize, opt: usize) {
    if let Some(l) = f.lines.get_mut(line) {
        if opt < l.options.len() {
            l.options.remove(opt);
            drop_duplicate(f, line);
        }
    }
}

pub fn delete_line(f: &mut SwapFile, line: usize) {
    if line < f.lines.len() {
        f.lines.remove(line);
    }
}

/// Adds a line naming only some options (the game puts those first), replacing an
/// existing line with the same menu in its place. A new line goes in its A-Z place
/// ([`sort_lines`]), after the name's other lines. Blank or comma-containing input, and
/// text the file can't hold, is ignored.
pub fn add_short_line(f: &mut SwapFile, name: &str, options: Vec<String>) {
    let name = name.trim();
    let options: Vec<String> = options.into_iter().map(|o| o.trim().to_owned()).filter(|o| !o.is_empty()).collect();
    let bad = |s: &str| s.contains(',') || !osrs_formats::encodable(s);
    if name.is_empty() || bad(name) || options.is_empty() || options.iter().any(|o| bad(o)) {
        return;
    }
    let line = SwapLine { name: name.to_owned(), options };
    if f.lines.iter().any(|l| l.same_menu(&line)) {
        f.upsert(line);
    } else {
        let key = sort_key(&line);
        let at = f.lines.partition_point(|l| sort_key(l) <= key);
        f.lines.insert(at, line);
    }
}

/// One change the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Move { line: usize, from: usize, to: usize },
    Dash { line: usize, opt: usize },
    Remove { line: usize, opt: usize },
    Add { line: usize, opt: String },
    Delete(usize),
    AddLine { name: String, options: Vec<String> },
}

impl Edit {
    pub fn apply(&self, f: &mut SwapFile) {
        match self {
            Edit::Move { line, from, to } => move_option(f, *line, *from, *to),
            Edit::Dash { line, opt } => toggle_dash(f, *line, *opt),
            Edit::Remove { line, opt } => remove_option(f, *line, *opt),
            Edit::Add { line, opt } => add_option(f, *line, opt.clone()),
            Edit::Delete(line) => delete_line(f, *line),
            Edit::AddLine { name, options } => add_short_line(f, name, options.clone()),
        }
    }

    /// The Undo toast's text for this edit to `f` (before it is made): a deleted line, an
    /// unlisted option or a reorder names what went where;
    /// an add, or putting an option back, has none.
    fn snack(&self, f: &SwapFile) -> Option<String> {
        let opt = |line: usize, o: usize| f.lines.get(line)?.options.get(o).cloned();
        let bare = |o: String| o.strip_prefix('-').map(str::to_owned).unwrap_or(o);
        match self {
            Edit::Delete(line) => f.lines.get(*line).map(|l| format!("Removed \"{}\"", l.name)),
            Edit::Remove { line, opt: o } => opt(*line, *o).map(|o| format!("\"{}\" back to the game's order", bare(o))),
            Edit::Dash { line, opt: o } => opt(*line, *o).map(|o| match o.strip_prefix('-') {
                Some(shown) => format!("Showing \"{shown}\" again"),
                None => format!("Hid \"{o}\""),
            }),
            Edit::Move { line, from, .. } => opt(*line, *from).map(|o| format!("Moved \"{}\"", bare(o))),
            Edit::Add { .. } | Edit::AddLine { .. } => None,
        }
    }
}

/// One change to a list of options: a line's in edit mode, or the new swap's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptEdit {
    Move { from: usize, to: usize },
    Dash(usize),
    Remove(usize),
    Add(String),
}

impl OptEdit {
    /// The same change to line `line` of a file.
    pub fn on_line(self, line: usize) -> Edit {
        match self {
            OptEdit::Move { from, to } => Edit::Move { line, from, to },
            OptEdit::Dash(opt) => Edit::Dash { line, opt },
            OptEdit::Remove(opt) => Edit::Remove { line, opt },
            OptEdit::Add(opt) => Edit::Add { line, opt },
        }
    }

    /// Applies it to options that are not in a file yet, by a file line's rules.
    pub fn apply_to(self, options: &mut Vec<String>) {
        let line = SwapLine { name: String::new(), options: std::mem::take(options) };
        let mut f = SwapFile { header: "1".into(), lines: vec![line] };
        self.on_line(0).apply(&mut f);
        *options = f.lines.pop().map(|l| l.options).unwrap_or_default();
    }
}

/// Applies `e` to the session's entryswaps (`alt`: entryswapsalt) through
/// [`Session::commit`]: only an edit that changes the file is one. An edit that would make
/// a second withdraw or deposit line of a name is not applied (the screens don't offer
/// one; see `second_bank_line`). Returns true if line numbers may have moved (lines
/// added or removed).
pub fn apply_edit(session: &mut Session, alt: bool, e: &Edit) -> bool {
    let area = if alt { Area::ShiftSwaps } else { Area::Swaps };
    let mut shifted = false;
    let committed = session.commit(area, |file: &SwapFile, trial: &mut SwapFile| {
        e.apply(trial);
        if adds_second_bank_line(file, trial) {
            return Err(());
        }
        shifted = trial.lines.len() != file.lines.len();
        Ok(e.snack(file))
    });
    committed == Ok(true) && shifted
}

#[cfg(test)]
mod tests {
    use super::*;
    use osrs_menus::ItemMenus;

    use crate::test_support::SWAPS;

    thread_local! {
        /// How many name keys this thread has made (see [`name_key`]).
        pub(super) static KEYS_MADE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn file(s: &str) -> SwapFile {
        SwapFile::parse(format!("1\n{s}").as_bytes()).unwrap()
    }

    #[test]
    fn unlisting_an_option_says_where_it_goes() {
        let f = file("Lobster,Eat,Drop\n");
        assert_eq!(Edit::Remove { line: 0, opt: 1 }.snack(&f).as_deref(), Some("\"Drop\" back to the game's order"));
    }
    fn csv(f: &SwapFile) -> String {
        String::from_utf8(f.to_bytes().unwrap()).unwrap()
    }

    fn session(swaps: &[u8]) -> Session {
        crate::test_support::session_with(&[(osrs_sync::FileKind::EntrySwaps, swaps)])
    }

    /// No edit makes a second withdraw or deposit line of a name; lines a file already
    /// has several of stay editable.
    #[test]
    fn apply_edit_never_makes_a_second_bank_line_of_a_kind() {
        let mut s = session(b"1\nCoal,Withdraw-1\nCoal,Deposit-All\nIron ore,Withdraw-14\nIron ore,Withdraw-500\n");
        let add = |name: &str, o: &str| Edit::AddLine { name: name.into(), options: vec![o.into()] };
        assert!(!apply_edit(&mut s, false, &add("Coal", "Withdraw-5")));
        assert!(!apply_edit(&mut s, false, &Edit::Add { line: 1, opt: "Withdraw-5".into() }), "the deposit line would become withdraw");
        assert!(!apply_edit(&mut s, false, &add("Iron ore", "Withdraw-1")));
        assert!(s.dirty().is_empty(), "nothing applied");
        apply_edit(&mut s, false, &Edit::Add { line: 3, opt: "Placeholder".into() });
        apply_edit(&mut s, false, &add("Iron ore", "Deposit-All"));
        let lines: Vec<String> = s.swaps().ok().unwrap().lines.iter().map(|l| format!("{},{}", l.name, l.options.join(","))).collect();
        assert_eq!(lines, ["Coal,Withdraw-1", "Coal,Deposit-All", "Iron ore,Withdraw-14", "Iron ore,Withdraw-500,Placeholder", "Iron ore,Deposit-All"]);
    }

    #[test]
    fn edits_that_change_nothing_leave_the_file_equal() {
        let mut f = SwapFile::parse(SWAPS).unwrap();
        let before = f.clone();
        Edit::Move { line: 0, from: 0, to: 0 }.apply(&mut f);
        Edit::Add { line: 0, opt: f.lines[0].options[0].clone() }.apply(&mut f); // already there
        assert_eq!(f, before);
    }

    #[test]
    fn filter_by_name_and_category() {
        let f = SwapFile::parse(include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat")).unwrap();
        let st = SwapsState { filter: "grimy".into(), category: Some(LineFilter::Item) };
        let v = st.visible(&f, None);
        assert!(!v.is_empty());
        for i in &v {
            let l = &f.lines[*i];
            assert!(l.name.starts_with("Grimy"));
            assert_eq!(l.options, ["Clean", "Use", "Drop"]);
        }
        let all = SwapsState { filter: "grimy".into(), category: None }.visible(&f, None);
        assert!(all.len() > v.len(), "Deposit-All lines only show without the category");
    }

    #[test]
    fn no_match_text_names_query_and_filter() {
        assert_eq!(no_match_text("zzzz", None), "No lines match \"zzzz\".");
        assert_eq!(no_match_text("  zzzz ", Some(LineFilter::Withdraw)), "No lines match \"zzzz\" in Withdraw.");
        assert_eq!(no_match_text("", Some(LineFilter::Withdraw)), "No lines in Withdraw.");
        assert_eq!(no_match_text("  ", Some(LineFilter::NpcObject)), "No lines in NPC/object.");
    }

    #[test]
    fn move_option_reorders() {
        let mut f = file("Zaff,Trade,Talk-to\n");
        move_option(&mut f, 0, 1, 0);
        assert_eq!(csv(&f), "1\nZaff,Talk-to,Trade\n");
        move_option(&mut f, 0, 0, 5); // out of range: ignored
        assert_eq!(csv(&f), "1\nZaff,Talk-to,Trade\n");
    }

    #[test]
    fn toggle_dash_flips_prefix() {
        let mut f = file("Guard,-Attack\n");
        toggle_dash(&mut f, 0, 0);
        assert_eq!(csv(&f), "1\nGuard,Attack\n");
        toggle_dash(&mut f, 0, 0);
        assert_eq!(csv(&f), "1\nGuard,-Attack\n");
    }

    #[test]
    fn toggle_dash_creating_exact_duplicate_dedupes() {
        let mut f = file("X,a\nX,-a\n");
        toggle_dash(&mut f, 1, 0);
        assert_eq!(csv(&f), "1\nX,a\n");
    }

    #[test]
    fn toggle_dash_keeps_other_menus_of_same_name() {
        let mut f = file("X,a,b\nX,-a,b\nX,a\n");
        toggle_dash(&mut f, 1, 0);
        assert_eq!(csv(&f), "1\nX,a,b\nX,a\n");
    }

    #[test]
    fn add_short_line_edits_existing_same_menu() {
        let mut f = file("Avantoe,Deposit-All\n");
        add_short_line(&mut f, "Avantoe", vec!["Deposit-All".into()]);
        assert_eq!(f.lines.len(), 1);
    }

    /// Text the game's files can't hold never gets in, so it can't block a save.
    #[test]
    fn unencodable_text_is_not_added() {
        let mut f = file("Zaff,Trade\n");
        add_option(&mut f, 0, "Wield\u{2192}".into());
        add_short_line(&mut f, "Zaff \u{1f600}", vec!["Trade".into()]);
        add_short_line(&mut f, "Zaff", vec!["\u{416}".into()]);
        assert_eq!(csv(&f), "1\nZaff,Trade\n");
        assert!(unencodable_note("Wield\u{2192}").is_some());
        assert_eq!(unencodable_note("Caf\u{e9}"), None, "Windows-1252 letters are fine");
    }

    /// The refusal says what can be typed, in words, without naming a code page.
    #[test]
    fn unencodable_note_names_no_code_page() {
        let note = unencodable_note("Wield\u{2192}").unwrap();
        assert!(!note.contains("Windows-1252"), "{note}");
        assert_eq!(note, "\u{201c}\u{2192}\u{201d} can't be used: the game can't store this character (letters, digits and common punctuation only).");
    }

    #[test]
    fn add_short_line_keeps_full_line() {
        let mut f = file("Grimy torstol,Deposit-All,Deposit-5,Deposit-10,Deposit-X,Deposit-1\n");
        add_short_line(&mut f, "Grimy torstol", vec!["Deposit-All".into()]);
        assert_eq!(f.lines.len(), 2);
    }

    /// A line naming both withdraw and deposit amounts (the user's Bird nest) orders both
    /// bank menus: its own label, and both bank filters show it.
    #[test]
    fn mixed_bank_lines() {
        assert!(is_mixed_bank(&["Deposit-All", "Deposit-1", "Withdraw-14", "Withdraw-All"]));
        assert!(is_mixed_bank(&["-Deposit-All", "Withdraw-14"]), "hidden ones count");
        assert!(!is_mixed_bank(&["Withdraw-1", "Placeholder"]));
        assert!(!is_mixed_bank(&["Deposit-All", "Deposit-box"]), "an object's option is no amount");
        assert_eq!(bank_group("Withdraw-14"), Some(OptionsKind::BankWithdraw));
        assert_eq!(bank_group("-Deposit-All"), Some(OptionsKind::BankDeposit));
        assert_eq!(bank_group("Placeholder"), None);
        let f = file("Bird nest,Deposit-All,Deposit-1,Withdraw-14,Withdraw-All\nCoal,Withdraw-1\nLobster,Deposit-All\n");
        assert_eq!(line_context(&f.lines[0], None), "Bank \u{b7} Deposit + Withdraw");
        assert_eq!(line_context(&f.lines[1], None), "Bank \u{b7} Withdraw");
        assert_eq!(line_context(&f.lines[2], None), "Bank \u{b7} Deposit");
        let shown = |c| SwapsState { category: Some(c), ..Default::default() }.visible(&f, None);
        assert_eq!(shown(LineFilter::Deposit), [0, 2]);
        assert_eq!(shown(LineFilter::Withdraw), [0, 1]);
        // One bank swap per kind: the mixed line is the name's withdraw and its deposit line.
        let o = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(bank_kinds(&f, "Bird nest", None), [OptionsKind::BankWithdraw, OptionsKind::BankDeposit]);
        assert_eq!(second_bank_line(&f, "Bird nest", &o(&["Deposit-5"]), None), Some(OptionsKind::BankDeposit));
        assert_eq!(second_bank_line(&f, "Bird nest", &o(&["Withdraw-5"]), None), Some(OptionsKind::BankWithdraw));
        assert_eq!(second_bank_line(&f, "Bird nest", &o(&["Deposit-All", "Deposit-5", "Withdraw-14"]), Some(0)), None, "its own line keeps both");
        assert_eq!(second_bank_line(&f, "Coal", &o(&["Withdraw-1", "Deposit-1"]), Some(1)), None, "Coal has no deposit line");
        assert_eq!(second_bank_line(&f, "Lobster", &o(&["Deposit-All", "Withdraw-1"]), None), Some(OptionsKind::BankDeposit), "a mixed line orders the deposit menu too");
        let mut h = f.clone();
        add_short_line(&mut h, "Bird nest", o(&["Deposit-5"]));
        assert!(adds_second_bank_line(&f, &h), "a second deposit line of Bird nest");
        let mut h = f.clone();
        add_option(&mut h, 1, "Deposit-1".into());
        assert!(!adds_second_bank_line(&f, &h), "Coal's first deposit options");
        let mut h = f.clone();
        add_option(&mut h, 2, "Withdraw-1".into());
        add_short_line(&mut h, "Lobster", o(&["Withdraw-5"]));
        assert!(adds_second_bank_line(&f, &h), "Lobster's mixed line and a second withdraw line");
    }

    #[test]
    fn one_bank_line_per_kind() {
        let o = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let f = file("Coal,Withdraw-14\nCoal,Withdraw-500\nLobster,-Deposit-All,Deposit-1\nLobster,Eat\n");
        assert_eq!(bank_kind(&["Placeholder", "-Withdraw-X"]), Some(OptionsKind::BankWithdraw));
        assert_eq!(bank_kind(&["Deposit-box"]), None, "an object's option");
        assert_eq!(bank_kinds(&f, "Coal", None), [OptionsKind::BankWithdraw]);
        assert_eq!(bank_kinds(&f, "Lobster", None), [OptionsKind::BankDeposit]);
        assert!(bank_kinds(&f, "Lobster", Some(2)).is_empty());
        // Adding: a kind the name has is refused, another kind or a non-bank line is not.
        assert_eq!(second_bank_line(&f, "Coal", &o(&["Withdraw-1"]), None), Some(OptionsKind::BankWithdraw));
        assert_eq!(second_bank_line(&f, "Coal", &o(&["Deposit-1"]), None), None);
        assert_eq!(second_bank_line(&f, "Lobster", &o(&["Withdraw-All", "Deposit-1"]), None), Some(OptionsKind::BankDeposit), "a mixed line orders its deposit menu too");
        assert_eq!(second_bank_line(&f, "Lobster", &o(&["Deposit-5"]), None), Some(OptionsKind::BankDeposit));
        assert_eq!(second_bank_line(&f, "Lobster", &o(&["Eat", "Drop"]), None), None);
        assert_eq!(second_bank_line(&f, "Coal", &o(&["Withdraw-14"]), None), None, "replaces its own line");
        // Changing a line: keeping its kind is fine (also with two of a kind), switching
        // to a kind another line has is not.
        assert_eq!(second_bank_line(&f, "Coal", &o(&["Withdraw-14", "Placeholder"]), Some(0)), None);
        assert_eq!(second_bank_line(&f, "Lobster", &o(&["-Deposit-All", "Deposit-1", "Withdraw-1"]), Some(2)), None, "no withdraw line");
        let g = file("Coal,Withdraw-1\nCoal,Deposit-All\n");
        assert_eq!(second_bank_line(&g, "Coal", &o(&["Deposit-All", "Withdraw-5"]), Some(1)), Some(OptionsKind::BankWithdraw));
        // An edit is checked by what it does to the counts.
        let mut h = g.clone();
        add_short_line(&mut h, "Coal", o(&["Withdraw-5"]));
        assert!(adds_second_bank_line(&g, &h));
        assert!(!adds_second_bank_line(&f, &f), "files with two of a kind are kept");
        let mut h = f.clone();
        add_option(&mut h, 0, "Placeholder".into());
        delete_line(&mut h, 3);
        assert!(!adds_second_bank_line(&f, &h));
        // Names match in any case, as the game's menus key them.
        assert_eq!(second_bank_line(&g, "coal", &o(&["Withdraw-5"]), None), Some(OptionsKind::BankWithdraw));
        assert_eq!(bank_kinds(&g, " COAL", None).len(), 2);
        let mut h = g.clone();
        add_short_line(&mut h, "coal", o(&["Deposit-1"]));
        assert!(adds_second_bank_line(&g, &h), "coal next to Coal");
        assert_eq!(indices_named(&h, " COAL"), [0, 1, 2]);
        assert_eq!(lines_named(&h, "coal"), 3);
    }

    #[test]
    fn add_remove_delete() {
        let mut f = file("X,a\nY,b\n");
        add_option(&mut f, 0, " c ".into());
        add_option(&mut f, 0, "a".into()); // duplicate ignored
        add_option(&mut f, 0, "".into());
        assert_eq!(csv(&f), "1\nX,a,c\nY,b\n");
        remove_option(&mut f, 0, 0);
        assert_eq!(csv(&f), "1\nX,c\nY,b\n");
        delete_line(&mut f, 0);
        assert_eq!(csv(&f), "1\nY,b\n");
    }

    #[test]
    fn add_option_ignores_dash_variant() {
        let mut f = file("X,-Foo
");
        add_option(&mut f, 0, "Foo".into());
        assert_eq!(csv(&f), "1
X,-Foo
");
    }

    #[test]
    fn move_add_remove_creating_exact_duplicate_dedupe() {
        let mut f = file("X,a,b
X,b,a
");
        move_option(&mut f, 1, 0, 1);
        assert_eq!(csv(&f), "1
X,a,b
");
        let mut f = file("X,a
X,a,b
");
        remove_option(&mut f, 1, 1);
        assert_eq!(csv(&f), "1
X,a
");
        let mut f = file("X,a,b
X,a
");
        add_option(&mut f, 1, "b".into());
        assert_eq!(csv(&f), "1
X,a,b
");
    }

    fn menus() -> MenuIndex {
        // Slots as in the live cache (2778).
        let cloak = ItemMenus::from_ops(["", "Wear", "Monastery Teleport", "Farm Teleport", "Drop"], &["Kandarin Monastery", "Ardougne Farm"]);
        let mut glory = ItemMenus::from_ops(["", "Wear", "", "Rub", "Drop"], &["Edgeville", "Karamja"]);
        glory.sub_ops[3] = vec!["Edgeville".into(), "Karamja".into(), "Draynor Village".into()];
        let lobster = ItemMenus::from_ops(["Eat", "", "", "", "Drop"], &[]);
        let banker = vec!["Talk-to".to_string(), "Bank".into(), "Collect".into()];
        let items = [("Ardougne cloak 3".into(), cloak), ("Amulet of glory(4)".into(), glory), ("Lobster".into(), lobster)];
        MenuIndex::from_parts(2778, Some(243), items, [("Banker".into(), banker)])
    }

    /// A name is known as an item (the item list's or the menus'), an NPC or an object,
    /// in any case; without the menus only the item list counts.
    #[test]
    fn known_name_checks_items_npcs_and_objects() {
        let ix = menus().with_objects([("Bank booth".into(), vec!["Bank".to_string()])]);
        let db = osrs_items::ItemDb::from_items(vec![osrs_items::Item { id: 5295, name: "Ranarr seed".into(), variant: false }]);
        for name in ["Banker", "banker", "Lobster", "bank booth", "RANARR SEED", " Ranarr seed "] {
            assert!(known_name(Some(&ix), &db, name), "{name:?} is known");
        }
        for name in ["Bankerz", "Ranarr", "", "*ranarr*"] {
            assert!(!known_name(Some(&ix), &db, name), "{name:?} is not");
        }
        assert!(known_name(None, &db, "ranarr seed"), "the item list alone");
        assert!(!known_name(None, &db, "Banker"), "an NPC needs the menus");
        assert!(!known_name(None, &osrs_items::ItemDb::default(), "Ranarr seed"));
    }

    fn strs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    #[test]
    fn options_for_items_and_npcs_from_the_index() {
        let ix = menus();
        let f = file("ardougne cloak 3,-Farm Teleport,Wear,Rub
Banker,Bank,Talk-to
Ardougne cloak 3,Withdraw-1
");
        // The inventory menu, Examine, then what the file has that the index doesn't
        // (any case, no `-`). The worn menu is a menu of its own.
        let o = options_for(Some(&ix), &f, "Ardougne Cloak 3", OptionsKind::Any);
        assert_eq!(strs(&o), ["Wear", "Monastery Teleport", "Use", "Farm Teleport", "Drop", "Examine", "Rub"]);
        let o = options_for(Some(&ix), &f, "Ardougne Cloak 3", OptionsKind::Worn);
        assert_eq!(strs(&o), ["Remove", "Kandarin Monastery", "Ardougne Farm", "Examine"]);
        let o = options_for(Some(&ix), &f, "Banker", OptionsKind::Any);
        assert_eq!(strs(&o), ["Talk-to", "Bank", "Collect", "Examine"]);
    }

    #[test]
    fn options_for_bank_withdraw_and_deposit() {
        let ix = menus();
        let f = file("Lobster,Withdraw-27,Withdraw-1
Lobster,Deposit-All,Eat
Lobster,Eat,Use
Coal,Withdraw-3
");
        let w = ["Withdraw-1", "Withdraw-5", "Withdraw-10", "Withdraw-X", "Withdraw-All", "Withdraw-All-but-1", "Placeholder", "Examine"];
        let o = options_for(Some(&ix), &f, "lobster", OptionsKind::BankWithdraw);
        assert_eq!(strs(&o), [&w[..], &["Withdraw-27"]].concat(), "custom Withdraw-N of this item only");
        let o = options_for(Some(&ix), &f, "Lobster", OptionsKind::BankDeposit);
        assert_eq!(strs(&o), ["Deposit-1", "Deposit-5", "Deposit-10", "Deposit-X", "Deposit-All", "Eat", "Examine"]);
        // Without the index: the fixed sets and the file.
        let o = options_for(None, &f, "Lobster", OptionsKind::BankDeposit);
        assert_eq!(strs(&o), ["Deposit-1", "Deposit-5", "Deposit-10", "Deposit-X", "Deposit-All", "Examine", "Eat"]);
        assert_eq!(strs(&options_for(None, &f, "Coal", OptionsKind::BankWithdraw)), [&w[..], &["Withdraw-3"]].concat());
    }

    /// Without the index, or for a name it doesn't know: only what the file has for
    /// this menu (the view adds "+ custom"), never the bank's options.
    #[test]
    fn options_for_unknown_name_has_no_bank_defaults() {
        let f = file("Ardougne cloak 3,Monastery Teleport,-Wear
Ardougne cloak 3,Withdraw-1
Mystery box,Open,Placeholder
");
        assert_eq!(strs(&options_for(None, &f, "Ardougne cloak 3", OptionsKind::Any)), ["Monastery Teleport", "Wear"]);
        let ix = menus();
        assert_eq!(strs(&options_for(Some(&ix), &f, "Mystery box", OptionsKind::Any)), ["Open"]);
        assert_eq!(strs(&options_for(None, &f, "Mystery box", OptionsKind::Any)), ["Open"]);
        assert!(options_for(None, &f, "Nobody", OptionsKind::Any).is_empty());
        assert!(options_for(Some(&ix), &f, "Nobody", OptionsKind::Worn).is_empty());
    }

    /// The user's report: a banker was offered Withdraw-* and Deposit-* options.
    #[test]
    fn options_for_npc_has_no_bank_options() {
        let f = file("Banker,Bank,Talk-to
Banker,Withdraw-1
Banker,Deposit-All
");
        let bank = |o: &String| o.starts_with("Withdraw-") || o.starts_with("Deposit-") || o == "Placeholder";
        let ix = menus();
        for index in [Some(&ix), None] {
            let o = options_for(index, &f, "Banker", OptionsKind::Any);
            assert!(!o.iter().any(bank), "{o:?}");
            assert!(o.contains(&"Bank".to_string()) && o.contains(&"Talk-to".to_string()), "{o:?}");
            let d = default_menu(index, "Banker", OptionsKind::Any).unwrap_or_default();
            assert!(!d.iter().any(bank), "{d:?}");
        }
        assert_eq!(strs(&options_for(Some(&ix), &f, "Banker", OptionsKind::Any)), ["Talk-to", "Bank", "Collect", "Examine"]);
    }

    /// Objects ("Bank booth", "Spirit tree") get their actions like NPCs; a name both an
    /// NPC and an object have gets both lists, the NPC's first.
    #[test]
    fn options_for_object_from_index() {
        let strings = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let ix = menus().with_objects([
            ("Bank booth".into(), strings(&["Use", "Bank", "Collect", "Deposit-box"])),
            ("Spirit tree".into(), strings(&["Travel", "Talk-to"])),
            ("Banker".into(), strings(&["Inspect", "Bank"])),
        ]);
        let f = file("Spirit tree,Talk-to,Travel\n");
        let o = options_for(Some(&ix), &f, "bank booth", OptionsKind::Any);
        assert_eq!(strs(&o), ["Use", "Bank", "Collect", "Deposit-box", "Examine"]);
        assert_eq!(default_menu(Some(&ix), "Spirit tree", OptionsKind::Any).unwrap(), ["Travel", "Talk-to"]);
        assert_eq!(strs(&options_for(Some(&ix), &f, "Spirit tree", OptionsKind::Any)), ["Travel", "Talk-to", "Examine"]);
        assert_eq!(default_menu(Some(&ix), "Banker", OptionsKind::Any).unwrap(), ["Talk-to", "Bank", "Collect", "Inspect"]);
        assert_eq!(default_menu(Some(&ix), "Bank booth", OptionsKind::Worn), None, "objects are not worn");
        // "Deposit-box" is an object's action, not a bank deposit amount.
        let l = SwapLine::from_csv("Bank booth,Deposit-box,Bank");
        assert_eq!(OptionsKind::of_line(&l, Some(&ix)), OptionsKind::Any);
    }

    fn names(f: &SwapFile) -> Vec<String> {
        f.lines.iter().map(|l| format!("{},{}", l.name, l.options.join(","))).collect()
    }

    /// A-Z by name, any case; lines of one name keep their order (the client falls back
    /// to any saved order for a name, so which comes first matters).
    #[test]
    fn sort_is_stable_for_same_name() {
        let mut f = file("b,1\nA,2\nLobster,Eat,Use\nlobster ,Withdraw-14\na,3\nB,4\nLobster,Withdraw-1\n");
        sort_lines(&mut f);
        assert_eq!(names(&f), ["A,2", "a,3", "b,1", "B,4", "Lobster,Eat,Use", "lobster ,Withdraw-14", "Lobster,Withdraw-1"]);
        // As `LC_ALL=C sort -s -f -t, -k1,1`: the fixture is unchanged.
        let b = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
        let mut f = SwapFile::parse(b).unwrap();
        sort_lines(&mut f);
        assert_eq!(f.to_bytes().unwrap(), b.to_vec());
    }

    #[test]
    fn added_line_lands_sorted() {
        let mut f = file("Apple,Eat\nBanker,Bank\nBanker,Talk-to,Bank\nZaff,Trade\n");
        add_short_line(&mut f, "banker", vec!["Collect".into()]);
        add_short_line(&mut f, "Mystery box", vec!["Open".into()]);
        add_short_line(&mut f, "Aardvark", vec!["Pet".into()]);
        assert_eq!(
            names(&f),
            ["Aardvark,Pet", "Apple,Eat", "Banker,Bank", "Banker,Talk-to,Bank", "banker,Collect", "Mystery box,Open", "Zaff,Trade"]
        );
        // Replacing a line with the same menu keeps its place.
        add_short_line(&mut f, "Banker", vec!["Bank".into()]);
        assert_eq!(f.lines.len(), 7);
    }

    #[test]
    fn deposit_options_leave_out_what_the_bank_never_shows() {
        // The drop slot (option 5) by slot, whatever its name ("Release" here).
        let potion = ItemMenus::from_ops(["Drink", "", "Empty", "Check", "Release"], &[]);
        let ix = MenuIndex::from_parts(1, None, [("Potion".into(), potion)], []);
        let o = options_for(Some(&ix), &file("Potion,Deposit-All\n"), "Potion", OptionsKind::BankDeposit);
        assert_eq!(strs(&o), ["Deposit-1", "Deposit-5", "Deposit-10", "Deposit-X", "Deposit-All", "Drink", "Empty", "Check", "Examine"]);
        // The item's own menu keeps them, with the client's Use.
        let o = options_for(Some(&ix), &file(""), "Potion", OptionsKind::Any);
        assert_eq!(strs(&o), ["Drink", "Empty", "Use", "Check", "Release", "Examine"]);
    }

    #[test]
    fn options_for_trims_names_like_the_index() {
        let f = file("Lobster ,Deposit-All,Deposit-7\n");
        let o = options_for(Some(&menus()), &f, " lobster", OptionsKind::BankDeposit);
        assert!(o.contains(&"Deposit-7".to_string()), "{o:?}");
        assert!(o.contains(&"Eat".to_string()), "{o:?}");
    }

    #[test]
    fn name_suggestions_from_the_file_then_the_item_list() {
        let item = |id, name: &str| osrs_items::Item { id, name: name.into(), variant: false };
        let db = osrs_items::ItemDb::from_items(vec![item(1, "Ranarr seed"), item(2, "Ranarr weed"), item(3, "Grimy ranarr weed")]);
        let f = file("ranarr weed,Clean\nBanker,Bank\nGrimy ranarr weed,Clean\n");
        assert_eq!(name_suggestions(&f, &db, "ranarr", 6), ["ranarr weed", "Grimy ranarr weed", "Ranarr seed"]);
        assert_eq!(name_suggestions(&f, &db, "ranarr", 2).len(), 2);
        assert!(name_suggestions(&f, &db, "  ", 6).is_empty());
        assert!(name_suggestions(&f, &db, "Banker", 6).is_empty(), "a whole name: nothing to suggest");
        assert!(name_suggestions(&f, &db, "ranarr seed", 6).is_empty(), "an item's whole name too");
        let many = file(&(0..20).map(|n| format!("Bar {n:02},Use\n")).chain(["bar,Use\n".into()]).collect::<String>());
        assert!(name_suggestions(&many, &db, "BAR", 3).is_empty(), "a whole name past the limit");
    }

    /// Many matching lines cost one key each, not one per pair (5000 lines took seconds).
    #[test]
    fn name_suggestions_are_linear_in_the_lines() {
        const N: usize = 5000;
        let f = file(&(0..N).map(|n| format!("Bar {n:04},Use,Drop\n")).collect::<String>());
        let before = KEYS_MADE.with(|n| n.get());
        assert_eq!(name_suggestions(&f, &osrs_items::ItemDb::default(), "a", 50).len(), 50);
        // Linear: about one key per line (today the query's, then one per line, the item
        // list being empty), not one per pair of lines.
        let made = KEYS_MADE.with(|n| n.get()) - before;
        assert!(made <= 2 * N, "{made} keys for {N} lines");
    }

    #[test]
    fn options_kind_of_category() {
        let ix = menus();
        let l = |s: &str| OptionsKind::of_line(&SwapLine::from_csv(s), Some(&ix));
        assert_eq!(l("Coal,-Withdraw-1,Withdraw-All"), OptionsKind::BankWithdraw);
        assert_eq!(l("Coal,-Deposit-All"), OptionsKind::BankDeposit);
        assert_eq!(l("Coal,Deposit-All"), OptionsKind::BankDeposit);
        assert_eq!(l("Guard,-Attack"), OptionsKind::Any);
        // Worn lines: "Remove" (the user's `Farming cape(t),Teleport,Boost,Remove`), or
        // only worn options the inventory menu doesn't have.
        assert_eq!(l("Farming cape(t),Teleport,Boost,Remove"), OptionsKind::Worn);
        assert_eq!(l("Ardougne cloak 3,Ardougne Farm,Kandarin Monastery"), OptionsKind::Worn);
        assert_eq!(l("Ardougne cloak 3,Farm Teleport,Wear"), OptionsKind::Any);
        assert_eq!(OptionsKind::of_line(&SwapLine::from_csv("Ardougne cloak 3,Ardougne Farm"), None), OptionsKind::Any, "no index");
    }

    /// What "+ New swap" preselects: the game's menu only, in its order.
    #[test]
    fn default_menu_is_the_game_menu() {
        let ix = menus();
        let d = |name: &str, kind| default_menu(Some(&ix), name, kind);
        // Use after option 3; option 4 (Farm Teleport) and the drop slot after it. The
        // user's own line has this set: `Monastery Teleport,Wear,Use,Farm Teleport,Drop`.
        assert_eq!(d("Ardougne cloak 3", OptionsKind::Any).unwrap(), ["Wear", "Monastery Teleport", "Use", "Farm Teleport", "Drop"]);
        assert_eq!(d("Lobster", OptionsKind::Any).unwrap(), ["Eat", "Use", "Drop"], "fewer than 3 options");
        assert_eq!(d("Amulet of glory(4)", OptionsKind::Any).unwrap(), ["Wear", "Use", "Rub", "Drop"], "option 4 is not Drop");
        assert_eq!(d("Ardougne cloak 3", OptionsKind::Worn).unwrap(), ["Remove", "Kandarin Monastery", "Ardougne Farm"]);
        assert_eq!(d("Lobster", OptionsKind::Worn), None, "not worn");
        assert_eq!(d("Banker", OptionsKind::Any).unwrap(), ["Talk-to", "Bank", "Collect"]);
        assert_eq!(d("Mystery box", OptionsKind::Any), None);
        assert_eq!(d("Lobster", OptionsKind::BankWithdraw).unwrap(), WITHDRAW, "no Placeholder or Examine");
        assert_eq!(d("Lobster", OptionsKind::BankDeposit).unwrap(), ["Deposit-1", "Deposit-5", "Deposit-10", "Deposit-X", "Deposit-All", "Eat"]);
        for kind in [OptionsKind::Any, OptionsKind::Worn] {
            assert!(!d("Ardougne cloak 3", kind).unwrap().contains(&"Examine".to_string()));
        }
    }

    /// Sub-options (destinations under "Rub") are offered in both item menus, never
    /// preselected.
    #[test]
    fn sub_ops_are_offered_not_preselected() {
        let ix = menus();
        let f = file("");
        for kind in [OptionsKind::Any, OptionsKind::Worn] {
            let o = options_for(Some(&ix), &f, "Amulet of glory(4)", kind);
            assert!(o.contains(&"Draynor Village".to_string()), "{kind:?}: {o:?}");
            assert!(!default_menu(Some(&ix), "Amulet of glory(4)", kind).unwrap().contains(&"Draynor Village".to_string()));
        }
        let o = options_for(Some(&ix), &f, "Amulet of glory(4)", OptionsKind::Any);
        assert_eq!(strs(&o), ["Wear", "Use", "Rub", "Drop", "Examine", "Edgeville", "Karamja", "Draynor Village"]);
        assert!(!options_for(Some(&ix), &f, "Amulet of glory(4)", OptionsKind::BankDeposit).contains(&"Edgeville".to_string()));
    }

    const SHOP_FILE: &str = "Battlestaff,Buy 50,Buy 1,Buy 5,Buy 10,Value\nBattlestaff,Sell 1,Value\nBattlestaff,Withdraw-1,Withdraw-14\nBattlestaff,Deposit-All\nBattlestaff,Wield,Use\n";
    fn shop_like(o: &String) -> bool {
        o.starts_with("Buy ") || o.starts_with("Sell ") || o == "Value"
    }
    fn bank_like(o: &String) -> bool {
        o.starts_with("Withdraw-") || o.starts_with("Deposit-") || o == "Placeholder"
    }

    #[test]
    fn shop_line_kinds() {
        let l = |s: &str| OptionsKind::of_line(&SwapLine::from_csv(s), None);
        assert_eq!(l("Battlestaff,Buy 50,Buy 1,Buy 5,Buy 10,Value"), OptionsKind::ShopBuy);
        assert_eq!(l("Battlestaff,Sell 1,Value"), OptionsKind::ShopSell);
        assert_eq!(l("Battlestaff,-Buy 1,Value"), OptionsKind::ShopBuy, "hidden");
        assert_eq!(l("Battlestaff,Buy X"), OptionsKind::ShopBuy);
        assert_eq!(l("Battlestaff,Value"), OptionsKind::Any);
        let d = |kind| default_menu(None, "Battlestaff", kind).unwrap();
        assert_eq!(d(OptionsKind::ShopBuy), ["Value", "Buy 1", "Buy 5", "Buy 10", "Buy 50"]);
        assert_eq!(d(OptionsKind::ShopSell), ["Value", "Sell 1", "Sell 5", "Sell 10", "Sell 50"]);
    }

    #[test]
    fn shop_line_not_offered_bank_options() {
        let f = file(SHOP_FILE);
        for kind in [OptionsKind::ShopBuy, OptionsKind::ShopSell] {
            let o = options_for(Some(&menus()), &f, "Battlestaff", kind);
            assert!(!o.iter().any(bank_like), "{kind:?}: {o:?}");
            assert!(o.contains(&"Examine".to_string()), "Examine offered: {o:?}");
            assert!(!default_menu(None, "Battlestaff", kind).unwrap().contains(&"Examine".to_string()), "not preselected");
        }
        let o = options_for(None, &f, "Battlestaff", OptionsKind::ShopBuy);
        assert_eq!(strs(&o), ["Value", "Buy 1", "Buy 5", "Buy 10", "Buy 50", "Examine"]);
        assert!(!o.iter().any(|x| x.starts_with("Sell ")), "the sell menu is another menu");
    }

    #[test]
    fn bank_line_not_offered_shop_options() {
        let f = file(SHOP_FILE);
        for kind in [OptionsKind::BankWithdraw, OptionsKind::BankDeposit] {
            let o = options_for(None, &f, "Battlestaff", kind);
            assert!(!o.iter().any(shop_like), "{kind:?}: {o:?}");
        }
        // Custom-X amounts stay options of their own.
        let o = options_for(None, &f, "Battlestaff", OptionsKind::BankWithdraw);
        assert!(o.contains(&"Withdraw-14".to_string()) && o.contains(&"Withdraw-X".to_string()), "{o:?}");
    }

    #[test]
    fn item_line_offered_neither() {
        let f = file(SHOP_FILE);
        for kind in [OptionsKind::Any, OptionsKind::Worn] {
            let o = options_for(None, &f, "Battlestaff", kind);
            assert!(!o.iter().any(|x| shop_like(x) || bank_like(x)), "{kind:?}: {o:?}");
        }
        assert_eq!(strs(&options_for(None, &f, "Battlestaff", OptionsKind::Any)), ["Wield", "Use"]);
    }

    #[test]
    fn lines_named_counts_any_case() {
        let f = file("Battlestaff,Use,Wield,Drop\nbattlestaff ,Withdraw-1\nEarth battlestaff,Wield\n");
        assert_eq!(lines_named(&f, "BATTLESTAFF"), 2);
        assert_eq!(lines_named(&f, "Nothing"), 0);
    }

    /// The real item list when this machine has one, else 16k made-up items.
    fn bench_db() -> osrs_items::ItemDb {
        let real = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("bankstander/cache/items.json"));
        if let Some(db) = real.and_then(|p| osrs_items::load_cache(&p).ok()) {
            return db;
        }
        let words = ["Ranarr", "seed", "Grimy", "weed", "Rune", "platebody", "Dragon", "bones", "Amulet", "of", "glory"];
        osrs_items::ItemDb::from_items(
            (0..16_000)
                .map(|i: i32| {
                    let name = format!("{} {} {i}", words[i as usize % words.len()], words[(i as usize / 7) % words.len()]);
                    osrs_items::Item { id: i, name, variant: i % 5 == 0 }
                })
                .collect(),
        )
    }

    /// Time of one name suggestion query on a 2000-line file with the real item list
    /// when there is one (run with `cargo test --release -p bankstander bench_ -- --ignored --nocapture`).
    #[test]
    #[ignore = "needs a release build to mean anything; run with --ignored --nocapture"]
    fn bench_name_suggestions_2000_lines() {
        let text: String = (0..2000).map(|n| format!("Bar {n:04},Use,Drop\n")).collect();
        let f = file(&text);
        let db = bench_db();
        let n = 20;
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(name_suggestions(&f, &db, "a", 50));
        }
        eprintln!("name suggestions, 2000 lines, {} items, query \"a\": {:.2} ms", db.len(), t.elapsed().as_secs_f64() * 1000.0 / n as f64);
    }

    /// A file read and written without edits is the same bytes; hiding an option changes
    /// only its "-".
    #[test]
    fn hiding_changes_only_the_prefix() {
        let bytes = b"1\nCoal,Withdraw-1,-Withdraw-All\nBanker,Bank,Talk-to\n".to_vec();
        let mut f = SwapFile::parse(&bytes).unwrap();
        assert_eq!(f.to_bytes().unwrap(), bytes, "byte-identical round trip");
        toggle_dash(&mut f, 1, 1);
        assert_eq!(f.to_bytes().unwrap(), b"1\nCoal,Withdraw-1,-Withdraw-All\nBanker,Bank,-Talk-to\n".to_vec());
        toggle_dash(&mut f, 0, 1);
        toggle_dash(&mut f, 1, 1);
        assert_eq!(f.to_bytes().unwrap(), b"1\nCoal,Withdraw-1,Withdraw-All\nBanker,Bank,Talk-to\n".to_vec());
    }

}
