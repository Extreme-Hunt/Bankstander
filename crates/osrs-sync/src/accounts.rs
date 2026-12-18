//! Jagex accounts: finding each `users/<id>/` folder and naming it.

use std::collections::HashMap;

use crate::fs::Fs;
use crate::layout::{is_account_id, AccountId, FileKind, Layout, Place};
use crate::report::why;

/// The preferences2 key holding the account's name (e.g. "Test Main" in the test fixtures).
pub const NAME_KEY: u16 = 0x0234;

/// What [`discover`] found, and where it couldn't look.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Discovered {
    /// Every account folder that holds at least one of the three files, sorted by place
    /// and then id.
    pub accounts: Vec<AccountId>,
    /// Each place (with why) where a listing or check failed, so accounts may be missing
    /// from `accounts`: never to be read as "no accounts there". A users root that
    /// doesn't exist is not a failure (no profile there).
    pub failed: Vec<(Place, String)>,
}

/// Every account folder on every place in `l` that holds at least one of the three
/// files. Folders the game hasn't made are never listed, so nothing built from this
/// creates `users/<id>`. A root that can't be listed, or a folder where no file was seen
/// and one couldn't be checked, is reported in `failed`; a root that is not there is
/// skipped.
pub fn discover(fs: &dyn Fs, l: &Layout) -> Discovered {
    let mut found = Discovered::default();
    for place in Place::ALL {
        let Some(root) = l.users_root(place) else { continue };
        let names = match fs.list_dir(root) {
            Ok(n) => n,
            // A listing that fails on a root that isn't there is no profile; one that
            // fails on a root that is there (or can't be told) is a failed check.
            Err(e) => {
                if !matches!(fs.is_dir(root), Ok(false)) {
                    found.failed.push((place, why(&e)));
                }
                continue;
            }
        };
        // Every account folder's files, checked in one batch.
        let ids: Vec<String> = names.into_iter().filter(|n| is_account_id(n)).collect();
        let files: Vec<std::path::PathBuf> = ids.iter().flat_map(|id| FileKind::ALL.map(|k| root.join(id).join(k.file_name()))).collect();
        let mut checked = fs.stat_many(&files).into_iter();
        for id in ids {
            let mut has_file = false;
            let mut unchecked = None;
            for _ in FileKind::ALL {
                match checked.next().unwrap_or_else(|| Err(std::io::Error::other("not checked"))) {
                    Ok(Some(_)) => has_file = true,
                    Ok(None) => {}
                    Err(e) => unchecked = Some(why(&e)),
                }
            }
            if has_file {
                // Found by another file; a file whose check failed is reported by whatever
                // reads it.
                found.accounts.push(AccountId { place, id });
            } else if let Some(e) = unchecked {
                // Nothing seen, and something couldn't be checked: it may be an account.
                found.failed.push((place, format!("{id}: {e}")));
            }
        }
    }
    sort_accounts(&mut found.accounts);
    found
}

/// By place, then numerically by id; no repeats.
fn sort_accounts(v: &mut Vec<AccountId>) {
    v.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
    v.dedup();
}

/// Every account that has at least one working copy in the sync folder (in
/// `current/<key>/`), whether or not its game folder is on this machine: the desktop
/// pushes the phone accounts' copies to the PC client. Lenient: a listing or check that
/// fails leaves accounts out of this list, which only fills the account lists;
/// nothing is written or deleted from it.
pub fn accounts_with_copies(fs: &dyn Fs, l: &Layout) -> Vec<AccountId> {
    let names = fs.list_dir(&l.current_dir()).unwrap_or_default();
    let keyed: Vec<AccountId> = names.iter().filter_map(|n| AccountId::from_key(n)).collect();
    // Every copy checked in one batch.
    let files: Vec<std::path::PathBuf> = keyed.iter().flat_map(|a| FileKind::ALL.map(|k| l.current_path(a, k))).collect();
    let checked = fs.stat_many(&files);
    let n = FileKind::ALL.len();
    let mut found: Vec<AccountId> =
        keyed.into_iter().zip(checked.chunks(n)).filter(|(_, c)| c.iter().any(|c| matches!(c, Ok(Some(_))))).map(|(a, _)| a).collect();
    sort_accounts(&mut found);
    found
}

/// Every account with at least one backup in `osrs_backups/<key>/` (a folder named as a
/// set, see `backup::parse_backup_folder`), whether or not it still has a game folder or a
/// copy. Lenient like [`accounts_with_copies`]: a failed listing leaves accounts out of
/// this display list. Folders that aren't account keys (opened plain folders back up into
/// `osrs_backups/<folder name>/`) are never listed. Nothing is read but the listings' names
/// (P3-3: no stat of every backup on each refresh): one per account.
pub fn accounts_with_backups(fs: &dyn Fs, l: &Layout) -> Vec<AccountId> {
    let root = l.backups_root();
    let keys = fs.list_dir(&root).unwrap_or_default();
    let has_backup = |a: &AccountId| {
        let names = fs.list_dir(&l.backup_dir_for(a)).unwrap_or_default();
        names.iter().any(|n| crate::backup::parse_backup_folder(n).is_some())
    };
    let mut found: Vec<AccountId> = keys.iter().filter_map(|k| AccountId::from_key(k)).filter(has_backup).collect();
    sort_accounts(&mut found);
    found
}

/// The account's name from its `preferences2.dat` bytes (key `0x0234`), trimmed, with
/// the game's non-breaking spaces as plain spaces. `None` if missing or blank. A file in
/// another version is read whole, and only if it reads cleanly (see
/// `Prefs::parse_any_version`).
pub fn account_name(prefs_bytes: &[u8]) -> Option<String> {
    use osrs_formats::Prefs;
    let s = if Prefs::version_of(prefs_bytes) == Some(Prefs::VERSION) {
        Prefs::read_str(prefs_bytes, NAME_KEY)?
    } else {
        match Prefs::parse_any_version(prefs_bytes).ok()?.get(NAME_KEY)? {
            osrs_formats::Value::Str(s) => s.clone(),
            _ => return None,
        }
    };
    let s = s.replace('\u{a0}', " ");
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// `src` (a preferences2.dat) with the account name (key `0x0234`) replaced by the one
/// in `target_prefs`, mirroring the target's name record: copied byte for byte when it
/// has one, left out when it parses without one, empty when the target has no file.
/// Fails if `src` or the target can't be parsed, so a half-changed file is never
/// produced and an unreadable name is never blanked. Either may be in a version
/// bankstander doesn't know only when `ok` allows it (see `Versions::check`), and both
/// must be one version: the result keeps it.
pub fn with_name_of(src: &[u8], target_prefs: Option<&[u8]>, ok: &crate::Versions) -> Result<Vec<u8>, osrs_formats::FormatError> {
    let kind = FileKind::Preferences2;
    let usable = |b: &[u8]| ok.check(kind, b).map_err(|u| osrs_formats::FormatError::UnknownVersion { found: u.version });
    usable(src)?;
    let mut p = osrs_formats::Prefs::parse_any_version(src)?;
    match target_prefs {
        None => p.set(NAME_KEY, osrs_formats::Value::Str(String::new())),
        Some(t) => {
            usable(t)?;
            let target = osrs_formats::Prefs::parse_any_version(t)?;
            if !crate::same_version(&crate::version_of(kind, src), &crate::version_of(kind, t)) {
                return Err(osrs_formats::FormatError::UnknownVersion { found: crate::version_of(kind, t) });
            }
            match target.get(NAME_KEY) {
                Some(v) => p.set(NAME_KEY, v.clone()),
                None => {
                    p.remove(NAME_KEY);
                }
            }
        }
    }
    p.to_bytes()
}

/// How many of an account's newest preferences2 backups [`read_names`] tries for a name.
const NAME_BACKUPS: usize = 5;

/// Each account's name, read from its game folder's preferences2.dat, else from its
/// `current/` copy, else from its newest 5 preferences2 backups (`NAME_BACKUPS`), newest
/// first, the first that has a name (an account with only backups left). The backups are
/// listed once and read one by one until a name is found; a read is the check (a folder
/// so named can't be read).
pub fn read_names(fs: &dyn Fs, l: &Layout, accts: &[AccountId]) -> Vec<(AccountId, Option<String>)> {
    let kind = FileKind::Preferences2;
    let name_in = |p: &std::path::Path| fs.read(p).ok().and_then(|b| account_name(&b));
    accts
        .iter()
        .map(|a| {
            let game = a.base(l).map(|b| b.join(kind.file_name()));
            let copy = l.current_path(a, kind);
            let n = game
                .iter()
                .chain(std::iter::once(&copy))
                .find_map(|p| name_in(p))
                .or_else(|| crate::backup::newest_first(fs, &l.backup_dir_for(a), kind).iter().take(NAME_BACKUPS).find_map(|p| name_in(p)));
            (a.clone(), n)
        })
        .collect()
}

/// What people call each account, in the same order (the app adds where it is):
/// - "Test Main"; the same id elsewhere gets the same name
/// - "… 5555" when no name is known
/// - "Test Main 5555" when the same name belongs to different ids
pub fn short_names(accts: &[(AccountId, Option<String>)]) -> Vec<String> {
    // One name per id: the first one found on any place.
    let mut by_id: HashMap<&str, &str> = HashMap::new();
    for (a, n) in accts {
        if let Some(n) = n {
            by_id.entry(a.id.as_str()).or_insert(n.as_str());
        }
    }
    let mut ids_per_name: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, n) in &by_id {
        ids_per_name.entry(n).or_default().push(id);
    }
    accts
        .iter()
        .map(|(a, _)| {
            match by_id.get(a.id.as_str()) {
                None => format!("… {}", a.short_id()),
                Some(n) if ids_per_name[n].len() > 1 => format!("{n} {}", a.short_id()),
                Some(n) => n.to_string(),
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::fs::MemFs;
    use chrono::{DateTime, NaiveDate, Utc};
    use std::path::{Path, PathBuf};

    pub const SYNC: &str = "/storage/emulated/0/Documents/bankstander";
    pub const PC_USERS: &str = "/pc/Jagex/Old School Runescape/users";
    pub const B_ID: &str = "1234567890123456789";
    pub(crate) const PREFS_U0: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
    const PREFS_U10: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u10.dat");

    #[test]
    fn with_name_of_keeps_target_name_bytes() {
        let out = with_name_of(PREFS_U0, Some(PREFS_U10), &crate::Versions::default()).unwrap();
        assert_eq!(osrs_formats::Prefs::read_str(&out, NAME_KEY).as_deref(), Some("Test Alt"));
        let (mut a, mut b) = (osrs_formats::Prefs::parse(PREFS_U0).unwrap(), osrs_formats::Prefs::parse(&out).unwrap());
        a.remove(NAME_KEY);
        b.remove(NAME_KEY);
        assert_eq!(a, b);
        let back = with_name_of(PREFS_U10, Some(PREFS_U0), &crate::Versions::default()).unwrap();
        assert_eq!(osrs_formats::Prefs::read_str(&back, NAME_KEY).as_deref(), Some("Test\u{a0}Main"));
    }

    #[test]
    fn with_name_of_same_is_identity() {
        for x in [PREFS_U0, PREFS_U10] {
            assert_eq!(with_name_of(x, Some(x), &crate::Versions::default()).unwrap(), x.to_vec());
        }
    }

    #[test]
    fn with_name_of_no_target_is_empty_name() {
        let out = with_name_of(PREFS_U0, None, &crate::Versions::default()).unwrap();
        assert_eq!(osrs_formats::Prefs::read_str(&out, NAME_KEY).as_deref(), Some(""));
    }

    #[test]
    fn with_name_of_keeps_missing_name_missing() {
        let mut target = osrs_formats::Prefs::parse(PREFS_U10).unwrap();
        target.remove(NAME_KEY);
        let out = with_name_of(PREFS_U0, Some(&target.to_bytes().unwrap()), &crate::Versions::default()).unwrap();
        assert!(osrs_formats::Prefs::parse(&out).unwrap().get(NAME_KEY).is_none());
    }

    /// `b` as version 6: the same layout, another version byte.
    fn v6(b: &[u8]) -> Vec<u8> {
        let mut b = b.to_vec();
        b[0] = 6;
        b
    }

    /// The name record of `b`, read whatever its version.
    fn name_in(b: &[u8]) -> Option<osrs_formats::Value> {
        osrs_formats::Prefs::parse_any_version(b).unwrap().get(NAME_KEY).cloned()
    }

    /// Version 6 accepted (Continue).
    fn six() -> crate::Versions {
        let mut v = crate::Versions::default();
        v.insert(crate::Format::Prefs, "6");
        v
    }

    /// A file in another version takes the target's name only once that version is
    /// accepted and both read cleanly, and only into a target of that version: the result
    /// keeps it. Else nothing is made.
    #[test]
    fn with_name_of_needs_an_accepted_clean_version_on_both_sides() {
        let none = crate::Versions::default();
        let alt = Some(osrs_formats::Value::Str("Test Alt".into()));
        // Not accepted: refused, from it and into it.
        assert!(with_name_of(&v6(PREFS_U0), Some(&v6(PREFS_U10)), &none).is_err());
        assert!(with_name_of(&v6(PREFS_U0), None, &none).is_err());
        assert!(with_name_of(PREFS_U0, Some(&v6(PREFS_U10)), &none).is_err());
        // Accepted, one version: the name moves, the version stays.
        let out = with_name_of(&v6(PREFS_U0), Some(&v6(PREFS_U10)), &six()).unwrap();
        assert_eq!((out[0], name_in(&out)), (6, alt));
        assert_eq!(with_name_of(&v6(PREFS_U0), None, &six()).unwrap()[0], 6);
        // Two versions: never mixed, either way.
        assert!(with_name_of(&v6(PREFS_U0), Some(PREFS_U10), &six()).is_err());
        assert!(with_name_of(PREFS_U0, Some(&v6(PREFS_U10)), &six()).is_err());
        // Accepted but not reading cleanly: refused, on either side.
        let mut bad = v6(PREFS_U10);
        bad.extend_from_slice(&[0, 1]);
        assert!(with_name_of(&v6(PREFS_U0), Some(&bad), &six()).is_err());
        assert!(with_name_of(&bad, Some(&v6(PREFS_U10)), &six()).is_err());
    }

    /// An account's name is read from a file in another version that reads cleanly; not
    /// from one that doesn't.
    #[test]
    fn account_name_of_a_clean_unknown_version() {
        assert_eq!(account_name(&v6(PREFS_U0)).as_deref(), Some("Test Main"));
        let mut bad = v6(PREFS_U0);
        bad.push(0);
        assert_eq!(account_name(&bad), None);
    }

    #[test]
    fn with_name_of_refuses_unreadable_target() {
        assert!(with_name_of(PREFS_U0, Some(b"junk"), &crate::Versions::default()).is_err());
        assert!(with_name_of(PREFS_U0, Some(&PREFS_U10[..PREFS_U10.len() - 3]), &crate::Versions::default()).is_err());
    }

    pub fn now() -> DateTime<Utc> {
        NaiveDate::from_ymd_opt(2026, 12, 3).unwrap().and_hms_opt(10, 0, 0).unwrap().and_utc()
    }

    pub fn layout() -> Layout {
        let mut l = Layout::android_default();
        l.pc_users = Some(PathBuf::from(PC_USERS));
        l
    }

    /// u0: A (the old u0 id) and B; u10: C (the old u10 id); PC: A.
    pub fn a() -> AccountId {
        AccountId::fixture(Place::U0)
    }
    pub fn b() -> AccountId {
        AccountId::new(Place::U0, B_ID)
    }
    pub fn c() -> AccountId {
        AccountId::fixture(Place::U10)
    }
    pub fn pc_a() -> AccountId {
        AccountId::fixture(Place::Pc)
    }

    pub fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    pub fn game_file(l: &Layout, a: &AccountId, k: FileKind) -> String {
        format!("{}/{}", norm(&a.base(l).unwrap()), k.file_name())
    }

    pub fn cur_file(l: &Layout, a: &AccountId, k: FileKind) -> String {
        norm(&l.current_path(a, k))
    }

    /// Fake contents unique per tag, account and file. preferences2.dat is a real file
    /// (the u0 fixture) whose account name is the tag and the account.
    pub fn bytes(tag: &str, a: &AccountId, k: FileKind) -> Vec<u8> {
        if k == FileKind::Preferences2 {
            let mut p = osrs_formats::Prefs::parse(PREFS_U0).unwrap();
            p.set(NAME_KEY, osrs_formats::Value::Str(format!("{tag}:{}", a.key())));
            return p.to_bytes().unwrap();
        }
        format!("1\n{tag}:{}:{}\n", a.key(), k.file_name()).into_bytes()
    }

    /// The four accounts' game files, plus folders that must not count.
    pub fn seeded() -> (MemFs, Layout) {
        let fs = MemFs::new();
        let l = layout();
        for acct in [a(), b(), c(), pc_a()] {
            for k in FileKind::ALL {
                fs.put(&game_file(&l, &acct, k), &bytes("game", &acct, k));
            }
        }
        fs.mkdir(&format!("{}/555", norm(&l.u0_users)));
        fs.put(&format!("{}/notanid/entryswaps.dat", norm(&l.u0_users)), b"x");
        fs.put(&format!("{}/777/other.dat", norm(&l.u10_users)), b"x");
        (fs, l)
    }

    pub fn seed_current(fs: &MemFs, l: &Layout, tag: &str) {
        for acct in [a(), b(), c(), pc_a()] {
            for k in FileKind::ALL {
                fs.put(&cur_file(l, &acct, k), &bytes(tag, &acct, k));
            }
        }
    }

    #[test]
    fn discover_finds_all_with_files() {
        let (fs, l) = seeded();
        // A folder with just one of the three files counts.
        let d = AccountId::new(Place::U10, "42");
        fs.put(&game_file(&l, &d, FileKind::Preferences2), b"p");
        assert_eq!(discover(&fs, &l).accounts, vec![b(), a(), d, c(), pc_a()]);
        // No PC client: only the phone's.
        let mut phone = l.clone();
        phone.pc_users = None;
        assert!(!discover(&fs, &phone).accounts.iter().any(|x| x.place == Place::Pc));
        // A missing users root is skipped, not an error.
        assert_eq!(discover(&MemFs::new(), &l), Discovered::default());
    }

    #[test]
    fn discover_reports_a_root_it_could_not_list() {
        let (fs, l) = seeded();
        fs.fail_reads_under(&norm(l.users_root(Place::U10).unwrap()));
        let d = discover(&fs, &l);
        assert_eq!(d.accounts, vec![b(), a(), pc_a()], "the other roots are still found");
        assert_eq!(d.failed.len(), 1);
        assert_eq!(d.failed[0].0, Place::U10);
        // One account folder whose files can't be checked: reported, with its id.
        let (fs, l) = seeded();
        fs.fail_reads_under(&norm(&c().base(&l).unwrap()));
        let d = discover(&fs, &l);
        assert!(!d.accounts.contains(&c()));
        assert!(!d.failed.is_empty() && d.failed.iter().all(|(p, why)| *p == Place::U10 && why.starts_with(&format!("{}: ", c().id))), "{:?}", d.failed);
    }

    #[test]
    fn account_name_from_prefs_fixture() {
        assert_eq!(account_name(PREFS_U0).as_deref(), Some("Test Main"));
        assert_eq!(account_name(PREFS_U10).as_deref(), Some("Test Alt"));
        assert_eq!(account_name(b"garbage"), None);
        let (fs, l) = seeded();
        fs.put(&game_file(&l, &a(), FileKind::Preferences2), PREFS_U0);
        fs.put(&game_file(&l, &b(), FileKind::Preferences2), b"junk");
        fs.put(&game_file(&l, &c(), FileKind::Preferences2), b"junk");
        fs.put(&cur_file(&l, &c(), FileKind::Preferences2), PREFS_U10);
        let names = read_names(&fs, &l, &[a(), c(), b()]);
        assert_eq!(names[0].1.as_deref(), Some("Test Main"));
        assert_eq!(names[1].1.as_deref(), Some("Test Alt"), "falls back to the current/ copy");
        assert_eq!(names[2].1, None);
    }

    #[test]
    fn short_names_fallbacks_and_duplicates() {
        let n = |s: &str| Some(s.to_string());
        let other = AccountId::new(Place::U10, "999991111");
        let accts = vec![
            (a(), n("Test Main")),
            (b(), None),
            (c(), n("Test Alt")),
            (pc_a(), None),
            (other.clone(), n("Test Alt")),
        ];
        assert_eq!(
            short_names(&accts),
            vec!["Test Main", "… 6789", "Test Alt 2222", "Test Main", "Test Alt 1111"]
        );
    }

    #[test]
    fn accounts_with_copies_lists_folder_copies() {
        let (fs, l) = seeded();
        assert!(accounts_with_copies(&fs, &l).is_empty());
        // An old flat copy is no account's copy.
        fs.put(&format!("{SYNC}/current/entryswaps_u0.dat"), b"x");
        assert!(accounts_with_copies(&fs, &l).is_empty());
        seed_current(&fs, &l, "cur");
        // Not counted: an empty key folder, a folder that isn't a key, a stray file.
        fs.mkdir(&format!("{SYNC}/current/u10-42"));
        fs.put(&format!("{SYNC}/current/notakey/entryswaps.dat"), b"x");
        fs.put(&format!("{SYNC}/current/u0-1/other.dat"), b"x");
        assert_eq!(accounts_with_copies(&fs, &l), vec![b(), a(), c(), pc_a()]);
    }

    #[test]
    fn backups_only_account_listed() {
        let (fs, l) = seeded();
        assert!(accounts_with_backups(&fs, &l).is_empty());
        let gone = AccountId::new(Place::U0, "42");
        let bdir = |a: &AccountId| norm(&l.backup_dir_for(a));
        // Its game folder and copy are gone; only backups are left.
        let named = |n: &str| {
            let mut p = osrs_formats::Prefs::parse(PREFS_U0).unwrap();
            p.set(NAME_KEY, osrs_formats::Value::Str(n.into()));
            p.to_bytes().unwrap()
        };
        fs.put(&format!("{}/2026-12-01_10-00-00Z/preferences2.dat", bdir(&gone)), &named("Old Name"));
        fs.put(&format!("{}/2026-12-05_10-00-00Z/preferences2.dat", bdir(&gone)), &named("New Name"));
        fs.put(&format!("{}/2026-12-06_10-00-00Z/entryswaps.dat", bdir(&gone)), b"x");
        // The newest one has no name (and one is unreadable): the newest named one counts.
        fs.put(&format!("{}/2026-12-06_10-00-00Z/preferences2.dat", bdir(&gone)), &named(""));
        fs.put(&format!("{}/2026-12-07_10-00-00Z/preferences2.dat", bdir(&gone)), b"junk");
        fs.put(&format!("{}/2026-12-03_10-00-00Z/entryswaps.dat", bdir(&c())), b"x");
        // Not listed: a folder of no account, a key folder without restorable backups.
        fs.put(&format!("{SYNC}/osrs_backups/stuff/2026-12-03_10-00-00Z/entryswaps.dat"), b"x");
        fs.put(&format!("{}/entryswaps_u0_20261203_100000Z.dat", bdir(&b())), b"x");
        fs.mkdir(&bdir(&pc_a()));
        assert_eq!(accounts_with_backups(&fs, &l), vec![gone.clone(), c()]);
        // Its name comes from the newest preferences2 backup; the others' as before.
        let names = read_names(&fs, &l, &[gone.clone(), c()]);
        assert_eq!(names[0].1.as_deref(), Some("New Name"));
        assert_eq!(names[1].1, Some(format!("game:{}", c().key())));
        assert_eq!(short_names(&names)[0], "New Name");
        // No backups folder at all: none.
        assert!(accounts_with_backups(&MemFs::new(), &l).is_empty());
    }

    /// Discovery lists each users folder once and checks all of its accounts' files in one
    /// batch (on the phone one root command), and a status read of what it found asks for
    /// nothing more when the same files were just checked.
    #[test]
    fn discover_checks_each_place_in_one_batch() {
        use crate::fs::counting::Counting;
        let mem = MemFs::new();
        let l = layout();
        for (place, id) in [(Place::U0, "1"), (Place::U0, "2"), (Place::U10, "3"), (Place::U10, "4")] {
            let base = norm(&AccountId::new(place, id).base(&l).unwrap());
            mem.put(&format!("{base}/entryswaps.dat"), b"1\n");
        }
        let fs = Counting::new(mem);
        assert_eq!(discover(&fs, &l).accounts.len(), 4);
        // One listing per place (the PC's users folder isn't there), one batch per place found.
        assert_eq!((fs.of("stat_many"), fs.of("info")), (2, 0), "{:?}", fs.calls());
        fs.reset();
        let rows = crate::status_for(&fs, &l, &discover(&fs, &l).accounts);
        assert_eq!(rows.len(), 12);
        assert_eq!((fs.of("stat_many"), fs.of("info")), (3, 0), "{:?}", fs.calls());
        fs.reset();
        assert_eq!(accounts_with_copies(&fs, &l), Vec::<AccountId>::new());
        assert!(fs.total() <= 2, "{:?}", fs.calls());
    }

    /// The name fallback reads at most the newest 5 preferences2 backups, and stops at the
    /// first with a name; no check per backup.
    #[test]
    fn read_names_reads_at_most_5_backups() {
        use crate::fs::counting::Counting;
        let mem = MemFs::new();
        let l = layout();
        let gone = AccountId::new(Place::U0, "42");
        let bdir = norm(&l.backup_dir_for(&gone));
        let nameless = {
            let mut p = osrs_formats::Prefs::parse(PREFS_U0).unwrap();
            p.remove(NAME_KEY);
            p.to_bytes().unwrap()
        };
        for d in 1..=28 {
            for h in 10..12 {
                mem.put(&format!("{bdir}/2026-11-{d:02}_{h}-00-00Z/preferences2.dat"), &nameless);
            }
        }
        let fs = Counting::new(mem);
        assert_eq!(read_names(&fs, &l, std::slice::from_ref(&gone))[0].1, None);
        // The game file and the copy, then 5 backups.
        assert_eq!(fs.of("read"), 2 + 5, "{:?}", fs.calls());
        assert_eq!(fs.of("is_dir") + fs.of("info"), 0, "{:?}", fs.calls());
        assert!(fs.total() <= 2 + 5 + 1, "{:?}", fs.calls());
        // Lazily: the newest with a name ends it.
        let mut p = osrs_formats::Prefs::parse(PREFS_U0).unwrap();
        p.set(NAME_KEY, osrs_formats::Value::Str("Test Main".into()));
        fs.inner.put(&format!("{bdir}/2026-11-30_10-00-00Z/preferences2.dat"), &p.to_bytes().unwrap());
        fs.reset();
        assert_eq!(read_names(&fs, &l, &[gone])[0].1.as_deref(), Some("Test Main"));
        assert_eq!(fs.of("read"), 2 + 1, "{:?}", fs.calls());
    }
}
