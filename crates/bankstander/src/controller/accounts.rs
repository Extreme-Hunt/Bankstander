//! The accounts the controller knows, and how they are named on screen.

use super::*;

/// The accounts the controller knows, how they are shown, and what the last account read
/// found about them.
pub(crate) struct Accounts {
    /// Game folders found on this side (the phone's u0 and u10, or the PC client's).
    pub(crate) found: Vec<AccountId>,
    /// Accounts with working copies in the sync folder, from any side.
    pub(crate) copies: Vec<AccountId>,
    /// Accounts with backups the app can restore, in `osrs_backups/<key>/`.
    pub(crate) backups: Vec<AccountId>,
    /// The time of each of their newest backup set: when it was last saved (every save
    /// backs up first).
    pub(crate) last_backup: HashMap<AccountId, chrono::DateTime<chrono::Utc>>,
    /// Accounts removed from the app (`osrs_sync::removed`), by place and then id. They
    /// are in none of the lists above.
    pub(crate) removed: Vec<AccountId>,
    /// The removed accounts with a game folder on this side (so a profile whose every
    /// account is removed says so, not that it has none).
    pub(crate) removed_found: Vec<AccountId>,
    /// The names read at the last refresh; kept until the next one.
    pub(crate) names: HashMap<AccountId, Option<String>>,
    /// What each account is called on screen, without where it is (`osrs_sync::short_names`).
    pub(crate) labels: HashMap<AccountId, String>,
    /// An account read has finished, so a side without accounts really has none.
    pub(crate) read: bool,
    /// What the last read couldn't read: a users folder that couldn't be listed, a
    /// removed list that couldn't be read. Accounts may be missing from the lists.
    pub(crate) problems: Vec<String>,
    /// The files of the accounts found, as the last read found them.
    pub(crate) status: Vec<StatusRow>,
    /// The last account read found that root access is missing or refused (Android).
    pub(crate) no_root: bool,
    /// The last account read found the game running (the open account's card says so).
    pub(crate) game_running: bool,
    /// The last account read found the PC client's users folder (desktop).
    pub(crate) pc_client: bool,
}

impl Default for Accounts {
    fn default() -> Accounts {
        Accounts {
            found: Vec::new(),
            copies: Vec::new(),
            backups: Vec::new(),
            last_backup: HashMap::new(),
            removed: Vec::new(),
            removed_found: Vec::new(),
            names: HashMap::new(),
            labels: HashMap::new(),
            read: false,
            problems: Vec::new(),
            status: Vec::new(),
            no_root: false,
            game_running: false,
            // Until read, the PC client counts as there (no "No PC client" note).
            pc_client: true,
        }
    }
}

impl Accounts {
    /// Every known account, game folder or copy, by place and then id.
    pub(crate) fn all(&self) -> Vec<AccountId> {
        let mut v = self.found.clone();
        v.extend(self.copies.iter().filter(|a| !self.found.contains(a)).cloned());
        v.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
        v
    }

    /// [`Self::all`] and the accounts with only backups left, by place and then id.
    pub(crate) fn listed(&self) -> Vec<AccountId> {
        let mut v = self.all();
        v.extend(self.backups.iter().filter(|a| !v.contains(a)).cloned().collect::<Vec<_>>());
        v.sort_by(|a, b| a.order_key().cmp(&b.order_key()));
        v
    }

    /// Has backups, but neither a game folder on this side nor a copy.
    pub(crate) fn backups_only(&self, a: &AccountId) -> bool {
        self.backups.contains(a) && !self.found.contains(a) && !self.copies.contains(a)
    }

    pub(crate) fn relabel(&mut self) {
        let mut all = self.listed();
        all.extend(self.removed.iter().filter(|a| !all.contains(a)).cloned().collect::<Vec<_>>());
        let named: Vec<(AccountId, Option<String>)> =
            all.iter().map(|a| (a.clone(), self.names.get(a).cloned().flatten())).collect();
        let old = std::mem::replace(&mut self.labels, all.into_iter().zip(osrs_sync::short_names(&named)).collect());
        // An account that is gone (its folder deleted) keeps its name in Results.
        for (a, l) in old {
            self.labels.entry(a).or_insert(l);
        }
    }

    /// "Test Main", "Test Main 6789" when names clash, or "… 5555" without a known name.
    pub(crate) fn short(&self, a: &AccountId) -> String {
        self.labels.get(a).cloned().unwrap_or_else(|| osrs_sync::short_names(&[(a.clone(), None)]).remove(0))
    }

    /// "Test Main · Personal", or "… 5555 · Personal" for an account without a known name.
    pub(crate) fn label(&self, a: &AccountId) -> String {
        format!("{} · {}", self.short(a), place_label(a.place))
    }
}

/// Where an account is, in plain words: the phone's two profiles are "Personal" (u0) and
/// "Work" (u10).
pub(crate) fn place_label(p: Place) -> &'static str {
    match p {
        Place::U0 => "Personal",
        Place::U10 => "Work",
        Place::Pc => "PC",
    }
}

/// A folder, e.g. "current/u0-1/": relative to `base` (the sync folder) when it is
/// under it, else the full path.
pub(super) fn describe_folder(dir: &Path, base: Option<&Path>) -> String {
    match base {
        Some(b) if dir.starts_with(b) && dir != b => format!("{}/", rel_to(b, dir)),
        _ => dir.display().to_string(),
    }
}

/// A folder by its own name, as the chip names a folder session: "mine/" (the full path
/// for a folder with no name of its own, a drive's root).
pub(super) fn folder_name(dir: &Path) -> String {
    match dir.file_name() {
        Some(n) => format!("{}/", n.to_string_lossy()),
        None => dir.display().to_string(),
    }
}
