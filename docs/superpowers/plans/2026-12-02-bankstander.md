# Bankstander Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Rust + egui app for rooted Android and Windows that syncs and edits the official OSRS client's entry swaps, alt swaps, bank tags and hidden ground items.

**Architecture:** A Cargo workspace at the repo root:
- **`osrs-formats`:** a pure library that parses and writes the three file formats (byte-exact round trips).
- **`osrs-sync`:** file moving, backups, pull/push/save and game-running checks, written against an `Fs` trait. It has local, root (`su`) and in-memory implementations.
- **`osrs-items`:** the OSRS Wiki item list and icon cache.
- **`bankstander`:** the eframe app. UI state logic lives in plain structs with unit tests, and the egui views are thin.

**Tech Stack:** Rust 1.94 (stable), eframe/egui (current release), `encoding_rs` (cp1252), `chrono`, `ureq` + `serde_json` (Wiki), `image`, `rfd` (Windows folder picker), `android-activity` via eframe's Android support.

**Spec:** `docs/superpowers/specs/2026-12-02-bankstander-design.md` (theme addendum: `2026-12-02-bankstander-theme-design.md`). Read it before any task. It holds the file formats, paths and safety rules this plan builds on.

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
- **Look (Tasks 10b onward):** every screen uses `ui::widgets` and the `ui::theme` palette; no ad-hoc colours in screens. Theme addendum: `docs/superpowers/specs/2026-12-02-bankstander-theme-design.md`.
- **Jagex font data is never bundled or committed** — not in the APK, the repo, or test fixtures. RuneScape fonts are built at run time from OpenRS2 (User-Agent `bankstander`); Pixelify Sans (OFL) and egui's default font are the fallback.

## Review Focus

1. **A `preferences2.dat` from a future client version** (version ≠ 5, or an unknown record type): editing is disabled for that file with a message, while pull and push still copy it unchanged. Tests: Task 2 `rejects_unknown_version` and `rejects_unknown_record_type`; Task 5 `pull_copies_unparseable_file`.
2. **Pushing or saving while the game is open:** refused before any file is touched, with the reason shown. Tests: Task 5 `push_refused_when_game_running` and `save_refused_when_game_running`.
3. **One file missing or failing in the middle of a pull or push:** the other files still go through, and the report counts and names the failure. Tests: Task 5 `push_continues_after_missing_source` and `backup_failure_blocks_overwrite`.
4. **A tag name typed with a character cp1252 can't encode** (an emoji, say), or with the existing NBSP/trailing space: the bad name is refused with a message, and existing names round-trip exactly. Tests: Task 2 `string_roundtrip_nbsp`; Task 3 `rename_rejects_unencodable`.
5. **A swap file with CRLF endings, blank lines or no final newline** (hand-edited on Windows): it parses, and saves as LF with a final newline. Tests: Task 1 `parse_crlf_blank_lines_no_final_newline`.
6. **No network, OpenRS2 down, or a changed cache format when refreshing fonts:** the app keeps the fonts it had (or the fallback), shows the error, and never writes a half-built font. Tests: Task 10c `failed_refresh_keeps_existing_fonts`, `parse_metrics_requires_257_bytes`, `build_ttf_parses_and_maps_cp1252`.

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
├── crates/osrs-fonts/                 OpenRS2 font groups → TTF (Task 10c)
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
    └── src/ui/{sync.rs,swaps.rs,bank.rs,ground.rs,picker.rs,theme.rs,widgets.rs}
    └── assets/fonts/                  PixelifySans-Regular.ttf + OFL.txt (fallback)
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

### Task 10b: Theme, shared components, fallback fonts, restyle Sync and Swaps

**Spec:** `docs/superpowers/specs/2026-12-02-bankstander-theme-design.md`. Token reference: `docs/superpowers/specs/references/scim-design-tokens.md`.

**Files:**
- Modify: `crates/bankstander/src/ui/theme.rs`. Replace the palette and add the font setup.
- Create: `crates/bankstander/src/ui/widgets.rs`
- Create: `crates/bankstander/assets/fonts/PixelifySans-Regular.ttf` and `assets/fonts/OFL.txt`. Pixelify Sans, SIL OFL 1.1, from the google/fonts repository. Ship the licence text next to the font.
- Modify: `src/ui/sync.rs`, `src/ui/swaps.rs`, `src/app.rs`. These move to the widgets, the header and the result lines.

**Interfaces:**
- Consumes: `Session`, the Sync screen (Task 9), the Swaps view (Task 10) and `text_input::field`.
- Produces, in `ui::theme`:
  - **Palette constants:**
    - `BG = #181410`, `PANEL = #221c14`, `BAR = #2a221a`, `INSET = #0c0a06`
    - `BORDER = #3e3428`, `HOVER_FILL = #3e3828`, `HOVER_EDGE = #6a5e4e`
    - `TEXT = #d3c2a3`, `LABEL = #c3a777`, `MUTED = #9c8768`
    - `GOLD = #cf8a3e`, `GOLD_INK = #e0a35c`, `SELECTED_FILL = #352c21`
    - Keep the existing danger and success colours, re-tuned to the palette.
  - `pub const RADIUS: u8 = 2;` and `pub const TOUCH: f32 = 44.0;`. `TOUCH` is the minimum tap size, applied on Android.
  - `pub struct RsFonts { pub plain11: Option<Vec<u8>>, pub plain12: Option<Vec<u8>>, pub bold12: Option<Vec<u8>>, pub quill8: Option<Vec<u8>> }`, with `Default`. Task 10c fills it.
  - `pub fn install_fonts(ctx: &egui::Context, rs: &RsFonts)`. It defines named families, each with this fallback chain:
    - `"title"`: Quill 8 → Pixelify Sans → default proportional
    - `"label"`: Bold 12 → Pixelify Sans → default proportional
    - `"body"`: Plain 12 → default proportional
    - `"small"`: Plain 11 → default proportional
  - Text styles map as: `Heading` → `title`; `Name("label")` → `label`; `Body` and `Button` → `body`; `Small` → `small`.
  - `pub fn apply(ctx)` keeps its signature and applies the palette and the shape.
- Produces, in `ui::widgets`. Each function is a thin painter over egui and returns `Response` unless noted:
  - `panel(ui, title: Option<&str>, add: impl FnOnce(&mut Ui))`: a PANEL fill with a 1px BORDER. The title uses the `label` style, upper case.
  - `item_slot(ui, size: f32, label: Option<&str>, selected: bool, paint: impl FnOnce(&Painter, Rect)) -> Response`: an INSET square with a 1px BORDER. On hover it uses HOVER_FILL and HOVER_EDGE. When selected it uses SELECTED_FILL, a GOLD border and a soft glow. The label is small-caps.
  - `chip(ui, text: &str, kind: ChipKind, selected: bool) -> Response`, where `pub enum ChipKind { Normal, LeftClick, Deprioritised }`.
  - `button(ui, text)` and `primary_button(ui, text)`.
  - `checkbox(ui, value: &mut bool, text: &str)`: a 16 px INSET box with a GOLD tick.
  - `segmented<T: PartialEq + Copy>(ui, value: &mut T, options: &[(T, &str)]) -> bool`: returns true if the value changed. The active segment has a GOLD border, GOLD_INK text and SELECTED_FILL.
  - `collapsible(ui, id_salt: &str, title: &str, default_open: bool, add: impl FnOnce(&mut Ui))`: when open, the title and chevron are GOLD.
  - `action_bar(ctx, id: &str, add: impl FnOnce(&mut Ui))`: a bottom panel in BAR.
  - `confirm(ctx, title: &str, lines: &[String], confirm_label: &str) -> Option<bool>`: a modal.
  - `pub fn min_touch() -> f32`: `TOUCH` on Android, 28.0 on desktop.
  - `pub struct MenuEntry { pub verb: String, pub target: Option<String> }` and `pub fn choose_option(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize>`: opens the "Choose Option" menu on secondary click (desktop) or long-press (`resp.long_touched()` / held ≥ 500 ms on Android) at the pointer; returns the picked index the frame it is clicked; "Cancel" (always appended) and clicking outside close it. Style per reference screenshot `.superpowers/sdd/2026-12-02-bankstander/ref-screens/choose-option.jpg`: near-black fill, 1px dark-tan border, header "Choose Option" in tan (`label` style), verb in white, target in `GOLD_INK`.
  - `pub fn tooltip(resp: Response, title: &str, body: &str) -> Response`: dark box, title in `GOLD_INK`, body in `TEXT` (`ref-screens/tooltip.jpg`); shown on hover (desktop) and on press-and-hold when the element has no menu (Android).
  - `pub fn underline_tabs<T: PartialEq + Copy>(ui, value: &mut T, options: &[(T, &str)]) -> bool`: active tab in `GOLD_INK` with a 2px `GOLD` underline (`ref-screens/menu-tabs.jpg`); used for sub-tabs (Entry/Alt swaps).
- Produces, in `ui::sync`:
  - `fn rel_to(base: &Path, p: &Path) -> String`: `p` relative to `base` with `/` separators. If `p` is not under `base`, `p` is returned unchanged.
  - Result lines read `<profile> <file> -> <relative target>`.

- [ ] **Step 1: Write the failing tests** (the `#[cfg(test)]` blocks in `widgets.rs`, `theme.rs` and `sync.rs`)

```rust
#[test] fn apply_sets_palette() { /* after theme::apply(&ctx): ctx.style().visuals.panel_fill == PANEL, window_fill == PANEL, extreme_bg_color == INSET */ }
#[test] fn install_fonts_without_rs_uses_fallbacks() { /* install_fonts(&ctx, &RsFonts::default()); ctx.fonts: families "title","label","body","small" all exist; "label" chain starts with "pixelify" */ }
#[test] fn install_fonts_with_rs_puts_rs_first() { /* RsFonts{bold12: Some(<any valid TTF bytes, e.g. Pixelify itself>) ..}; "label" chain starts with "rs_bold12", then "pixelify" */ }
#[test] fn segmented_click_changes_value() { /* headless egui frame: click the 2nd segment → value == options[1].0, returns true; clicking the active one → false */ }
#[test] fn choose_option_secondary_click_opens_and_picks() { /* headless: secondary-click a button → menu open with entries + "Cancel"; click entry 1 → Some(1) and menu closed; click Cancel → None and closed */ }
#[test] fn choose_option_long_press_opens_on_touch() { /* touch press held 600 ms without moving → menu open */ }
#[test] fn underline_tabs_click_changes_value() { /* as segmented */ }
#[test] fn slot_and_chip_meet_min_touch() { /* item_slot(size 10.0) and chip("x") responses have rect height >= min_touch() */ }
#[test] fn rel_to_strips_sync_dir() { /* rel_to("/storage/emulated/0/Documents/bankstander", ".../bankstander/osrs_backups/u10/entryswaps_u10_20261202_224505.dat") == "osrs_backups/u10/entryswaps_u10_20261202_224505.dat"; a path outside → unchanged */ }
#[test] fn pull_line_names_profile_and_target() { /* the pull report line for u10 entryswaps reads "u10 entryswaps.dat -> current/entryswaps_u10.dat" */ }
```

- [ ] **Step 2: Run them and confirm they fail.** `cargo test -p bankstander`
- [ ] **Step 3: Implement the code.**
  - Write `theme.rs` (palette, `install_fonts`, `apply`) and embed Pixelify with `include_bytes!`.
  - Write `widgets.rs`.
  - Call `install_fonts(ctx, &RsFonts::default())` at start-up. Task 10c swaps in the real fonts.
- [ ] **Step 4: Run them and confirm they pass,** then run `cargo test --workspace` and `cargo clippy -p bankstander --all-targets`.
- [ ] **Step 5: Restyle the app.**
  - **Screen tabs:** use `segmented`.
  - **Sync screen:** sections become `panel` and `collapsible`. Pull/Push buttons and Save become `button` and `primary_button`. Confirmations use `confirm`. Result lines use the new format and show backup paths with `rel_to(sync_dir)`.
  - **Swaps view:** long-press / right-click on a line → `choose_option` with Edit, Add option, Toggle deprioritise (per chip), Delete line; sub-tabs → `underline_tabs`; chips get a `tooltip` ("Left-click" / "Deprioritised").
  - **Swaps view:** options become `chip` (LeftClick for the first option, Deprioritised for `-` options). The sub-tabs become `segmented`. "+ swap" and "Sort A–Z" go in an `action_bar`.
  - **Header:** the item counter stays on one line at 400 dp width, by shortening it to e.g. "16 265 items" or by moving it.
- [ ] **Step 6: Check by hand on desktop.**
  - Run the app and capture its window **without injecting input**: no mouse or keyboard driving.
  - Save the screenshots to `.superpowers/sdd/2026-12-02-bankstander/task-10b-sync.png` and `task-10b-swaps.png` (plus one with the Choose Option menu open, opened by calling the menu state directly, not by injected input).
  - Build the APK (README "Build (per shell)") for the user's phone check.
- [ ] **Step 7: Commit:** `git commit -m "Add scim-style theme, shared widgets and fallback fonts"`

---

### Task 10c: RuneScape fonts from OpenRS2 (`osrs-fonts`)

**Spec:** the theme addendum, "Fonts". Format reference with sources: `docs/superpowers/specs/references/osrs-font-research.md` §4. Where a value is quoted here, use it verbatim.

**Files:**
- Create: `crates/osrs-fonts/` with these modules:
  - `src/lib.rs`
  - `src/container.rs`
  - `src/reftable.rs`
  - `src/sprite.rs`
  - `src/ttf.rs`: port of Scim.GG `scripts/assets/bitmapFont.ts`, MIT. Keep its copyright and licence header in the file.
  - `src/fetch.rs`
- Modify: the workspace `Cargo.toml`; `bankstander` (load at start-up and a "Refresh fonts" button on the Sync screen, next to "Refresh item list").

**Interfaces:**
- Consumes: `theme::RsFonts`, `theme::install_fonts` (Task 10b). Reuse the `ureq` agent settings used by `osrs-items`: timeouts and User-Agent `bankstander`.
- Produces:
  - `pub enum Face { Plain11, Plain12, Bold12, Quill8 }`, with:
    - `fn name(self) -> &'static str`, giving `p11_full`, `p12_full`, `b12_full`, `q8_full`
    - `fn file_stem(self) -> &'static str`, giving `RuneScape-Plain-11` etc.
    - `const ALL: [Face; 4]`
  - `pub fn djb2(name: &str) -> i32`, the Java-int form `h = c + ((h << 5) - h)`.
  - `pub fn decode_container(b: &[u8]) -> Result<Vec<u8>, FontError>`:
    - Layout: `type u8, clen i32`, then for types 1 and 2 `ulen i32`, then `clen` bytes.
    - Type 0 is none, 1 is bzip2 and 2 is gzip.
    - bzip2 data has no header: prepend `BZh1` before decoding.
    - Check that the decoded length equals `ulen`.
  - `pub fn find_group(reftable: &[u8], name_hash: i32) -> Result<Option<u32>, FontError>`:
    - Header: protocol 5–7; a revision `i32` if protocol ≥ 6; flags; a count (u16, or a bigSmart for protocol 7).
    - Then group-id deltas, then name hashes when `flags & 1` is set.
    - Return an error for an unknown protocol.
  - `pub struct Glyph { pub offset_x: i32, pub offset_y: i32, pub width: u32, pub height: u32, pub lit: Vec<bool> }`
  - `pub fn decode_sprites(b: &[u8]) -> Result<Vec<Glyph>, FontError>`: footer-based sprite group (see research §4). Bit 0 of the per-frame flags means column-major. Index 0 is transparent.
  - `pub struct Metrics { pub advances: [u8; 256], pub ascent: u8 }` and `pub fn parse_metrics(b: &[u8]) -> Result<Metrics, FontError>`: exactly 257 bytes.
  - `pub fn build_ttf(face: Face, glyphs: &[Glyph], m: &Metrics) -> Result<Vec<u8>, FontError>`:
    - Requires exactly 256 glyphs.
    - cmap maps cp1252 code points (byte `b` → its Unicode character).
    - Each lit pixel run becomes square on-curve contours.
    - Glyph placement: `left = offset_x`, `top = ascent - offset_y`.
  - `pub fn latest_cache_id(caches_json: &str) -> Result<u32, FontError>`: the newest entry by `timestamp` with `game == "oldschool"` and `environment == "live"`.
  - `pub fn fetch_fonts() -> Result<Vec<(Face, Vec<u8>)>, FontError>`. It fetches:
    - `https://archive.openrs2.org/caches.json`
    - `.../caches/runescape/{id}/archives/255/groups/8.dat` and `.../13.dat`
    - for each face, `.../archives/8/groups/{g}.dat` and `.../archives/13/groups/{g}.dat`
    - Then it builds all four faces. If any face fails, the whole call returns `Err`.
  - `pub fn save_fonts(dir: &Path, fonts: &[(Face, Vec<u8>)]) -> io::Result<()>`: atomic (temp file + rename), one `<file_stem>.ttf` per face.
  - `pub fn load_fonts(dir: &Path) -> Vec<(Face, Vec<u8>)>`: faces whose file is missing or fails to parse are left out. The editor maps the result into `RsFonts`.

**No Jagex data in the repo:** test fixtures are synthesised inside the tests, by encoding a tiny sprite group, metrics and containers in test helpers. Never commit downloaded groups or generated TTFs. The live test is `#[ignore]`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test] fn djb2_known_values() { assert_eq!(djb2("p11_full"), -342013218); assert_eq!(djb2("p12_full"), -313384067);
    assert_eq!(djb2("b12_full"), 1057075019); assert_eq!(djb2("q8_full"), -1097177625); }
#[test] fn container_none_gzip_bzip2_roundtrip() { /* encode b"hello" as type 0, 2 (flate2), 1 (bzip2 with the "BZh1" header stripped) → decode == b"hello"; a wrong ulen → Err */ }
#[test] fn find_group_by_name_protocol_6_and_7() { /* synthetic ref tables (flags 1, groups [3, 494, 495], hashes [1, djb2("p11_full"), djb2("p12_full")]) → Some(494) / Some(495); unknown hash → None; protocol 4 → Err */ }
#[test] fn decode_sprites_row_and_column_major() { /* synthetic 2-frame group: frame 0 row-major 2x1 [1,0], frame 1 column-major 1x2 [0,1] with offsets (1,2),(0,3) → lit and offsets as encoded */ }
#[test] fn parse_metrics_requires_257_bytes() { /* 257 bytes → advances[65] and ascent as given; 256 bytes → Err */ }
#[test] fn build_ttf_parses_and_maps_cp1252() { /* 256 synthetic glyphs ('A' = 0x41 has a 2x2 block, advance 7) → ttf_parser::Face::parse ok; glyph_index('A') some; advance of 'A' == 7 * units-per-pixel; glyph_index('€') (cp1252 0x80) some; 255 glyphs → Err */ }
#[test] fn latest_cache_id_picks_newest_oldschool_live() { /* JSON with an older oldschool/live, a newer runescape entry, a newest oldschool/beta → id of the oldschool/live one */ }
#[test] fn failed_refresh_keeps_existing_fonts() { /* save_fonts(dir, good); simulate a failed fetch (Err) handled by the editor's refresh fn → files in dir are byte-identical to before */ }
#[test] #[ignore] fn live_openrs2_builds_four_fonts() { /* fetch_fonts() → 4 faces, each parses with ttf_parser */ }
```

Add `ttf-parser` as a dev-dependency. The `failed_refresh` test lives in `bankstander`, next to the refresh function.

- [ ] **Step 2: Run them and confirm they fail.** `cargo test -p osrs-fonts`
- [ ] **Step 3: Implement the modules.** Port `bitmapFont.ts` closely: tables, checksums and `checkSumAdjustment`. Its glyph-to-TTF logic is MIT; keep the notice.
- [ ] **Step 4: Run them and confirm they pass.** Then run `cargo test -p osrs-fonts -- --ignored` once, with network, and record the output in the report.
- [ ] **Step 5: Wire the editor.**
  - **Start-up:** `load_fonts(app_data/fonts)` → `RsFonts` → `install_fonts`.
  - **Sync screen:** a "Refresh fonts" button runs `fetch_fonts` on the background job thread, then calls `save_fonts` and re-runs `install_fonts`.
  - **Failure:** a failed refresh shows the error in Results and keeps the current fonts.
  - **Crisp text:** set font sizes to whole multiples of each face's pixel height at the current `pixels_per_point`.
  - On Android, `app_data` is the directory where the item-list cache already lives.
- [ ] **Step 6: Check by hand on desktop.** Refresh the fonts with network access, restart, and capture a window screenshot without input injection to `task-10c-fonts.png`. Build the APK for the user's phone check.
- [ ] **Step 7: Commit:** `git commit -m "Build RuneScape fonts from OpenRS2 at run time"`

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

### Task 12b: Menu options from the game cache (`osrs-menus`)

**Spec:** theme addendum, "Addendum 2: swap editing redesign and full menu options".

**Files:**
- Create: `crates/osrs-menus/` with these modules:
  - `src/lib.rs`: `MenuIndex`, save/load, the freshness check.
  - `src/itemdef.rs`: item definition decode.
  - `src/npcdef.rs`: NPC definition decode.
  - `src/archive.rs`: split a multi-file JS5 group into files.
- Reuse `osrs-fonts`'s container decode, reftable parsing and OpenRS2 fetch. Move them into a small shared module, or make `osrs-fonts` export them. Do not copy them.
- Modify: `bankstander` (start-up check, "Refresh menus" button, fallback wiring).

**Interfaces:**
- **Consumes:** from `osrs-fonts` (Task 10c), `decode_container`, `latest_cache_id` and the HTTP agent settings (User-Agent `bankstander`, timeouts, body cap).
- **Produces:**
  - `pub struct MenuIndex { pub cache_id: u32, pub build: Option<u32>, items: BTreeMap<String, ItemMenus>, npcs: BTreeMap<String, Vec<String>> }`
  - `pub struct ItemMenus { pub inventory: Vec<String>, pub worn: Vec<String>, pub ground: Vec<String> }`. Each list is in game order, with null and `"hidden"` entries removed and duplicate names merged.
  - `fn item(&self, name: &str) -> Option<&ItemMenus>` and `fn npc(&self, name: &str) -> Option<&[String]>`. Both look names up case-insensitively, as the swap file does.
  - `pub fn split_group(data: &[u8], file_count: usize) -> Result<Vec<Vec<u8>>, MenuError>`: the JS5 multi-file group trailer (chunk count byte at the end, then delta-encoded chunk sizes). Follow RuneLite `ArchiveFiles.loadContents` and cite it. File ids come from the reftable.
  - `pub fn decode_item(id: u32, b: &[u8]) -> Result<ItemDef, MenuError>`: opcode loop per RuneLite `ItemLoader` (cite it). It must decode every opcode, so that unknown ones don't desync the stream. It keeps the name (op 2), ground options (30–34), inventory options (35–39) and the params map (op 249); worn options are params 451–458.
  - `pub fn decode_npc(id: u32, b: &[u8]) -> Result<NpcDef, MenuError>`: per RuneLite `NpcLoader`. It keeps the name and options 30–34.
  - An unknown opcode is an `Err` for that one definition. The entry is skipped and counted, and the whole build fails only if more than 1% of entries fail.
  - `pub fn fetch_index() -> Result<MenuIndex, MenuError>`. It fetches:
    - archive 255 group 2 (reftable for index 2)
    - archive 2 group 10 (items) and group 9 (NPCs)
    - then splits, decodes and builds the index
  - Notes (OSRS data):
    - Items with noted or placeholder templates have no own options; skip them.
    - Inventory option 4 defaults to "Drop" when null, per the client.
    - Bounds are as in Task 10c: container cap 16 MiB, and file counts are bounded by the reftable.
  - `pub fn save_index(dir, &MenuIndex)` writes atomically (temp file + rename) in a compact format (bincode or serde_json). `pub fn load_index(dir) -> Option<MenuIndex>` returns `None` on a missing or corrupt file.
  - `pub fn newer_build_available(saved: &MenuIndex, caches_json: &str) -> bool`.
  - Editor-side:
    - `fn options_for(index: Option<&MenuIndex>, swaps: &SwapFile, name: &str, kind: OptionsKind) -> Vec<String>`
    - `enum OptionsKind { Any, BankWithdraw, BankDeposit }`
    - It returns the spec's option sets: for an item, the inventory options followed by the worn options; for an NPC, its options; for bank lines, the fixed withdraw/deposit sets plus the item's inventory options (deposit only) plus custom `Withdraw-N` from the file.
    - It always merges in the options already present in the swap file for that name, then de-duplicates.
    - With no index, it gives the swap-file options plus the bank defaults.

**No Jagex data in the repo:** tests synthesise item and NPC definitions and multi-file groups with test encoders. The live test is `#[ignore]` and asserts that `Ardougne cloak 3` offers `Monastery Teleport` and `Farm Teleport`, and that `Banker` offers `Talk-to`, `Bank` and `Collect`.

- [ ] **Step 1: Write the failing tests:**
  - `split_group_two_chunks`
  - `decode_item_names_and_options` (inventory ops, op 4 default "Drop", params 451+ worn)
  - `decode_item_skips_all_known_opcodes` (a definition using many opcodes, ending at 0)
  - `decode_npc_options`
  - `unknown_opcode_fails_that_entry_only`
  - `index_lookup_case_insensitive`
  - `save_load_roundtrip_and_corrupt_is_none`
  - `newer_build_detected`
  - `options_for_bank_withdraw_and_deposit`
  - `options_for_falls_back_without_index`
  - `#[ignore] live_index_has_cloak_and_banker`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run the ignored live test once and record its output.
- [ ] **Step 5: Wire the editor.**
  - On start-up: load the index, then run the background freshness check through the job mechanism, with `catch_unwind` as in Task 10c.
  - The "Refresh menus" button goes on the Sync screen.
  - A failed refresh keeps the existing index and reports the error in Results.
- [ ] **Step 6: Commit:** `git commit -m "Build item and NPC menu options from the OpenRS2 cache"`

---

### Task 12c: Swap editor redesign (option list, available options, guided add)

**Spec:** theme addendum, Addendum 2.

**Files:**
- Modify: the swaps view (`ui/swaps.rs` and its `LineEditor`), and the bank swaps panel (`ui/bank/side.rs`).
- Modify: `swaps_state.rs` only if a new pure operation is needed.

**Interfaces:**
- **Consumes:** `options_for` and `OptionsKind` (Task 12b); `swaps_state` (Task 10); widgets (Task 10b).
- **Produces:** one shared option-list editor used by the swaps view and the bank swaps panel. The bank panel uses `OptionsKind::BankWithdraw` / `OptionsKind::BankDeposit`, keyed by the line's category.

**Behaviour:**
- **Edit mode rows:** one row per option: drag handle, name, deprioritise toggle, and a remove "x" inside the row. Rows are at least `min_touch()` tall. Drag to reorder.
- **Available options:** chips for `options_for(...)` minus the options already used. Tap one to append it. A "custom..." chip opens free-text entry through `text_input::field`.
- **"+ swap":** enter the name (with suggestions from ItemDb or the index), then the screen shows the full menu with the default order preselected. Confirm calls `add_short_line` with the chosen order.
- **View mode stays as it is:** chips; tap to deprioritise, drag to reorder, hold for the menu.
- **Session rule:** edits go through `apply_edit` (try on a copy, then `swaps_mut()` only when the result changed).
- **Swap-line rules:** never prune different option sets; only exact duplicates are removed.
- **Landscape (user feedback):** when the height is short, the header (Entry/Alt tabs, search, filter, hint) scrolls away with the list. The bottom action bar sits below the list and never covers rows, in view mode, edit mode and the guided add.

- [ ] **Step 1: Write the failing harness tests (egui_kittest, never OS-level input):**
  - `edit_row_remove_removes_that_option`
  - `available_options_append`
  - `add_swap_shows_full_menu_and_saves_order` (with a synthetic `MenuIndex` containing Ardougne cloak 3)
  - `bank_panel_withdraw_offers_bank_set`
  - `rows_fit_phone_width` (360 and 412 wide)
  - `landscape_list_has_room_and_bar_does_not_overlap` (915x412: in edit mode on a 7-option line, every row rect is above the action bar's top, and the list's visible height is at least half the screen)
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Take `#[ignore]` screenshots of edit mode, guided add and the bank panel at 412x915 and 915x412.
- [ ] **Step 5: Commit:** `git commit -m "Redesign swap editing around an option list with the item's full menu"`

---

### Task 12d: Herb labels on item slots (Item Identification style)

**Spec:** theme addendum, "Addendum 3: herb labels".

**Files:**
- Create: `crates/bankstander/src/herb_labels.rs`, for the name table, classification and settings.
- Modify: `ui/widgets.rs` (`item_slot` draws the label), and `ui/sync.rs` (the "Display" section).
- Modify: the app's settings persistence. Reuse the fonts data dir and an atomic write.

**Interfaces:**
- `pub enum HerbKind { Seed, Clean, Grimy }`
- `pub enum LabelLength { Short, Medium }`
- `pub struct LabelSettings { pub seeds: bool, pub herbs: bool, pub grimy: bool, pub length: LabelLength }`
  - `Default` is all on, with `Short`.
  - `fn load(dir) -> LabelSettings` and `fn save(dir, &LabelSettings) -> io::Result<()>`
- `pub fn classify(item_name: &str) -> Option<(HerbKind, usize)>`, where the `usize` is the herb's table index. It's case-insensitive.
- `pub fn label(item_name: &str, s: &LabelSettings) -> Option<(&'static str, HerbKind)>` returns `None` when the kind is switched off.
- `item_slot` gets the label from the app's current `LabelSettings`. Store it in egui memory/context data, or pass it in; avoid threading a new parameter through every call site if a context-stored value is cleaner.

- [ ] **Step 1: Write the failing tests:**
  - `classify_seed_clean_grimy` covers "Ranarr seed", "Ranarr weed", "Grimy ranarr weed", "Guam leaf", "Dwarf weed seed", "Torstol" and "Grimy torstol".
  - `classify_ignores_others` covers "Ranarr potion (unf)" → None (potions aren't in scope), "Bird nest" → None, and "Seed box" → None.
  - `label_respects_switches_and_length` checks "R" for Short, "Ranarr" for Medium, and None when `herbs` is off.
  - `settings_roundtrip_and_corrupt_is_default`.
  - The harness test `bank_grid_shows_herb_label` uses a synthetic tag holding a Ranarr seed id and an ItemDb that names it. It asserts the label text is present, and absent after the switch is turned off.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.** Copy the short/medium strings from RuneLite's `ItemIdentification.java` source (fetch it), not from memory, and credit it as the spec says.
- [ ] **Step 4: Run them and confirm they pass.** Take an `#[ignore]` screenshot of a bank tag with seeds, clean herbs and grimy herbs at 412x915. The layout test must still pass with the Display section added.
- [ ] **Step 5: Commit:** `git commit -m "Label herbs, grimy herbs and herb seeds on item slots"`

---

### Task 12e: Object menus, bank options only on bank lines, sorted by default, build label

**Spec:** theme addendum, "Addendum 4".

**Files:**
- Modify: `osrs-menus` (loc decoding, index format), and `swaps_state.rs` (`options_for`).
- Modify: the swaps view, the action bar, and session load/save ordering.
- Modify: `ui/sync.rs` (build label), and `build.rs` or an env var for the git hash.

**Interfaces:**
- `pub fn decode_object(id: u32, b: &[u8]) -> Result<ObjectDef, MenuError>`, following RuneLite `ObjectLoader` (cite it). It decodes every opcode and keeps the name and actions 30–34.
- `MenuIndex::object(&self, name) -> Option<&[String]>`, with the format version bumped.
- `options_for`: `Any` = item, NPC and object options. The bank sets go only to `BankWithdraw`/`BankDeposit`. The `BANK_DEFAULTS` fallback under `Any` is removed.
- `pub fn sort_lines(f: &mut SwapFile)`: a stable, case-insensitive sort by trimmed name. It's applied at load (the result becomes the baseline) and before encoding on save.

- [ ] **Step 1: Write the failing tests:**
  - `decode_object_actions`
  - `index_object_lookup` (synthetic)
  - `options_for_npc_has_no_bank_options`
  - `options_for_unknown_name_has_no_bank_defaults`
  - `options_for_object_from_index`
  - `sort_is_stable_for_same_name`
  - `load_sorted_is_not_dirty`
  - `added_line_lands_sorted`
  - `no_sort_button`
  - `sync_shows_build_label`
  - Extend the `#[ignore]` live test: "Bank booth" offers "Bank", and "Spirit tree" offers "Travel".
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Also run the live test once. The layout test must keep passing.
- [ ] **Step 5: Commit:** `git commit -m "Add object menus, keep bank options to bank lines, sort swaps by default, show build"`

---

### Task 12f: Shop buy/sell menus and profile labels

**Spec:** theme addendum, "Addendum 5".

**Files:**
- Modify: `osrs-formats` (the category check, tightened), and `swaps_state.rs` (`OptionsKind`, `options_for`, `default_menu`, `of_line`).
- Modify: the swaps view (the filter tab and the guided add kind choice).
- Modify: `osrs-formats` prefs (a string accessor for key `0x0234`).
- Modify: `ui/sync.rs` and the Results/report labels (profile labels and the shared-profile note).

**Interfaces:**
- `OptionsKind` gains `ShopBuy` and `ShopSell`.
- The `Category` filter gains `Shop`, which matches `Buy <n>` / `Sell <n>` / `Buy X` / `Sell X`.
- `Withdraw`/`Deposit` match only real bank amounts (number, X, All, All-but-1), the same rule as `of_line`.
- `pub fn profile_name(p: &Prefs) -> Option<String>` returns key `0x0234` as a string: trimmed, with empty giving `None`.
- `pub fn profile_label(profile: &str, name: Option<&str>) -> String` gives "u0 · Name", or "u0" with no name.

- [ ] **Step 1: Write the failing tests:**
  - `shop_line_kinds`: "Battlestaff,Buy 50,Buy 1,Buy 5,Buy 10,Value" is ShopBuy, and "Battlestaff,Sell 1,Value" is ShopSell.
  - `bank_line_not_offered_shop_options`
  - `shop_line_not_offered_bank_options`
  - `item_line_offered_neither`
  - `category_bank_booth_deposit_box_is_not_deposit`
  - `shop_filter_tab_lists_shop_lines`
  - `guided_add_buy_preselects_shop_menu`
  - `profile_name_from_prefs`: the u0 fixture gives "Test Main", and a missing key gives None.
  - `profile_label_fallback`
  - `sync_shows_profile_labels_and_note`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** The layout test must keep passing at all three sizes, with long names.
- [ ] **Step 5: Commit:** `git commit -m "Add shop buy/sell swap kinds and label profiles with their account name"`

---

### Task 12g: Accounts in osrs-sync (discovery, names, pull/push per account)

**Spec:** `docs/superpowers/specs/2026-12-03-bankstander-accounts-design.md` (approved).

**Files:**
- Modify: `crates/osrs-sync/src/{layout,fs,rootfs,ops,backup}.rs`, plus a new `accounts.rs`.
- Modify: `osrs-formats` prefs (the string accessor for key `0x0234`).
- Modify: the bankstander call sites, only enough to compile and keep today's screens working on the first discovered account per profile. The real UI comes in 12h.

**Interfaces:**
- `Layout` holds users roots instead of account dirs:
  - `u0_users` = `/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users`
  - `u10_users` = `/data/user/10/…/users`
  - `pc_users` = `%LOCALAPPDATA%\Jagex\Old School Runescape\users`
- `pub enum Place { U0, U10, Pc }`, which replaces `Profile` for game sides. `pub struct AccountId { pub place: Place, pub id: String }`.
  - `fn key(&self) -> String` returns `"u0-5555555555555555555"`.
  - `fn base(&self, l: &Layout) -> Option<PathBuf>`.
- `Fs::list_dir(&self, p: &Path) -> io::Result<Vec<String>>` returns names only. Implement it for LocalFs, MemFs and RootFs. RootFs runs it via `su` with `ls -1A`, quoted with `sh_quote`. Names containing `/` or newlines are rejected, and anything that isn't a decimal id is skipped.
- `pub fn discover(fs, l) -> Vec<AccountId>` returns the folders that hold at least one of the three files, sorted by place and then id.
- `pub fn account_name(prefs_bytes: &[u8]) -> Option<String>` reads key `0x0234` (trimmed, non-empty). `pub fn display_names(accts: &[(AccountId, Option<String>)]) -> Vec<String>`:
  - "Name · u0"
  - "… 5555 · u0" when there's no name
  - the last 4 digits are added when the same name belongs to different ids
- Working copies:
  - `current_dir_for(a) = sync_dir/current/<key>/`, with files named as in the game (`entryswaps.dat` …).
  - `backup_dir_for(a) = sync_dir/osrs_backups/<key>/`.
- `pull(fs, l, now) -> Report` pulls every discovered phone account (U0/U10) to its own current dir, with a backup of the old copy. `pull_pc` does the same for PC accounts.
- `push(fs, l, from: &AccountId, to: &[AccountId], now) -> Result<Report, Refused>`:
  - It's refused while the game runs.
  - Each target must be in `discover()`; otherwise `Refused::UnknownAccount`, and nothing is written.
  - `from == to` means "each to itself".
  - Backups are written per target.
  - The PC variants keep their existing guard (`NoPcClient`).
- `save_profile`/`SaveTarget` take an `AccountId` (game) or a current dir.
- Report lines name accounts by key; the UI maps keys to display names. `Subject::Copied` ends carry `AccountId`.

- [ ] **Step 1: Write the failing tests** (MemFs with u0 accounts A=fixture id and B, u10 account C=fixture id, and PC A):
  - `discover_finds_all_with_files` (an empty folder or a non-numeric name is skipped)
  - `account_name_from_prefs_fixture` (u0 fixture → "Test Main")
  - `display_names_fallbacks_and_duplicates`
  - `pull_copies_every_account`
  - `push_to_ticked_targets_only`
  - `push_refuses_undiscovered_target`
  - `push_refused_while_game_runs`
  - `each_to_itself`
  - `rootfs_list_dir_script_quotes_path`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace`; the existing editor tests must still pass, with minimal call-site changes.
- [ ] **Step 5: Commit:** `git commit -m "Discover Jagex accounts and sync per account"`

---

### Task 12h: Accounts in the editor (open, pull/push dialog, labels)

**Spec:** the accounts design (approved).

**Files:**
- Modify: `ui/sync.rs`, `session.rs` (it opens an `AccountId` game folder or its current dir), `app.rs` (it discovers accounts and reads their names in a background job), and the report wording.

**Behaviour:**
- **Open for editing:** a list of every account, showing the game folder and the `current/` copy, with display names. The names are read from each account's `preferences2.dat` and cached until the next refresh.
- **Pull:** one button that pulls all accounts.
- **Push:** a dialog with:
  - the source account (`current/` copy)
  - target checkboxes for every discovered account (phone accounts; PC accounts on Windows)
  - two presets: "Each to itself" and "This account to all"
  - a confirm screen listing each target and file
- **Labels:**
  - The status table and Results lines use display names ("Test Main · u0: entryswaps.dat -> current/").
  - A one-line muted note says the settings are per Jagex account.
- **Layout:** everything fits 360 px. The layout test gets 4 accounts and long names at all three sizes.

- [ ] **Step 1: Write the failing harness tests:**
  - `open_list_shows_all_accounts_by_name`
  - `push_dialog_targets_and_presets`
  - `push_confirm_lists_targets`
  - `results_use_display_names`
  - `names_load_in_background_and_refresh`
  - layout with 4 accounts
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Edit and sync any Jagex account from the editor"`

---

### Task 12i: Keep each account's own name when pushing preferences2.dat

**Spec:** accounts design, "Addendum: keep each account's own name on push".

**Files:**
- Modify: `osrs-formats/src/prefs.rs` (a raw string set/get that keeps the exact bytes).
- Modify: `osrs-sync/src/{accounts,ops}.rs` (`push`, `push_pc`).
- Modify: `bankstander/src/ui/sync.rs` (remove the name note).

**Interfaces:**
- `pub fn with_name_of(src: &[u8], target_prefs: Option<&[u8]>) -> Result<Vec<u8>, FormatError>` in osrs-sync accounts. It returns `src` with key `0x0234` set to the target's raw value, or to empty when the target has no file or no key.
- It must round-trip: `with_name_of(x, Some(x)) == x`, byte for byte.

- [ ] **Step 1: Write the failing tests:**
  - `with_name_of_keeps_target_name_bytes`, using the u0 and u10 fixtures. The result's name is "Test Alt" when the target is u10, and every other record equals the source.
  - `with_name_of_same_is_identity`
  - `with_name_of_no_target_is_empty_name`
  - `push_to_other_account_keeps_target_name` (MemFs)
  - `push_each_to_itself_unchanged`
  - `unparseable_source_prefs_fails_that_file_only`
  - `confirm_has_no_name_note`
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace` and build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Keep each account's own name when pushing preferences"`

---

### Task 12j: Sync text wraps, Discard button, Edit on its own row

**Source:** user feedback on APK v17 (2026-12-03), from screenshots.
- On the Sync screen, the open file's status text ("not understood, can't be edited (file tru…") and the per-account note run past the right edge. The whole panel gets wider than the screen.
- "If I got changes I'd like a discard button too."
- "The edit button on swaps... I'd prefer it comes on the next row instead of being appended to the list of option swaps."

**Files:**
- Modify: `ui/sync.rs` (status rows, note, Save row).
- Modify: `session.rs` (`discard`).
- Modify: `ui/swaps.rs` (line view).

**Behaviour:**
- **Text wraps:** every status, error and note text on the Sync screen wraps inside the panel. That covers the file status per file, the hints, the per-account note and the Results lines. The file-name column keeps its width, and the status wraps under it if needed. Nothing may widen the panel beyond the screen.
- **Discard:**
  - **Where it shows:** next to Save. It is enabled only when there are unsaved changes.
  - **Confirming:** tapping it opens the confirm dialog "Discard unsaved changes to <label>?", which lists the changed files. The dialog has "Discard" and "Cancel".
  - **What it does:** Discard resets every changed file of the open session to its baseline, which is what was loaded. Nothing is written to disk.
  - **Afterwards:** the swaps, bank and ground views show the reverted data. Open edit modes and bank selection reset safely, the same way as after a reload.
  - `Session::discard(&mut self)` re-parses from the baseline bytes. Afterwards, nothing is dirty.
- **Edit on its own row:** in the swaps view and the bank swaps panel, a line's "Edit" button sits on its own row below the line's option chips, left-aligned. It is never wrapped in with the chips.

- [ ] **Step 1: Write the failing tests:**
  - `sync_status_text_wraps_at_360` (a long error status, measured at 360x800: no widget extends past the screen)
  - `discard_reverts_all_dirty_files_and_is_not_dirty`
  - `discard_needs_confirm`
  - `discard_disabled_when_clean`
  - `edit_button_on_its_own_row` (the Edit rect's top is below every chip's bottom on that line)
  - The layout test still passes at all 3 sizes.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Wrap Sync text, add Discard, put Edit on its own row"`

---

### Task 12k: preferences2 tail as sections; first ground item and first tag on a fresh account

**Source:** the user's alt account (a fresh account on u0). Its `preferences2.dat` showed as "not understood (file truncated)". The user shared the file locally; it must not be committed.

**What the file showed:**
- **Records:** version 5, count 411. The records parse fine.
- **Tail:** the tail is only `00 00`. Main accounts have `00 01 00 03`, then a u16 count, then that many NUL-terminated names.
- **Reading:** the tail is `u16 section_count`, then that many sections of the form `u16 kind, u16 n, n × string`. Kind 3 is the hidden ground items. A fresh account has 0 sections.
- **No tags:** the file has no bank-tag records (keys `0x057a`–`0x057f` and the layouts at `0x05a2`–`0x05b3` are absent).

**Files:**
- Modify: `osrs-formats/src/prefs.rs` (the tail model), the tag read/write in osrs-formats, and `bank_state.rs` if needed.

**Interfaces:**
- `Prefs` keeps the tail as `Vec<TailSection>`, where `TailSection { kind: u16, names: Vec<String> }`.
- `hidden_ground_items()` / `hidden_ground_items_mut()` read the kind-3 section. The mut accessor creates the kind-3 section on first use, and a file that is never changed keeps the 0 sections it had.
- Encoding round-trips byte for byte for both layouts.
- An unknown section kind still parses with the same layout, and is kept and written back unchanged.
- `read_tags` on a file without tag records returns 0 tags.
- `write_tags` with 1 or more tags on such a file inserts the needed records with the same keys, types and layout as a real file. Copy the record shapes from the u0 fixture: name strings at `0x057a+i`, and the three arrays per tag at `0x05a2+3i..`. They are inserted in ascending key order if the parser keeps records sorted; otherwise they are appended in the same relative order as the fixture. Document what the fixture shows.

- [ ] **Step 1: Write the failing tests** (synthetic bytes: build a fixture-like file with 2 records and tail `00 00`):
  - `parses_zero_section_tail`
  - `zero_section_roundtrip_exact`
  - `existing_fixtures_still_roundtrip` (u0, u10)
  - `first_hidden_ground_item_creates_section`
  - `fresh_file_has_no_tags`
  - `first_tag_on_fresh_file_roundtrips_and_reads_back`
  - `unknown_tail_section_kept`
  - Also check once, without committing it, against the user's alt-account file (kept outside the repo): it parses and round-trips exactly. State the result in the report.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace` and build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Read the preferences2 tail as sections; first ground item and tag on a fresh account"`

---

### Task 12l: Delete a game account folder

**Spec:** the accounts design, Addendum "delete an account folder". The dialog text, the refusal cases and what is kept are binding.

**Files:**
- `osrs-sync/src/ops.rs`: `delete_account`.
- `fs.rs`/`rootfs.rs`: `remove_dir_all`.
- `ui/sync.rs`: "Delete…" per account, plus the confirm dialog with the tick.
- `ui::widgets`: a danger button, if there isn't one.
- `session.rs`/`app.rs`: close an open, clean session for that account.

**Interfaces:**
- `pub fn delete_account(fs, l, a: &AccountId) -> Result<Report, Refused>`.
  - `Refused::GameRunning`, `UnknownAccount` and `BadPath` come from osrs-sync.
  - The "unsaved changes" refusal is checked in the editor before calling.
- `Fs::remove_dir_all(&self, p)`. RootFs runs `rm -rf -- '<p>'` via su. The path is checked first to be `<users root>/<decimal id>`.

- [ ] **Step 1: Write the failing tests:**
  - `delete_removes_only_that_folder` (keeps `current/<key>/` and the backups)
  - `delete_refused_while_game_runs`
  - `delete_refused_undiscovered`
  - `delete_refused_bad_path`
  - `rootfs_remove_script_quotes_path`
  - Harness tests: `delete_needs_tick`, `delete_cancel_keeps_folder`, `delete_refused_with_unsaved_edits`, `delete_closes_clean_session_and_relists`
  - The layout test still passes at all 3 sizes.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Delete a game account folder from the Sync screen"`

---

### Task 12m: Item sprites in hidden ground items and swaps; Delete on its own row

**Source:** user feedback on build 34356a3 (2026-12-03), from screenshots of Ground items and Sync. The user asked: "In the hidden items and menu swaps could it show the items inventory sprite. As for the delete option, put it on a new row instead of appended at the end of the buttons."

**Files:**
- Modify: `ui/ground.rs` and `ui/swaps.rs`, including the bank swaps panel if it lists swap lines.
- Modify: `ui/sync.rs`, the account rows.
- Modify: `ui::widgets`, if a shared "row icon" helper is needed.

**Behaviour:**
- **Sprites:**
  - **Where:** each hidden ground-item row and each swap line whose name is an item shows that item's inventory sprite, left of the name.
  - **Lookup:** use `ItemDb::id_for_name` and `Icons::texture`, the same source as the bank grid.
  - **Size:** about 32 px tall, the bank's item_slot scale, and never taller than the row's text height plus padding. Rows keep their current height or grow only slightly.
  - **No sprite:** names that are not items (NPCs, objects, wildcard patterns with `*`, unknown names) show no sprite. An empty slot of the same width keeps the names aligned.
  - **Loading:** while a sprite is loading, the empty slot shows.
  - **Matching:** case-insensitive and trimmed, as the game matches ground-item names.
  - **Nothing written:** never write anything to the files; this is display only.
  - **Offline:** with no item DB or icons offline, the screens look as today plus the empty slot, with no errors.
- **Delete row:**
  - On the Sync screen, each account's "Delete…" button sits on its own row below "Game folder" and "Copy in current/", **left-aligned**, at every width, including landscape 915 px where it must not join the button row.
  - It stays red and is spaced at least one row gap from the buttons above.

- [ ] **Step 1: Write the failing tests:**
  - `ground_row_shows_item_sprite`: the harness with an ItemDb and a preloaded icon texture; the row's image is present for "Bucket" and absent for "Gold*".
  - `swap_line_shows_item_sprite_not_for_npc`
  - `rows_aligned_without_sprite`: the name's x position is equal with and without a sprite.
  - `delete_on_own_row_left_aligned_all_sizes`: the Delete rect's top is below the bottom of both buttons, and its left equals "Game folder"'s left, at 360, 412 and 915.
  - The layout test still passes at all 3 sizes.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Build the APK.
- [ ] **Step 5: Commit:** `git commit -m "Show item sprites in ground items and swaps; Delete on its own row"`

---

### Task 12n: Stackable items show the full stack

**Source:** user, 2026-12-03: "For seed sprites I want it to always show the maximum seeds."

**What the wiki gives** (checked 2026-12-03 on the Bucket API `infobox_item`):
- **Every image, in order:** `image` lists all of an item's stack images, smallest stack first.
  - Ranarr seed: `File:Ranarr seed 1.png` … `File:Ranarr seed 5.png`.
  - Coins: `Coins 1.png` … `Coins 10000.png`.
- **Today:** `parse_page` keeps only the first image, which is the one-seed picture.

**Files:**
- Modify: `osrs-items/src/lib.rs`.
- Modify: `bankstander/src/icons.rs`.
- Modify: `bankstander/src/app.rs`, where the item cache is loaded.

**Behaviour and interfaces:**
- **Item:** `Item` gains `#[serde(default)] pub icons: Vec<String>`. It holds every image of the row, without the `File:` prefix, in wiki order. `icon_file` stays the first image, for compatibility.
- **Picking the icon:** `pub fn display_icon(&self) -> &str`.
  - **Stack pictures:** `icons` are stack pictures when there are 2 or more and every one matches `<same base> <positive integer>.<ext>` (base identical, ignoring case), e.g. `Coins 1.png` ... `Coins 10000.png`. Then it returns the one with the **largest number**, compared numerically. There is no name check.
  - **Everything else:** mixed bases, a single image, or no numeric suffix: it returns `icon_file` (the first image), as before.
  - The icon loader uses `display_icon()`.
- **Old item cache (`items.json`):**
  - **Stale:** a cache from before this change has no `icons` on any item. When none of the loaded items has non-empty `icons`, the cache counts as stale.
  - **Refetch:** the app re-fetches the list once, the same way as a missing cache. If that fetch fails, it keeps using the old cache and shows no new error.
- **Saved pictures:** the icon disk cache is keyed by the icon file name, not the item id. A changed picture is then fetched fresh, and the old `<id>.png` files are simply never read again.
  - **File name:** a safe file name built from the wiki name, e.g. `Ranarr_seed_5.png`. Bytes outside `[A-Za-z0-9._-]` become `_` or are percent-encoded, and the name is never a path.
  - **Textures in memory:** the in-memory map stays keyed by id within a run.
- **Scope:** seeds, coins, runes, arrows and other stackables (including tree seeds without "seed" in the name, such as Acorn) all show their biggest stack.

- [ ] **Step 1: Write the failing tests:**
  - `parse_page_keeps_all_images` (a synthetic Bucket JSON with 5 seed images)
  - `stack_display_icon_is_biggest_stack`: Ranarr seed 1..5 gives 5; Coins 1..10000 gives `Coins 10000.png`; an unordered list gives the max; mixed bases give the first; one image gives it; Rune arrow 1, 2, 5 gives 5.
  - `old_cache_without_icons_is_stale`
  - `icon_cache_keyed_by_file`: the `load_or_fetch` fetch callback is called again when the icon file changes for the same id, and the cache file name is safe for `../x.png`.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace`.
- [ ] **Step 5: Commit:** `git commit -m "Show stackable items as their biggest stack sprite"`

---

### Task 12o: RuneLite icons only; opened folders use game names

**Source:** the user, 2026-12-03:
- **Icons:** "Only use runelite icons." This came after a comparison. RuneLite's `https://static.runelite.net/cache/item/icon/<id>.png` gives 36×32 PNGs drawn as the game draws them, and they already show the big stack (coins 995 is a pile, Ranarr seed 5295 is 5 seeds). Stack-size ids such as 1004 return 404.

**Decisions (the controller's calls):**
- **No wiki pictures at all.**
  - The wiki item list (`osrs-items` `fetch_all`, `items.json`) stays, because the files store names and names → ids still comes from it.
  - Only the picture source changes, to RuneLite by id. There is no fallback: when RuneLite has no icon (404) or fails, the row shows the empty slot.
- **Remove the 12n code that only served wiki picture picking:**
  - `Item.icons`, `display_icon`, the stale-cache probe, and the background stale refresh with its `refresh_rx`.
  - The icon cache keyed by wiki file name.
  - Old caches that still contain an `icons` field must still load; serde ignores the unknown field.
  - Keep the guard that stops "Refresh items" from starting while a load is in flight.
- **Icon cache:**
  - New icons go in a new folder, `<cache>/item-icons/<id>.png`, so the old wiki PNGs in `<cache>/icons/` are never read.
  - The old `<cache>/icons/` folder is deleted once, in the background and best effort, with no error shown.
  - A 404 counts as "no icon" for the rest of the run (no 30 s retries). Other failures keep the existing retry.
  - Requests send User-Agent `bankstander`.
- **Remove the flat name style for opened folders:**
  - `SaveTarget::Folder.suffix` and `FileKind::copy_name`.
  - The desktop's "name style" choice when opening a folder.
  - An opened folder now always uses game names (`entryswaps.dat` …) and backs up into `osrs_backups/<folder name>/`, or as `folder_target` maps it today for `current/<key>/`.

**Files:**
- `osrs-items/src/lib.rs`: `icon_url` and `fetch_icon` by id, and remove the 12n picking.
- `bankstander/src/icons.rs`
- `bankstander/src/app.rs`
- `osrs-sync/src/{ops,fs,rootfs,layout,lib}.rs`
- `bankstander/src/ui/sync.rs`
- `bankstander/src/session.rs`
- The affected tests.

- [ ] **Step 1: Write the failing tests:**
  - `icon_url_is_runelite_by_id` (995 → `https://static.runelite.net/cache/item/icon/995.png`)
  - `icon_cache_path_is_item_icons_id`
  - `not_found_icon_not_retried`
  - `old_items_cache_with_icons_field_loads`
  - `opened_folder_uses_game_names`
  - A grep check: no `copy_name` is left in the code.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace` and build the signed APK.
- [ ] **Step 5: Commit:** `git commit -m "Use RuneLite item icons; opened folders use game names"`

---

### Task 12p: Root detection, readable ground names, duplicate bank items, styled text dialog

**Source:** user feedback on build 432dcbe (2026-12-07), from screenshots:
1. Without root, Pull said "No account folders found (log in to the game once first)". The user said: "Maybe it's handy to detect that somewhere."
2. On Ground items the names are hard to read: "Is it bold? That may be the cause."
3. In the bank item menu the user asked: "allow to duplicate an item in the bank".
4. In the add picker the error "Item 25584 is already in this tag." should go: "allow to add duplicate items. So the error text is redundant."
5. The native "Search items" text dialog is a stock Material dialog. The user asked: "Can these be styled professionally in the same way as the rest of the app? Check other places too."

**Behaviour:**
- **Root detection (Android only):**
  - **The check:** on the first discovery or Pull, osrs-sync checks once whether `su` works, by running a trivial command through the existing su wrapper. The result is cached until the user presses "Check again" or a later su command succeeds.
  - **When su is missing, refused or fails:**
    - The Sync screen shows a danger note at the top of "Open for editing": "No root access. The game keeps these files in its private app storage, so this app needs root (Magisk or KernelSU), and it must be allowed in your root manager." The note has a "Check again" button.
    - Pull and Push report "No root access" as their failure line in Results, instead of "No account folders found…".
    - "No account folders found…" remains only when root works but no account folder exists.
  - The note fits 360 px and wraps. The desktop and PC never show it.
- **Readable ground names:**
  - Hidden ground-item names use the regular body font, RuneScape Plain 12. Their colour stays the same, or becomes the primary text colour if it is darker today.
  - Apply the same font to the item-name rows of the add picker results and the swaps list names, so lists read the same. The bank tag title and section headings keep their bold font.
  - Check: no list row of names uses the Bold 12 face.
- **Duplicate bank items:**
  - `BankState::add_item` no longer refuses an id already in the tag, and the "already in this tag" error is removed.
  - The picker adds another copy at the first free cell, and its result row stays tappable.
  - The bank item menu gains "Duplicate <name>". It places a copy of that item in the first free cell of the open tag, and it sits between "Use as tag icon" and "Remove".
  - "Remove" removes only the tapped copy.
  - Read and write keep duplicates. Each copy is its own entry with its own position, in the same three arrays.
  - `read_tags`/`write_tags` round-trip a tag with the same id twice (test).
  - **Unverified:** whether the game shows duplicates. The user verifies this in game.
- **Styled text dialog** (`AndroidUi.showTextInput`, used by every `text_input::field` on Android, which is all text boxes):
  - **Look:** replace the stock AlertDialog look with the app's look, using the tokens in `docs/superpowers/specs/references/scim-design-tokens.md`:
    - **Panel:** background `#221c14`, a 1 px border `#3e3428`, 2 px corners, no Material rounding or elevation tint.
    - **Title:** heading colour `#e2cea3`.
    - **Field:** inset background `#0c0a06`, a 1 px border `#3e3428` that turns `#cf8a3e` when focused, text `#d3c2a3`, hint `#9c8768`, cursor and selection in accent `#cf8a3e`.
    - **Buttons:** "Cancel" uses surface `#181410`, border `#3e3428` and text `#c3a777`. "OK" is the primary button, with accent border `#cf8a3e` and text `#e0a35c`. Square buttons, the same shape as the app's.
    - **Backdrop:** dim `rgba(8,6,4,0.72)`.
  - **Fonts:** the title uses `RuneScape-Bold-12.ttf` and the field and buttons use `RuneScape-Plain-12.ttf`, loaded with `Typeface.createFromFile` from the fonts dir. Rust passes the path. If the files are missing, it falls back to the default typeface.
  - **Behaviour stays the same:** OK, Cancel, IME Done, dismiss and one result per call. The keyboard itself is the system keyboard and is not styled.
  - The dialog is sized to the screen width minus the app's side margin, and its text sizes match the app's text sizes.

**Files:**
- `osrs-sync/src/{rootfs,ops,fs}.rs`, for the root probe and the report line.
- `bankstander/src/ui/sync.rs`.
- `ui/ground.rs`, `ui/picker.rs` and `ui/swaps.rs`, for the fonts.
- `bank_state.rs`, `ui/bank/mod.rs` and `osrs-formats/src/tags.rs`, if duplicates are dropped anywhere.
- `java/dev/bankstander/app/AndroidUi.java` and `android.rs`/`text_input.rs`, to pass the font dir.

- [ ] **Step 1: Write the failing tests:**
  - `no_root_reports_no_root_not_no_accounts`. Use a RootFs probe seam, or an Fs that reports a no-root error kind.
  - `sync_shows_no_root_note_and_check_again`
  - `ground_names_use_plain_font`
  - `add_item_allows_duplicate`
  - `duplicate_menu_adds_copy`
  - `remove_removes_only_tapped_copy`
  - `tags_roundtrip_duplicate_ids`
  - `picker_has_no_duplicate_error`
  - The layout test still passes at all 3 sizes.
  - Java has no unit test. Check it by building the APK.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Run `cargo test --workspace` and build the signed APK.
- [ ] **Step 5: Commit:** `git commit -m "Detect missing root, plain list names, duplicate bank items, styled text dialog"`

---

### Task 12q: Force close the game from a "game is running" refusal

**Source:** user, 2026-12-07, with a screenshot of the refusal "Save to Test Main · u0 game: Refused: The game is running; close it first". The user asked: "Is it possible to add a button to force close it? I don't have the game open regarding my activities."

**Cause:** `RootFs::game_running` runs `pidof com.jagex.oldscape.android`. Android keeps the game's process cached, or running in the background, after the user leaves the game or swipes it from recents. So `pidof` finds it although no game window is open.

**Behaviour (Android only):**
- **Where the button shows:**
  - Every Results entry refused with `Refused::GameRunning` on the phone gets a "Force close game" button under the refusal line. That covers Save, Push, Delete and Pull if it is guarded.
  - The confirm dialogs that already warn about the game do not change.
- **The confirm dialog:**
  - Tapping the button opens a confirm titled "Force close Old School RuneScape?" with the text "This stops the game on every profile (u0 and u10), like Force stop in Android's app info. If you are still logged in, the game may lose settings it hasn't saved yet."
  - Its buttons are a danger "Force close" and "Cancel", with Cancel as the default.
- **What it does:**
  - It runs `am force-stop --user all com.jagex.oldscape.android` through the existing su wrapper, as a job off the UI thread.
  - Then it checks `game_running()` again.
- **What it reports:**
  - **Success:** "Game closed." When the game is closed afterwards, the Results line reads exactly that.
  - **Still running:** "The game is still running." When it is still found, it reports that line as a failure.
  - **Error:** if su fails, the error line.
- **No auto-retry:** the refused action is not retried automatically. The user taps Save or Push again.
- **Desktop and PC:** they never show the button; the PC refusal stays as today.
- **Interfaces:**
  - `Fs::stop_game(&self) -> io::Result<()>`. RootFs implements it with the command above. LocalFs and the PC return `Unsupported`. MemFs records the call and clears its running flag.
  - `osrs_sync::force_close_game(fs) -> Report`.
- **Layout:** the button fits 360 px.

**Files:** `osrs-sync/src/{fs,rootfs,ops,lib}.rs` and `bankstander/src/ui/sync.rs`.

- [ ] **Step 1: Write the failing tests:**
  - `force_close_stops_and_rechecks` (MemFs)
  - `force_close_reports_still_running`
  - `rootfs_stop_game_script` (asserts the exact command string)
  - `refused_game_running_shows_force_close_button` (harness, phone)
  - `force_close_needs_confirm`
  - `desktop_refusal_has_no_force_close`
  - The layout test still passes at all 3 sizes.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Build the signed APK *after* committing, so the build label shows the commit.
- [ ] **Step 5: Commit:** `git commit -m "Force close the game from a game-is-running refusal"`

---

### Task 12r: Delete covers the copy too; no deleted account in Pull/Push

**Source:** the user, 2026-12-07, with a screenshot of the Sync account list. The user said: "I was able to delete the data, however I've noticed when pulling it would also try to pull data from the deleted game folder, as well as pushing to it until I closed and reopened the app after a game folder delete. It also shows still the button for the copy in current for other alt, which I think the delete button should cover, it should cover both."

**Bug:** after "Delete…", Pull and Push still included the deleted account until the app restarted.
- `ops::pull`/`push` call `discover()` fresh, so the stale account comes from somewhere else. The candidates are:
  - a cache in RootFs (listing or `info`)
  - the editor's `Accounts` state, used for the Push target list or for Pull's labels
  - a delete that didn't really remove the folder until later
- **Find the root cause first** (systematic debugging) and write a failing test that reproduces it: discover, delete, then Pull/Push.
- After a successful delete, the account must be gone from every list and every job until the folder reappears.

**Delete covers both:**
- "Delete…" removes the account's game folder **and** its working copy `current/<key>/`, whichever of the two exist.
- An account that only has a copy left gets "Delete…" too. That is Test Alt · u0 in the screenshot.
- **Backups in `osrs_backups/<key>/` are always kept.**
- The dialog lists both paths that will be deleted and keeps the tick. Its note becomes: "The backups in osrs_backups/ are kept, so you can restore from them."
- The refusal rules from 12l still apply:
  - the game must not be running, but only when the game folder is part of the delete
  - unsaved edits block the delete
  - a clean open session is closed only after a successful delete
  - paths are validated exactly: the game folder as today, and the copy as exactly `<sync>/current/<key>` with a valid key
- The Results line reads "<name>: deleted users/<id>/ and current/<key>/" (or just the part that existed).
- **Interface:** `delete_account` returns which parts it removed.

**Files:**
- `osrs-sync/src/{ops,accounts,rootfs,fs}.rs`
- `bankstander/src/ui/sync.rs`
- the spec addendum: update section 2 for "both" and record the user's request

- [ ] **Step 1: Write the failing tests:**
  - `deleted_account_absent_from_pull_and_push_without_restart` (harness: delete, then Pull, then the Push dialog targets)
  - `delete_removes_game_folder_and_copy_keeps_backups`
  - `copy_only_account_has_delete`
  - `delete_copy_only_skips_game_running_check`
  - `delete_copy_path_validated`
  - The layout test still passes at all 3 sizes.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Commit, then build the signed APK.
- [ ] **Step 5: Commit:** `git commit -m "Delete removes the game folder and the copy; deleted accounts leave Pull and Push at once"`

---

### Task 12s: Restore from the app's backups

**Source:** the user, 2026-12-07: "Also would it be possible to restore from a backup made in the app?"

**What the backups are today:** `osrs_backups/<key>/<stem>_<YYYYMMDD_HHMMSS>.dat`, written by Pull (the old copy), Push and Save (the old game file), and copy saves (see `backup.rs`).

**Behaviour (the controller's calls):**
- **Where:** each account row on the Sync screen gets "Backups…", shown when `osrs_backups/<key>/` has at least one backup.
  - Accounts that only have backups left (no game folder, no copy) are listed too, under the same name rules, with "(backups only)".
  - Their name comes from the newest `preferences2` backup.
- **The Backups screen:**
  - A dialog/panel lists the backups newest first, grouped by timestamp. One row per timestamp shows the time ("2026-12-07 18:52:04") and the files in that group (entryswaps, entryswapsalt, preferences2) with their sizes.
  - It fits 360 px and scrolls.
- **Restore:**
  - Tapping a group opens a confirm: "Restore these files to <name>'s copy in current/?", listing the files. The copy's current files are backed up first. Buttons: "Restore" and "Cancel".
  - Restore writes the chosen backup files into `current/<key>/` under the game file names (`entryswaps.dat` …), creating the folder if needed.
  - It never writes into the game folder. To put the files in the game, the user pushes as usual.
  - The Results line reads "<name>: restored <files> from <time> to current/<key>/. Push to put them in the game."
- **Safety:**
  - Only files from `osrs_backups/<key>/` whose names parse as `<known stem>_<timestamp>.dat` are offered.
  - The copy's current files are backed up before they are overwritten.
  - It is refused while that account's copy is open with unsaved edits. A clean open copy session is reloaded afterwards.
- **Interfaces:**
  - `osrs_sync::list_backups(fs, l, a) -> Vec<BackupSet { at: NaiveDateTime, files: Vec<(FileKind, PathBuf, u64)> }>`
  - `osrs_sync::restore(fs, l, a, set, now) -> Result<Report, Refused>`
  - `accounts::backup_only_accounts(fs, l)`, or extend discovery listing with a flag.

**Files:**
- `osrs-sync/src/{backup,ops,accounts,lib}.rs`
- `bankstander/src/ui/sync.rs`
- `ui::widgets`, if a list dialog is needed

- [ ] **Step 1: Write the failing tests:**
  - `list_backups_groups_by_timestamp_newest_first` (ignores files that don't parse)
  - `restore_writes_copy_and_backs_up_old`
  - `restore_never_touches_game_folder`
  - `restore_refused_with_unsaved_copy`
  - `backups_only_account_listed`
  - `backups_dialog_lists_and_confirms` (harness)
  - The layout test still passes at all 3 sizes, with a backups list.
- [ ] **Step 2: Run them and confirm they fail.**
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run them and confirm they pass.** Commit, then build the signed APK.
- [ ] **Step 5: Commit:** `git commit -m "Restore an account's copy from the app's backups"`

---

### Task 12t: Simpler push dialog

**Source:** the user, 2026-12-07, with the spec's addendum "remove or delete an account, simpler push, live text, back button" (accounts spec). That addendum is binding for 12t–12x.

**Behaviour:** remove the "Each to itself" and "This account to all" buttons and `PushDialog::{each_to_itself,this_to_all}`. Everything else is unchanged: Copy from (radio), To these accounts (all ticked when it opens), Next and Cancel.

**Files:** `bankstander/src/ui/sync.rs`, `app_accounts_tests.rs`, `app_layout_tests.rs`

- [ ] **Step 1:** Update the tests:
  - `push_dialog_targets_and_presets` becomes `push_dialog_has_no_presets`: neither label exists, all targets are ticked when it opens, and picking a copy and unticking a target still pushes as chosen.
  - The tests that pressed the presets select via the radio and tick boxes instead.
  - The layout scenes drop the preset press.
- [ ] **Step 2:** Implement, and run `cargo test --workspace`. Expected: all pass.
- [ ] **Step 3:** Commit: `git commit -m "Push dialog: just Copy from and To these accounts"`

---

### Task 12u: Dialogs within the safe area; the Back button

**Behaviour:** see the addendum's sections "Dialogs and the system bars" and "Back button".
- The app's safe-area rect is made readable by `ui::widgets` (e.g. stored in egui `Context` data each frame). `dialog_choice` and every other modal place and size themselves within it.
- **Back:** map `Key::BrowserBack` to closing the topmost modal, popup or menu.
  - The suggested way: turn it into an Escape press at frame start, then fall back when nothing consumed it.
  - The fallback is: Sync tab, then background through a new JNI call `AndroidUi.moveToBack(Activity)` → `moveTaskToBack(true)`. The background step is a no-op off Android.
  - It is ignored while a run is in progress.
  - It must never confirm a dialog.

**Files:** `bankstander/src/{app.rs,android.rs}`, `ui/widgets.rs`, `java/dev/bankstander/app/AndroidUi.java`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - `dialog_stays_above_nav_bar`: with bottom insets of 48 pt, the Backups list with many sets has its frame fully inside the safe rect.
  - `back_closes_dialog_without_confirming`: the delete dialog is open, BrowserBack is pressed, the dialog is closed and nothing is deleted.
  - `back_goes_to_sync_tab`
  - `back_on_sync_requests_background` (via a test hook or counter)
  - `back_ignored_while_busy`
  - The layout test passes at all 3 sizes.
- [ ] **Step 2:** Run them and confirm they fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run them and confirm they pass. Commit, then build the signed APK.
- [ ] **Step 5:** Commit: `git commit -m "Dialogs stay within the system bars; Back closes, then goes to Sync"`

---

### Task 12v: Live text and quick clear

**Behaviour:** see the addendum's section "Live text and quick clear".
- **Java:** a `TextWatcher` on the dialog's `EditText` queues a live-update event for `id`, which `text_input::poll` applies to the field. Use the same queue and wire form as the final result, extended with an event kind.
  - The dialog gets `Gravity.TOP` and keeps within the system bars.
  - Add a Clear button. Cancel sends the original text back.
- **Rust:** `text_input::field` applies live events, and Cancel restores. It draws the "×" when the text isn't empty, on desktop too.
- The picker's search, swaps search and name, ground search and add, and the bank tag names all go through `text_input::field`, so they all gain both.

**Files:** `java/.../AndroidUi.java`, `bankstander/src/{text_input.rs,android.rs}`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - `decode_live_update_event` and `cancel_restores_original` (unit tests on `text_input`'s wire form and state)
  - `clear_button_empties_field` (harness, swaps search: the list shows everything again)
  - `clear_button_absent_when_empty`
  - The layout test passes at all 3 sizes with a filled search.
- [ ] **Step 2:** Run them and confirm they fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run them and confirm they pass. Commit, then build the signed APK.
- [ ] **Step 5:** Commit: `git commit -m "Text fields update as you type and clear with one tap"`

---

### Task 12w: Remove an account (reversible)

**Behaviour:** see the addendum's section "Remove (reversible)".
- **Interfaces:**
  - `osrs_sync::removed::{read(fs, l) -> BTreeSet<AccountId>, write(fs, l, &BTreeSet<AccountId>) -> io::Result<()>}`, with the file at `l.sync_dir.join("removed-accounts.txt")`
  - Pull and push filter their discovered accounts by it.
  - The editor keeps the set with the accounts and re-reads it whenever the accounts are read.

**Files:** `osrs-sync/src/{removed.rs (new),ops.rs,lib.rs}`, `bankstander/src/ui/sync.rs`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - `removed_round_trip_ignores_junk`
  - `pull_and_push_skip_removed`
  - `remove_hides_row_and_push_targets` (harness)
  - `bring_back_restores_row`
  - `remove_refused_with_unsaved_edits`
  - `removed_section_absent_when_none`
  - The layout test passes at all 3 sizes with a removed account.
- [ ] **Step 2:** Run them and confirm they fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run them and confirm they pass. Commit, then build the signed APK.
- [ ] **Step 5:** Commit: `git commit -m "Remove an account from the app, and bring it back"`

---

### Task 12x: Delete an account permanently

**Behaviour:** see the addendum's section "Delete (permanent)".
- `DeleteParts` gains `backups`, and the editor always passes every part present. Keep the struct so `osrs_sync` stays explicit.
- The backups path is validated exactly. Removing the account's line from `removed-accounts.txt` happens after the folders are gone.

**Files:** `osrs-sync/src/ops.rs`, `bankstander/src/ui/sync.rs`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - `delete_removes_backups_too`
  - `delete_rejects_wrong_backup_path`
  - `delete_drops_removed_line`
  - `backups_only_account_can_be_deleted` (harness)
  - `removed_account_can_be_deleted`
  - `delete_dialog_lists_all_three` (harness)
  - The layout test passes at all 3 sizes.
- [ ] **Step 2:** Run them and confirm they fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run them and confirm they pass. Commit, then build the signed APK.
- [ ] **Step 5:** Commit: `git commit -m "Delete removes everything for an account, backups included"`

---

### Task 12y: The add dialog; backdrops on native dialogs

**Source:** the spec addendum "search vs add; the add dialog; backdrops" (accounts spec). It is binding for 12y and 12z.

**Behaviour:**
- Build the reusable add dialog: Rust API in `text_input.rs` (or a new `add_dialog.rs` beside it), one call per frame while open:
  - It takes an id salt, a title, the current query (`&mut String`), the rows to show (`&[AddRow { label, id: Option<i32>, icon: Option<PathBuf>, ticked: bool }]`) and the hint.
  - It returns events: the query changed, row `i` tapped, closed.
  - On Android it is a native dialog in `AndroidUi.java` with the text dialog's look: an `EditText`, a `ListView` (or a `LinearLayout` in a `ScrollView`) of rows (sprite `ImageView` from the file, name, muted id, ✓), then Clear and Done.
    - Rows are pushed from Rust whenever they change, through a JNI call `setAddRows(id, String[] labels, int[] ids, String[] iconPaths, boolean[] ticked)`.
    - Taps and text come back through the existing queue, as new event kinds.
  - On desktop it is an egui modal with the same parts.
- Restore the dim behind the native text dialog, and give the add dialog the same dim, using the backdrop colour token. Taps outside close it as the spec says and never reach the app.

**Files:** `java/.../AndroidUi.java`, `bankstander/src/{text_input.rs or add_dialog.rs, android.rs}`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - Wire-form decode of the new events (row tap, close).
  - The desktop modal shows its rows, and tapping a row reports its index.
  - Clear empties the query.
  - Back closes it as Done.
  - The empty query shows the hint.
  - Each new test is seen failing first.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite. Commit, then build the signed APK.
- [ ] **Step 4:** Commit: `git commit -m "An add dialog with live results; native dialogs dim what is behind them"`

---

### Task 12z: Search vs Add on Bank, Ground items and Swaps

**Behaviour:** see the addendum.
- Each screen keeps its search, and gains "Add…", which opens the 12y dialog wired as the spec says:
  - Bank: multi-add, ✓.
  - Ground: "Hide “<text>”" first, multi-add, ✓.
  - Swaps: "Use “<text>”" first, single pick, opens New swap with the name.
- Remove the replaced fields and chips (ground "Name to hide" with Hide; the swaps new-name field and chips; the picker's field and results). Keep the picker's drag-to-grid only if it still has a home; otherwise drop it and its tests.

**Files:** `bankstander/src/ui/{picker.rs,ground.rs,swaps.rs,bank/*}`, plus tests

- [ ] **Step 1:** Write the failing tests (harness):
  - `bank_add_dialog_adds_and_ticks`
  - `ground_add_dialog_hides_item_and_wildcard`
  - `ground_add_existing_name_ticks_without_change`
  - `swaps_add_dialog_picks_name_and_opens_new_swap`
  - `search_fields_still_filter`
  - The layout test passes at all 3 sizes, with each add dialog open and results showing.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite. Commit, then build the signed APK.
- [ ] **Step 4:** Commit: `git commit -m "Add… opens a live add dialog on Bank, Ground items and Swaps"`

---

### Task 12aa: Typing in place on the phone

**Source:** the spec addendum "typing in place; add buttons; one wording" (accounts spec). It is binding for 12aa and 12ab.

**Behaviour:** see the addendum.
- `text_input::field` on Android: a tap starts inline editing.
  - Rust sends the field's rect in physical px, the text, the hint and the look to a new JNI call `AndroidUi.showInline(Activity, long id, int l, int t, int r, int b, String text, String hint, ...look)`. Each frame while editing, it calls `moveInline(id, l, t, r, b)` when the rect changes, and `hideInline(id)` when the field is no longer drawn or is off-screen.
  - Java shows a non-modal, focusable `PopupWindow` (or a view added over the content) holding a styled `EditText` at exactly that rect. Touches outside end editing and pass through to the app (not touch-modal; outside touches not consumed).
  - Live text goes through the existing queue, and the end comes back as a final result.
- The egui field draws itself as normal under the overlay, so there is no flicker at start and end. The × stays tappable: the native field leaves room for it at its right end, and the × is drawn by egui.
- Remove `showTextInput` and the native text dialog (Clear, Cancel, OK) once nothing uses it. Keep the add dialog.

**Files:** `java/.../AndroidUi.java`, `bankstander/src/{text_input.rs,android.rs}`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - The rect conversion from points to physical px within the safe area.
  - `field` requests inline start on a tap (fake native), moves on a rect change, and hides when not drawn.
  - Live and final events update the String.
  - The × works while editing.
  - The layout test passes at all 3 sizes.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite. Commit, then build the signed APK.
- [ ] **Step 4:** Commit: `git commit -m "Phone text fields are typed in place"`

---

### Task 12ab: Add buttons open the add dialog; one wording

**Behaviour:** see the addendum.
- Swaps: "+ New swap" opens the add dialog directly. A pick opens New swap with the name, and the panel's Add… button goes.
- Ground: "+ Hide items".
- Bank: "+ Add items" with the title "Add items to <tag>"; "+ New bank swap".
- Swaps search: "Search swaps".
- Audit every label against the rule, and update the tests and accessible names.

**Files:** `bankstander/src/ui/{swaps.rs,ground.rs,bank/*}`, plus tests

- [ ] **Step 1:** Write the failing tests:
  - `new_swap_opens_add_dialog_in_one_tap`
  - The labels match the table.
  - The layout test passes at all 3 sizes.
- [ ] **Step 2:** Implement.
- [ ] **Step 3:** Run the full suite. Commit, then build the signed APK.
- [ ] **Step 4:** Commit: `git commit -m "Add buttons open the add dialog; one wording for labels"`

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
