//! Drafts of unsaved edits (accounts spec addendum 2026-12-09): written while edits are
//! unsaved and on close, removed by Save and Discard, and offered back at the next start.
//! Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, dirty_main_copy, dirty_main_game, open_game, phone_on, press_last};
use super::*;
use crate::drafts::Draft;
use osrs_formats::Prefs;
use osrs_sync::SaveTarget;
use std::sync::Arc;

/// The draft file of the main account's session (the one the tests edit).
fn draft_file(h: &AppHarness) -> PathBuf {
    file_of(h, &main_source())
}

fn file_of(h: &AppHarness, source: &SaveTarget) -> PathBuf {
    crate::drafts::dir_for(&app(h).cache_dir).join(crate::drafts::file_name_of(source))
}

fn draft(h: &AppHarness) -> Option<Draft> {
    std::fs::read(draft_file(h)).ok().map(|b| Draft::parse(&b).unwrap())
}

/// Closes the app as the desktop window does (eframe's `on_exit`).
fn close(h: &mut AppHarness) {
    eframe::App::on_exit(h.state_mut().as_mut().unwrap());
}

fn main() -> AccountId {
    AccountId::fixture(Place::U0)
}

/// The main account's game files: the session the tests edit.
fn main_source() -> SaveTarget {
    SaveTarget::Game(main())
}

/// A draft's time (local, as written) as the start-up question shows it: "17 Dec 12:58".
fn draft_shown(at: chrono::NaiveDateTime) -> String {
    use chrono::TimeZone;
    let utc = chrono::Local.from_local_datetime(&at).earliest().unwrap().with_timezone(&chrono::Utc);
    crate::controller::when_stamp(utc, chrono::Utc::now(), &chrono::Local, false)
}

fn hides_unsaved(s: &crate::session::Session) -> bool {
    s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test")
}

#[test]
fn close_writes_the_draft_of_unsaved_edits_only() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("draft-close-clean", fs, l);
    close(&mut h);
    assert!(draft(&h).is_none(), "nothing unsaved: no draft");
    let (mut h, _fs, _l) = dirty_main_game("draft-close");
    close(&mut h);
    let d = draft(&h).expect("a draft");
    assert_eq!(d.source, main_source());
    assert_eq!(d.shown, "Test Main · Personal", "named by its account only");
    assert_eq!(d.files.iter().map(|f| f.kind).collect::<Vec<_>>(), vec![FileKind::Preferences2]);
    assert!(Prefs::parse(&d.files[0].bytes).unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test"));
}

/// While edits are unsaved, a draft is written without a close: within 30 s of the
/// frame clock (0.1 s a step), and again for newer edits no sooner than 30 s after.
/// The frame clock stops in the frame that starts the write, and stays still while the
/// test waits for the writer thread (V-4: a slow thread on a loaded machine would
/// otherwise run the clock on to the next write).
#[test]
fn unsaved_edits_are_drafted_at_most_every_30_s() {
    let (mut h, _fs, _l) = dirty_main_game("draft-periodic");
    let keeper = app(&h).drafts.clone();
    let mut steps = 0;
    while keeper.writes_started_for_test() == 0 && steps < 301 {
        h.run_steps(1);
        steps += 1;
    }
    assert_eq!(keeper.writes_started_for_test(), 1, "within 30 s ({steps} steps)");
    wait_still(&mut h, "the draft is written", |h| draft(h).is_some());
    let first = draft(&h).unwrap().files;
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Newer edit".into()));
    h.run_steps(200);
    assert_eq!(keeper.writes_started_for_test(), 1, "not again within 30 s");
    assert_eq!(draft(&h).unwrap().files, first, "not again within 30 s");
    crate::test_support::wait_until("the newer edits are drafted", || {
        h.run_steps(1);
        draft(&h).unwrap().files != first
    });
}

/// A draft that can't be written (full storage, say) is shown once, as a failure that
/// stays, however often the write is tried again; the next write that works takes it
/// down.
#[test]
fn a_draft_that_cannot_be_written_shows_one_toast() {
    let (mut h, _fs, _l) = dirty_main_game("draft-unwritable");
    let dir = crate::drafts::dir_for(&app(&h).cache_dir);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
    // A file where the drafts folder goes: no draft can be written in it.
    std::fs::write(&dir, b"not a folder").unwrap();
    let told = |h: &AppHarness| app(h).toasts.texts_for_test().iter().filter(|t| t.contains("can't be kept as a draft")).count();
    // The write is started within 30 s of the frame clock (counted in the frame that
    // starts it, as in `unsaved_edits_are_drafted_at_most_every_30_s`); how soon the
    // writer thread then fails is the machine's speed, not the app's: waited for
    // without a step budget.
    let keeper = app(&h).drafts.clone();
    let mut steps = 0;
    while keeper.writes_started_for_test() == 0 && steps < 301 {
        h.run_steps(1);
        steps += 1;
    }
    assert_eq!(keeper.writes_started_for_test(), 1, "within 30 s ({steps} steps)");
    crate::test_support::wait_until("the failure is shown", || {
        h.run_steps(1);
        told(&h) > 0
    });
    assert_eq!(told(&h), 1);
    assert!(app(&h).toasts.texts_for_test().iter().any(|t| t.starts_with("Unsaved changes can't be kept as a draft: ")), "{:?}", app(&h).toasts.texts_for_test());
    h.run_steps(600);
    assert_eq!(told(&h), 1, "still one after 60 s more");
    std::fs::remove_file(&dir).unwrap();
    crate::test_support::wait_until("the toast goes after the next write", || {
        h.run_steps(1);
        told(&h) == 0
    });
    assert!(draft(&h).is_some(), "written");
}

#[test]
fn save_removes_the_draft() {
    let (mut h, _fs, _l) = dirty_main_game("draft-save");
    close(&mut h);
    assert!(draft(&h).is_some());
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved");
    assert!(draft(&h).is_none(), "the draft is gone");
    close(&mut h);
    assert!(draft(&h).is_none(), "and not written again");
}

#[test]
fn discard_removes_the_draft() {
    let (mut h, _fs, _l) = dirty_main_game("draft-discard");
    close(&mut h);
    assert!(draft(&h).is_some());
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(draft(&h).is_none());
}

/// The main account's game files open with an unsaved edit, closed with their draft
/// written, then a new start (another harness) on the same files with that draft, waiting
/// at the start-up question.
fn restart_with_draft(tag: &str, before_start: impl FnOnce(&MemFs, &Layout)) -> (AppHarness, Arc<MemFs>, Layout, Draft) {
    restart_with_draft_of(tag, |_| {}, before_start)
}

/// [`restart_with_draft`], with `edit` made to the session too before the close.
fn restart_with_draft_of(tag: &str, edit: impl FnOnce(&mut Workspace), before_start: impl FnOnce(&MemFs, &Layout)) -> (AppHarness, Arc<MemFs>, Layout, Draft) {
    restart_with_draft_last(tag, edit, before_start, None)
}

/// [`restart_with_draft_of`], with `last` as the account opened live last time.
fn restart_with_draft_last(
    tag: &str,
    edit: impl FnOnce(&mut Workspace),
    before_start: impl FnOnce(&MemFs, &Layout),
    last: Option<AccountId>,
) -> (AppHarness, Arc<MemFs>, Layout, Draft) {
    restart_from(tag, dirty_main_game, edit, before_start, last, None)
}

/// The session `dirty` opens with an unsaved edit (and `edit` made to it), closed with its
/// draft written (named `shown` instead, when given: a draft's name may differ from how the
/// source is named now), then a
/// new start (another harness) on the same files with that draft and `last` as the account
/// opened live last time, waiting at the start-up question.
fn restart_from(
    tag: &str,
    dirty: fn(&str) -> (AppHarness, Arc<MemFs>, Layout),
    edit: impl FnOnce(&mut Workspace),
    before_start: impl FnOnce(&MemFs, &Layout),
    last: Option<AccountId>,
    shown: Option<&str>,
) -> (AppHarness, Arc<MemFs>, Layout, Draft) {
    restart_with(tag, dirty, edit, before_start, last, |d| {
        if let Some(s) = shown {
            d.shown = s.into();
        }
    })
}

/// [`restart_from`], with `fix` made to the draft before the new start.
fn restart_with(
    tag: &str,
    dirty: fn(&str) -> (AppHarness, Arc<MemFs>, Layout),
    edit: impl FnOnce(&mut Workspace),
    before_start: impl FnOnce(&MemFs, &Layout),
    last: Option<AccountId>,
    fix: impl FnOnce(&mut Draft),
) -> (AppHarness, Arc<MemFs>, Layout, Draft) {
    let (mut h, fs, l) = dirty(&format!("{tag}-before"));
    edit(h.state_mut().as_mut().unwrap().ws.as_mut().unwrap());
    h.run_steps(1);
    close(&mut h);
    let source = app(&h).ws.as_ref().unwrap().session.source.clone();
    let mut d = Draft::parse(&std::fs::read(file_of(&h, &source)).unwrap()).unwrap();
    fix(&mut d);
    drop(h);
    // The account the next start opens is the test's `last` only (not the one the first
    // run opened, which its settings file keeps).
    fs.remove(&l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/"));
    before_start(&fs, &l);
    let mut h = harness(tag, vec2(412.0, 915.0));
    let file = file_of(&h, &source);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, d.to_bytes().unwrap()).unwrap();
    let a = h.state_mut().as_mut().unwrap();
    a.ws = None;
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs.clone(), l.clone());
    a.ctl.set_last_account_for_test(last);
    a.begin(None);
    wait_idle(&mut h);
    (h, fs, l, d)
}

fn question(d: &Draft) -> String {
    format!("Restore unsaved changes to Test Main · Personal from {}?", draft_shown(d.at))
}

#[test]
fn start_up_restores_the_edits_as_unsaved_on_the_same_source() {
    let (mut h, _fs, _l, d) = restart_with_draft("draft-restore", |_, _| {});
    assert!(h.query_by_label(&question(&d)).is_some(), "asked at start");
    assert!(h.query_by_label(crate::ui::accounts::DRAFT_CHANGED).is_none(), "the files are as the draft found them");
    assert!(app(&h).ws.is_none(), "nothing opened before the answer");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert_eq!(s.source, main_source());
    assert_eq!(s.dirty(), vec![FileKind::Preferences2], "unsaved");
    assert!(hides_unsaved(s));
    assert!(h.query_by_label("• 1 change").is_some(), "the count shows");
    assert!(draft(&h).is_some(), "kept until Save or Discard");
    // The restored edits are this run's: Discard removes their draft.
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(draft(&h).is_none());
}

/// ACC-M6: the draft question names the unsaved changes by area, as the change sheet
/// does; the file names are only in the folded detail.
#[test]
fn draft_prompt_names_areas() {
    let (h, _fs, _l, d) = restart_from("draft-areas", dirty_main_game, rename_first_tag, |_, _| {}, None, None);
    assert!(h.query_by_label(&question(&d)).is_some(), "asked at start");
    assert!(h.query_by_label("Unsaved: Bank tags and Ground items").is_some(), "by area");
    assert!(h.query_by_label_contains(".dat").is_none(), "no file names shown");
}

/// A restored draft of an account's game files makes that account the one the next start
/// opens, as opening it does.
#[test]
fn restoring_a_draft_remembers_its_account() {
    let (mut h, _fs, _l, _d) = restart_with_draft("draft-last-account", |_, _| {});
    assert_eq!(app(&h).ctl.last_account(), None, "none remembered before");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(app(&h).ctl.last_account(), Some(&AccountId::fixture(Place::U0)));
}

/// The game changes the main account's preferences2.dat: `f` on it as it is now.
fn game_changes_prefs(fs: &MemFs, l: &Layout, f: impl FnOnce(&mut Prefs)) {
    let p = game_file(l, FileKind::Preferences2);
    let mut prefs = Prefs::parse(&fs.get(&p).unwrap()).unwrap();
    f(&mut prefs);
    fs.put(&p, &prefs.to_bytes().unwrap());
}

fn hides(s: &crate::session::Session, name: &str) -> bool {
    s.prefs().ok().unwrap().hidden_ground_items().iter().any(|n| n == name)
}

fn first_tag(s: &crate::session::Session) -> String {
    osrs_formats::read_tags(s.prefs().ok().unwrap()).unwrap()[0].name.clone()
}

/// The draft's edit renames the first bank tag to "Zz mine".
fn rename_first_tag(w: &mut Workspace) {
    crate::test_support::edit_prefs(&mut w.session, crate::session::Area::BankTags, |p| {
        let mut t = osrs_formats::read_tags(p).unwrap();
        t[0].name = "Zz mine".into();
        osrs_formats::write_tags(p, &t).unwrap();
    });
}

/// The game changed the file since the draft: Restore merges, as Keep my changes does. The
/// draft's edit goes over the game's newer file, whose own change stays; nothing to ask,
/// and the session reads the game's file as it is now (so Save doesn't ask again).
#[test]
fn draft_restore_keeps_the_games_newer_settings() {
    let (mut h, fs, l, d) = restart_with_draft("draft-merge", |fs, l| game_changes_prefs(fs, l, |p| p.hidden_ground_items_mut().push("Newer on disk".into())));
    assert!(h.query_by_label(&question(&d)).is_some());
    assert!(h.query_by_label(crate::ui::accounts::DRAFT_CHANGED).is_none(), "not put over the newer file");
    assert!(h.query_by_label(&crate::ui::accounts::draft_merged(FileKind::Preferences2)).is_some(), "said it is merged");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert!(hides_unsaved(s), "the draft's edit");
    assert!(hides(s, "Newer on disk"), "the game's newer change");
    assert_eq!(s.dirty(), vec![FileKind::Preferences2], "unsaved");
    assert_eq!(s.original(FileKind::Preferences2), fs.get(&game_file(&l, FileKind::Preferences2)).as_deref(), "measured against the game's file now");
    assert!(draft(&h).is_some(), "kept until Save or Discard");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(app(&h).ctl.prompts.confirm.is_none(), "no conflict asked");
    let saved = Prefs::parse(&fs.get(&game_file(&l, FileKind::Preferences2)).unwrap()).unwrap();
    assert!(saved.hidden_ground_items().iter().any(|n| n == "Unsaved test") && saved.hidden_ground_items().iter().any(|n| n == "Newer on disk"), "both saved");
    assert!(draft(&h).is_none(), "the draft is gone");
}

/// The game renames the first bank tag to "Zz theirs" (a clash with [`rename_first_tag`])
/// and hides an item.
fn game_clashes(fs: &MemFs, l: &Layout) {
    game_changes_prefs(fs, l, |p| {
        let mut t = osrs_formats::read_tags(p).unwrap();
        t[0].name = "Zz theirs".into();
        osrs_formats::write_tags(p, &t).unwrap();
        p.hidden_ground_items_mut().push("Newer on disk".into());
    })
}

/// The draft's edits: [`rename_first_tag`], and a swap line "Zz drafted".
fn tag_and_swap(w: &mut Workspace) {
    rename_first_tag(w);
    crate::test_support::edit_swaps(&mut w.session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz drafted,Drop")));
}

fn has_swap(s: &crate::session::Session, name: &str) -> bool {
    s.swaps().ok().unwrap().lines.iter().any(|l| l.name == name)
}

/// "Use the game's" drops only the clashing file's edits. Another file the game changed
/// too (entryswaps.dat, merged cleanly) is restored; the draft on disk keeps only it.
#[test]
fn use_the_games_restores_the_other_files() {
    let (mut h, _fs, _l, _d) = restart_with("draft-theirs-rest", dirty_main_game, tag_and_swap, |fs, l| {
        game_clashes(fs, l);
        let p = game_file(l, FileKind::EntrySwaps);
        let mut f = osrs_formats::SwapFile::parse(&fs.get(&p).unwrap()).unwrap();
        f.upsert(osrs_formats::SwapLine::from_csv("Zz the game's,Drop"));
        fs.put(&p, &f.to_bytes().unwrap());
    }, None, |_| {});
    assert!(h.query_by_label(&crate::ui::accounts::draft_merged(FileKind::EntrySwaps)).is_some(), "the swaps merge cleanly");
    press_label(&mut h, "Use the game's");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert!(has_swap(s, "Zz drafted") && has_swap(s, "Zz the game's"), "the swap file merged");
    assert_eq!(first_tag(s), "Zz theirs", "the game's tag");
    assert!(hides(s, "Newer on disk"));
    assert_eq!(s.dirty(), vec![FileKind::EntrySwaps], "only the swaps unsaved");
    let kinds: Vec<FileKind> = draft(&h).expect("kept").files.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec![FileKind::EntrySwaps], "the dropped edits are gone from the draft too");
}

/// "Use the game's" with the only other drafted file unreadable now (cut short, say,
/// while the game writes it): nothing is opened, and the draft keeps that file's edits
/// for a later start; only the clashing file's are dropped.
#[test]
fn use_the_games_keeps_the_skipped_files_drafted() {
    let (mut h, _fs, _l, _d) = restart_with("draft-theirs-skip", dirty_main_game, tag_and_swap, |fs, l| {
        game_clashes(fs, l);
        fs.put(&game_file(l, FileKind::EntrySwaps), b"\xff\xfe not swaps");
    }, None, |_| {});
    assert!(h.query_by_label_contains("entryswaps.dat is not restored").is_some(), "the skipped file is named");
    press_label(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "nothing to restore now: nothing opened");
    let d = draft(&h).expect("the draft is kept");
    assert_eq!(d.files.iter().map(|f| f.kind).collect::<Vec<_>>(), vec![FileKind::EntrySwaps], "with only the skipped file's edits");
    assert!(osrs_formats::SwapFile::parse(&d.files[0].bytes).unwrap().lines.iter().any(|l| l.name == "Zz drafted"));
}

/// The draft and the game changed the same tag: the question names it, as Keep my changes
/// does. "Keep my changes" restores the draft's tag with the game's other changes; "Use
/// the game's" drops the draft's edits to the file.
#[test]
fn draft_restore_asks_on_a_clash() {
    let clash = |fs: &MemFs, l: &Layout| {
        game_changes_prefs(fs, l, |p| {
            let mut t = osrs_formats::read_tags(p).unwrap();
            t[0].name = "Zz theirs".into();
            osrs_formats::write_tags(p, &t).unwrap();
            p.hidden_ground_items_mut().push("Newer on disk".into());
        })
    };
    let (mut h, _fs, _l, d) = restart_with_draft_of("draft-clash-keep", rename_first_tag, clash);
    assert!(h.query_by_label(&question(&d)).is_some());
    assert!(h.query_by_label("You both changed:").is_some());
    assert!(h.query_by_label("  bank tag \"Zz mine\" (the game's: \"Zz theirs\")").is_some(), "the clash named");
    assert!(h.query_by_label("Keep my changes: yours of these are restored, with the game's other changes.").is_some());
    assert!(h.query_by_label("Use the game's: your draft's changes to preferences2.dat are dropped.").is_some());
    assert!(h.query_by_label("Restore").is_none(), "the two answers instead");
    press_label(&mut h, "Keep my changes");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert_eq!(first_tag(s), "Zz mine", "the draft's");
    assert!(hides_unsaved(s) && hides(s, "Newer on disk"), "the rest of both");
    assert_eq!(s.dirty(), vec![FileKind::Preferences2]);
    assert!(draft(&h).is_some());

    let (mut h, _fs, _l, _d) = restart_with_draft_of("draft-clash-theirs", rename_first_tag, clash);
    press_label(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert!(app(&h).ws.is_none(), "nothing left to restore: nothing opened");
    assert!(draft(&h).is_none(), "the draft is gone, as with Discard draft");
}

/// A draft of format 1 has no opened-from bytes to merge against: Restore puts its edits
/// over the newer file, and says so.
#[test]
fn start_up_says_when_the_source_changed_since() {
    let (mut h, fs, l, d) = restart_with(
        "draft-changed",
        dirty_main_game,
        |_| {},
        |fs, l| game_changes_prefs(fs, l, |p| p.hidden_ground_items_mut().push("Newer on disk".into())),
        None,
        |d| d.files.iter_mut().for_each(|f| f.opened = None),
    );
    assert!(h.query_by_label(&question(&d)).is_some());
    assert!(h.query_by_label(crate::ui::accounts::DRAFT_CHANGED).is_some(), "the note");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(hides_unsaved(s), "the draft over the newer file");
    assert!(!hides(s, "Newer on disk"), "the whole file, as before");
    assert_eq!(s.dirty(), vec![FileKind::Preferences2]);
    let _ = (fs, l);
}

#[test]
fn discard_draft_deletes_it_and_opens_nothing() {
    let (mut h, _fs, _l, _d) = restart_with_draft("draft-discard-draft", |_, _| {});
    press_label(&mut h, "Discard draft");
    wait_idle(&mut h);
    assert!(draft(&h).is_none());
    assert!(app(&h).ws.is_none());
    assert!(h.query_all_by_label("Open Test Main · Personal").next().is_some(), "the accounts are read after the answer");
}

#[test]
fn cancel_keeps_the_draft() {
    let (mut h, _fs, _l, d) = restart_with_draft("draft-cancel", |_, _| {});
    press_label(&mut h, "Cancel");
    wait_idle(&mut h);
    assert!(h.query_by_label(&question(&d)).is_none(), "closed");
    assert!(draft(&h).is_some(), "kept");
    assert!(app(&h).ws.is_none());
}

#[test]
fn a_gone_source_offers_only_discard_draft() {
    let (mut h, _fs, _l, d) = restart_with_draft("draft-gone", remove_main_game);
    let title = format!("Unsaved changes to Test Main · Personal from {}", draft_shown(d.at));
    assert!(h.query_by_label(&title).is_some(), "said so");
    assert!(h.query_by_label("Test Main · Personal is no longer there, so they can't be restored.").is_some());
    assert!(h.query_by_label("Restore").is_none(), "nothing to restore into");
    press_label(&mut h, "Discard draft");
    wait_idle(&mut h);
    assert!(draft(&h).is_none());
}

/// A damaged draft never stops the start: no question, the accounts are read.
#[test]
fn a_damaged_draft_is_ignored_at_start() {
    let (fs, l) = accounts_fs();
    let mut h = harness("draft-damaged", vec2(412.0, 915.0));
    let file = draft_file(&h);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"not a draft").unwrap();
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.begin(None);
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("Restore unsaved changes").is_none());
    assert!(h.query_all_by_label("Open Test Main · Personal").next().is_some(), "started as usual");
}

/// The main account's game file `k`, as the in-memory folders name it.
fn game_file(l: &Layout, k: FileKind) -> String {
    main().base(l).unwrap().join(k.file_name()).to_string_lossy().replace('\\', "/")
}

/// Removes every file of the main account's game folder.
fn remove_main_game(fs: &MemFs, l: &Layout) {
    for k in FileKind::ALL {
        fs.remove(&game_file(l, k));
    }
}

/// A drafted file the game's files now hold in a form the editor doesn't understand is
/// not restored, and is named; Save then leaves it as it is.
#[test]
fn restore_leaves_out_a_file_not_understood_now_and_save_leaves_it() {
    const UNKNOWN: &[u8] = b"\x06\x00\x00rest of an unknown file";
    let swap = |w: &mut Workspace| crate::test_support::edit_swaps(&mut w.session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz drafted,Drop")));
    let (mut h, fs, l, d) = restart_with_draft_of("draft-locked", swap, |fs, l| fs.put(&game_file(l, FileKind::Preferences2), UNKNOWN));
    assert_eq!(d.files.len(), 2);
    assert!(h.query_by_label(&question(&d)).is_some());
    assert!(h.query_by_label_contains("preferences2.dat is not restored: it can't be edited now (").is_some(), "named before the choice");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert_eq!(s.dirty(), vec![FileKind::EntrySwaps], "only the file understood now");
    assert!(s.locked_reason(FileKind::Preferences2).is_some(), "still locked");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_file(&l, FileKind::Preferences2)).unwrap(), UNKNOWN, "never written");
    let lines = app(&h).ctl.run_lines_for_test(0);
    assert!(lines.iter().any(|x| x.starts_with("Left as is (not understood): preferences2.dat")), "{lines:?}");
    assert!(lines.iter().any(|x| x.starts_with("edited entryswaps.dat -> current/")), "{lines:?}");
}

/// A drafted file that was there when the draft was made and is gone now is not made
/// again; with nothing left to restore, only "Discard draft" is offered.
#[test]
fn a_file_gone_since_is_not_restored() {
    let (h, _fs, _l, d) = restart_with_draft("draft-file-gone", |fs, l| fs.remove(&game_file(l, FileKind::Preferences2)));
    let title = format!("Unsaved changes to Test Main · Personal from {}", draft_shown(d.at));
    assert!(h.query_by_label(&title).is_some());
    assert!(h.query_by_label("preferences2.dat is not restored: the file is no longer there.").is_some());
    assert!(h.query_by_label(crate::ui::accounts::DRAFT_NOTHING).is_some());
    assert!(h.query_by_label("Restore").is_none());
}

/// "Discard and open" on the same source removes the draft only once the new reading
/// replaced the edits: a reading that fails keeps both.
#[test]
fn discard_and_open_removes_the_draft_only_once_replaced() {
    for fail in [true, false] {
        let (mut h, fs, l) = dirty_main_game(&format!("draft-reopen-{fail}"));
        close(&mut h);
        if fail {
            fs.fail_reads_under(&main().base(&l).unwrap().to_string_lossy().replace('\\', "/"));
        }
        // The same source asked for again (as a draft or its card can).
        let a = h.state_mut().as_mut().unwrap();
        a.ctl.request_open(&a.ws, main_source(), l.clone());
        h.run_steps(2);
        press_last(&mut h, "Discard and open");
        wait_idle(&mut h);
        let dirty = !app(&h).ws.as_ref().unwrap().session.dirty().is_empty();
        assert_eq!(dirty, fail, "the edits stay only when the read failed");
        assert_eq!(draft(&h).is_some(), fail, "and so does their draft");
    }
}

/// A draft of the main account's game files from an earlier day, its source named
/// without its place, written to the app's drafts folder under its own file name.
fn put_game_draft(h: &AppHarness) -> Draft {
    let l = Layout::android_default();
    let source = SaveTarget::Game(AccountId::fixture(Place::U0));
    let d = Draft {
        shown: "Test Main · Personal's game folder".into(),
        at: chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap().and_hms_opt(18, 52, 4).unwrap(),
        source: source.clone(),
        layout: l,
        files: vec![crate::drafts::DraftFile { kind: FileKind::EntrySwaps, bytes: crate::test_support::SWAPS.to_vec(), base: Some(crate::drafts::hash(crate::test_support::SWAPS)), opened: None }],
    };
    let file = file_of(h, &source);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, d.to_bytes().unwrap()).unwrap();
    d
}

/// Starts the app again on `h`'s files, with no session open.
fn restart(h: &mut AppHarness) {
    let a = h.state_mut().as_mut().unwrap();
    a.ws = None;
    a.begin(None);
    wait_idle(h);
}

/// Cancel keeps every draft, so editing another source writes its own draft beside the
/// kept one; the next start asks about the older one, then the newer.
#[test]
fn cancel_keeps_the_draft_when_another_source_is_edited() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("draft-two-sources", fs, l);
    let a = put_game_draft(&h);
    let a_file = file_of(&h, &a.source);
    restart(&mut h);
    assert!(h.query_by_label_contains("Test Main · Personal from").is_some(), "A is asked about");
    press_label(&mut h, "Cancel");
    wait_idle(&mut h);
    open_game(&mut h, "Test Alt · Work");
    crate::test_support::edit_prefs(&mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
    close(&mut h);
    let b_file = file_of(&h, &SaveTarget::Game(AccountId::fixture(Place::U10)));
    assert!(a_file.exists(), "A's draft is still there");
    assert!(b_file.exists(), "B's draft is written beside it");
    // The next start: A (older) first, then B.
    restart(&mut h);
    assert!(h.query_by_label_contains("Test Main · Personal from").is_some(), "A first");
    press_label(&mut h, "Discard draft");
    wait_idle(&mut h);
    assert!(!a_file.exists(), "A's draft is gone");
    assert!(b_file.exists(), "B's is kept");
    assert!(h.query_by_label_contains("Test Alt · Work from").is_some(), "then B");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    assert!(hides_unsaved(&app(&h).ws.as_ref().unwrap().session));
}

/// A draft that would replace other unsaved edits can only be discarded or kept.
#[test]
fn a_restore_never_replaces_other_unsaved_edits() {
    let (mut h, _fs, _l) = dirty_main_copy("draft-busy");
    put_game_draft(&h);
    h.state_mut().as_mut().unwrap().begin(None);
    wait_idle(&mut h);
    assert!(h.query_by_label(crate::ui::accounts::DRAFT_BUSY).is_some());
    assert!(h.query_by_label("Restore").is_none());
    assert!(!app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "the open edits stay");
    // EC-7: the controller refuses it too, whatever asks (not only the dialog's buttons).
    let before = app(&h).ws.as_ref().unwrap().session.source.clone();
    for answer in [crate::controller::DraftAnswer::Restore, crate::controller::DraftAnswer::UseTheirs] {
        let a = h.state_mut().as_mut().unwrap();
        let mut out = crate::controller::Outcome::default();
        a.ctl.draft_answered(&mut a.ws, answer, &mut out);
        h.run_steps(2);
        let s = &app(&h).ws.as_ref().unwrap().session;
        assert_eq!(s.source, before, "{answer:?}: not replaced");
        assert!(!s.dirty().is_empty(), "{answer:?}: the open edits stay");
        assert!(h.query_by_label(crate::ui::accounts::DRAFT_BUSY).is_some(), "{answer:?}: still asked");
    }
}

/// A restored draft is what the start opens: the last account is not opened over it.
#[test]
fn restored_draft_wins_over_last_account() {
    let alt = AccountId::fixture(Place::U10);
    let (mut h, _fs, _l, d) = restart_with_draft_last("draft-wins", |_| {}, |_, _| {}, Some(alt));
    assert!(h.query_by_label(&question(&d)).is_some(), "asked first");
    assert!(app(&h).ws.is_none(), "nothing opened before the answer");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("the draft's source").session;
    assert_eq!(s.source, main_source(), "the draft's source, not the last account");
    assert!(hides_unsaved(s), "with the draft's edits");
}

/// The start-up question names the draft's account only, also for a draft an older
/// version named "… game folder", and before the accounts are read.
#[test]
fn draft_question_names_the_account() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("draft-names-account", fs, l);
    put_game_draft(&h);
    restart(&mut h);
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).unwrap().and_hms_opt(18, 52, 4).unwrap();
    assert!(h.query_by_label(&format!("Restore unsaved changes to Test Main · Personal from {}?", draft_shown(at))).is_some(), "named by its account");
    assert!(h.query_by_label_contains("game folder").is_none());
    press_label(&mut h, "Cancel");
    wait_idle(&mut h);
    // A new start, the accounts not read yet.
    let (h, _fs, _l, d) = restart_from("draft-names-account-new", dirty_main_game, |_| {}, |_, _| {}, None, Some("Test Main · Personal's game folder"));
    assert!(h.query_by_label(&question(&d)).is_some(), "named by its account");
    assert!(h.query_by_label_contains("game folder").is_none());
}

/// A draft of an account's old copy in `current/` (a folder opened there with Open folder…)
/// is restored into that account's game; its draft goes with the Save.
#[test]
fn old_copy_draft_restores_into_the_game() {
    let (mut h, fs, l, d) = restart_from("draft-old-copy", dirty_main_copy, |_| {}, |_, _| {}, None, Some("Test Main · Personal's copy"));
    assert!(d.source.is_current_of(&l, &main()), "a draft of the old copy");
    assert!(h.query_by_label(&question(&d)).is_some(), "asked about the account");
    assert!(h.query_by_label_contains("copy").is_none(), "not about a copy");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert_eq!(s.source, main_source(), "the account's game");
    assert_eq!(s.dirty(), vec![FileKind::Preferences2], "unsaved");
    assert!(hides_unsaved(s));
    assert!(!file_of(&h, &d.source).exists(), "the old copy's draft is gone");
    assert!(draft_file(&h).exists(), "kept as the game's draft until Save or Discard");
    press_button(&mut h, "Save");
    wait_idle(&mut h);
    assert!(Prefs::parse(&fs.get(&game_file(&l, FileKind::Preferences2)).unwrap()).unwrap().hidden_ground_items().iter().any(|n| n == "Unsaved test"), "saved into the game");
    assert!(!draft_file(&h).exists(), "the draft is gone");
}

/// A draft of an old copy whose account is gone from the game offers only discard.
#[test]
fn old_copy_draft_of_a_gone_account_offers_only_discard() {
    let (mut h, _fs, _l, d) = restart_from("draft-old-copy-gone", dirty_main_copy, |_| {}, remove_main_game, None, Some("Test Main · Personal's copy"));
    let title = format!("Unsaved changes to Test Main · Personal from {}", draft_shown(d.at));
    assert!(h.query_by_label(&title).is_some(), "said so");
    assert!(h.query_by_label("Test Main · Personal is no longer there, so they can't be restored.").is_some());
    assert!(h.query_by_label("Restore").is_none(), "nothing to restore into");
    press_label(&mut h, "Discard draft");
    wait_idle(&mut h);
    assert!(!file_of(&h, &d.source).exists());
}

/// Test Main's entryswaps.dat in version 2: the phone's accounts, Test Main opened,
/// "Continue" answered for that version, and both files edited (a swap and a hidden
/// item), unsaved.
fn dirty_main_v2(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    fs.put(&game_file(&l, FileKind::EntrySwaps), b"2\nAltar,Pray-at\nBanker,Bank,Talk-to\n");
    let mut h = phone_on(tag, fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    press_button(&mut h, "Continue");
    h.run_steps(2);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    assert_eq!(s.read_only(FileKind::EntrySwaps), None, "accepted");
    crate::test_support::edit_swaps(s, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz drafted,Drop")));
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Unsaved test".into()));
    h.run_steps(2);
    (h, fs, l)
}

/// The sync folder's settings file says "Continue" to entryswaps.dat version 2.
fn accepts_v2(fs: &MemFs, l: &Layout) {
    fs.put(&l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/"), b"edit_version.entryswaps=2\n");
}

/// I2 (EC-1): the phone reads its settings file only with root, so at start it doesn't
/// know the "Continue" answers yet. A draft of a file in an accepted version is still
/// restored: the draft check reads the settings first, and never calls the file read only.
#[test]
fn a_draft_of_an_accepted_version_is_restored_on_the_phone() {
    let (mut h, _fs, _l, d) = restart_with("draft-accepted-v2", dirty_main_v2, |_| {}, accepts_v2, None, |_| {});
    assert_eq!(d.files.len(), 2, "both files drafted");
    assert!(h.query_by_label(&question(&d)).is_some(), "asked at start");
    assert!(h.query_by_label_contains("read only").is_none(), "the answer is known before the check");
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    let s = &app(&h).ws.as_ref().expect("opened").session;
    assert_eq!(s.dirty(), vec![FileKind::EntrySwaps, FileKind::Preferences2], "both restored");
    assert!(has_swap(s, "Zz drafted"));
}

/// The drafted swaps of `h`'s draft file, if it holds entryswaps.dat.
fn drafted_swaps(h: &AppHarness) -> Option<Vec<u8>> {
    draft(h)?.files.into_iter().find(|f| f.kind == FileKind::EntrySwaps).map(|f| f.bytes)
}

/// I2: a drafted file skipped as read only (its version's "Continue" is not known now:
/// the settings file was lost, say) is never deleted. Restoring the other files, then
/// drafting, saving or discarding them, keeps its edits drafted for a later start.
#[test]
fn a_draft_skipped_as_read_only_is_never_deleted() {
    for end in ["flush", "save", "discard"] {
        let (mut h, _fs, _l, d) = restart_with(&format!("draft-read-only-{end}"), dirty_main_v2, |_| {}, |_, _| {}, None, |_| {});
        let kept = d.files.iter().find(|f| f.kind == FileKind::EntrySwaps).unwrap().bytes.clone();
        assert!(h.query_by_label("entryswaps.dat is not restored: it is read only (version 2).").is_some(), "{end}: named");
        press_label(&mut h, "Restore");
        wait_idle(&mut h);
        assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "{end}: the other file restored");
        // The opened file's version is asked about again: "Not now" keeps it read only.
        press_button(&mut h, "Not now");
        h.run_steps(2);
        match end {
            "flush" => {
                let a = h.state_mut().as_mut().unwrap();
                crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Newer edit".into()));
                h.run_steps(1);
                close(&mut h);
                let files: Vec<FileKind> = draft(&h).unwrap().files.iter().map(|f| f.kind).collect();
                assert!(files.contains(&FileKind::Preferences2), "{end}: this run's edits drafted too: {files:?}");
            }
            "save" => {
                press_button(&mut h, "Save");
                wait_idle(&mut h);
                assert!(app(&h).ws.as_ref().unwrap().session.dirty().is_empty(), "saved");
            }
            _ => {
                discard_changes(&mut h);
                wait_idle(&mut h);
            }
        }
        close(&mut h);
        assert_eq!(drafted_swaps(&h).as_ref(), Some(&kept), "{end}: the read-only file's edits stay drafted");
    }
}

/// I2 (review): a file held back from a restore as read only whose version is then
/// accepted ("Continue") in the same run gets its drafted edits at once, so no later
/// edit or draft write can drop them; the next draft write keeps them with the new edit.
#[test]
fn held_edits_are_applied_once_their_version_is_accepted() {
    let (mut h, _fs, _l, _d) = restart_with("draft-held-continue", dirty_main_v2, |_| {}, |_, _| {}, None, |_| {});
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.dirty(), vec![FileKind::Preferences2], "held back");
    // An edit of another file meanwhile: its undo step outlives the held file going in.
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_prefs(&mut a.ws.as_mut().unwrap().session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Undo me".into()));
    h.run_steps(1);
    press_button(&mut h, "Continue");
    h.run_steps(2);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(has_swap(s, "Zz drafted"), "the held edits are in the session");
    assert!(s.can_undo(), "the other file's undo step stays");
    assert_eq!(s.dirty(), vec![FileKind::EntrySwaps, FileKind::Preferences2]);
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_swaps(&mut a.ws.as_mut().unwrap().session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz after,Drop")));
    h.run_steps(1);
    close(&mut h);
    let text = String::from_utf8(drafted_swaps(&h).expect("drafted")).unwrap();
    assert!(text.starts_with("2\n"), "its own version: {text}");
    assert!(text.contains("\nZz drafted,Drop\n") && text.contains("\nZz after,Drop\n"), "both kept: {text}");
}

/// I2 (round 2): the held file's version is accepted while another account is open; the
/// held account opened again gets the held edits as it opens, and they stay drafted.
#[test]
fn held_edits_go_in_when_their_account_is_opened_again() {
    let alt = AccountId::fixture(Place::U10);
    let alt_swaps = |l: &Layout| format!("{}/{}", alt.base(l).unwrap().to_string_lossy().replace('\\', "/"), FileKind::EntrySwaps.file_name());
    let (mut h, fs, l, _d) = restart_with("draft-held-reopen", dirty_main_v2, |_| {}, |fs, l| fs.put(&alt_swaps(l), b"2\nAltar,Pray-at\n"), None, |_| {});
    press_label(&mut h, "Restore");
    wait_idle(&mut h);
    press_button(&mut h, "Not now");
    h.run_steps(2);
    discard_changes(&mut h);
    wait_idle(&mut h);
    assert!(drafted_swaps(&h).is_some(), "held: still drafted");
    open_game(&mut h, "Test Alt · Work");
    // "Not now" holds for this run: Edit anyway… asks again, here on the other account.
    let ask = crate::controller::VersionAsk { kind: FileKind::EntrySwaps, format: crate::versions::Format::Swaps, version: "2".into(), account: "Test Alt · Work".into() };
    h.state_mut().as_mut().unwrap().ctl.ask_version_again(&ask);
    h.run_steps(2);
    press_button(&mut h, "Continue");
    h.run_steps(2);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(alt));
    open_game(&mut h, "Test Main · Personal");
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert!(has_swap(s, "Zz drafted"), "applied as it opened");
    let a = h.state_mut().as_mut().unwrap();
    crate::test_support::edit_swaps(&mut a.ws.as_mut().unwrap().session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz after,Drop")));
    h.run_steps(1);
    close(&mut h);
    let text = String::from_utf8(drafted_swaps(&h).expect("drafted")).unwrap();
    assert!(text.contains("\nZz drafted,Drop\n") && text.contains("\nZz after,Drop\n"), "both kept: {text}");
    let _ = (fs, l);
}
