# Bankstander Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust + egui app for rooted Android and Windows that syncs and edits the official OSRS client's entry swaps, alt swaps, bank tags and hidden ground items.

**Architecture:** A Cargo workspace at the repo root:
- **`osrs-formats`:** a pure library that parses and writes the three file formats (byte-exact round trips).
- **`osrs-sync`:** file moving, backups, pull/push/save and game-running checks, written against an `Fs` trait. It has local, root (`su`) and in-memory implementations.
- **`osrs-items`:** the OSRS Wiki item list and icon cache.
- **`bankstander`:** the eframe app. UI state logic lives in plain structs with unit tests, and the egui views are thin.

**Tech Stack:** Rust 1.94 (stable), eframe/egui (current release), `encoding_rs` (cp1252), `chrono`, `ureq` + `serde_json` (Wiki), `image`, `rfd` (Windows folder picker), `android-activity` via eframe's Android support.

**Spec:** `docs/superpowers/specs/2026-12-02-bankstander-design.md`. Read it before any task. It holds the file formats, paths and safety rules this plan builds on.

## Global Constraints

- **Profile paths:**
  - u0: `/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users/<account id>/`
  - u10: `/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/<account id>/`
  - PC: `%LOCALAPPDATA%\Jagex\Old School Runescape\users\<account id>\`
  - Phone sync folder: `/storage/emulated/0/Documents/bankstander/`
- **Synced file names:** `entryswaps.dat`, `entryswapsalt.dat`, `preferences2.dat`. Copies in `current/` are named `<stem>_u0.dat` / `<stem>_u10.dat`.
- **Backup path:** `osrs_backups/<u0|u10|pc>/<stem>_<YYYYmmdd_HHMMSS>.dat`. A clash adds `_2`, `_3`, … before `.dat`. A backup is never overwritten.
- **Files written under `/data/`:** owner and group copied from the containing folder, `chmod 600`, then `restorecon`. A failed chown is reported as a warning; chmod and restorecon failures are ignored.
- **Moving files never parses them.** Pull, push, status and backups are byte copies.
- **Editing is gated per file:** an unknown version, unknown record type or any parse failure turns editing off for that file only, with a message.
- **No writing to game folders while the game runs.** Saves and pushes into a game folder are refused while the game is running.
- **Untouched data stays byte-exact:** everything in `preferences2.dat` the editor does not edit is written back unchanged.
- **Wiki requests:** User-Agent `bankstander`, with no personal data.
- **UI rules:**
  - Bank tags are a **vertical** strip to the left of an 8-column grid, never horizontal bank tabs.
  - Bank swaps are edited through the same `SwapFile` the swaps view uses; there is no second copy.
- **Swap-line rules:**
  - Never prune lines with the same name and a different option set. Only exact duplicate lines may be removed.
  - "Same menu" means the same name and the same *set* of option strings, compared with any `-` prefix included.

## Review Focus

1. **A `preferences2.dat` from a future client version** (version ≠ 5, or an unknown record type): editing is disabled for that file with a message, while pull and push still copy it unchanged. Tests: Task 2 `rejects_unknown_version` and `rejects_unknown_record_type`; Task 5 `pull_copies_unparseable_file`.
2. **Pushing or saving while the game is open:** refused before any file is touched, with the reason shown. Tests: Task 5 `push_refused_when_game_running` and `save_refused_when_game_running`.
3. **One file missing or failing in the middle of a pull or push:** the other files still go through, and the report counts and names the failure. Tests: Task 5 `push_continues_after_missing_source` and `backup_failure_blocks_overwrite`.
4. **A tag name typed with a character cp1252 can't encode** (an emoji, say), or with the existing NBSP/trailing space: the bad name is refused with a message, and existing names round-trip exactly. Tests: Task 2 `string_roundtrip_nbsp`; Task 3 `rename_rejects_unencodable`.
5. **A swap file with CRLF endings, blank lines or no final newline** (hand-edited on Windows): it parses, and saves as LF with a final newline. Tests: Task 1 `parse_crlf_blank_lines_no_final_newline`.

---

## File Structure

```
bankstander/                             repo root
├── Cargo.toml                         workspace
├── README.md                          build/run/install commands (desktop + Android)
├── crates/osrs-formats/
│   ├── src/lib.rs                     re-exports, FormatError
│   ├── src/swaps.rs                   SwapFile / SwapLine
│   ├── src/prefs.rs                   Prefs / Record / Value, ground items tail
│   ├── src/tags.rs                    BankTag view over Prefs
│   └── tests/fixtures/                prefs_u0.dat prefs_u10.dat prefs_pc.dat swaps_u0.dat swapsalt_u0.dat
├── crates/osrs-sync/
│   ├── src/lib.rs
│   ├── src/layout.rs                  Profile, FileKind, Layout
│   ├── src/fs.rs                      Fs trait, LocalFs, MemFs
│   ├── src/rootfs.rs                  RootFs (su), sh_quote
│   ├── src/backup.rs                  backup naming
│   └── src/ops.rs                     status, pull, push, pull_pc, push_pc, save_profile, Report
├── crates/osrs-items/
│   ├── src/lib.rs                     Item, ItemDb, cache, fetch, icon_url
│   └── tests/fixtures/wiki_page.json  recorded Wiki response
└── crates/bankstander/
    ├── src/main.rs                    desktop entry
    ├── src/lib.rs                     android_main + App
    ├── src/app.rs                     App, screen switching, loaded profile
    ├── src/session.rs                 Session: loaded files, edit gating, dirty tracking, save
    ├── src/bank_state.rs              BankState: tag/grid operations (pure, tested)
    ├── src/swaps_state.rs             SwapsState: grouping/filter/edit ops (pure, tested)
    ├── src/experimental.rs            flags for unverified tag features
    ├── src/icons.rs                   texture cache from osrs-items icons
    └── src/ui/{sync.rs,swaps.rs,bank.rs,ground.rs,picker.rs,theme.rs}
docs/todo.md                           status + link to this plan
```

---

### Task 1: Workspace and swap file format

**Files:**
- Create: `Cargo.toml`, `crates/osrs-formats/{Cargo.toml,src/lib.rs,src/swaps.rs}`, `crates/osrs-formats/tests/fixtures/{swaps_u0.dat,swapsalt_u0.dat}` (copied from `current/entryswaps_u0.dat`, `current/entryswapsalt_u0.dat`), `docs/todo.md`
- Test: `crates/osrs-formats/src/swaps.rs` (`#[cfg(test)] mod tests`)

**Interfaces:**
- Produces:
  - `pub enum FormatError { UnknownVersion { found: String }, UnknownRecordType { key: u16, offset: usize, ty: u8 }, Truncated { offset: usize }, Unencodable { text: String } }`, which implements `Display` and `std::error::Error`.
  - `pub struct SwapLine { pub name: String, pub options: Vec<String> }`, with `fn same_menu(&self, other: &SwapLine) -> bool` and `fn category(&self) -> Category`.
  - `pub enum Category { BankWithdraw, BankDeposit, NpcObject, Item }`
  - `pub struct SwapFile { pub header: String, pub lines: Vec<SwapLine> }`, with:
    - `fn parse(bytes: &[u8]) -> Result<SwapFile, FormatError>`
    - `fn to_bytes(&self) -> Result<Vec<u8>, FormatError>`
    - `fn sort_az(&mut self)`
    - `fn upsert(&mut self, line: SwapLine)`
    - `fn dedupe_exact(&mut self)`
    - `fn indices_for(&self, name: &str) -> Vec<usize>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn roundtrip_fixture() { // committed file is already sorted LF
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
#[test] fn sort_matches_osrs_sync_sh() { // stable, case-insensitive on name only, header kept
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
    assert!(!l("X,a").same_menu(&l("X,a,b")));          // short vs full: different
    assert!(!l("X,-a,b").same_menu(&l("X,a,b")));       // dash counts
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
}
#[test] fn cp1252_roundtrip() {
    let b = b"1\nCaf\xe9,Use\n";
    assert_eq!(SwapFile::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cargo test -p osrs-formats swaps`
Expected: compile errors or failures, because the types don't exist yet.

- [ ] **Step 3: Implement `swaps.rs` and `FormatError` in `lib.rs`**
  - **Encoding:** decode and encode with `encoding_rs::WINDOWS_1252`. If an encode fails, return `FormatError::Unencodable`.
  - **Header:** after trimming `\r`, the header must be exactly `1`.
  - **Sort key:** the name with ASCII lowercase folded to uppercase, compared byte-wise, using the stable `sort_by`. That matches `LC_ALL=C sort -s -f -t, -k1,1`.
  - **Categories, first match wins:**
    - any option starting `Withdraw-` → `BankWithdraw`
    - any option starting `Deposit-` → `BankDeposit`
    - any option starting `-`, or any of `Talk-to`, `Bank`, `Trade`, `Attack`, `Pickpocket`, `Climb-up`, `Climb-down`, `Enter`, `Board` → `NpcObject`
    - otherwise → `Item`
  - **`from_csv`:** add `SwapLine::from_csv(&str) -> SwapLine`, which splits on `,`.

- [ ] **Step 4: Run the tests and confirm they pass**

Run: `cargo test -p osrs-formats swaps`
Expected: all of them pass.

- [ ] **Step 5: Create `docs/todo.md`**

It links this plan and lists the tasks as checkboxes, per `~/.claude/CLAUDE.md`. Tick Task 1.

- [ ] **Step 6: Commit**

```bash
git add editor docs/todo.md
git commit -m "Add editor workspace and entry swap file format"
```

---

### Task 2: preferences2.dat format with byte-exact round trip

**Files:**
- Create: `crates/osrs-formats/src/prefs.rs`, `tests/fixtures/prefs_u0.dat`, `prefs_u10.dat` (from `current/`), `prefs_pc.dat` (copy of `%LOCALAPPDATA%\Jagex\Old School Runescape\users\<account id>\preferences2.dat`)

**Interfaces:**
- Consumes: `FormatError` (Task 1).
- Produces:
  - `pub enum Value { Int(i32), Str(String), IntArray { subtype: u8, values: Vec<i32> } }`
  - `pub struct Record { pub key: u16, pub value: Value }`
  - `pub struct Prefs { pub version: u8, pub records: Vec<Record>, pub tail_head: [u8; 4], pub hidden_ground_items: Vec<String> }`
  - `impl Prefs`:
    - `fn parse(bytes: &[u8]) -> Result<Prefs, FormatError>`
    - `fn to_bytes(&self) -> Result<Vec<u8>, FormatError>`
    - `fn get(&self, key: u16) -> Option<&Value>`
    - `fn set(&mut self, key: u16, value: Value)`, which inserts in key order
    - `fn remove(&mut self, key: u16) -> Option<Value>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn roundtrip_all_fixtures() {
    for b in [&include_bytes!("../tests/fixtures/prefs_u0.dat")[..],
              &include_bytes!("../tests/fixtures/prefs_u10.dat")[..],
              &include_bytes!("../tests/fixtures/prefs_pc.dat")[..]] {
        assert_eq!(Prefs::parse(b).unwrap().to_bytes().unwrap(), b.to_vec());
    }
}
#[test] fn decodes_known_values() {
    let p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
    assert_eq!(p.version, 5);
    assert_eq!(p.records.len(), 493);
    assert_eq!(p.get(0x057a), Some(&Value::Str("farming ".into())));
    assert_eq!(p.hidden_ground_items.len(), 96);
    assert_eq!(p.hidden_ground_items[0], "Gold ring");
    assert_eq!(p.tail_head, [0, 1, 0, 3]);
}
#[test] fn string_roundtrip_nbsp() {
    let p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
    assert_eq!(p.get(0x0234), Some(&Value::Str("Test\u{a0}Main".into())));
}
#[test] fn rejects_unknown_version() { let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec(); b[0] = 6;
    assert!(matches!(Prefs::parse(&b), Err(FormatError::UnknownVersion { .. }))); }
#[test] fn rejects_unknown_record_type() { // first record type byte is at offset 5
    let mut b = include_bytes!("../tests/fixtures/prefs_u0.dat").to_vec(); b[5] = 9;
    assert!(matches!(Prefs::parse(&b), Err(FormatError::UnknownRecordType { ty: 9, .. }))); }
#[test] fn rejects_truncated() { let b = include_bytes!("../tests/fixtures/prefs_u0.dat");
    assert!(matches!(Prefs::parse(&b[..b.len() - 3]), Err(FormatError::Truncated { .. }))); }
#[test] fn set_keeps_keys_sorted_and_updates_count() {
    let mut p = Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap();
    p.set(0x0580, Value::Str("new".into()));
    let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
    assert_eq!(again.records.len(), 494);
    assert!(again.records.windows(2).all(|w| w[0].key < w[1].key));
}
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cargo test -p osrs-formats prefs`
Expected: failures, because the types don't exist yet.

- [ ] **Step 3: Implement `prefs.rs` to the layout in the spec's "`preferences2.dat`" section**
  - **Version:** anything other than `5` is `UnknownVersion`.
  - **Strings:** cp1252, NUL-terminated.
  - **Arrays:** `u16 n, u8 subtype, n × i32`.
  - **Tail:** 4 raw bytes, then `u16 n` and n NUL-terminated names.
  - **Truncation:** bytes left over after the last tail name, or data running out early, is `Truncated`.
  - **Record count:** the header count is written as `records.len()`.

- [ ] **Step 4: Run the tests and confirm they pass**

Run: `cargo test -p osrs-formats prefs`
Expected: all of them pass.

- [ ] **Step 5: Commit**: `git commit -m "Add preferences2.dat parser/writer with byte-exact round trip"`

---

### Task 3: Bank tags model

**Files:**
- Create: `crates/osrs-formats/src/tags.rs`

**Interfaces:**
- Consumes: `Prefs`, `Value` (Task 2).
- Produces:
  - `pub const MAX_TAGS: usize = 20`
  - `pub struct TagItem { pub id: i32, pub col: i32, pub row: i32 }`
  - `pub struct BankTag { pub slot: Option<u8>, pub name: String, pub icon: i32, pub items: Vec<TagItem> }`
  - `pub fn read_tags(p: &Prefs) -> Result<Vec<BankTag>, FormatError>`, returning tags in display order
  - `pub fn write_tags(p: &mut Prefs, tags: &[BankTag]) -> Result<(), FormatError>`

**Key layout (from the spec):**
- Order list: `0x0565 + i` (i < 20) holds slots, `-1` = empty.
- Per slot `s`:
  - name: `0x057a + s`
  - icon: `0x058e + s`
  - item IDs: `0x05a2 + 3s` (subtype 1)
  - columns: `0x05a3 + 3s` (subtype 0)
  - rows: `0x05a4 + 3s` (subtype 0)
- `0x0579` is never touched.

**`write_tags` rules:**
- **Existing tags** keep their `slot`.
- **New tags** (`slot: None`) get the lowest free slot.
- **Removed slots** lose all five records.
- **The order list** is rewritten as the slots in the given order, padded with `-1` to 20.
- **Names** are encoded to cp1252 up front, so an unencodable name returns `Unencodable` before anything changes.
- **More than 20 tags** returns an error; reuse `Unencodable` with a message, or add a `TooManyTags` variant to `FormatError`.

- [ ] **Step 1: Write the failing tests**

```rust
fn u0() -> Prefs { Prefs::parse(include_bytes!("../tests/fixtures/prefs_u0.dat")).unwrap() }
#[test] fn reads_six_tags_in_order() {
    let t = read_tags(&u0()).unwrap();
    assert_eq!(t.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
               ["farming ", "bird house", "fishing", "Mining", "Woodcutting", "Thieving"]);
    assert_eq!(t[0].icon, 9811);
    assert_eq!(t[0].items.len(), 46);
    assert_eq!(t[0].items[0], TagItem { id: 7409, col: 0, row: 2 });
}
#[test] fn write_unchanged_is_byte_identical() {
    let mut p = u0(); let before = p.to_bytes().unwrap();
    let t = read_tags(&p).unwrap(); write_tags(&mut p, &t).unwrap();
    assert_eq!(p.to_bytes().unwrap(), before);
}
#[test] fn reorder_changes_only_order_list() {
    let mut p = u0(); let orig = p.clone();
    let mut t = read_tags(&p).unwrap(); t.swap(0, 1); write_tags(&mut p, &t).unwrap();
    assert_eq!(p.get(0x0565), Some(&Value::Int(1)));
    assert_eq!(p.get(0x0566), Some(&Value::Int(0)));
    for r in &orig.records { if !(0x0565..=0x0578).contains(&r.key) { assert_eq!(p.get(r.key), Some(&r.value)); } }
}
#[test] fn add_uses_lowest_free_slot() {
    let mut p = u0(); let mut t = read_tags(&p).unwrap();
    t.push(BankTag { slot: None, name: "herbs".into(), icon: 257, items: vec![TagItem { id: 257, col: 0, row: 0 }] });
    write_tags(&mut p, &t).unwrap();
    assert_eq!(p.get(0x0580), Some(&Value::Str("herbs".into())));   // slot 6
    assert_eq!(p.get(0x056b), Some(&Value::Int(6)));
}
#[test] fn delete_removes_records_and_compacts_order() {
    let mut p = u0(); let mut t = read_tags(&p).unwrap(); t.remove(0);
    write_tags(&mut p, &t).unwrap();
    assert_eq!(p.get(0x057a), None); assert_eq!(p.get(0x05a2), None);
    assert_eq!(p.get(0x0565), Some(&Value::Int(1)));
    assert_eq!(p.get(0x056a), Some(&Value::Int(-1)));
}
#[test] fn rename_rejects_unencodable() {
    let mut p = u0(); let before = p.clone(); let mut t = read_tags(&p).unwrap();
    t[0].name = "farm 🌱".into();
    assert!(matches!(write_tags(&mut p, &t), Err(FormatError::Unencodable { .. })));
    assert_eq!(p, before);
}
#[test] fn rejects_twenty_first_tag() { /* 21 tags → Err, prefs unchanged */ }
```

- [ ] **Step 2: Run the tests and confirm they fail**

Run: `cargo test -p osrs-formats tags`
Expected: failures.

- [ ] **Step 3: Implement `tags.rs` following the rules above**

Derive `Clone`, `PartialEq` and `Debug` on `Prefs`, `Record` and `Value` if Task 2 didn't already.

- [ ] **Step 4: Run all format tests and confirm they pass**

Run: `cargo test -p osrs-formats`
Expected: all of them pass.

- [ ] **Step 5: Commit**: `git commit -m "Add bank tag read/write over preferences2"`

---

### Task 4: Layout, Fs trait, backups

**Files:**
- Create: `crates/osrs-sync/{Cargo.toml,src/lib.rs,src/layout.rs,src/fs.rs,src/backup.rs}`

**Interfaces:**
- Produces:
  - `pub enum Profile { U0, U10, Pc }`, with `fn tag(&self) -> &'static str` returning `"u0"`, `"u10"` or `"pc"`.
  - `pub enum FileKind { EntrySwaps, EntrySwapsAlt, Preferences2 }`, with `const ALL: [FileKind; 3]`, `fn file_name(&self) -> &'static str`, and `fn copy_name(&self, p: Profile) -> String` (e.g. `"entryswaps_u0.dat"`).
  - `pub struct Layout { pub sync_dir: PathBuf, pub u0_base: PathBuf, pub u10_base: PathBuf, pub pc_base: Option<PathBuf> }`, with:
    - `fn android_default(u0_id: &str, u10_id: &str) -> Layout`, each base being that profile's `users/<id>/`
    - `fn windows_default(sync_dir: PathBuf, pc_id: &str) -> Layout`, which reads `LOCALAPPDATA`
    - `fn current_dir(&self) -> PathBuf`
    - `fn backup_dir(&self, p: Profile) -> PathBuf`
    - `fn game_base(&self, p: Profile) -> Option<&Path>`
  - `pub struct FileInfo { pub size: u64, pub modified: Option<SystemTime> }`
  - `pub trait Fs`:
    - `fn read(&self, p: &Path) -> io::Result<Vec<u8>>`
    - `fn write(&self, p: &Path, data: &[u8]) -> io::Result<()>`
    - `fn info(&self, p: &Path) -> io::Result<Option<FileInfo>>`, where `None` means missing
    - `fn is_dir(&self, p: &Path) -> bool`
    - `fn create_dir_all(&self, p: &Path) -> io::Result<()>`
    - `fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>>`, where `Some(warning)` carries a warning
    - `fn game_running(&self) -> io::Result<bool>`
  - `pub struct LocalFs;` (`fix_app_perms` does nothing; `game_running` checks the Windows process list)
  - `pub struct MemFs` (test helper, behind `#[cfg(any(test, feature = "testing"))]`), with:
    - `fn new() -> MemFs`
    - `fn put(&self, p: &str, data: &[u8])`
    - `fn mkdir(&self, p: &str)`
    - `fn set_running(&self, r: bool)`
    - `fn fail_writes_under(&self, prefix: &str)`
    - `fn get(&self, p: &str) -> Option<Vec<u8>>`
    - `fn paths(&self) -> Vec<String>`
  - `pub fn backup(fs: &dyn Fs, file: &Path, dest_dir: &Path, now: chrono::NaiveDateTime) -> io::Result<Option<PathBuf>>`, which returns `None` when `file` is missing.

- [ ] **Step 1: Write the failing tests** (in `backup.rs` and `layout.rs`)

```rust
#[test] fn backup_name_and_suffix() {
    let fs = MemFs::new(); fs.put("/c/entryswaps.dat", b"x");
    let now = NaiveDate::from_ymd_opt(2026,12,2).unwrap().and_hms_opt(19,54,32).unwrap();
    let a = backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now).unwrap().unwrap();
    let b = backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now).unwrap().unwrap();
    assert_eq!(a, PathBuf::from("/b/entryswaps_20261202_195432.dat"));
    assert_eq!(b, PathBuf::from("/b/entryswaps_20261202_195432_2.dat"));
}
#[test] fn backup_of_missing_file_is_none() { /* returns Ok(None), writes nothing */ }
#[test] fn copy_names() { assert_eq!(FileKind::Preferences2.copy_name(Profile::U10), "preferences2_u10.dat"); }
#[test] fn android_paths() { let l = Layout::android_default("1", "2");
    assert_eq!(l.u10_base, PathBuf::from("/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/2"));
    assert_eq!(l.backup_dir(Profile::U0), PathBuf::from("/storage/emulated/0/Documents/bankstander/osrs_backups/u0")); }
```

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p osrs-sync`

- [ ] **Step 3: Implement the interfaces above**

- **Windows `game_running`:** run `tasklist /FI "IMAGENAME eq osclient.exe" /NH` and check the output for `osclient.exe`. **First confirm the process name:** start the official client (not RuneLite) and run `tasklist | findstr /i osclient`. If the name differs, use the real one and note it in `README.md`.
- **Other platforms:** `LocalFs` returns `Ok(false)`.

- [ ] **Step 4: Run the tests and confirm they pass.** `cargo test -p osrs-sync`

- [ ] **Step 5: Commit**: `git commit -m "Add sync layout, Fs abstraction and backups"`

---

### Task 5: Sync operations (status, pull, push, PC, save)

**Files:**
- Create: `crates/osrs-sync/src/ops.rs`

**Interfaces:**
- Consumes: Task 4.
- Produces:
  - `pub enum PushSource { Each, From(Profile) }`
  - `pub struct ReportLine { pub ok: bool, pub text: String }`
  - `pub struct Report { pub lines: Vec<ReportLine>, pub failures: usize }`
  - `pub enum Refused { GameRunning, NoPcClient }`, which implements `Display`
  - `pub struct StatusRow { pub profile: Profile, pub kind: FileKind, pub info: Option<FileInfo>, pub dir_found: bool }`
  - `pub fn status(fs: &dyn Fs, l: &Layout) -> Vec<StatusRow>` (game profiles u0 and u10; plus PC when `pc_base` is set)
  - `pub fn pull(fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Report`
  - `pub fn push(fs: &dyn Fs, l: &Layout, src: PushSource, now: NaiveDateTime) -> Result<Report, Refused>`
  - `pub fn pull_pc(fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused>`
  - `pub fn push_pc(fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused>`
  - `pub enum SaveTarget { Game(Profile), Folder { dir: PathBuf, suffix: Option<Profile>, backup_as: Profile } }`
  - `pub fn save_profile(fs: &dyn Fs, l: &Layout, target: &SaveTarget, files: &[(FileKind, Vec<u8>)], now: NaiveDateTime) -> Result<Report, Refused>`

**Behaviour:**
- **Each file:**
  - a missing source is a failure, and the run continues
  - a missing target folder is a failure
  - if the backup fails, the target is not overwritten and it counts as a failure
  - otherwise the file is written, followed by `fix_app_perms`
- **Byte copies only:** nothing is ever parsed.
- **`pull_pc`** also snapshots the PC file into `backup_dir(Pc)`.
- **Game-running check:** `push`, `push_pc` and a `save_profile` into `Game(_)` check `game_running()` first and return `Refused::GameRunning` before touching anything.
- **`save_profile`:**
  - **Unchanged files:** a file whose bytes equal what's on disk is skipped and reported as unchanged.
  - **Game targets:** after writing into a game folder, the same bytes are also saved to `current/<copy_name>`, with its own backup.
  - **`Folder` targets:** a `Folder` with `suffix: Some(p)` writes `copy_name(p)`; with `None` it writes the plain file names.

- [ ] **Step 1: Write the failing tests** (`ops.rs`, using `MemFs` and the Android layout)

```rust
#[test] fn pull_copies_both_profiles_with_backups() { /* u0+u10 bases hold 3 files each; current/ has old copies
    → 6 files in current/ equal game bytes; 6 backups under osrs_backups/{u0,u10}; failures == 0 */ }
#[test] fn pull_copies_unparseable_file() { /* preferences2.dat = b"\x09garbage" → copied byte-for-byte, failures == 0 */ }
#[test] fn push_each_writes_own_copies() { /* current/*_u0 → u0 base, *_u10 → u10 base */ }
#[test] fn push_from_u0_writes_both() { /* current/*_u0 → both bases */ }
#[test] fn push_refused_when_game_running() { /* set_running(true) → Err(Refused::GameRunning); MemFs paths unchanged */ }
#[test] fn push_continues_after_missing_source() { /* entryswapsalt_u10.dat missing → other 5 written, failures == 1,
    a line mentions "entryswapsalt_u10.dat" */ }
#[test] fn backup_failure_blocks_overwrite() { /* fail_writes_under("/storage/emulated/0/Documents/bankstander/osrs_backups/u0")
    → u0 game files unchanged, failures == 3 */ }
#[test] fn save_game_mirrors_to_current_and_skips_unchanged() { /* save 3 files to Game(U0) where swapsalt equals disk
    → 2 written to u0 base and 2 to current/*_u0; swapsalt reported unchanged */ }
#[test] fn save_refused_when_game_running() { /* Game(U10) with running → Err, nothing written */ }
#[test] fn pc_ops_refused_without_pc_base() { /* pc_base None → Err(Refused::NoPcClient) */ }
```

Write each test fully, with the assertions given in its comment.

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p osrs-sync ops`
- [ ] **Step 3: Implement `ops.rs`**
- [ ] **Step 4: Run the tests and confirm they pass.** `cargo test -p osrs-sync`
- [ ] **Step 5: Commit**: `git commit -m "Add pull/push/status/save operations"`

---

### Task 6: Root file access (Android)

**Files:**
- Create: `crates/osrs-sync/src/rootfs.rs`

**Interfaces:**
- Consumes: the `Fs` trait (Task 4).
- Produces:
  - `pub fn sh_quote(s: &str) -> String`
  - `pub struct RootFs { pub tmp_dir: PathBuf }`, which implements `Fs`
  - `pub fn write_script(tmp: &Path, dst: &Path) -> String`
  - `pub fn perms_script(dst: &Path) -> String`

**Commands** (each run as `su -c <script>`):
- **read:** `cat <q path>`. Stdout is the raw bytes. A non-zero exit becomes an error carrying stderr.
- **info:** `stat -c '%s %Y' <q path>`. A non-zero exit means `None`.
- **write:** the bytes go to `tmp_dir/osrs-<n>.tmp`, then `write_script` runs: `cp <tmp> <dst> && rm -f <tmp>`.
- **fix_app_perms** (only for paths under `/data/`): ``o=$(stat -c %u:%g <q dir>) && chown "$o" <q dst>``. On failure it returns `Some(warning)`. Then `chmod 600 <q dst>; restorecon <q dst> 2>/dev/null; true`.
- **game_running:** `pidof com.jagex.oldscape.android`. Exit 0 means running.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn quote_spaces_and_quotes() {
    assert_eq!(sh_quote("/a b/c"), "'/a b/c'");
    assert_eq!(sh_quote("it's"), r#"'it'\''s'"#);
}
#[test] fn write_script_quotes_paths() {
    let s = write_script("/cache/osrs-1.tmp".as_ref(), "/data/user/0/x/Old School Runescape/entryswaps.dat".as_ref());
    assert_eq!(s, "cp '/cache/osrs-1.tmp' '/data/user/0/x/Old School Runescape/entryswaps.dat' && rm -f '/cache/osrs-1.tmp'");
}
#[test] fn perms_script_uses_parent_owner() {
    let s = perms_script("/data/user/10/x/y z/f.dat".as_ref());
    assert!(s.starts_with("o=$(stat -c %u:%g '/data/user/10/x/y z') && chown \"$o\" '/data/user/10/x/y z/f.dat'"));
    assert!(s.contains("chmod 600 '/data/user/10/x/y z/f.dat'"));
}
```

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p osrs-sync rootfs`
- [ ] **Step 3: Implement it.** Use `std::process::Command::new("su").arg("-c").arg(script)`, behind `#[cfg(target_os = "android")]` for the `Fs` impl. The script builders stay on all platforms so they can be tested.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit**: `git commit -m "Add su-based root file access for Android"`

---

### Task 7: Wiki item database and icon cache

**Files:**
- Create: `crates/osrs-items/{Cargo.toml,src/lib.rs,tests/fixtures/wiki_page.json}`

**Interfaces:**
- Produces:
  - `pub struct Item { pub id: i32, pub name: String, pub icon_file: String, pub variant: bool }`, with serde derives
  - `pub struct ItemDb`, with:
    - `fn from_items(v: Vec<Item>) -> ItemDb`
    - `fn get(&self, id: i32) -> Option<&Item>`
    - `fn search(&self, q: &str, limit: usize) -> Vec<&Item>`
    - `fn id_for_name(&self, name: &str) -> Option<i32>`
    - `fn len(&self) -> usize`
  - `pub fn load_cache(path: &Path) -> io::Result<ItemDb>`
  - `pub fn save_cache(db: &ItemDb, path: &Path) -> io::Result<()>`
  - `pub fn fetch_all() -> Result<Vec<Item>, String>`, which sends User-Agent `bankstander`
  - `pub fn parse_page(json: &str) -> Result<(Vec<Item>, bool /*more pages*/), String>`
  - `pub fn icon_url(icon_file: &str) -> String`
  - `pub fn fetch_icon(icon_file: &str) -> Result<Vec<u8>, String>`

- [ ] **Step 1: Choose the source and record a fixture**
  - **Requirement:** find a Wiki API query that returns **every** item, untradeables included, with ID, name and inventory image. One candidate is the Wiki's `action=bucket` API over the `infobox_item` bucket; check the Wiki's API docs.
  - **Check:** the result must contain ID 7409 (Magic secateurs) and 22997 (Bottomless compost bucket).
  - **Fixture:** save one page of the response as `tests/fixtures/wiki_page.json`, cut down to about 30 items that include 7409, 22997, a noted variant and a placeholder variant.
  - **Write it down:** the endpoint and query go in a doc comment on `fetch_all`.

- [ ] **Step 2: Write the failing tests**

```rust
#[test] fn parses_fixture_page() { let (items, _) = parse_page(include_str!("../tests/fixtures/wiki_page.json")).unwrap();
    assert!(items.iter().any(|i| i.id == 7409 && i.name == "Magic secateurs"));
    assert!(items.iter().any(|i| i.id == 22997)); }
#[test] fn search_hides_variants_and_ranks_prefix_first() {
    let db = ItemDb::from_items(vec![
        Item { id: 1, name: "Ranarr seed".into(), icon_file: "Ranarr seed.png".into(), variant: false },
        Item { id: 2, name: "Ranarr seed".into(), icon_file: "Ranarr seed.png".into(), variant: true },
        Item { id: 3, name: "Grimy ranarr weed".into(), icon_file: "x.png".into(), variant: false }]);
    let r: Vec<i32> = db.search("ranarr", 10).iter().map(|i| i.id).collect();
    assert_eq!(r, vec![1, 3]);
}
#[test] fn icon_url_replaces_spaces() {
    assert_eq!(icon_url("Magic secateurs.png"), "https://oldschool.runescape.wiki/images/Magic_secateurs.png");
}
#[test] fn cache_roundtrip() { /* save_cache to temp dir, load_cache, equal len and get(7409) */ }
```

- [ ] **Step 3: Run the tests and confirm they fail.** `cargo test -p osrs-items`
- [ ] **Step 4: Implement `lib.rs`**
  - **What counts as a variant:** decide it from the Wiki data (noted or placeholder flags, or a name/version field). Write the rule in a comment, and cover it with the fixture's noted and placeholder entries in `parses_fixture_page`.
  - **Search:** case-insensitive, base items only. Name-prefix matches come first, then other matches, alphabetical within each group.
- [ ] **Step 5: Run the tests and confirm they pass.**
- [ ] **Step 6: Commit**: `git commit -m "Add OSRS Wiki item database and icon fetching"`

---

### Task 8: Phone vertical slice (milestone, user checkpoint)

This is the riskiest part, proven first: the Android build, root reading, Wiki icons, typing with the on-screen keyboard, and touch dragging.

**Files:**
- Create: `crates/bankstander/{Cargo.toml,src/main.rs,src/lib.rs,src/app.rs,src/icons.rs,src/ui/theme.rs}`, `README.md`

**Interfaces:**
- Consumes: `RootFs`/`LocalFs`, `Layout`, `FileKind` (Tasks 4–6); `Prefs`, `read_tags` (Tasks 2–3); `ItemDb`, `fetch_icon` (Task 7).
- Produces:
  - `pub struct App` implementing `eframe::App`
  - `#[no_mangle] fn android_main(app: AndroidApp)` in `lib.rs`
  - `pub struct Icons`, with `fn texture(&mut self, ctx: &egui::Context, db: &ItemDb, id: i32) -> Option<egui::TextureHandle>`. It loads icons in the background and caches PNGs under the app's cache folder at `icons/<id>.png`.

- [ ] **Step 1: Set up the Android toolchain** (one-time, on the build PC)
  - **Install:** a JDK 17, the Android SDK command-line tools, platform-tools (adb already exists at `C:\Android\platform-tools`), one Android platform, the NDK, and `rustup target add aarch64-linux-android`.
  - **Packaging:** pick one of `cargo-apk`, `xbuild` or `cargo-ndk` + Gradle.
  - **Write down** in `README.md` the exact install commands, environment variables, build command and install command (`adb install -r …`).

- [ ] **Step 2: Build the slice app**
  - **On start:** it loads `preferences2.dat` for u0. On Android that goes through `RootFs` from `Layout::android_default`, with the account folder found under each profile's `users/`; on desktop through a folder picked with `rfd` (`current/`, `_u0` copies).
  - **Tags:** it shows the tag strip vertically on the left (icons) and the first tag's items in an 8-column grid positioned by `col`/`row`, with Wiki icons.
  - **Typing test:** a text field that searches `ItemDb` and lists results.
  - **Dragging:** one grid item can be dragged to another cell, in memory only.
  - **No writing:** nothing is written anywhere yet.

- [ ] **Step 3: Check it on desktop**

Run: `cargo run -p bankstander`, then pick `current/`.
Expected:
- six tags in the left strip with icons
- the farming tag shows 46 items
- typing `ranarr` lists Ranarr items

- [ ] **Step 4: Check it on the phone with the user**
  - **Build and install** with the README commands.
  - **User checklist (all must pass):**
    1. Root prompt granted, and the tags shown match the game.
    2. Tapping the search field brings up the keyboard, and typed text appears.
    3. Dragging an item with a finger moves it.
  - **Ask** the user to compare the grid with the in-game bank tag. If items are mirrored or transposed, `col`/`row` are swapped: update `TagItem` reading in Task 3 and its test, then record the result.
  - **If the keyboard fails:** stop and report it to the user. The spec's fallback (a JNI text dialog) becomes an extra task before Task 9.

- [ ] **Step 5: Commit**: `git commit -m "Add editor app vertical slice (desktop + Android)"`

---

### Task 9: Session (load, edit gating, dirty tracking, save) and Sync screen

**Files:**
- Create: `crates/bankstander/src/session.rs`, `src/ui/sync.rs`
- Modify: `src/app.rs` (screens: Sync, Swaps, Bank, Ground items)

**Interfaces:**
- Consumes: Task 5 ops; Task 1–3 formats.
- Produces:
  - `pub enum Parsed<T> { Ok(T), Locked(String /*reason*/), Missing }`
  - `pub struct Session`, with:
    - `pub source: SaveTarget`
    - `pub swaps: Parsed<SwapFile>`
    - `pub swaps_alt: Parsed<SwapFile>`
    - `pub prefs: Parsed<Prefs>`
    - `pub original: HashMap<FileKind, Vec<u8>>`
  - `impl Session`:
    - `fn load(fs: &dyn Fs, l: &Layout, source: SaveTarget) -> Session`
    - `fn dirty(&self) -> Vec<FileKind>`
    - `fn encode(&self) -> Result<Vec<(FileKind, Vec<u8>)>, FormatError>`, which covers only parsed and changed files
    - `fn save(&self, fs: &dyn Fs, l: &Layout, now: NaiveDateTime) -> Result<Report, Refused>`

- [ ] **Step 1: Write the failing tests** (`session.rs`, with `MemFs` behind the `osrs-sync` `testing` feature)

```rust
#[test] fn unparseable_prefs_is_locked_and_never_saved() { /* prefs bytes b"\x06..." → Parsed::Locked(reason containing "version");
    after editing swaps, encode() returns only EntrySwaps */ }
#[test] fn untouched_session_is_not_dirty() { /* load from fixtures → dirty() empty */ }
#[test] fn edit_then_save_writes_only_changed_file() { /* upsert a swap line → dirty() == [EntrySwaps]; save to Game(U0)
    → report shows entryswaps written to game + current/, the other two not written */ }
```

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p bankstander session`
- [ ] **Step 3: Implement `Session`.** `dirty` compares the encoded bytes with `original`.
- [ ] **Step 4: Run the tests and confirm they pass.**

- [ ] **Step 5: Build the Sync screen** (`ui/sync.rs`)
  - **Status table:** `status()` rows (profile, file, size, date, or MISSING).
  - **Buttons:** Pull; Push each / Push u0 → both / Push u10 → both; on Windows, Pull PC / Push PC.
  - **Report:** each run shows its `Report` lines, with failures in red.
  - **Confirm:** a confirmation dialog names the files and targets before any push.
  - **Refusals:** a `Refused` shows its reason.
  - **Open for editing:** Game u0 / Game u10 (Android), or a folder (`current/` with a u0 or u10 suffix, or the PC client folder). This creates a `Session`.
  - **Save:** a Save button shows the files about to be written, then calls `Session::save`.
  - **Windows sync folder:** asked for once with `rfd` and remembered through eframe persistence. It feeds `Layout::windows_default`, so backups for the PC client folder go to its `osrs_backups/pc/`.
  - **Item list:** a "Refresh item list" button runs `fetch_all` and then `save_cache`, in the background. On first start with no cache, it runs automatically.

- [ ] **Step 6: Check it by hand**
  - **Desktop:** open `current/`, change nothing, and Save reports "unchanged".
  - **Phone (with the user, game closed):**
    - Pull, then compare against `osrs-sync status` output.
    - Push u0 → both, then open the game and confirm it loads normally.

- [ ] **Step 7: Commit**: `git commit -m "Add editing session and Sync screen"`

---

### Task 10: Swaps view (entry swaps and alt swaps)

**Files:**
- Create: `crates/bankstander/src/swaps_state.rs`, `src/ui/swaps.rs`

**Interfaces:**
- Consumes: `SwapFile`, `SwapLine`, `Category` (Task 1); `Session` (Task 9).
- Produces:
  - `pub struct SwapsState { pub filter: String, pub category: Option<Category> }`, with `fn visible(&self, f: &SwapFile) -> Vec<usize>`
  - `pub fn move_option(f: &mut SwapFile, line: usize, from: usize, to: usize)`
  - `pub fn toggle_dash(f: &mut SwapFile, line: usize, opt: usize)`
  - `pub fn add_option(f: &mut SwapFile, line: usize, opt: String)`
  - `pub fn remove_option(f: &mut SwapFile, line: usize, opt: usize)`
  - `pub fn delete_line(f: &mut SwapFile, line: usize)`
  - `pub fn add_short_line(f: &mut SwapFile, name: &str, options: Vec<String>)`, which uses `upsert`
  - `pub fn suggested_options(f: &SwapFile, name: &str) -> Vec<String>`: the options already used in this name's lines, then the bank defaults `Withdraw-1`, `Withdraw-5`, `Withdraw-10`, `Withdraw-X`, `Withdraw-All`, `Withdraw-All-but-1`, `Deposit-1`, `Deposit-5`, `Deposit-10`, `Deposit-X`, `Deposit-All`, without duplicates

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn filter_by_name_and_category() { /* fixture swaps_u0: filter "grimy", category Some(Item) → only Grimy *,Clean,Use,Drop lines */ }
#[test] fn toggle_dash_flips_prefix() { /* "Guard,-Attack" toggle opt 0 → "Attack" */ }
#[test] fn toggle_dash_creating_exact_duplicate_dedupes() { /* lines "X,a" and "X,-a"; toggle → one "X,a" remains */ }
#[test] fn add_short_line_edits_existing_same_menu() { /* existing "Avantoe,Deposit-All"; add_short_line("Avantoe", ["Deposit-All"]) → still 1 line */ }
#[test] fn add_short_line_keeps_full_line() { /* existing full "Grimy torstol,Deposit-All,Deposit-5,...";
    add_short_line("Grimy torstol", ["Deposit-All"]) → 2 lines */ }
#[test] fn suggested_options_order() { /* name with "Use,Clean,Drop" → starts ["Use","Clean","Drop","Withdraw-1",...] */ }
```

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p bankstander swaps_state`
- [ ] **Step 3: Implement `swaps_state.rs`**
- [ ] **Step 4: Run the tests and confirm they pass.**

- [ ] **Step 5: Build `ui/swaps.rs`**
  - **Layout:** two sub-tabs (Entry swaps / Alt swaps); a search field and category chips; a list of lines where the name is shown and options appear as draggable chips (the first marked "left-click", `-` options shown as "deprioritised").
  - **Line editing:** per-line delete; "+ option" offers `suggested_options` plus free text.
  - **Adding a line:** a "+ swap" button (name + options → `add_short_line`).
  - **Sort:** a "Sort A–Z" button (`sort_az`).
  - **Disabled when Locked:** when the file is `Parsed::Locked`, the view shows the reason instead.

- [ ] **Step 6: Check it by hand on desktop**
  - Reorder `Zaff,Trade,Talk-to` to `Talk-to,Trade`, save to a scratch copy of `current/`, and check the file in git diff.

- [ ] **Step 7: Commit**: `git commit -m "Add entry/alt swaps editor view"`

---

### Task 11: Bank editor (tags, grid, picker, bank swaps panel)

**Files:**
- Create: `crates/bankstander/src/bank_state.rs`, `src/experimental.rs`, `src/ui/bank.rs`, `src/ui/picker.rs`

**Interfaces:**
- Consumes: `BankTag`, `TagItem`, `read_tags`, `write_tags`, `MAX_TAGS` (Task 3); `ItemDb` (Task 7); `swaps_state` functions (Task 10); `Session` (Task 9).
- Produces:
  - `pub struct BankState { pub tags: Vec<BankTag>, pub open: usize }`, with:
    - `fn from_prefs(p: &Prefs) -> Result<BankState, FormatError>`
    - `fn apply(&self, p: &mut Prefs) -> Result<(), FormatError>`
    - `fn move_tag(&mut self, from: usize, to: usize)`
    - `fn add_tag(&mut self, name: String, icon: i32) -> Result<(), String>`, which fails at `MAX_TAGS`
    - `fn delete_tag(&mut self, idx: usize)`
    - `fn rename(&mut self, idx: usize, name: String)`
    - `fn set_icon(&mut self, idx: usize, id: i32)`
    - `fn place(&mut self, item_idx: usize, col: i32, row: i32)`, which swaps with any item already in that cell
    - `fn add_item(&mut self, id: i32, col: i32, row: i32) -> Result<(), String>`, which fails if the ID is already in the tag
    - `fn remove_item(&mut self, item_idx: usize)`
  - `pub struct Experimental { pub positions: bool, pub add_tag: bool, pub delete_tag: bool }`
    - `Experimental::current()` returns the verified state. All three start `false` until Task 13. `positions` becomes `true` early if the Task 8 checkpoint confirmed col/row.
    - **UI rule:** a feature whose flag is `false` is shown with an "experimental" badge and a confirmation before use.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn place_swaps_occupied_cell() { /* items a(0,0), b(1,0); place(a,1,0) → a(1,0), b(0,0) */ }
#[test] fn place_into_empty_cell_moves() { /* a(0,0); place(a,3,2) → a(3,2) */ }
#[test] fn add_item_rejects_duplicate_id() { /* farming tag already has 7409 → Err */ }
#[test] fn add_tag_stops_at_twenty() { /* 20 tags → Err */ }
#[test] fn apply_roundtrip_unchanged_is_identical() { /* from_prefs(u0).apply(&mut u0) → bytes equal fixture */ }
#[test] fn move_tag_then_apply_changes_only_order() { /* compare as in Task 3 reorder test */ }
```

- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test -p bankstander bank_state`
- [ ] **Step 3: Implement `bank_state.rs` and `experimental.rs`**
- [ ] **Step 4: Run the tests and confirm they pass.**

- [ ] **Step 5: Build `ui/bank.rs` and `ui/picker.rs`**
  - **Tag strip:** a vertical strip on the left with each tag's icon. Tap opens the tag; drag reorders it; long-press or right-click shows Rename / Change icon / Delete; `+` adds a tag (both behind the experimental rules).
  - **Header:** the open tag's name.
  - **Grid:** 8 columns, cells sized to fill the width. Items can be dragged between cells. Grid rows run down to `max(row)+2`, so there's always free space.
  - **Picker** (`ui/picker.rs`): a search field over `ItemDb::search`. Drag or tap a result to add it at the first free cell. The same picker is used for "Change icon".
  - **Unknown IDs:** an item ID missing from `ItemDb` shows a placeholder box with its number.
  - **Bank swaps panel:**
    - **Opening it:** tapping or clicking an item opens a side or bottom panel.
    - **Contents:** the item's swap lines (`indices_for(db name)`) where `category()` is `BankWithdraw` or `BankDeposit`, edited with the Task 10 functions on `session.swaps`, the same data the swaps view uses.
    - **No name known:** the panel shows "no swap data".
    - **Adding a swap:** "+ bank swap" calls `add_short_line`.
  - **Look:** the theme (`ui/theme.rs`) uses a dark-brown bank frame; there's no Jagex interface art.

- [ ] **Step 6: Check it by hand (desktop, then phone with the user)**
  - **Desktop:** move an item, add `Ranarr seed` to farming, open its bank swaps panel, set `Withdraw-All` first, and save to a scratch copy of `current/`.
  - **Confirm the result:** `entryswaps` gets a `Ranarr seed,Withdraw-All` line, and preferences change only in the tag records (compare with the Task 2 parser, e.g. a debug dump).

- [ ] **Step 7: Commit**: `git commit -m "Add bank tag editor with grid, item picker and bank swaps panel"`

---

### Task 12: Hidden ground items view

**Files:**
- Create: `crates/bankstander/src/ui/ground.rs`

**Interfaces:**
- Consumes: `Prefs.hidden_ground_items` (Task 2); `ItemDb::search` (Task 7) for suggestions.
- Produces: `pub fn add_ground_item(p: &mut Prefs, name: &str) -> Result<(), String>`, which rejects duplicates (case-sensitive) and names cp1252 can't encode, plus `pub fn remove_ground_item(p: &mut Prefs, idx: usize)`. Both go in `ui/ground.rs`, or in `osrs-formats/src/prefs.rs` if they're cleaner there.

- [ ] **Step 1: Write the failing tests**: `add_rejects_duplicate`, `add_rejects_unencodable`, `remove_then_roundtrip_count` (after removing one, the re-parsed count is 95).
- [ ] **Step 2: Run the tests and confirm they fail.** `cargo test ground`
- [ ] **Step 3: Implement the functions and the view.** The view is a searchable list with a delete button per row, and an add field with item-name suggestions. It's disabled when prefs are `Locked`.
- [ ] **Step 4: Run the tests and confirm they pass.**
- [ ] **Step 5: Commit**: `git commit -m "Add hidden ground items editor"`

---

### Task 13: In-game verification of tag features (user checkpoint)

**Files:**
- Modify: `crates/bankstander/src/experimental.rs`, `docs/superpowers/specs/2026-12-02-bankstander-design.md` (record the results)

- [ ] **Step 1: Run the three checks with the user**
  - **How:** on the phone, using u10 (work) as the test profile, with the game closed. Each check is: edit → save → open the game → screenshot.
  1. **Positions:** move one item to a distinctive cell (col 7, row 0). Does the game show it top-right?
  2. **Add tag:** create a tag `test` with icon 257 and one item. Does it appear in the strip, and survive a game restart?
  3. **Delete tag:** delete `test`. Is it gone, and are the other tags intact?
- [ ] **Step 2: Flip the flags.** For each check that passed, set its `Experimental` flag to `true`. For any that failed, leave it `false`, note what the game did in the spec under "Unverified", and tell the user.
- [ ] **Step 3: Run the full suite.** `cargo test --workspace`. Expected: all pass.
- [ ] **Step 4: Commit**: `git commit -m "Record in-game verification of bank tag features"`

---

### Task 14: Docs and handover

**Files:**
- Modify: `README.md`, `sync-folder.md` (add a short "Editor app" section pointing to `README.md`), `docs/todo.md` (review section)

- [ ] **Step 1: Write the README**
  - **Contents:** desktop run; the Android build and install; first-run item download; the Sync screen in terms of the old `osrs-sync` commands (the table from the spec); where backups go.
- [ ] **Step 2: Final verification.** `cargo test --workspace && cargo build --release -p bankstander` (desktop), plus the Android release build. Expected: green.
- [ ] **Step 3: Update `docs/todo.md`.** Tick every task and add a Review section: what shipped, the Experimental flags' state, and what's left for project 2 (copying tags only) and project 3 (RuneLite).
- [ ] **Step 4: Commit**: `git commit -m "Document the editor app"`
