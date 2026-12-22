//! Files in a version bankstander doesn't know: the question to edit them anyway
//! ("Continue" / "Not now"), the answer kept, and the read-only state, which the
//! controller enforces whatever the screens offer. Driven headless with egui_kittest:
//! on an in-memory phone layout, and on a scratch folder at the phone's and the
//! desktop's size.

use super::accounts_tests::{accounts_fs, open_game, phone_on, show};
use super::bank_tests::{centre_of, tap};
use super::layout_tests::overflows;
use super::*;
use eframe::egui::accesskit::Role;
use eframe::egui::PointerButton;
use osrs_sync::{BackupSet, SaveTarget};
use std::sync::Arc;

/// A menu swap file in version 2 that reads cleanly with the known layout (lines A-Z, as
/// a save writes them, so a save of it changes only what was edited).
const SWAPS_V2: &[u8] = b"2\nAltar,Pray-at\nBanker,Bank,Talk-to\n";

const ASK_LINE: &str = "entryswaps.dat in Test Main · Personal is version 2; Bankstander knows version 1.";
const STRIP: &str = "Read only: entryswaps.dat is version 2; Bankstander knows version 1.";

fn main_account() -> AccountId {
    AccountId::fixture(Place::U0)
}

fn game_path(l: &Layout, a: &AccountId, k: FileKind) -> String {
    format!("{}/{}", a.base(l).unwrap().to_string_lossy().replace('\\', "/"), k.file_name())
}

/// The phone's accounts, Test Main's entryswaps.dat in version 2; Test Main opened.
fn opened_v2(tag: &str) -> (AppHarness, Arc<MemFs>, Layout) {
    let (fs, l) = accounts_fs();
    fs.put(&game_path(&l, &main_account(), FileKind::EntrySwaps), SWAPS_V2);
    let mut h = phone_on(tag, fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    (h, fs, l)
}

/// The question about entryswaps.dat in version 2 is open (for any account or folder).
fn asked(h: &AppHarness) -> bool {
    // Only the question's first line names the file this way ("<file> in <account> is
    // version 2; …"); the tests' files are in version 2.
    h.query_by_label_contains("entryswaps.dat in ").is_some()
}

fn session(h: &AppHarness) -> &Session {
    &app(h).ws.as_ref().unwrap().session
}

/// An edit of the open entryswaps.dat as the Swaps screen makes it; whether it went in.
fn try_edit(h: &mut AppHarness) -> bool {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    s.commit(crate::session::Area::Swaps, |_, f: &mut osrs_formats::SwapFile| {
        f.upsert(osrs_formats::SwapLine::from_csv("Zz new,Drop,Use"));
        Ok::<_, ()>(None)
    })
    .unwrap()
}

/// Every file in `fs` and its bytes.
fn snapshot(fs: &MemFs) -> Vec<(String, Option<Vec<u8>>)> {
    let mut paths = fs.paths();
    paths.sort();
    paths.into_iter().map(|p| (p.clone(), fs.get(&p))).collect()
}

fn results(h: &AppHarness) -> Vec<String> {
    let c = &app(h).ctl;
    (0..c.log_len_for_test()).flat_map(|i| c.run_lines_for_test(i)).collect()
}

/// Opening an account whose swap file is in another version that reads cleanly asks once
/// whether to edit it; "Continue" is kept for that version (in later runs too), and the
/// file is edited and saved in its own version.
#[test]
fn continue_is_kept_and_the_file_is_saved_in_its_version() {
    let (mut h, fs, l) = opened_v2("versions-continue");
    assert!(asked(&h), "the question is asked");
    assert!(h.query_by_label(ASK_LINE).is_some(), "naming the file and the account");
    assert!(h.query_by_label("It reads cleanly. A backup is made before every save.").is_some());
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), Some("2".into()));
    press_button(&mut h, "Continue");
    h.run_steps(2);
    assert!(!asked(&h));
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), None);
    let saved = osrs_sync::settings::Doc::parse(&app(&h).ctl.saved_settings_for_test());
    assert!(crate::versions::Accepted::from_doc(&saved).versions().contains(crate::versions::Format::Swaps, "2"), "kept for later runs");
    assert!(try_edit(&mut h));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_now(&mut a.ws);
    wait_idle(&mut h);
    let saved = fs.get(&game_path(&l, &main_account(), FileKind::EntrySwaps)).unwrap();
    assert_eq!(saved, b"2\nAltar,Pray-at\nBanker,Bank,Talk-to\nZz new,Drop,Use\n".to_vec(), "its own version");
    // Opened again (another session put in place): not asked again, still editable.
    open_game(&mut h, "Test Alt · Work");
    open_game(&mut h, "Test Main · Personal");
    assert!(!asked(&h));
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), None);
    // A later run (a new app on the same cache folder): not asked, editable.
    let cache = app(&h).cache_dir.clone();
    let mut later = harness("versions-continue-later", vec2(412.0, 915.0));
    let ctx = later.ctx.clone();
    *later.state_mut() = Some(App::styled(&ctx, cache, None, crate::icons::offline));
    let a = later.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut later);
    open_game(&mut later, "Test Main · Personal");
    assert!(!asked(&later), "kept from the earlier run");
    assert_eq!(session(&later).read_only(FileKind::EntrySwaps), None);
}

/// "Not now" opens it read only: everything shows, the strip says why, and nothing writes
/// it: the session refuses the edit, a save leaves it alone, and a copy or a restore of
/// the account is refused by the controller (whatever button started it).
#[test]
fn not_now_is_read_only_and_the_controller_refuses_writes() {
    let (mut h, fs, l) = opened_v2("versions-not-now");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    assert!(!asked(&h), "not asked again in this run");
    show(&mut h, Screen::Swaps);
    assert!(h.query_by_label(STRIP).is_some(), "the strip says why");
    assert!(super::swaps_tests::line_shown(&h, "Banker"), "its lines show");
    let new_swap = h.query_all_by_role_and_label(Role::Button, "+ New swap\u{2026}").next().expect("+ New swap\u{2026}");
    assert!(new_swap.accesskit_node().is_disabled(), "+ New swap is off");
    assert!(!try_edit(&mut h), "the edit is refused");
    let before = snapshot(&fs);
    // A save forced past the session bar's own check writes nothing of it.
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_for_test(&a.ws);
    wait_idle(&mut h);
    assert_eq!(fs.get(&game_path(&l, &main_account(), FileKind::EntrySwaps)).unwrap(), SWAPS_V2.to_vec());
    // A copy from it, or to it, and a restore into it are refused, and write nothing.
    let others = vec![AccountId::fixture(Place::U10)];
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.copy_for_test(&a.ws, main_account(), others.clone());
    wait_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.copy_for_test(&a.ws, AccountId::fixture(Place::U10), vec![main_account()]);
    wait_idle(&mut h);
    let set = BackupSet { at: chrono::Utc::now(), round: 1, dir: std::path::PathBuf::new(), origin: None, markers: Vec::new(), files: Vec::new() };
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.restore_for_test(&a.ws, main_account(), set);
    wait_idle(&mut h);
    let refused = "Refused: Test Main · Personal is open read only: entryswaps.dat is version 2. Choose Edit anyway… on Swaps first";
    assert_eq!(results(&h).iter().filter(|t| *t == refused).count(), 3, "{:#?}", results(&h));
    assert_eq!(snapshot(&fs), before, "nothing written");
    // "Edit anyway…" asks again.
    show(&mut h, Screen::Swaps);
    press_button(&mut h, "Edit anyway…");
    h.run_steps(2);
    assert!(asked(&h));
}

/// "Continue" whose answer can't be saved holds for this run, and says so.
#[test]
fn continue_not_saved_says_so() {
    let (mut h, fs, l) = opened_v2("versions-not-saved");
    fs.fail_writes_under(&l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/"));
    press_button(&mut h, "Continue");
    app(&h).ctl.flush_settings();
    h.run_steps(2);
    assert!(h.query_by_label_contains("Kept until the app closes: settings.txt could not be saved").is_some(), "said");
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), None, "edited in this run");
}

/// The toast's "Edit anyway…" (the lowest of the two on screen; the strip's is at the top).
fn toast_edit_anyway(h: &AppHarness) -> egui::Pos2 {
    let all = h.query_all_by_role_and_label(Role::Button, "Edit anyway…").map(|n| points(h, n.rect()));
    all.max_by(|a, b| a.center().y.total_cmp(&b.center().y)).expect("Edit anyway…").center()
}

/// Read only, on Medium the ✎ and the chips look inactive (see the review shots): a drag
/// of a chip or a tap on the ✎ changes nothing, opens nothing, and says why in one toast,
/// whose "Edit anyway…" asks again. On the phone a tap on a line's read row does the same.
/// On the Bank screen the same, for a new tag.
#[test]
fn a_read_only_edit_says_why_and_changes_nothing() {
    let toast = "Read only: entryswaps.dat is version 2.";
    // Medium: the chips and the ✎.
    let (mut h, _fs, _l) = opened_v2("versions-tried");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    h.set_size(super::swaps_tests::CARDS);
    show(&mut h, Screen::Swaps);
    h.run_steps(2);
    let before = session(&h).swaps().ok().cloned();
    assert!(h.query_by_label(toast).is_none());
    let chips = line_rects(&h, 1).1;
    finger_drag(&mut h, chips[1].center(), chips[0].center(), 3);
    h.run_steps(2);
    assert_eq!(session(&h).swaps().ok().cloned(), before, "nothing moved");
    assert!(h.query_by_label(toast).is_some(), "the drag says why");
    let pencil = centre_of(&h, "Edit Banker");
    tap(&mut h, pencil, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label(toast).count(), 1, "one toast, however many taps");
    assert!(h.query_by_role_and_label(Role::Button, "Done").is_none(), "no editor opened");
    assert!(session(&h).dirty().is_empty());
    let again = toast_edit_anyway(&h);
    tap(&mut h, again, PointerButton::Primary);
    h.run_steps(2);
    assert!(asked(&h), "asked again");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    // The phone: a tap on a line's read row.
    let (mut h, _fs, _l) = opened_v2("versions-tried-phone");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    show(&mut h, Screen::Swaps);
    let before = session(&h).swaps().ok().cloned();
    assert!(h.query_by_label(toast).is_none());
    let row = super::swaps_tests::line_anchor(&h, "Banker").center();
    tap(&mut h, row, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(toast).is_some(), "the tap says why");
    tap(&mut h, row, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label(toast).count(), 1, "one toast, however many taps");
    assert!(h.query_by_role_and_label(Role::Button, "Done").is_none(), "no editor opened");
    assert_eq!(session(&h).swaps().ok().cloned(), before);
    assert!(session(&h).dirty().is_empty());
    // Bank: Test Main's preferences2.dat in version 6 too.
    let (fs, l) = accounts_fs();
    let mut v6 = super::accounts_tests::prefs_named("Test Main");
    v6[0] = 6;
    fs.put(&game_path(&l, &main_account(), FileKind::Preferences2), &v6);
    let mut h = phone_on("versions-tried-bank", fs, l);
    open_game(&mut h, "Test Main · Personal");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    show(&mut h, Screen::Bank);
    let tags = session(&h).prefs().ok().cloned();
    let new_tag = centre_of(&h, "New tag");
    tap(&mut h, new_tag, PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label("Read only: preferences2.dat is version 6.").is_some(), "the tap says why");
    assert_eq!(session(&h).prefs().ok().cloned(), tags);
    assert!(session(&h).dirty().is_empty(), "nothing changed");
}

/// On the desktop, the Bank inspector's Add items is the add path: read only, its search
/// is off (as the phone's "+ Add items…" is), and the items found earlier look inactive.
#[test]
fn desktop_add_items_is_off_while_read_only() {
    let (fs, l) = accounts_fs();
    let mut v6 = super::accounts_tests::prefs_named("Test Main");
    v6[0] = 6;
    fs.put(&game_path(&l, &main_account(), FileKind::Preferences2), &v6);
    let mut h = harness("versions-desktop-add", vec2(1920.0, 1080.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    open_game(&mut h, "Test Main · Personal");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    show(&mut h, Screen::Bank);
    h.run_steps(2);
    let field = h.query_all_by_role(Role::TextInput).find(|n| n.accesskit_node().placeholder() == Some("Search items to add")).expect("the search");
    assert!(field.accesskit_node().is_disabled(), "off while read only");
}

/// A copy from an account that isn't open, whose preferences2.dat is in a version not
/// accepted ("Not now"), writes nothing; once accepted, it still never changes the
/// target's file version: that file is left as it is, the others are copied.
#[test]
fn a_copy_needs_the_version_accepted_whichever_account_is_open() {
    let (fs, l) = accounts_fs();
    let alt = AccountId::fixture(Place::U10);
    let k = FileKind::Preferences2;
    let mut v6 = super::accounts_tests::prefs_named("Test Main");
    v6[0] = 6;
    fs.put(&game_path(&l, &main_account(), k), &v6);
    let mut h = phone_on("versions-copy", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    press_button(&mut h, "Not now");
    h.run_steps(2);
    open_game(&mut h, "Test Alt · Work");
    let alt_files = |fs: &MemFs| FileKind::ALL.map(|k| fs.get(&game_path(&l, &alt, k)));
    let before = alt_files(&fs);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.copy_for_test(&a.ws, main_account(), vec![alt.clone()]);
    wait_idle(&mut h);
    let refused = results(&h).into_iter().find(|t| t.contains("nothing copied")).expect("refused");
    assert!(refused.contains("preferences2.dat is version 6, not accepted for editing yet"), "{refused}");
    assert_eq!(alt_files(&fs), before, "nothing of Test Alt's written");
    // Accepted: Test Alt's version 5 file stays; its swaps are copied.
    open_game(&mut h, "Test Main · Personal");
    show(&mut h, Screen::Ground);
    press_button(&mut h, "Edit anyway…");
    h.run_steps(2);
    press_button(&mut h, "Continue");
    h.run_steps(2);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.copy_for_test(&a.ws, main_account(), vec![alt.clone()]);
    wait_idle(&mut h);
    let line = format!("{}: preferences2.dat not copied: the game's is version 5; the copy is version 6", alt.key());
    assert!(results(&h).contains(&line), "{:#?}", results(&h));
    assert_eq!(fs.get(&game_path(&l, &alt, k)), before[2].clone(), "never another version");
    assert_eq!(fs.get(&game_path(&l, &alt, FileKind::EntrySwaps)), fs.get(&game_path(&l, &main_account(), FileKind::EntrySwaps)));
}

/// The game's file is now in another version than the one edited: Save asks, offers only
/// the game's version, and never writes the edits over it.
#[test]
fn another_version_on_disk_is_never_merged_or_written_over() {
    let (mut h, fs, l) = opened_v2("versions-clash");
    press_button(&mut h, "Continue");
    h.run_steps(2);
    assert!(try_edit(&mut h));
    let path = game_path(&l, &main_account(), FileKind::EntrySwaps);
    fs.put(&path, b"3\nAltar,Pray-at\n");
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_now(&mut a.ws);
    wait_idle(&mut h);
    assert!(h.query_by_label("The game's file is version 3 now; yours is version 2.").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Keep my changes").is_none(), "only the game's");
    press_button(&mut h, "Use the game's");
    wait_idle(&mut h);
    assert_eq!(fs.get(&path).unwrap(), b"3\nAltar,Pray-at\n".to_vec());
    assert!(session(&h).dirty().is_empty(), "the edits went");
}

/// The conflict dialog is open for a file that couldn't be read to merge; meanwhile the
/// game rewrote it, cleanly, in another version. "Keep my changes" then never writes the
/// edits (version 1) over it: the save says why, and the file stays as the game wrote it.
#[test]
fn keep_my_edits_after_a_version_change_is_refused() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("versions-keep-after-change", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_swaps(&mut w.session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz new,Drop,Use")));
    let path = game_path(&l, &main_account(), FileKind::EntrySwaps);
    fs.put(&path, b"");
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.save_now(&mut a.ws);
    wait_idle(&mut h);
    assert!(h.query_by_label("The game's version can't be read to merge with yours.").is_some(), "the conflict is open");
    fs.put(&path, SWAPS_V2);
    press_button(&mut h, "Keep my changes");
    wait_idle(&mut h);
    let lines = app(&h).ctl.run_lines_for_test(0);
    assert!(lines.iter().any(|t| t.contains("version 2")), "{lines:#?}");
    assert_eq!(fs.get(&path).unwrap(), SWAPS_V2.to_vec(), "never written over");
}

/// The question names the file and the account, and says what each answer does:
/// Continue holds for every account's files of that format in that version, from now on;
/// Not now leaves them read only until Edit anyway….
#[test]
fn version_question_says_what_each_answer_does() {
    use crate::controller::VersionAsk;
    use crate::versions::Format;
    let ask = VersionAsk { kind: FileKind::EntrySwaps, format: Format::Swaps, version: "2".into(), account: "Test Main · Personal".into() };
    let lines = ask.lines();
    assert_eq!(
        lines,
        [
            "entryswaps.dat in Test Main · Personal is version 2; Bankstander knows version 1.",
            "It reads cleanly. A backup is made before every save.",
            "Continue: every account's entryswaps.dat and entryswapsalt.dat in version 2 can be edited, now and later.",
            "Not now: read only until you choose Edit anyway…",
        ]
    );
    let text = lines.join("\n");
    assert!(text.contains("every account's entryswaps.dat and entryswapsalt.dat in version 2"));
    assert!(text.contains("read only until you choose Edit anyway"));
    let prefs = VersionAsk { kind: FileKind::Preferences2, format: Format::Prefs, version: "6".into(), account: "Test Alt · Work".into() };
    assert_eq!(prefs.lines()[0], "preferences2.dat in Test Alt · Work is version 6; Bankstander knows version 5.");
    assert_eq!(prefs.lines()[2], "Continue: every account's preferences2.dat in version 6 can be edited, now and later.");
}

/// The game rewrote the edited file in another version that doesn't read cleanly (a
/// real layout change, not damage): Save still offers only the game's, and writes
/// nothing over it. For a swap file and for preferences2.dat.
#[test]
fn an_unclean_new_version_on_disk_is_never_written_over() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("versions-clash-unclean", fs.clone(), l.clone());
    open_game(&mut h, "Test Main · Personal");
    let mut p6 = super::accounts_tests::prefs_named("Test Main");
    p6[0] = 6;
    p6.extend_from_slice(&[0, 1]);
    let cases: [(FileKind, Vec<u8>, &str); 2] = [
        (FileKind::EntrySwaps, b"2\r\nAltar,Pray-at\r\n".to_vec(), "The game's file is version 2 now; yours is version 1."),
        (FileKind::Preferences2, p6, "The game's file is version 6 now; yours is version 5."),
    ];
    for (k, disk, line) in cases {
        let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
        match k {
            FileKind::Preferences2 => crate::test_support::edit_prefs(&mut w.session, crate::session::Area::GroundItems, |p| p.hidden_ground_items_mut().push("Zz mine".into())),
            _ => crate::test_support::edit_swaps(&mut w.session, false, |f| f.upsert(osrs_formats::SwapLine::from_csv("Zz new,Drop,Use"))),
        }
        assert!(osrs_sync::looks_damaged(k, &disk).is_none() && !osrs_sync::reads_cleanly(k, &disk), "{k:?}: unclean, not damaged");
        let path = game_path(&l, &main_account(), k);
        fs.put(&path, &disk);
        let a = h.state_mut().as_mut().unwrap();
        a.ctl.save_now(&mut a.ws);
        wait_idle(&mut h);
        assert!(h.query_by_label(line).is_some(), "{k:?}: the clash");
        assert!(h.query_by_role_and_label(Role::Button, "Keep my changes").is_none(), "{k:?}: only the game's");
        press_button(&mut h, "Use the game's");
        wait_idle(&mut h);
        assert_eq!(fs.get(&path).unwrap(), disk, "{k:?}: never written over");
    }
}

/// The scratch folder's entryswaps.dat in version 2, opened as the app opens it, at
/// `size`.
fn scratch_v2(tag: &str, size: egui::Vec2) -> AppHarness {
    let mut h = harness(tag, size);
    let a = h.state_mut().as_mut().unwrap();
    let w = a.ws.as_ref().unwrap();
    let (source, layout) = (w.session.source.clone(), w.layout.clone());
    let SaveTarget::Folder { dir, .. } = &source else { panic!("a folder") };
    std::fs::write(dir.join("entryswaps.dat"), SWAPS_V2).unwrap();
    a.ws = Some(Workspace::load(&osrs_sync::LocalFs, layout, source));
    a.session_changed();
    a.screen = Screen::Swaps;
    h.run_steps(3);
    h
}

/// The question and the read-only strip fit the phone and the desktop: on screen, the
/// question's buttons whole and tappable, the strip under the top bar.
#[test]
fn the_question_and_the_strip_fit_phone_and_desktop() {
    for (w, hgt) in [(412.0, 915.0), (1920.0, 1080.0)] {
        let tag = format!("versions-fit-{w}");
        let mut h = scratch_v2(&tag, vec2(w, hgt));
        assert!(asked(&h), "{tag}: asked");
        let screen = h.ctx.content_rect();
        for b in ["Continue", "Not now"] {
            let r = points(&h, h.get_by_role_and_label(Role::Button, b).rect());
            assert!(screen.contains_rect(r), "{tag}: {b} at {r:?}");
            assert!(r.height() >= crate::ui::widgets::min_touch() - 0.5, "{tag}: {b} is tappable: {r:?}");
        }
        let out = overflows(&h, &format!("{tag} question"));
        assert!(out.is_empty(), "{}", out.join("\n"));
        press_button(&mut h, "Not now");
        h.run_steps(3);
        let strip = points(&h, h.get_by_label(STRIP).rect());
        let again = points(&h, h.get_by_role_and_label(Role::Button, "Edit anyway…").rect());
        assert!(screen.contains_rect(strip) && screen.contains_rect(again), "{tag}: {strip:?} {again:?}");
        assert!(strip.top() < hgt / 3.0, "{tag}: under the top bar: {strip:?}");
        let out = overflows(&h, &format!("{tag} read only"));
        assert!(out.is_empty(), "{}", out.join("\n"));
    }
}

/// Review PNGs of the question and the read-only state (`.superpowers/shots/versions/`,
/// git-ignored), on the phone (412x915 at x2.625) and the desktop (1920x1080), in each
/// font ("-rs" needs `BANKSTANDER_FONTS`).
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn versions_screenshots() {
    use super::layout_tests::shot_at;
    let dir = crate::test_support::review_png_dir("versions");
    let mut fonts = vec![(crate::ui::theme::FontChoice::NotoSans, "noto")];
    if std::env::var_os("BANKSTANDER_FONTS").is_some() {
        fonts.insert(0, (crate::ui::theme::FontChoice::RuneScape, "rs"));
    }
    for (choice, font) in fonts {
        for ((w, hgt), ppp) in [((412.0, 915.0), 2.625), ((1920.0, 1080.0), 1.0)] {
            let name = format!("{w}x{hgt}-{font}");
            let mut h = shot_at(&format!("versions-shot-{name}"), (w, hgt), ppp);
            let ctx = h.ctx.clone();
            let a = h.state_mut().as_mut().unwrap();
            a.display.settings.font = choice;
            let rs = a.display.fonts.clone();
            a.install_fonts(&ctx, rs);
            use crate::test_support::{session_with, PREFS, SWAPS_ALT};
            let session = session_with(&[(FileKind::EntrySwaps, SWAPS_V2), (FileKind::EntrySwapsAlt, SWAPS_ALT), (FileKind::Preferences2, PREFS)]);
            a.ws = Some(Workspace { session, layout: Layout::android_default(), copy_at: None });
            a.session_changed();
            a.screen = Screen::Swaps;
            let shot = |h: &mut AppHarness, what: &str| {
                h.remove_cursor();
                h.run_steps(3);
                let path = dir.join(format!("{what}-{name}.png"));
                h.render().expect("wgpu render").save(&path).unwrap();
                eprintln!("wrote {}", path.display());
            };
            shot(&mut h, "version-ask");
            press_button(&mut h, "Not now");
            shot(&mut h, "version-read-only");
        }
    }
}
