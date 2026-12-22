//! The questions the controller asks (the dialogs' contents, which the Accounts screen
//! draws): what each holds, the confirms' wording, and what each answer does.
// Clippy 1.100.1 false positive: it flags this module's test `thread_local!`, whose
// initializer is already `const { … }` (lint attributes on the macro call are ignored).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

use super::*;

/// The dialogs of Accounts and Settings, open while set: what a job found to ask about,
/// or what a button opened.
#[derive(Default)]
pub(crate) struct Prompts {
    pub(crate) copy: Option<CopyDialog>,
    pub(crate) delete: Option<DeleteDialog>,
    pub(crate) backups: Option<BackupsDialog>,
    /// The restore of a backup set: its files to tick.
    pub(crate) restore: Option<RestoreDialog>,
    pub(crate) confirm: Option<Confirm>,
    /// The "Force close Old School RuneScape?" dialog is open (phone).
    pub(crate) force_close: bool,
    /// The start-up question about a draft, while it is asked.
    pub(crate) draft: Option<DraftAsk>,
    /// The confirm before a smaller N deletes backups.
    pub(crate) retention: Option<RetentionAsk>,
}

impl Prompts {
    /// Whether one of them is open.
    pub(super) fn open(&self) -> bool {
        self.copy.is_some()
            || self.delete.is_some()
            || self.backups.is_some()
            || self.restore.is_some()
            || self.confirm.is_some()
            || self.force_close
            || self.draft.is_some()
            || self.retention.is_some()
    }
}

pub(crate) struct Confirm {
    pub(crate) title: String,
    pub(crate) lines: Vec<String>,
    /// Lines folded under "Files" (a copy's per-file list), after `lines`.
    pub(crate) folded: Vec<String>,
    pub(crate) button: &'static str,
    pub(super) action: Action,
    /// A second way to go on, shown after the main button (before Cancel).
    pub(super) alt: Option<(&'static str, Action)>,
    /// False greys every button but Cancel (nothing to confirm).
    pub(crate) can_confirm: bool,
    /// The main button is red and Cancel the default (Enter cancels).
    pub(crate) danger: bool,
    /// The `alt` button is red (it throws something away), Cancel not the default.
    pub(crate) red_alt: bool,
}

/// The start-up question about a draft: the draft, its source as read now, and what
/// that holds.
pub(crate) struct DraftAsk {
    pub(crate) stored: Box<Stored>,
    pub(crate) ws: Box<Workspace>,
    pub(crate) found: Found,
}

/// The open Copy dialog: whose settings, and the other accounts on this device, each with
/// its tick (none ticked when it opens).
#[derive(Debug, Clone)]
pub(crate) struct CopyDialog {
    pub(crate) from: AccountId,
    /// The source has no game folder on this device (the phone's copy on the desktop, the
    /// PC's on the phone): its copy in `current/` is copied as it is, without a pull, and
    /// this line says where the files come from and how fresh (see [`copy_source_line`]).
    pub(crate) from_copy: Option<String>,
    pub(crate) targets: Vec<(AccountId, bool)>,
    /// The files to copy, each ticked or not (all at first).
    pub(crate) files: Vec<(FileKind, bool)>,
}

impl CopyDialog {
    /// The ticked accounts.
    pub(crate) fn ticked(&self) -> Vec<AccountId> {
        self.targets.iter().filter(|t| t.1).map(|t| t.0.clone()).collect()
    }

    /// The ticked files.
    pub(crate) fn kinds(&self) -> Vec<FileKind> {
        self.files.iter().filter(|f| f.1).map(|f| f.0).collect()
    }
}

/// One folder a delete removes: where, and what is in it.
pub(crate) struct DeletePart {
    /// The folder's full path, as shown.
    pub(crate) path: String,
    /// Its names (a folder's ending in `/`), or why they couldn't be listed.
    pub(crate) files: Result<Vec<String>, String>,
    /// For a folder too long to list (the backups): "<n> backup files, <oldest> … <newest>"
    /// instead of its names (`backups_summary`).
    pub(crate) summary: Option<String>,
}

/// The open delete dialog: whose folders (the game folder, the copy in `current/`, the
/// backups in `osrs_backups/`, those that exist: osrs-sync's `delete_plan`), and the tick.
/// Exactly the folders shown are what a confirm deletes (`parts`); its line in
/// the removed list goes too.
pub(crate) struct DeleteDialog {
    pub(crate) account: AccountId,
    /// The plan's folders, which a confirm deletes.
    pub(crate) parts: DeleteParts,
    pub(crate) game: Option<DeletePart>,
    pub(crate) copy: Option<DeletePart>,
    pub(crate) backups: Option<DeletePart>,
    /// It is in the removed list.
    pub(crate) listed: bool,
    /// A copy-only account of the other side: where its game folder is ("PC", "phone"),
    /// which the delete doesn't touch.
    pub(crate) elsewhere: Option<&'static str>,
    /// "I understand this can't be undone" is ticked.
    pub(crate) understood: bool,
}

/// One backup set of the Backups list, worded once when the list is opened (a list of
/// thousands is not worded again every frame).
pub(crate) struct BackupRow {
    /// When it was made, as shown (`set_time`).
    pub(crate) time: String,
    /// What made it, in words (`origin_text`); `None` for a set without the record.
    pub(crate) origin: Option<String>,
    /// Its files, each as `set_file` shows it.
    pub(crate) files: Vec<String>,
    /// Each file holds what the game has now (`same_as_now`); the same order.
    pub(crate) same: Vec<bool>,
}

/// The Backups list's rows for `sets` (newest first), worded once: each time as
/// [`set_time_in`] shows it, with seconds only when another set shares its minute; what
/// made it ([`origin_text`]; `own` is the list's account, `label` names the others); its
/// files, and which of them hold what the game has now (`same`, from [`same_as_now`]; none
/// for a set it doesn't cover).
pub(super) fn backup_rows<Tz: chrono::TimeZone>(sets: &[BackupSet], same: &[Vec<bool>], own: &AccountId, label: &dyn Fn(&AccountId) -> String, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> Vec<BackupRow>
where
    Tz::Offset: std::fmt::Display,
{
    // The local minute of each set, and how many sets each minute has.
    let minute = |s: &BackupSet| chrono::Timelike::with_second(&s.at.with_timezone(tz).naive_local(), 0);
    let mut per_minute: std::collections::HashMap<_, usize> = std::collections::HashMap::new();
    for s in sets {
        *per_minute.entry(minute(s)).or_default() += 1;
    }
    sets.iter()
        .enumerate()
        .map(|(i, s)| {
            let shared = per_minute.get(&minute(s)).is_some_and(|&n| n > 1);
            let files: Vec<String> = s.files.iter().map(|(k, _, size)| set_file(*k, *size)).collect();
            let same = same.get(i).cloned().unwrap_or_else(|| vec![false; files.len()]);
            BackupRow { time: set_time_in(s, shared, now, tz), origin: origin_text(s.origin.as_ref(), own, label, now, tz), files, same }
        })
        .collect()
}

/// What made a backup set, as its row says it: "Before Save", "Back up now", "Before
/// Copy from <account>" ("this account" for the list's own, `own`: the first step of a
/// copy from it backs up its own copies), "Before restore of <time>"; `None` for a set
/// without the record.
pub(super) fn origin_text<Tz: chrono::TimeZone>(origin: Option<&osrs_sync::Origin>, own: &AccountId, label: &dyn Fn(&AccountId) -> String, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> Option<String>
where
    Tz::Offset: std::fmt::Display,
{
    use osrs_sync::Origin;
    Some(match origin? {
        Origin::Save => "Before Save".to_string(),
        Origin::BackUpNow => "Back up now".to_string(),
        Origin::CopyFrom(a) if a == own => "Before Copy from this account".to_string(),
        Origin::CopyFrom(a) => format!("Before Copy from {}", label(a)),
        Origin::Restore(at) => format!("Before restore of {}", when_stamp(*at, now, tz, false)),
    })
}

/// How many of the newest sets [`same_as_now`] compares with the game's files: a bound on
/// the reads (root commands on the phone) a listing costs, however many sets are kept.
pub(super) const SAME_CHECK_SETS: usize = 20;

/// For each of `sets` (newest first), which of its files hold exactly what the game has
/// now (`current`, from [`game_files_now`]): a backup file is read only when its size is
/// the game file's, and only in the newest [`SAME_CHECK_SETS`] sets (the older ones' are
/// all `false`). A file that can't be read is not the same.
pub(super) fn same_as_now(fs: &dyn osrs_sync::Fs, current: &[(FileKind, Vec<u8>)], sets: &[BackupSet]) -> Vec<Vec<bool>> {
    sets.iter()
        .enumerate()
        .map(|(i, s)| {
            s.files
                .iter()
                .map(|(k, p, size)| {
                    let now = current.iter().find(|(c, _)| c == k).map(|(_, d)| d);
                    i < SAME_CHECK_SETS && now.is_some_and(|d| d.len() as u64 == *size && fs.read(p).is_ok_and(|b| b == *d))
                })
                .collect()
        })
        .collect()
}

/// `a`'s game files as they are now, each kind it has with its bytes (one read each): what
/// [`same_as_now`] compares with. None when it has no game folder here, or a file that
/// can't be read (left out: nothing is "same as now" then).
pub(super) fn game_files_now(fs: &dyn osrs_sync::Fs, l: &Layout, a: &AccountId) -> Vec<(FileKind, Vec<u8>)> {
    let Some(base) = a.base(l) else { return Vec::new() };
    FileKind::ALL.into_iter().filter_map(|k| fs.read(&base.join(k.file_name())).ok().map(|d| (k, d))).collect()
}

/// `a`'s backup sets as the Backups list shows them (newest first, same-state sets as one:
/// [`collapse_same_state`]), with which files of each are the same as the game's now
/// ([`same_as_now`]; the game's files are read only when there is a set), or why they
/// couldn't be listed.
pub(super) fn list_for_backups(fs: &dyn osrs_sync::Fs, l: &Layout, a: &AccountId) -> Result<ListedSets, String> {
    let sets = collapse_same_state(fs, osrs_sync::list_backups_strict(fs, l, a)?);
    let current = if sets.is_empty() { Vec::new() } else { game_files_now(fs, l, a) };
    let same = same_as_now(fs, &current, &sets);
    Ok(ListedSets { sets, same })
}

/// An account's backup sets, listed for the Backups list ([`list_for_backups`]).
pub(crate) struct ListedSets {
    pub(crate) sets: Vec<BackupSet>,
    /// For each set, which of its files are the same as the game's now (`same_as_now`).
    pub(crate) same: Vec<Vec<bool>>,
}

/// The restore of one backup set into the game: a tick per file of the set (all ticked
/// at first); only the ticked ones are restored.
pub(crate) struct RestoreDialog {
    pub(crate) account: AccountId,
    /// The files offered.
    pub(crate) set: BackupSet,
    /// The whole set they come from (holding each of them): the restore sends it, so the
    /// prune afterwards keeps every file of it.
    pub(crate) whole: BackupSet,
    /// The set's time as shown (in the title, and the toast afterwards).
    pub(crate) time: String,
    pub(crate) title: String,
    /// Each file of `set` as shown (`set_file`), and whether it is ticked.
    pub(crate) ticks: Vec<(String, bool)>,
    /// The lines under the ticks: what a restore does.
    pub(crate) lines: Vec<String>,
    /// The areas of the open account with unsaved changes (none when it isn't open), and
    /// that account as named.
    pub(crate) unsaved: Vec<Area>,
    pub(crate) shown: String,
}

impl RestoreDialog {
    /// The areas with unsaved changes in the open account whose files are ticked.
    fn unsaved_ticked(&self) -> Vec<Area> {
        let ticked = self.ticked();
        self.unsaved.iter().copied().filter(|a| ticked.contains(&a.file())).collect()
    }

    /// Whether a ticked file has unsaved changes in the open account (R3-UI-6): then
    /// "Save first" and "Discard and restore" instead of "Restore", and it is said.
    pub(crate) fn dirty(&self) -> bool {
        !self.unsaved_ticked().is_empty()
    }

    /// The lines under the ticks as they read now: the unsaved changes (by area) only
    /// while a ticked file has them, those of the ticked files.
    pub(crate) fn shown_lines(&self) -> Vec<String> {
        let unsaved = self.unsaved_ticked();
        let line = (!unsaved.is_empty())
            .then(|| format!("{} has unsaved changes in {}: restoring discards them unless you save first.", self.shown, area_list(&unsaved)));
        self.lines.iter().cloned().chain(line).collect()
    }

    /// The buttons, the main one first.
    pub(crate) fn actions(&self) -> &'static [&'static str] {
        if self.dirty() {
            &["Save first", "Discard and restore"]
        } else {
            &["Restore"]
        }
    }

    /// The kinds of the ticked files, in the set's order.
    fn ticked(&self) -> Vec<FileKind> {
        self.set.files.iter().zip(&self.ticks).filter(|(_, t)| t.1).map(|(f, _)| f.0).collect()
    }
}

/// The open Backups list: one account's backup sets, newest first.
pub(crate) struct BackupsDialog {
    pub(crate) account: AccountId,
    /// The backup folder, as shown.
    pub(crate) folder: String,
    pub(crate) sets: Vec<BackupSet>,
    /// `sets`, worded; the same order.
    pub(crate) rows: Vec<BackupRow>,
    /// Its "Back up now" is running (the list stays open meanwhile).
    pub(crate) running: bool,
    /// How its last "Back up now" went, under the button, and whether it failed.
    pub(crate) note: Option<(String, bool)>,
    /// That note offers Force close (refused because the game runs, on the phone).
    pub(crate) force_close: bool,
}

impl BackupsDialog {
    /// The list of `listed`, worded once (`backup_rows`; `label` names other accounts).
    pub(crate) fn new(account: AccountId, folder: String, listed: ListedSets, label: &dyn Fn(&AccountId) -> String) -> Self {
        let ListedSets { sets, same } = listed;
        let rows = backup_rows(&sets, &same, &account, label, chrono::Utc::now(), &chrono::Local);
        Self { account, folder, sets, rows, running: false, note: None, force_close: false }
    }
}

/// `sets` (newest first) with the sets taken in the same second that hold the same files
/// (same kinds, same bytes) as one, the lowest round kept: they are one state to go back
/// to. A backups folder may hold such pairs (a save or a restore used to back up the
/// snapshot in `current/` too, the round after the game's files); sets that differ both
/// stay. Sets that can't be read stay as they are.
pub(super) fn collapse_same_state(fs: &dyn osrs_sync::Fs, sets: Vec<BackupSet>) -> Vec<BackupSet> {
    type Files = Vec<(FileKind, Vec<u8>)>;
    let content = |s: &BackupSet| -> Option<Files> {
        s.files.iter().map(|(k, p, _)| fs.read(p).ok().map(|d| (*k, d))).collect()
    };
    // Each kept set with its files' bytes (read only when another set shares its second).
    let mut kept: Vec<(BackupSet, Option<Files>)> = Vec::new();
    for s in sets {
        let same_second: Vec<usize> = (0..kept.len()).filter(|&i| kept[i].0.at == s.at).collect();
        if same_second.is_empty() {
            kept.push((s, None));
            continue;
        }
        let Some(mine) = content(&s) else {
            kept.push((s, None));
            continue;
        };
        let mut twin = None;
        for i in same_second {
            if kept[i].1.is_none() {
                kept[i].1 = content(&kept[i].0);
            }
            if kept[i].1.as_ref() == Some(&mine) {
                twin = Some(i);
                break;
            }
        }
        match twin {
            Some(i) if s.round < kept[i].0.round => kept[i].0 = s,
            Some(_) => {}
            None => kept.push((s, Some(mine))),
        }
    }
    kept.into_iter().map(|(s, _)| s).collect()
}

/// The folder line of the Delete dialog for an account's backups folder, from what a
/// delete would do there (`osrs_sync::BackupsToDelete`): "<folder>: <n> backups, <oldest>
/// … <newest>" (a backup being one of the app's set folders; one time once when they show
/// the same), or "<folder>: no backups",
/// then ". <m> other files and folders are kept." for everything else in it (a user's
/// folder of old flat backups, say), which the delete leaves alone.
pub(super) fn backups_summary(folder: &str, content: &osrs_sync::BackupsToDelete) -> String {
    let n = content.sets.len();
    let when = |at: &chrono::DateTime<chrono::Utc>| when_stamp(*at, chrono::Utc::now(), &chrono::Local, false);
    let went = match content.sets.first().zip(content.sets.last()).map(|(a, b)| (when(a), when(b))) {
        Some((a, b)) if a == b => format!("{n} backup{}, {a}", if n == 1 { "" } else { "s" }),
        Some((a, b)) => format!("{n} backup{}, {a} … {b}", if n == 1 { "" } else { "s" }),
        None => "no backups".to_string(),
    };
    let kept = match content.kept_words() {
        Some(k) => format!(". {k} {} kept.", if content.kept_files + content.kept_folders == 1 { "is" } else { "are" }),
        None => String::new(),
    };
    format!("{folder}: {went}{kept}")
}

/// The confirm before backups are deleted for the setting: the setting, the backups it
/// would delete (what a confirm deletes, at most), and the removed account being brought
/// back, if that is what asks.
pub(crate) struct RetentionAsk {
    pub(crate) keep: Keep,
    pub(crate) doomed: Vec<retention::Backup>,
    pub(crate) back: Option<AccountId>,
}

/// What would be deleted, as the confirm lists it: a line per account, "<account>: <n>
/// backups (<f> files), from <date> and older" (a backup is a snapshot set, deleted
/// whole; the file count only when it says more than the sets; the date of the newest of
/// them, in local time), in the order planned.
pub(crate) fn retention_rows(doomed: &[retention::Backup], label: &dyn Fn(&AccountId) -> String) -> Vec<String> {
    type Sets = std::collections::BTreeSet<(chrono::DateTime<chrono::Utc>, u32)>;
    let mut groups: Vec<(&AccountId, Sets, usize)> = Vec::new();
    for b in doomed {
        match groups.iter_mut().find(|g| *g.0 == b.account) {
            Some(g) => {
                g.1.insert((b.at, b.round));
                g.2 += 1;
            }
            None => groups.push((&b.account, Sets::from([(b.at, b.round)]), 1)),
        }
    }
    groups
        .into_iter()
        .filter_map(|(a, sets, files)| {
            let newest = sets.last()?.0;
            let n = sets.len();
            let s = if n == 1 { "" } else { "s" };
            let files = if files > n { format!(" ({files} files)") } else { String::new() };
            Some(format!("{}: {n} backup{s}{files}, from {} and older", label(a), when_stamp(newest, chrono::Utc::now(), &chrono::Local, false)))
        })
        .collect()
}

/// The backups folder `dir` of `a` as the Delete dialog shows it, `path` as shown: its
/// summary (`backups_summary`) instead of its names, made once here (off the UI thread),
/// not every frame; why it couldn't be read, if it couldn't.
pub(super) fn backups_part(fs: &dyn osrs_sync::Fs, dir: &std::path::Path, path: String, a: &AccountId) -> DeletePart {
    match osrs_sync::backups_to_delete(fs, dir) {
        Ok(content) => DeletePart { path, files: Ok(Vec::new()), summary: Some(backups_summary(&format!("osrs_backups/{}/", a.key()), &content)) },
        Err(e) => DeletePart { path, files: Err(e.to_string()), summary: None },
    }
}

/// When a backup set was made, as shown: in local time, "7 Dec 18:52" (`when_stamp`),
/// with " (2)" for a second set in the same second.
pub(super) fn set_time(s: &BackupSet) -> String {
    set_time_in(s, false, chrono::Utc::now(), &chrono::Local)
}

/// [`set_time`] in zone `tz` as of `now`, with the seconds when `seconds` ("7 Dec
/// 18:52:04", for sets that share a minute).
pub(super) fn set_time_in<Tz: chrono::TimeZone>(s: &BackupSet, seconds: bool, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    #[cfg(test)]
    SET_TIME_CALLS.with(|c| c.set(c.get() + 1));
    let at = when_stamp(s.at, now, tz, seconds);
    if s.round > 1 {
        format!("{at} ({})", s.round)
    } else {
        at
    }
}

#[cfg(test)]
thread_local! {
    /// How many times `set_time` ran on this thread, for the test that it is not once a frame.
    static SET_TIME_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn set_time_calls() -> usize {
    SET_TIME_CALLS.with(|c| c.get())
}

#[cfg(test)]
pub(crate) fn set_time_calls_reset() {
    SET_TIME_CALLS.with(|c| c.set(0));
}

/// What file `k` holds, as the Copy dialog ticks it and its confirm lists it.
pub(crate) fn copy_words(k: FileKind) -> &'static str {
    match k {
        FileKind::EntrySwaps => "Swaps",
        FileKind::EntrySwapsAlt => "Shift-click swaps",
        FileKind::Preferences2 => "Bank tags, ground items and client settings",
    }
}

/// Areas as a question about unsaved changes names them: "Swaps", "Swaps and Bank
/// tags", "Swaps, Bank tags and Ground items".
pub(crate) fn area_list(areas: &[Area]) -> String {
    let names: Vec<&str> = areas.iter().map(|a| a.label()).collect();
    match names.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

/// The areas of `s` with unsaved changes, as every question about them names them
/// ("Swaps and Bank tags"; see [`area_list`]). File names go in the folded detail only.
pub(crate) fn unsaved_areas(s: &Session) -> String {
    area_list(&s.areas_unsaved())
}

/// A backup's file as listed: "entryswaps.dat (16.4 KB)" (see [`size_text`]).
pub(super) fn set_file(kind: FileKind, size: u64) -> String {
    format!("{} ({})", kind.file_name(), size_text(size))
}

/// A file's size as listed (R3-UI-9): "512 B" below 1 KB, else "16.4 KB" or "1.2 MB" (one
/// decimal; 1 KB = 1024 bytes).
pub(crate) fn size_text(size: u64) -> String {
    if size < 1024 {
        return format!("{size} B");
    }
    // KB as shown (to one decimal): one that would show as 1024.0 is 1.0 MB.
    let kb = (size as f64 / 1024.0 * 10.0).round() / 10.0;
    if kb < 1024.0 {
        format!("{kb:.1} KB")
    } else {
        format!("{:.1} MB", size as f64 / (1024.0 * 1024.0))
    }
}

impl Controller {
    /// The conflict dialog about the first file of `resolve`: the game changed it, and it
    /// has unsaved edits (listed by area); what both changed, and what each answer does.
    pub(super) fn conflict_confirm(&mut self, ws: &Option<Workspace>, resolve: Resolve) {
        let (Some(w), Some(Conflict { kind, clashes, gone, versions })) = (ws.as_ref(), resolve.left.first()) else { return };
        let kind = *kind;
        // Edits made in one version are never written over another: only the game's.
        if let Some((mine, theirs)) = versions {
            let mut lines = vec![format!("The game's file is version {theirs} now; yours is version {mine}.")];
            lines.push("They can't be merged, and yours is not saved over it.".into());
            lines.push("Use the game's: your changes to this file are dropped.".into());
            self.prompts.confirm = Some(Confirm {
                title: format!("The game changed {} since you opened it", kind.file_name()),
                lines,
                folded: Vec::new(),
                button: "Use the game's",
                action: Action::Conflict { keep: false, resolve },
                alt: None,
                can_confirm: true,
                danger: false,
                red_alt: false,
            });
            return;
        }
        let mut lines = vec!["Your unsaved changes in it:".to_string()];
        lines.extend(w.session.changes_by_area().into_iter().filter(|(a, _)| a.file() == kind).map(|(a, n)| format!("  {}: {n}", a.label())));
        match clashes {
            Some(clashes) => {
                lines.push("You both changed:".into());
                lines.extend(clashes.iter().map(|c| format!("  {c}")));
                lines.push("Keep my changes: yours of these are saved, with the game's other changes.".into());
            }
            None if *gone => {
                lines.push("The game's file is gone: it was deleted since you opened it.".into());
                lines.push("Keep my changes: your whole file is saved again.".into());
            }
            None => {
                lines.push("The game's version can't be read to merge with yours.".into());
                lines.push("Keep my changes: your whole file is saved; the game's version goes into a backup.".into());
            }
        }
        lines.push("Use the game's: your changes to this file are dropped.".into());
        self.prompts.confirm = Some(Confirm {
            title: format!("The game changed {} since you opened it", kind.file_name()),
            lines,
            folded: Vec::new(),
            button: "Keep my changes",
            action: Action::Conflict { keep: true, resolve: resolve.clone() },
            alt: Some(("Use the game's", Action::Conflict { keep: false, resolve })),
            can_confirm: true,
            danger: false,
            red_alt: true,
        });
    }

    /// The confirm lines for the files a check `found` couldn't check: "<account>: <file>
    /// could not be checked: <why>".
    pub(super) fn unchecked_lines(&self, found: &Checked) -> Vec<String> {
        let line = |u: &osrs_sync::Unchecked| format!("{}: {} could not be checked: {}", self.accounts.label(&u.account), u.kind.file_name(), u.why);
        found.unchecked.iter().map(line).collect()
    }

    /// The confirm of a copy: the game files it replaces although they changed since the
    /// last copy, and those that could not be checked (`found`), first; the files, folded.
    /// When the source is open with unsaved edits in the files copied, it says they are
    /// not included, and offers to save them first ("Save and copy").
    pub(super) fn copy_confirm(&mut self, d: CopyDialog, ws: &Option<Workspace>, found: &Checked) {
        let to = d.ticked();
        let from = self.accounts.label(&d.from);
        let names: Vec<String> = to.iter().map(|t| self.accounts.label(t)).collect();
        let title = format!("Copy {from} to {}?", names.join(", "));
        let mut lines: Vec<String> = found
            .conflicts
            .iter()
            .map(|c| format!("{}: {} changed in the game since the last copy; copying replaces those changes", self.accounts.label(&c.account), c.kind.file_name()))
            .collect();
        lines.extend(self.unchecked_lines(found));
        let kinds = d.kinds();
        // Only edits in the files copied matter: of the source's game folder, or, copied
        // from its copy, of that copy open as a folder (Task 8 Minor 3).
        let of_source = |w: &Workspace| {
            Self::is_game_of(w, &d.from) || (d.from_copy.is_some() && matches!(&w.session.source, SaveTarget::Folder { dir, .. } if *dir == w.layout.current_copies(&d.from)))
        };
        let unsaved = ws.as_ref().filter(|w| w.session.dirty().iter().any(|k| kinds.contains(k)) && of_source(w));
        // Named by area: those of the files copied.
        let unsaved = unsaved.map(|w| area_list(&w.session.areas_unsaved().into_iter().filter(|a| kinds.contains(&a.file())).collect::<Vec<_>>()));
        if let Some(areas) = &unsaved {
            lines.push(format!("Unsaved changes in {areas} are not included."));
        }
        lines.push(BACKS_UP.into());
        // By target (the source is in the title): its name, then what it gets, in the
        // Copy dialog's words, the file after.
        let folded = names.iter().flat_map(|t| std::iter::once(format!("{t}:")).chain(kinds.iter().map(|&k| format!("  {} ({})", copy_words(k), k.file_name())))).collect();
        let op = SyncOp::Copy { from: d.from, to, kinds, from_copy: d.from_copy.is_some() };
        let (button, action, alt) = match unsaved {
            Some(_) => ("Save and copy", Action::SaveThen(op.clone()), Some(("Copy without them", Action::Sync(op)))),
            None => ("Copy", Action::Sync(op), None),
        };
        self.prompts.confirm = Some(Confirm { title, lines, folded, button, action, alt, can_confirm: true, danger: false, red_alt: false });
    }

    /// The confirm before `set` (a backup of `a`'s game files) is put back into the game:
    /// the files it holds, and that the game's current files are backed up first. If `a`
    /// is open with unsaved edits, the choice is "Save first" (then restore), "Discard and
    /// restore" or Cancel.
    /// `time`: the set's time as the list showed it (`set_time` from elsewhere).
    pub(crate) fn ask_restore_to_game(&mut self, ws: &Option<Workspace>, a: AccountId, set: BackupSet, whole: BackupSet, time: &str) {
        let name = self.accounts.label(&a);
        if let Some(why) = self.read_only_refusal(ws, std::slice::from_ref(&a)) {
            return self.refuse(format!("Restore {name}"), why);
        }
        let ticks = set.files.iter().map(|(k, _, size)| (set_file(*k, *size), true)).collect();
        let lines = vec![BACKS_UP.to_string()];
        let (time, title) = (time.to_string(), format!("Restore {name}'s files from {time} to the game?"));
        let (unsaved, shown) = match Self::open_for(ws, &a) {
            Some(w) => (w.session.areas_unsaved(), self.describe(&w.session.source, &w.layout, true)),
            None => (Vec::new(), String::new()),
        };
        self.prompts.restore = Some(RestoreDialog { account: a, set, whole, time, title, ticks, lines, unsaved, shown });
    }

    /// The restore dialog's answer: `choice`, the button pressed (see
    /// `RestoreDialog::actions`), or `None` for Cancel. The ticked files are restored, or
    /// saved first then restored.
    pub(crate) fn restore_answered(&mut self, ws: &Option<Workspace>, choice: Option<usize>) {
        let Some(d) = self.prompts.restore.take() else { return };
        let Some(i) = choice else { return };
        let only = d.ticked();
        if only.is_empty() {
            return;
        }
        // The whole set goes along: the prune afterwards keeps every file of it.
        let dirty = d.dirty();
        let (account, set, time) = (d.account, d.whole, d.time);
        let action = if dirty && i == 0 { Action::SaveThenRestore { account, set, only, time } } else { Action::Restore { account, set, only, time } };
        self.run(ws, action);
    }
}

/// Why a draft that could be restored can only be discarded or kept for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftBlock {
    /// Another source is open with unsaved edits: a restore would replace them.
    Busy,
    /// An old copy's draft, whose account's game has a (newer) draft of its own.
    Older,
}

/// The answer to the start-up question about a draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftAnswer {
    /// "Restore", or "Keep my changes" when the game changed what the draft changed too.
    Restore,
    /// "Use the game's": restores all but the files with clashes (`Found::Ready`'s
    /// `merged`), whose edits leave the draft. Files skipped for now stay drafted, so
    /// with nothing else to restore nothing opens; with nothing left at all it is
    /// "Discard draft".
    UseTheirs,
    /// "Discard draft".
    Discard,
    /// Cancel: this draft and the ones still to ask about are kept for the next start.
    Cancel,
}

impl Confirm {
    /// The second button's text, if it has one.
    pub(crate) fn alt_label(&self) -> Option<&'static str> {
        self.alt.as_ref().map(|a| a.0)
    }
}

impl Controller {
    /// The Copy dialog's Next (with one ticked): checks that the game is closed, then goes
    /// on (see `check_copy_closed`).
    pub(crate) fn copy_next(&mut self) {
        if let Some(d) = self.prompts.copy.take() {
            self.check_copy_closed(d);
        }
    }

    /// The `i`th backup set tapped in the Backups list: asks to restore it to the game.
    pub(crate) fn backup_chosen(&mut self, ws: &Option<Workspace>, i: usize) {
        let Some(d) = self.prompts.backups.take() else { return };
        let set = d.sets[i].clone();
        self.ask_restore_to_game(ws, d.account, set.clone(), set, &d.rows[i].time);
    }

    /// The Backups list's Force close (under a note that Back up now was refused while the
    /// game runs): the note goes, and the Force close confirm asks.
    pub(crate) fn backups_force_close(&mut self) {
        if let Some(d) = self.prompts.backups.as_mut() {
            d.note = None;
            d.force_close = false;
        }
        self.prompts.force_close = true;
    }

    /// The retention confirm's answer. "Delete old backups" (`go`) saves the setting and
    /// deletes the backups it listed, or brings the removed account back; Cancel keeps the
    /// old setting and every backup.
    pub(crate) fn retention_answered(&mut self, go: bool) {
        let Some(ask) = self.prompts.retention.take() else { return };
        if go {
            let shown = ask.doomed.into_iter().map(|b| b.path).collect();
            match ask.back {
                Some(a) => self.start_removal(&None, a, false, Some(shown)),
                None => self.start_retention(ask.keep, shown),
            }
        } else if matches!(self.remove_undo, RemoveUndo::PuttingBack(_)) {
            // A remove's Undo that asked first and was cancelled: a later plain Bring
            // back must not open the session that remove closed.
            self.remove_undo = RemoveUndo::Idle;
        }
    }

    /// The delete dialog's "Delete for good": refused if the account is open with unsaved
    /// changes; else it deletes, and only once that is done is the account's session
    /// closed (see `poll`).
    pub(crate) fn delete_confirmed(&mut self, ws: &Option<Workspace>) {
        let Some(d) = self.prompts.delete.take() else { return };
        if !self.refuse_if_unsaved(ws, &d.account) {
            self.start_delete(d.account, d.parts);
        }
    }

    /// The Force close confirm's answer: `go` force-stops the game in a job. Only the
    /// result is shown; the refused action is not retried.
    pub(crate) fn force_close_answered(&mut self, go: bool) {
        self.prompts.force_close = false;
        if go {
            self.names_next = false;
            self.start("Closing the game…", |fs| {
                let report = osrs_sync::force_close_game(fs);
                Job::Ran(Run { title: "Force close game".into(), at: stamp(), base: PathBuf::new(), result: Ok(report) }, None)
            });
        }
    }

    /// The confirm's answer: `choice`, the button chosen (0 the main one, 1 the `alt`), or
    /// `None` for Cancel, which only closes it. Discard drops the open session's edits here
    /// (it needs the workspace itself).
    pub(crate) fn confirm_answered(&mut self, ws: &mut Option<Workspace>, choice: Option<usize>, out: &mut Outcome) {
        let Some(c) = self.prompts.confirm.take() else { return };
        let action = match choice {
            Some(0) => c.action,
            Some(_) => c.alt.unwrap().1,
            None => return,
        };
        match action {
            Action::Close => self.close(ws, out),
            Action::DiscardThenCheckCopy(d) => {
                // The edits go now; the copy reads the target again once it has run.
                if let Some(w) = ws {
                    self.drafts.discarded(&w.session.source, w.session.revision());
                    w.session.discard();
                    out.opened = true;
                }
                self.check_copy(d);
            }
            a => self.run(ws, a),
        }
    }

    /// Why the asked draft can't be restored now (only discarded or kept), if so: the
    /// dialog offers only "Discard draft" then, and [`Self::draft_answered`] refuses a
    /// restore whoever asks (EC-7).
    pub(crate) fn draft_block(&self, ws: &Option<Workspace>) -> Option<DraftBlock> {
        let ask = self.prompts.draft.as_ref()?;
        let target = &ask.ws.session.source;
        if ws.as_ref().is_some_and(|w| !w.session.dirty().is_empty() && w.session.source != *target) {
            return Some(DraftBlock::Busy);
        }
        (ask.stored.draft.source != *target && self.drafts.has_named(target)).then_some(DraftBlock::Older)
    }

    /// The start-up question about a draft was answered (`prompts.draft`). Each answer but
    /// Cancel goes on to the next draft; Cancel keeps this draft and the rest. A restore
    /// that [`Self::draft_block`] refuses changes nothing: the question stays.
    pub(crate) fn draft_answered(&mut self, ws: &mut Option<Workspace>, answer: DraftAnswer, out: &mut Outcome) {
        if matches!(answer, DraftAnswer::Restore | DraftAnswer::UseTheirs) {
            if let Some(why) = self.draft_block(ws) {
                log::warn!("draft not restored: {why:?}");
                return;
            }
        }
        let Some(mut ask) = self.prompts.draft.take() else { return };
        let Found::Ready { apply, merged, skip, .. } = &ask.found else {
            assert!(!matches!(answer, DraftAnswer::Restore | DraftAnswer::UseTheirs), "Restore is offered only when ready");
            return self.draft_dropped(ws, ask, answer);
        };
        let clashing: Vec<FileKind> = merged.iter().filter(|(_, c)| !c.is_empty()).map(|(k, _)| *k).collect();
        let read_only: Vec<FileKind> = skip.iter().filter(|(_, s)| matches!(s, drafts::Skip::ReadOnly(_))).map(|(k, _)| *k).collect();
        let apply: Vec<FileKind> = match answer {
            DraftAnswer::UseTheirs => apply.iter().copied().filter(|k| !clashing.contains(k)).collect(),
            _ => apply.clone(),
        };
        if answer == DraftAnswer::UseTheirs {
            *ask.stored = self.drafts.drop_files(&ask.stored, &clashing);
        }
        match answer {
            // Only skipped files are left: they stay drafted for a later start.
            DraftAnswer::UseTheirs if apply.is_empty() => self.next_draft(ws),
            DraftAnswer::Restore | DraftAnswer::UseTheirs => {
                let mut new = *ask.ws;
                let bad = drafts::restore(&ask.stored.draft, &mut new.session, &apply);
                for k in bad {
                    log::warn!("draft: {} could not be read back, so it was left as it is", k.file_name());
                }
                self.drafts.adopt(&ask.stored, &new.session.source, new.session.revision());
                self.drafts.hold(&ask.stored.draft, &new.session.source, &read_only);
                match self.replace(ws, new, out) {
                    Some(note) => self.error = Some(note.shown),
                    // Open now as an Open makes it: the next start opens it.
                    None => {
                        if let Some(SaveTarget::Game(a)) = ws.as_ref().map(|w| w.session.source.clone()) {
                            self.remember_last(&a);
                        }
                    }
                }
                self.start_dir = None;
                self.next_draft(ws);
            }
            _ => self.draft_dropped(ws, ask, answer),
        }
    }

    /// A draft answered "Discard draft" or Cancel.
    fn draft_dropped(&mut self, ws: &mut Option<Workspace>, ask: DraftAsk, answer: DraftAnswer) {
        match answer {
            DraftAnswer::Restore | DraftAnswer::UseTheirs => unreachable!("not a drop"),
            DraftAnswer::Discard => {
                self.drafts.remove(&ask.stored);
                self.next_draft(ws);
            }
            DraftAnswer::Cancel => {
                // Cancel: this draft and the rest stay for the next start.
                self.draft_queue.clear();
                self.after_draft(ws);
            }
        }
    }
}

/// Where a copy's files come from and how fresh, for the Copy dialog of a source with no
/// game folder on this device: "From the phone's copy, last synced 17 Dec 21:40"
/// (the PC's copy for a PC account), in `tz`. `at`: when its files were last written,
/// the newest of them (`None`: not known).
pub(crate) fn copy_source_line<Tz: chrono::TimeZone>(place: osrs_sync::Place, at: Option<chrono::DateTime<chrono::Utc>>, now: chrono::DateTime<chrono::Utc>, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let side = if place == osrs_sync::Place::Pc { "the PC's copy" } else { "the phone's copy" };
    match at {
        Some(t) => format!("From {side}, last synced {}", when_stamp(t, now, tz, false)),
        None => format!("From {side} (when it was last synced is not known)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 8: the copy's source and freshness in local time (the year when it isn't this
    /// year's: a copy may be old), and plainly unknown without a time.
    #[test]
    fn copy_source_line_wording() {
        use chrono::TimeZone;
        let cet = chrono::FixedOffset::east_opt(3600).unwrap();
        let at = chrono::Utc.with_ymd_and_hms(2026, 12, 17, 20, 40, 0).unwrap();
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 21, 10, 0, 0).unwrap();
        assert_eq!(copy_source_line(osrs_sync::Place::U0, Some(at), now, &cet), "From the phone's copy, last synced 17 Dec 21:40");
        assert_eq!(copy_source_line(osrs_sync::Place::U10, Some(at), now, &cet), "From the phone's copy, last synced 17 Dec 21:40");
        assert_eq!(copy_source_line(osrs_sync::Place::Pc, Some(at), now, &cet), "From the PC's copy, last synced 17 Dec 21:40");
        // 23:30 UTC on 31 Dec is already the next year there.
        let late = chrono::Utc.with_ymd_and_hms(2025, 12, 31, 23, 30, 0).unwrap();
        assert_eq!(copy_source_line(osrs_sync::Place::U0, Some(late), now, &cet), "From the phone's copy, last synced 1 Jan 00:30");
        let old = chrono::Utc.with_ymd_and_hms(2025, 12, 17, 20, 40, 0).unwrap();
        assert_eq!(copy_source_line(osrs_sync::Place::Pc, Some(old), now, &cet), "From the PC's copy, last synced 17 Dec 2025 21:40");
        assert_eq!(copy_source_line(osrs_sync::Place::Pc, None, now, &cet), "From the PC's copy (when it was last synced is not known)");
    }

    /// R3-UI-9: a backup's size reads at a glance: bytes below 1 KB, else KB or MB with
    /// one decimal (1 KB = 1024 bytes), never a long run of digits.
    #[test]
    fn sizes_read_at_a_glance() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1024), "1.0 KB");
        assert_eq!(size_text(16_767), "16.4 KB");
        assert_eq!(size_text(1_048_575), "1.0 MB", "never 1024.0 KB");
        assert_eq!(size_text(1_048_576), "1.0 MB");
        assert_eq!(set_file(FileKind::EntrySwaps, 16_767), "entryswaps.dat (16.4 KB)");
    }

    /// The backups that go (oldest … newest, or the one time), or none, then what is kept,
    /// if anything.
    #[test]
    fn backups_summary_wording() {
        let (l, a) = (Layout::android_default(), AccountId::fixture(osrs_sync::Place::U0));
        let dir = l.backup_dir_for(&a);
        let summary = |names: &[&str]| {
            let fs = osrs_sync::MemFs::new();
            let d = dir.to_string_lossy().replace('\\', "/");
            fs.mkdir(&d);
            for n in names {
                fs.put(&format!("{d}/{n}"), b"x");
            }
            backups_summary("f/", &osrs_sync::backups_to_delete(&fs, &dir).unwrap())
        };
        let t = |n: &str| when_stamp(osrs_sync::parse_backup_folder(n).unwrap().0, chrono::Utc::now(), &chrono::Local, false);
        let (a1, b1, c1) = ("2026-11-01_10-00-00Z", "2026-12-05_10-00-00Z", "2026-12-05_10-00-00Z_2");
        assert_eq!(summary(&[]), "f/: no backups");
        assert_eq!(summary(&[".2026-11-01_10-00-00Z.osrs-tmp/entryswaps.dat"]), "f/: no backups", "the app's leftover goes, unnamed");
        assert_eq!(summary(&["notes.txt"]), "f/: no backups. 1 other file is kept.");
        assert_eq!(summary(&["old/entryswaps_20261101_100000Z.dat", "x/y.txt"]), "f/: no backups. 2 other folders are kept.");
        let sets = [&format!("{b1}/entryswaps.dat"), "notes.txt", &format!("{a1}/preferences2.dat"), &format!("{c1}/entryswaps.dat"), "x/y.txt"].map(|s| s.to_string());
        let got = summary(&sets.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!(got, format!("f/: 3 backups, {} … {}. 2 other files and folders are kept.", t(a1), t(b1)));
        assert_eq!(summary(&[&format!("{a1}/entryswaps.dat")]), format!("f/: 1 backup, {}", t(a1)), "one time, once");
        assert_eq!(summary(&[&format!("{a1}/notes.txt")]), "f/: no backups. 1 other folder is kept.", "a set's name holding no game file");
    }

    /// Sets of one second with the same files are one row (the lowest round); different
    /// bytes, another second or another kind of file keep them apart.
    #[test]
    fn same_second_same_files_collapse() {
        let (l, a) = (Layout::android_default(), AccountId::fixture(osrs_sync::Place::U0));
        let fs = osrs_sync::MemFs::new();
        let dir = l.backup_dir_for(&a).to_string_lossy().replace('\\', "/");
        let put = |name: &str, bytes: &[u8]| fs.put(&format!("{dir}/{name}"), bytes);
        put("2026-12-07_10-00-00Z/entryswaps.dat", b"same");
        put("2026-12-07_10-00-00Z_2/entryswaps.dat", b"same");
        put("2026-12-07_10-00-01Z/entryswaps.dat", b"same");
        put("2026-12-07_10-00-02Z/entryswaps.dat", b"one");
        put("2026-12-07_10-00-02Z_2/entryswaps.dat", b"two");
        let rows = collapse_same_state(&fs, osrs_sync::list_backups_strict(&fs, &l, &a).unwrap());
        let got: Vec<(String, u32)> = rows.iter().map(|s| (osrs_sync::shown_time(s.at), s.round)).collect();
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(got.iter().filter(|(t, _)| t.ends_with(":00")).collect::<Vec<_>>().len(), 1, "{got:?}");
        assert!(got.iter().any(|(t, r)| t.ends_with(":00") && *r == 1), "{got:?}");
        assert_eq!(got.iter().filter(|(t, _)| t.ends_with(":02")).count(), 2, "different bytes stay: {got:?}");
    }

    /// A set made at `at` (UTC "YYYY-MM-DD_HH-MM-SSZ"), round `round`, with `origin` and
    /// one entryswaps.dat of `size` bytes.
    fn set_at(at: &str, round: u32, origin: Option<osrs_sync::Origin>) -> BackupSet {
        let at = osrs_sync::parse_backup_folder(at).unwrap().0;
        BackupSet { at, round, dir: std::path::PathBuf::from("b"), origin, markers: Vec::new(), files: vec![(FileKind::EntrySwaps, std::path::PathBuf::from("b/entryswaps.dat"), 10)] }
    }

    /// Seconds only on the rows whose minute (in the zone) another row shares; a second
    /// round of one second keeps " (2)".
    #[test]
    fn rows_add_seconds_only_within_a_minute() {
        let cet = chrono::FixedOffset::east_opt(3600).unwrap();
        let now = osrs_sync::parse_backup_folder("2026-12-21_10-00-00Z").unwrap().0;
        let sets = [
            set_at("2026-12-17_11-58-30Z", 2, None),
            set_at("2026-12-17_11-58-30Z", 1, None),
            set_at("2026-12-17_11-58-04Z", 1, None),
            set_at("2026-12-17_11-57-59Z", 1, None),
            set_at("2025-12-17_11-58-04Z", 1, None),
        ];
        let own = AccountId::fixture(osrs_sync::Place::U0);
        let rows = backup_rows(&sets, &[], &own, &|_| "N".into(), now, &cet);
        let times: Vec<&str> = rows.iter().map(|r| r.time.as_str()).collect();
        assert_eq!(times, ["17 Dec 12:58:30 (2)", "17 Dec 12:58:30", "17 Dec 12:58:04", "17 Dec 12:57", "17 Dec 2025 12:58"]);
        assert!(rows.iter().all(|r| r.origin.is_none() && r.same == [false]), "no record, nothing compared");
    }

    /// What made a set, in words; a set without the record says nothing.
    #[test]
    fn origin_is_worded() {
        use osrs_sync::{Origin, Place};
        let cet = chrono::FixedOffset::east_opt(3600).unwrap();
        let now = osrs_sync::parse_backup_folder("2026-12-21_10-00-00Z").unwrap().0;
        let (own, alt) = (AccountId::fixture(Place::U0), AccountId::fixture(Place::U10));
        let label = |a: &AccountId| if *a == alt { "Test Alt · Work".to_string() } else { "Test Main · Personal".to_string() };
        let word = |o: Option<Origin>| origin_text(o.as_ref(), &own, &label, now, &cet);
        assert_eq!(word(Some(Origin::Save)).as_deref(), Some("Before Save"));
        assert_eq!(word(Some(Origin::BackUpNow)).as_deref(), Some("Back up now"));
        assert_eq!(word(Some(Origin::CopyFrom(alt.clone()))).as_deref(), Some("Before Copy from Test Alt · Work"));
        // Copy from this account backs up its own copies first (before they are refreshed).
        assert_eq!(word(Some(Origin::CopyFrom(own.clone()))).as_deref(), Some("Before Copy from this account"));
        let at = osrs_sync::parse_backup_folder("2026-12-17_11-58-04Z").unwrap().0;
        assert_eq!(word(Some(Origin::Restore(at))).as_deref(), Some("Before restore of 17 Dec 12:58"));
        assert_eq!(word(None), None);
    }

    /// "same as now": the game's files are read once; a backup file only when its size is
    /// the game file's, and only in the newest `SAME_CHECK_SETS` sets.
    #[test]
    fn same_as_now_reads_only_equal_sizes() {
        use osrs_sync::Place;
        let (l, a) = (Layout::android_default(), AccountId::fixture(Place::U0));
        let fs = osrs_sync::Counting::new(osrs_sync::MemFs::new());
        let base = a.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        fs.inner.put(&format!("{base}/entryswaps.dat"), b"swaps");
        fs.inner.put(&format!("{base}/preferences2.dat"), b"prefs");
        let dir = l.backup_dir_for(&a).to_string_lossy().replace('\\', "/");
        let put = |name: &str, bytes: &[u8]| fs.inner.put(&format!("{dir}/{name}"), bytes);
        // Newest first: the same files; a same-size different one; other sizes.
        put("2026-12-07_10-00-03Z/entryswaps.dat", b"swaps");
        put("2026-12-07_10-00-03Z/preferences2.dat", b"prefs");
        put("2026-12-07_10-00-02Z/entryswaps.dat", b"SWAPS");
        put("2026-12-07_10-00-02Z/preferences2.dat", b"older prefs");
        put("2026-12-07_10-00-01Z/entryswaps.dat", b"swaps, longer");
        for i in 0..SAME_CHECK_SETS {
            put(&format!("2026-12-06_10-00-{i:02}Z/entryswaps.dat"), b"swaps");
        }
        let sets = osrs_sync::list_backups_strict(&fs.inner, &l, &a).unwrap();
        fs.reset();
        let current = game_files_now(&fs, &l, &a);
        assert!(fs.of("read") <= 3, "the game's files read once: {:?}", fs.calls());
        assert_eq!(current.len(), 2);
        fs.reset();
        let same = same_as_now(&fs, &current, &sets);
        assert_eq!(same[0], [true, true], "the same bytes");
        assert_eq!(same[1], [false, false], "same size, other bytes; another size");
        assert_eq!(same[2], [false]);
        assert_eq!(same.len(), sets.len());
        assert!(same[3..SAME_CHECK_SETS].iter().all(|s| s == &[true]), "{same:?}");
        assert!(same[SAME_CHECK_SETS..].iter().all(|s| s == &[false]), "older rows: nothing compared");
        // Read: the two equal ones, the same-size one, and the newest 20's others (17).
        assert_eq!(fs.calls(), [("read", 2 + 1 + (SAME_CHECK_SETS - 3))].into_iter().collect(), "only equal sizes, only the newest {SAME_CHECK_SETS}");
    }
}
