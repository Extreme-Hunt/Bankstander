use std::path::{Path, PathBuf};

/// Where a game client keeps its `users/` folder: a phone profile or the PC client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    U0,
    U10,
    Pc,
}

impl Place {
    pub const ALL: [Place; 3] = [Place::U0, Place::U10, Place::Pc];

    /// Lower-case tag used in keys and folder names: `u0`, `u10`, `pc`.
    pub fn tag(&self) -> &'static str {
        match self {
            Place::U0 => "u0",
            Place::U10 => "u10",
            Place::Pc => "pc",
        }
    }

    /// How people read it: `u0`, `u10`, `PC`.
    pub fn label(&self) -> &'static str {
        match self {
            Place::Pc => "PC",
            p => p.tag(),
        }
    }

    pub fn is_phone(&self) -> bool {
        matches!(self, Place::U0 | Place::U10)
    }

    fn from_tag(t: &str) -> Option<Place> {
        Place::ALL.into_iter().find(|p| p.tag() == t)
    }
}

/// Test fixture accounts, one per place (the PC entry is the u0 account on the PC
/// client). The app itself special-cases no account.
#[cfg(any(test, feature = "testing"))]
pub const FIXTURE_IDS: [(Place, &str); 3] = [
    (Place::U0, "5555555555555555555"),
    (Place::U10, "12222222222222222222"),
    (Place::Pc, "5555555555555555555"),
];

/// Whether `s` is a plain decimal account id (the name of a `users/<id>` folder).
pub fn is_account_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit())
}

/// One Jagex account's folder on one place: `users/<id>/` on u0, u10 or the PC.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AccountId {
    pub place: Place,
    pub id: String,
}

impl AccountId {
    pub fn new(place: Place, id: &str) -> AccountId {
        AccountId { place, id: id.to_string() }
    }

    /// The test fixture account of `place` (see [`FIXTURE_IDS`]).
    #[cfg(any(test, feature = "testing"))]
    pub fn fixture(place: Place) -> AccountId {
        let id = FIXTURE_IDS.iter().find(|(p, _)| *p == place).map(|(_, id)| *id).unwrap_or_default();
        AccountId::new(place, id)
    }

    /// `u0-5555555555555555555`: names its `current/` and backup folders.
    pub fn key(&self) -> String {
        format!("{}-{}", self.place.tag(), self.id)
    }

    /// The inverse of `key`; `None` unless it is `<place>-<decimal id>`.
    pub fn from_key(key: &str) -> Option<AccountId> {
        let (tag, id) = key.split_once('-')?;
        let place = Place::from_tag(tag)?;
        is_account_id(id).then(|| AccountId::new(place, id))
    }

    /// The game's folder for this account; `None` when the layout has no such place
    /// (the PC on a machine without the PC client).
    pub fn base(&self, l: &Layout) -> Option<PathBuf> {
        Some(l.users_root(self.place)?.join(&self.id))
    }

    /// How accounts are listed: by place, then by id as a number (a shorter id first,
    /// then equal lengths in order); unlike the derived `Ord`, which compares ids as text.
    pub fn order_key(&self) -> (Place, usize, &str) {
        (self.place, self.id.len(), &self.id)
    }

    /// The last 4 digits of the id, e.g. `5555`.
    pub fn short_id(&self) -> &str {
        &self.id[self.id.len().saturating_sub(4)..]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    EntrySwaps,
    EntrySwapsAlt,
    Preferences2,
}

impl FileKind {
    pub const ALL: [FileKind; 3] = [
        FileKind::EntrySwaps,
        FileKind::EntrySwapsAlt,
        FileKind::Preferences2,
    ];

    pub fn file_name(&self) -> &'static str {
        match self {
            FileKind::EntrySwaps => "entryswaps.dat",
            FileKind::EntrySwapsAlt => "entryswapsalt.dat",
            FileKind::Preferences2 => "preferences2.dat",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub sync_dir: PathBuf,
    /// The `users/` folders that hold one folder per account.
    pub u0_users: PathBuf,
    pub u10_users: PathBuf,
    pub pc_users: Option<PathBuf>,
}

const SYNC_DIR_ANDROID: &str = "/storage/emulated/0/Documents/bankstander";
const U0_USERS: &str = "/data/user/0/com.jagex.oldscape.android/files/Old School Runescape/users";
const U10_USERS: &str = "/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users";


impl Layout {
    pub fn android_default() -> Layout {
        Layout {
            sync_dir: PathBuf::from(SYNC_DIR_ANDROID),
            u0_users: PathBuf::from(U0_USERS),
            u10_users: PathBuf::from(U10_USERS),
            pc_users: None,
        }
    }

    /// The desktop's layout: the sync folder `sync_dir` and the PC client's `users/` folder
    /// (`None` when no game folder is known; see `pc_client`). The phone's folders are
    /// there too, for the copies and backups of phone accounts.
    pub fn desktop(sync_dir: PathBuf, pc_users: Option<PathBuf>) -> Layout {
        Layout {
            sync_dir,
            u0_users: PathBuf::from(U0_USERS),
            u10_users: PathBuf::from(U10_USERS),
            pc_users,
        }
    }

    /// Whether a sync folder is known: an empty `sync_dir` means none was chosen yet (the
    /// desktop before one is), and then nothing in it may be read or written.
    pub fn has_sync_dir(&self) -> bool {
        !self.sync_dir.as_os_str().is_empty()
    }

    pub fn users_root(&self, p: Place) -> Option<&Path> {
        match p {
            Place::U0 => Some(&self.u0_users),
            Place::U10 => Some(&self.u10_users),
            Place::Pc => self.pc_users.as_deref(),
        }
    }

    /// `current/`.
    pub fn current_dir(&self) -> PathBuf {
        self.sync_dir.join("current")
    }

    /// The folder holding `a`'s working copies, with game names: `current/<key>/`.
    pub fn current_copies(&self, a: &AccountId) -> PathBuf {
        self.current_dir().join(a.key())
    }

    /// `a`'s working copy of `kind`: `current/<key>/<file name>`.
    pub fn current_path(&self, a: &AccountId, kind: FileKind) -> PathBuf {
        self.current_copies(a).join(kind.file_name())
    }

    /// `osrs_backups/`, which holds a folder of backups per account (or opened folder).
    pub fn backups_root(&self) -> PathBuf {
        self.sync_dir.join("osrs_backups")
    }

    /// Where `a`'s backups go: `osrs_backups/<key>/`.
    pub fn backup_dir_for(&self, a: &AccountId) -> PathBuf {
        self.backups_root().join(a.key())
    }

    /// Whether `dir` is a PC client account folder (`<pc users>/<id>`), however it is
    /// spelled.
    pub fn is_pc_account_dir(&self, dir: &Path) -> bool {
        let users = self.pc_users.as_deref();
        users.is_some_and(|u| dir.parent().is_some_and(|parent| same_dir(u, parent)))
    }
}

/// The sync folder for a folder the user picked: the picked folder's parent when it is
/// the sync folder's own `current/` or `osrs_backups/` (a desktop run pointed at those
/// would nest a second `current/` and `osrs_backups/` inside), else the folder itself.
pub fn sync_root_for(picked: &Path) -> PathBuf {
    let inner = picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("current") || n.eq_ignore_ascii_case("osrs_backups"));
    match picked.parent() {
        Some(parent) if inner && !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => picked.to_path_buf(),
    }
}

/// Lexical form of a directory path for comparison: no verbatim prefix, `/` separators,
/// no trailing separator, lower case (the PC client's folder is on a case-insensitive
/// filesystem).
fn norm_dir(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    s.trim_end_matches('/').to_lowercase()
}

/// Whether two paths name the same folder, however they were spelled: canonical
/// paths when both exist, otherwise the normalised spelling.
pub(crate) fn same_dir(a: &Path, b: &Path) -> bool {
    if let (Ok(x), Ok(y)) = (a.canonicalize(), b.canonicalize()) {
        if x == y {
            return true;
        }
    }
    norm_dir(a) == norm_dir(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    #[test]
    fn sync_root_is_the_parent_of_current_or_backups() {
        let root = Path::new("sync");
        assert_eq!(sync_root_for(&root.join("current")), root);
        assert_eq!(sync_root_for(&root.join("osrs_backups")), root);
        assert_eq!(sync_root_for(&root.join("Current")), root, "a Windows picker may change the case");
        assert_eq!(sync_root_for(&root.join("OSRS_BACKUPS")), root);
        assert_eq!(sync_root_for(root), root);
        assert_eq!(sync_root_for(&root.join("current").join("pc-1")), root.join("current").join("pc-1"));
        assert_eq!(sync_root_for(&root.join("my current")), root.join("my current"));
        assert_eq!(sync_root_for(Path::new("current")), Path::new("current"), "nothing above it");
    }

    #[test]
    fn android_paths() {
        let l = Layout::android_default();
        let c = AccountId::fixture(Place::U10);
        assert_eq!(
            norm(&c.base(&l).unwrap()),
            "/data/user/10/com.jagex.oldscape.android/files/Old School Runescape/users/12222222222222222222"
        );
        assert_eq!(norm(&l.current_dir()), "/storage/emulated/0/Documents/bankstander/current");
        assert!(AccountId::fixture(Place::Pc).base(&l).is_none());
        assert_eq!(l.users_root(Place::U0), Some(l.u0_users.as_path()));
    }

    const SYNC: &str = "/storage/emulated/0/Documents/bankstander";

    #[test]
    fn layout_has_no_flat_names() {
        let l = Layout::android_default();
        for (place, key) in [(Place::U0, "u0-5555555555555555555"), (Place::U10, "u10-12222222222222222222")] {
            let a = AccountId::fixture(place);
            assert_eq!(l.current_copies(&a), l.current_dir().join(key));
            assert_eq!(norm(&l.current_path(&a, FileKind::EntrySwapsAlt)), format!("{SYNC}/current/{key}/entryswapsalt.dat"));
            assert_eq!(norm(&l.backup_dir_for(&a)), format!("{SYNC}/osrs_backups/{key}"));
        }
    }

    #[test]
    fn other_accounts_map_to_folders() {
        let mut l = Layout::android_default();
        l.pc_users = Some(PathBuf::from("/pc/users"));
        let others = [
            // A second account on u0, and each fixture id on the other profile.
            AccountId::new(Place::U0, "1234567890123456789"),
            AccountId::new(Place::U0, "12222222222222222222"),
            AccountId::new(Place::U10, "5555555555555555555"),
            // Every PC account, the one sharing the u0 id included.
            AccountId::fixture(Place::Pc),
            AccountId::new(Place::Pc, "42"),
        ];
        for a in others {
            let key = a.key();
            assert_eq!(l.current_copies(&a), l.current_dir().join(&key), "{key}");
            assert_eq!(norm(&l.current_path(&a, FileKind::Preferences2)), format!("{SYNC}/current/{key}/preferences2.dat"));
            assert_eq!(norm(&l.backup_dir_for(&a)), format!("{SYNC}/osrs_backups/{key}"));
        }
    }

    #[test]
    fn keys_round_trip() {
        let a = AccountId::new(Place::U0, "5555555555555555555");
        assert_eq!(a.key(), "u0-5555555555555555555");
        assert_eq!(AccountId::from_key(&a.key()), Some(a.clone()));
        assert_eq!(a.short_id(), "5555");
        assert_eq!(AccountId::from_key("pc-12"), Some(AccountId::new(Place::Pc, "12")));
        for bad in ["u0", "u1-12", "u0-", "u0-12a", "u0-1/2", "u0--1"] {
            assert_eq!(AccountId::from_key(bad), None, "{bad}");
        }
        assert_eq!(AccountId::new(Place::U0, "12").short_id(), "12");
    }

    #[test]
    fn norm_dir_ignores_case_separators_and_verbatim_prefix() {
        let want = norm_dir(Path::new(r"C:\Users\Me\.runelite"));
        for p in [r"c:\users\me\.RuneLite\", r"\\?\C:\Users\Me\.runelite", "C:/Users/Me/.runelite/", r"\\?\c:\USERS\me\.runelite\"] {
            assert_eq!(norm_dir(Path::new(p)), want, "{p}");
        }
        assert_ne!(norm_dir(Path::new(r"C:\Users\Me\.runelite2")), want);
        assert!(same_dir(Path::new(r"C:\Nope\Missing\"), Path::new(r"\\?\c:\nope\missing")));
    }

    /// Windows spellings (a verbatim `\\?\` prefix, `\` separators, other capitals):
    /// elsewhere a `\` is no separator, so these strings name no folder at all.
    #[test]
    #[cfg(windows)]
    fn pc_account_dir_however_spelled() {
        let mut l = Layout::android_default();
        assert!(!l.is_pc_account_dir(Path::new(r"C:\Nope\Pc\Users\123")), "no PC client");
        l.pc_users = Some(PathBuf::from(r"C:\Nope\Pc\Users"));
        for yes in [r"C:\Nope\Pc\Users\123", r"\\?\c:\nope\pc\users\123\", "c:/NOPE/pc/users/123/"] {
            assert!(l.is_pc_account_dir(Path::new(yes)), "{yes}");
        }
        for no in [r"C:\Nope\Pc\Users", r"C:\Nope\Pc\Users\123\sub", r"C:\Nope\Pc\Users2\123"] {
            assert!(!l.is_pc_account_dir(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn desktop_layout_takes_the_game_folder_given() {
        let l = Layout::desktop(PathBuf::from("/s"), Some(PathBuf::from("/g/users")));
        assert_eq!(l.users_root(Place::Pc), Some(Path::new("/g/users")));
        assert_eq!(norm(&l.u0_users), norm(&Layout::android_default().u0_users));
        assert!(Layout::desktop(PathBuf::from("/s"), None).pc_users.is_none());
    }
}
