//! The Accounts home and Settings (UX step 2, "live-first"): one card per account, tapped
//! to edit it live, with its rarer actions behind ⋯; the app-level sections in Settings,
//! behind the gear. Driven headless with egui_kittest on an in-memory phone layout.

use super::accounts_tests::{accounts_fs, back, phone_on, show};
use super::*;
use eframe::egui::accesskit::Role;
use osrs_sync::SaveTarget;
use std::sync::Arc;

/// The sections that moved from the old Sync screen to Settings.
const SETTINGS: [&str; 4] = ["Keep backups", "Display", "Item list, fonts and menus", "Licences"];

/// The five entries of a card's ⋯ menu: those that open a dialog end in "…".
const MORE: [&str; 5] = ["Copy settings to accounts\u{2026}", "Back up now", "Backups\u{2026}", "Remove from list", "Delete\u{2026}"];

fn shown(h: &AppHarness, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}

/// Taps the gear: Settings.
fn to_settings(h: &mut AppHarness) {
    press_button(h, "Settings");
    h.run_steps(2);
    assert_eq!(app(h).screen, Screen::Settings);
}

/// Opens the ⋯ menu of the card labelled `label`.
fn open_more(h: &mut AppHarness, label: &str) {
    press_label(h, &format!("More for {label}"));
    h.run_steps(2);
    assert!(h.query_by_role_and_label(Role::Button, "Remove from list").is_some(), "the menu is open");
}

/// Every label and value on screen, as read out.
fn visible_texts(h: &AppHarness) -> Vec<String> {
    h.query_all_by(|_| true)
        .flat_map(|n| {
            let node = n.accesskit_node();
            [node.label(), node.value()]
        })
        .flatten()
        .collect()
}

/// Fails naming each text on screen that holds the old words.
fn assert_no_jargon(h: &AppHarness, where_: &str) {
    let old = ["current/", "Game folder", "Copy in current", "u0", "u10"];
    let bad: Vec<String> = visible_texts(h).into_iter().filter(|t| old.iter().any(|o| t.contains(o))).collect();
    assert!(bad.is_empty(), "{where_}: {bad:?}");
}

#[test]
fn cards_open_live() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-cards", fs, l);
    assert_eq!(app(&h).screen, Screen::Accounts, "Accounts is the first screen");
    press_label(&mut h, "Open Test Alt · Work");
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Swaps);
    let source = app(&h).ws.as_ref().expect("a session").session.source.clone();
    assert_eq!(source, SaveTarget::Game(AccountId::fixture(Place::U10)));
    assert!(h.query_by_role_and_label(Role::Button, "Test Alt · Work").is_some(), "the chip names it");
    // Its card says so.
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert!(shown(&h, "editing"));
}

/// Tapping the open account's own card, with an edit pending, only shows its swaps: no
/// "Discard and open", nothing read again, the edit kept.
#[test]
fn open_card_tap_keeps_edits() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-open-card", fs, l);
    press_label(&mut h, "Open Test Main · Personal");
    wait_idle(&mut h);
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_prefs(s, crate::session::Area::GroundItems, |p| {
        p.hidden_ground_items_mut().push("Unsaved test".into());
    });
    let revision = s.revision();
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    press_label(&mut h, "Open Test Main · Personal");
    h.run_steps(3);
    assert!(h.query_by_label("Discard and open").is_none(), "nothing asked");
    assert!(!app(&h).ctl.busy_for_test(), "nothing read again");
    assert_eq!(app(&h).screen, Screen::Swaps);
    let s = &app(&h).ws.as_ref().unwrap().session;
    assert_eq!(s.revision(), revision, "the same session");
    assert_eq!(s.dirty(), [FileKind::Preferences2], "the edit is kept");
}

#[test]
fn more_menu_has_the_five_actions() {
    let (fs, l) = accounts_fs();
    // With a backup: Backups… is offered only then.
    fs.put(&super::accounts_tests::backup_file(&l, &AccountId::fixture(Place::U0), "2026-12-05_10-00-00Z/entryswaps.dat"), b"x");
    let mut h = phone_on("home-more", fs, l);
    open_more(&mut h, "Test Main · Personal");
    for entry in MORE {
        assert!(h.query_by_role_and_label(Role::Button, entry).is_some(), "{entry}");
    }
    // The old row buttons are gone.
    for gone in ["Copy settings from Test Main · Personal", "Show backups of Test Main · Personal", "Remove Test Main · Personal", "Delete Test Main · Personal"] {
        assert!(h.query_by_label(gone).is_none(), "{gone}");
    }
    press_button(&mut h, "Remove from list");
    wait_idle(&mut h);
    assert!(!shown(&h, "Remove Test Main · Personal?"), "Remove asks nothing");
    assert!(shown(&h, "Removed Test Main · Personal from the list"));
}

#[test]
fn settings_holds_app_sections() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-settings", fs, l);
    for s in SETTINGS {
        assert!(!shown(&h, s), "{s} is not on Accounts");
    }
    to_settings(&mut h);
    for s in SETTINGS {
        bring_into_view(&mut h, s);
    }
    assert!(!shown(&h, "Open Test Main · Personal"), "no cards in Settings");
}

#[test]
fn no_copy_or_profile_jargon_visible() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-jargon", fs, l);
    assert_no_jargon(&h, "Accounts");
    open_more(&mut h, "Test Main · Personal");
    assert_no_jargon(&h, "the ⋯ menu");
    back(&mut h);
    to_settings(&mut h);
    assert_no_jargon(&h, "Settings");
}

#[test]
fn empty_states_offer_choose_account() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-empty", fs, l);
    h.state_mut().as_mut().unwrap().ws = None;
    for screen in [Screen::Swaps, Screen::Bank, Screen::Ground] {
        h.state_mut().as_mut().unwrap().screen = screen;
        h.run_steps(2);
        assert!(h.query_by_label_contains("Sync screen").is_none(), "{screen:?}: no old wording");
        assert!(h.query_all_by_label("No account open").count() >= 2, "{screen:?}: the chip and the note");
        press_button(&mut h, "Choose account");
        h.run_steps(2);
        assert_eq!(app(&h).screen, Screen::Accounts, "{screen:?}: Choose account goes to Accounts");
    }
}

#[test]
fn no_accounts_found_offers_refresh() {
    let h = phone_on("home-none", Arc::new(MemFs::new()), Layout::android_default());
    assert!(shown(&h, "No accounts found yet: log in to the game once, then Refresh."));
    assert!(h.query_by_role_and_label(Role::Button, "Refresh").is_some());
}

/// Desktop on a computer without the PC client: Accounts says so and points to "Open
/// folder…" in Settings; with the client there and no accounts yet, it says to log in.
#[test]
fn desktop_without_pc_client_points_to_open_folder() {
    const NO_CLIENT: &str = "No PC client found on this computer. Choose its folder under Game folder in Settings, or use Open folder… there to edit a folder of game files.";
    let desktop = |tag: &str, fs: MemFs, pc_users: Option<&str>| {
        let mut h = harness(tag, vec2(1000.0, 720.0));
        let l = Layout::desktop("/s".into(), pc_users.map(Into::into));
        let a = h.state_mut().as_mut().unwrap();
        a.ctl.use_fs_for_test(Arc::new(fs), l);
        a.ctl.refresh_accounts();
        wait_idle(&mut h);
        h
    };
    for (tag, pc_users) in [("home-no-pc-none", None), ("home-no-pc-missing", Some("/pc/users"))] {
        let mut h = desktop(tag, MemFs::new(), pc_users);
        assert!(shown(&h, NO_CLIENT), "{tag}");
        assert!(!shown(&h, "No accounts found yet: log in to the game once, then Refresh."), "{tag}");
        press_button(&mut h, "Open Settings");
        h.run_steps(2);
        assert_eq!(app(&h).screen, Screen::Settings, "{tag}");
        assert!(h.query_by_role_and_label(Role::Button, "Open folder…").is_some(), "{tag}");
    }
    let fs = MemFs::new();
    fs.mkdir("/pc/users");
    let h = desktop("home-pc-empty", fs, Some("/pc/users"));
    assert!(shown(&h, "No accounts found yet: log in to the game once, then Refresh."));
    assert!(!shown(&h, NO_CLIENT));
}

#[test]
fn back_from_settings_goes_to_accounts() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("home-back", fs, l);
    to_settings(&mut h);
    back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 0, "one step per press");
    back(&mut h);
    assert_eq!(app(&h).backgrounded, 1, "from Accounts the app goes to the background");
}

/// The gear is drawn, not shown as a missing glyph, with or without the RuneScape fonts
/// (the button text falls back to egui's own fonts). The fonts have no "⋯": its dots are
/// painted.
#[test]
fn gear_glyph_exists() {
    let mut h = harness("home-glyphs", vec2(412.0, 915.0));
    h.run_steps(1);
    let font = h.ctx.global_style().text_styles[&crate::ui::theme::label_style()].clone();
    assert!(h.ctx.fonts_mut(|f| f.has_glyph(&font, '⚙')), "{font:?}");
}

/// The phone's first frame has its Display settings from the start-up copy in its
/// private storage (the sync folder's file needs root, read with the first account
/// read): the font and the interface size are in use before that read, which then wins
/// and refreshes the copy; the copy's values never go into the shared file.
#[test]
fn the_phone_starts_with_its_start_up_copy() {
    let root = std::env::temp_dir().join("bankstander-ui-tests").join(format!("start-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cache = root.join("cache");
    let paths = crate::settings::LocalPaths::of(&cache);
    let d = crate::settings::DEVICE;
    std::fs::create_dir_all(paths.start.parent().unwrap()).unwrap();
    std::fs::write(&paths.start, format!("{d}font=noto_sans\n{d}ui_scale=150\n")).unwrap();
    crate::settings::phone_start_for_test();
    let sync = root.join("sync");
    let make = |ctx: &egui::Context| App::styled(ctx, cache.clone(), Some(sync.clone()), crate::icons::offline);
    let mut h = with_app_made(Harness::builder().with_size(vec2(1200.0, 900.0)), make);
    let s = app(&h).display.settings;
    assert_eq!((s.font, s.ui_scale), (crate::settings::FontChoice::NotoSans, Some(150)), "before the first frame");
    assert!(!app(&h).ctl.settings_known(), "the sync folder's file is not read yet");
    h.run_steps(2);
    assert_eq!(h.ctx.zoom_factor(), 1.5, "the first frame's size");
    // The account read brings the file, which says otherwise: it wins.
    let (fs, l) = accounts_fs();
    let file = l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/");
    fs.put(&file, format!("{d}font=runescape\n{d}ui_scale=125\nlater.key=x\n").as_bytes());
    let a = h.state_mut().as_mut().unwrap();
    a.ws = None;
    a.ctl.use_fs_for_test(fs.clone(), l);
    a.begin(None);
    wait_idle(&mut h);
    let s = app(&h).display.settings;
    assert_eq!((s.font, s.ui_scale), (crate::settings::FontChoice::RuneScape, Some(125)), "the file wins");
    app(&h).ctl.flush_settings();
    let copy = std::fs::read_to_string(&paths.start).unwrap();
    assert!(copy.contains(&format!("{d}font=runescape\n")) && copy.contains(&format!("{d}ui_scale=125\n")), "the copy follows: {copy}");
    assert!(!copy.contains("later.key"), "{copy}");
    // A change writes only itself; the file never gets the copy's old values.
    let changed = crate::settings::DisplaySettings { seeds: false, ..s };
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().apply(&ctx, crate::controller::Outcome { display: Some(changed), ..Default::default() });
    let text = app(&h).saved_display_text();
    assert!(text.contains(&format!("{d}seeds=false\n")) && text.contains(&format!("{d}ui_scale=125\n")), "{text}");
    assert!(!text.contains("noto_sans") && !text.contains("ui_scale=150"), "{text}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The desktop's "Choose..." picks another Backups folder later in the run: this
/// device's settings stay as they are (font, size, the edit-version answers) and go into
/// the new folder's file, which lacked them.
#[test]
fn another_backups_folder_keeps_this_devices_settings() {
    let root = std::env::temp_dir().join("bankstander-ui-tests").join(format!("another-folder-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (a, b) = (root.join("a"), root.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let d = crate::settings::DEVICE;
    std::fs::write(a.join(osrs_sync::settings::FILE), format!("{d}font=noto_sans\n{d}ui_scale=150\nedit_version.entryswaps=3\n")).unwrap();
    let cache = root.join("cache");
    let make = |ctx: &egui::Context| App::styled(ctx, cache.clone(), Some(a.clone()), crate::icons::offline);
    let mut h = with_app_made(Harness::builder().with_size(vec2(1200.0, 900.0)), make);
    assert_eq!(app(&h).display.settings.font, crate::settings::FontChoice::NotoSans, "folder A's, read at start");
    let ctl = &mut h.state_mut().as_mut().unwrap().ctl;
    ctl.pick_sync_dir_for_test(b.clone());
    ctl.choose_sync_dir();
    wait_idle(&mut h);
    let s = app(&h).display.settings;
    assert_eq!((s.font, s.ui_scale), (crate::settings::FontChoice::NotoSans, Some(150)), "unchanged");
    assert!(app(&h).ctl.accepted_for_test().contains(osrs_sync::Format::Swaps, "3"), "the answer is kept");
    app(&h).ctl.flush_settings();
    let text = std::fs::read_to_string(b.join(osrs_sync::settings::FILE)).unwrap_or_default();
    for want in [format!("{d}font=noto_sans\n"), format!("{d}ui_scale=150\n"), "edit_version.entryswaps=3\n".into()] {
        assert!(text.contains(&want), "{want} in folder B's file: {text}");
    }
    let _ = std::fs::remove_dir_all(&root);
}

// ---- Start-up: the last account opened live is opened again (Task 7) -----------------

/// A new start on `fs`: no session open, the phone layout, `last` as the account opened
/// live last time; the start runs (draft question, then the account read) until idle.
pub(super) fn start_with_last(tag: &str, fs: Arc<MemFs>, l: Layout, last: Option<AccountId>) -> AppHarness {
    let mut h = harness(tag, vec2(412.0, 915.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ws = None;
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.set_last_account_for_test(last);
    a.begin(None);
    wait_idle(&mut h);
    h
}

const NOTHING_OPENED: &str = "is no longer here, so nothing was opened.";

#[test]
fn reopens_last_account_at_start() {
    let (fs, l) = accounts_fs();
    let alt = AccountId::fixture(Place::U10);
    let h = start_with_last("start-reopen", fs, l, Some(alt.clone()));
    let source = app(&h).ws.as_ref().expect("opened with no tap").session.source.clone();
    assert_eq!(source, SaveTarget::Game(alt));
    assert!(h.query_by_role_and_label(Role::Button, "Test Alt · Work").is_some(), "the chip names it");
    assert!(h.query_by_label_contains(NOTHING_OPENED).is_none());
}

#[test]
fn last_account_gone_opens_nothing() {
    let (fs, l) = accounts_fs();
    let gone = AccountId::new(Place::U10, "55555555");
    let h = start_with_last("start-gone", fs, l, Some(gone));
    assert!(app(&h).ws.is_none(), "nothing opened");
    assert_eq!(app(&h).screen, Screen::Accounts);
    let line = h.query_by_label_contains(NOTHING_OPENED).expect("the Accounts home says why");
    let text = line.value().unwrap_or_default();
    assert!(text.ends_with(&format!("5555 · Work {NOTHING_OPENED}")), "{text:?}");
}

#[test]
fn no_root_opens_nothing() {
    let (fs, l) = accounts_fs();
    fs.set_root(false);
    let h = start_with_last("start-no-root", fs, l, Some(AccountId::fixture(Place::U10)));
    assert!(app(&h).ws.is_none(), "nothing opened without root");
    assert!(h.query_by_label_contains("No root access.").is_some(), "the root note");
    assert!(h.query_by_role_and_label(Role::Button, "Check again").is_some());
    assert!(h.query_by_role_and_label(Role::Button, "Refresh").is_none(), "Check again is the one way on (ACC-L9)");
    assert!(h.query_by_label_contains(NOTHING_OPENED).is_none(), "not said to be gone");
}

/// Opening an account live remembers it, in the settings file (this device's key).
#[test]
fn opening_live_remembers_the_account() {
    let (fs, l) = accounts_fs();
    let mut h = phone_on("start-remember", fs, l);
    assert_eq!(app(&h).ctl.last_account(), None);
    press_label(&mut h, "Open Test Alt · Work");
    wait_idle(&mut h);
    let alt = AccountId::fixture(Place::U10);
    assert_eq!(app(&h).ctl.last_account(), Some(&alt));
    let saved = osrs_sync::settings::Doc::parse(&app(&h).ctl.saved_settings_for_test());
    assert_eq!(crate::settings::last_account(&saved), Some(alt));
}

/// The settings come from the sync folder's file with the first account read (on the
/// phone that read needs root, so the first frame has the start-up copy's): the Display
/// settings and the account opened last follow it, and a change is written back with
/// the file's other lines (another device's, a later build's).
#[test]
fn settings_come_with_the_first_account_read() {
    let (fs, l) = accounts_fs();
    let file = l.sync_dir.join(osrs_sync::settings::FILE).to_string_lossy().replace('\\', "/");
    let alt = AccountId::fixture(Place::U10);
    fs.put(&file, format!("phone.font=runescape\n{d}font=noto_sans\n{d}last_account={}\nlater.key=x\n", alt.key(), d = crate::settings::DEVICE).as_bytes());
    let h = start_with_last("settings-first-read", fs.clone(), l, None);
    assert_eq!(app(&h).display.settings.font, crate::settings::FontChoice::NotoSans, "put in use");
    assert_eq!(app(&h).ws.as_ref().map(|w| w.session.source.clone()), Some(SaveTarget::Game(alt)), "the account opened last");
    let mut h = h;
    let s = crate::settings::DisplaySettings { seeds: false, ..app(&h).display.settings };
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().apply(&ctx, crate::controller::Outcome { display: Some(s), ..Default::default() });
    let text = app(&h).saved_display_text();
    for line in ["phone.font=runescape\n", "later.key=x\n", &format!("{}seeds=false\n", crate::settings::DEVICE), &format!("{}font=noto_sans\n", crate::settings::DEVICE)] {
        assert!(text.contains(line), "{line} in {text}");
    }
}

// ---- Settings > Game folder (desktop; Linux and macOS, review 3 F7) ---------------------

/// A PC client folder in a temp folder: `<root>/Jagex/Old School Runescape` with one
/// account holding a game file.
fn temp_client(root: &Path) -> osrs_sync::pc_client::ClientFolder {
    let dir = root.join("Jagex").join("Old School Runescape");
    let account = dir.join("users").join("123456789");
    std::fs::create_dir_all(&account).unwrap();
    std::fs::write(account.join("entryswaps.dat"), b"x").unwrap();
    osrs_sync::pc_client::ClientFolder { users: dir.join("users"), dir }
}

/// The desktop's Settings, with Auto finding `found`.
fn game_folder_settings(tag: &str, found: Vec<osrs_sync::pc_client::ClientFolder>) -> AppHarness {
    let mut h = harness(tag, vec2(1000.0, 900.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.find_clients_for_test(Arc::new(move || found.clone()));
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    show(&mut h, Screen::Settings);
    bring_into_view(&mut h, "Choose game folder…");
    h
}

/// The temp root of a Game folder test.
fn game_root(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join("bankstander-ui-tests").join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

#[test]
fn game_folder_auto_says_what_it_found() {
    let root = game_root("game-auto");
    let (a, b) = (temp_client(&root.join("a")), temp_client(&root.join("b")));
    let h = game_folder_settings("game-auto", vec![a.clone(), b.clone()]);
    assert!(shown(&h, &format!("Auto: {}", a.dir.display())), "the first found is used");
    assert!(h.query_by_label_contains(&b.dir.display().to_string()).is_some(), "the others are named");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(a.users.clone()));
    assert!(h.query_by_role_and_label(Role::Button, "Use Auto").is_none_or(|b| b.accesskit_node().is_disabled()), "Auto already");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn game_folder_none_found_says_so() {
    let h = game_folder_settings("game-none", Vec::new());
    assert!(shown(&h, "Auto: no game folder found"));
    assert!(h.query_by_role_and_label(Role::Button, "Choose game folder…").is_some());
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), None);
}

/// Choose…: a folder without accounts is refused (nothing kept); the game's folder (or
/// any folder in it) is kept in the settings and used; Use Auto goes back.
#[test]
fn choosing_a_game_folder_checks_and_keeps_it() {
    let root = game_root("game-choose");
    let found = temp_client(&root.join("found"));
    let mut h = game_folder_settings("game-choose", vec![found.clone()]);
    let key = crate::game_folder::key();
    // Refused: nothing changes.
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    h.state_mut().as_mut().unwrap().ctl.pick_game_folder_for_test(empty.clone());
    press_button(&mut h, "Choose game folder…");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("is not the game's folder").is_some(), "says why");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(found.users.clone()), "still Auto's");
    app(&h).ctl.flush_settings();
    assert!(!app(&h).ctl.saved_settings_for_test().contains(&key), "nothing kept");
    // An account folder inside the game's folder: the game's folder is used and kept.
    let chosen = temp_client(&root.join("mine"));
    h.state_mut().as_mut().unwrap().ctl.pick_game_folder_for_test(chosen.users.join("123456789"));
    press_button(&mut h, "Choose game folder…");
    wait_idle(&mut h);
    assert!(shown(&h, &chosen.dir.display().to_string()), "the folder in use");
    assert!(h.query_by_label_contains("is not the game's folder").is_none(), "the refusal is gone");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(chosen.users.clone()));
    app(&h).ctl.flush_settings();
    let text = app(&h).ctl.saved_settings_for_test();
    assert!(text.contains(&format!("{key}={}\n", chosen.dir.display())), "{text}");
    // Use Auto.
    press_button(&mut h, "Use Auto");
    wait_idle(&mut h);
    assert!(shown(&h, &format!("Auto: {}", found.dir.display())));
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(found.users.clone()));
    app(&h).ctl.flush_settings();
    assert!(!app(&h).ctl.saved_settings_for_test().contains(&key), "the key is out");
    let _ = std::fs::remove_dir_all(&root);
}

/// A chosen folder that is gone at start: no PC folder is used (never Auto's instead),
/// and Settings says why.
#[test]
fn a_chosen_game_folder_gone_is_said_and_not_replaced() {
    let root = game_root("game-gone");
    let found = temp_client(&root.join("found"));
    let gone = root.join("gone").join("Jagex").join("Old School Runescape");
    let sync = root.join("sync");
    std::fs::create_dir_all(&sync).unwrap();
    std::fs::write(sync.join(osrs_sync::settings::FILE), format!("{}={}\n", crate::game_folder::key(), gone.display())).unwrap();
    let cache = root.join("cache");
    let make = |ctx: &egui::Context| App::styled(ctx, cache.clone(), Some(sync.clone()), crate::icons::offline);
    let mut h = with_app_made(Harness::builder().with_size(vec2(1000.0, 900.0)), make);
    let f = found.clone();
    let ctl = &mut h.state_mut().as_mut().unwrap().ctl;
    ctl.find_clients_for_test(Arc::new(move || vec![f.clone()]));
    ctl.refresh_accounts();
    wait_idle(&mut h);
    show(&mut h, Screen::Settings);
    bring_into_view(&mut h, "Choose game folder…");
    assert!(shown(&h, &gone.display().to_string()), "the chosen folder");
    assert!(h.query_by_label_contains("is not the game's folder").is_some(), "and why it isn't used");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), None, "not Auto's instead");
    let _ = std::fs::remove_dir_all(&root);
}

/// The search runs in the account read's job, never on the UI thread (a slow disk or a
/// large ~/Games must not freeze the window).
#[test]
fn the_game_folder_is_looked_for_off_the_ui_thread() {
    let threads = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = threads.clone();
    let mut h = harness("game-thread", vec2(1000.0, 900.0));
    let ctl = &mut h.state_mut().as_mut().unwrap().ctl;
    ctl.find_clients_for_test(Arc::new(move || {
        seen.lock().unwrap().push(std::thread::current().id());
        Vec::new()
    }));
    ctl.refresh_accounts();
    wait_idle(&mut h);
    let ids = threads.lock().unwrap().clone();
    assert!(!ids.is_empty(), "looked for");
    assert!(ids.iter().all(|t| *t != std::thread::current().id()), "never on the UI thread");
}

/// The settings file's game folder changed by another run (or its line gone: Auto):
/// Results says so and the accounts are read again with it.
#[test]
fn a_game_folder_changed_in_the_settings_file_is_followed() {
    let root = game_root("game-follow");
    let (a, b, auto) = (temp_client(&root.join("a")), temp_client(&root.join("b")), temp_client(&root.join("auto")));
    let sync = root.join("sync");
    std::fs::create_dir_all(&sync).unwrap();
    let key = crate::game_folder::key();
    let file = sync.join(osrs_sync::settings::FILE);
    std::fs::write(&file, format!("{key}={}\n", a.dir.display())).unwrap();
    let cache = root.join("cache");
    let make = |ctx: &egui::Context| App::styled(ctx, cache.clone(), Some(sync.clone()), crate::icons::offline);
    let mut h = with_app_made(Harness::builder().with_size(vec2(1000.0, 900.0)), make);
    let found = auto.clone();
    let ctl = &mut h.state_mut().as_mut().unwrap().ctl;
    ctl.find_clients_for_test(Arc::new(move || vec![found.clone()]));
    ctl.refresh_accounts();
    wait_idle(&mut h);
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(a.users.clone()), "the chosen one");
    // Another run chose B.
    std::fs::write(&file, format!("{key}={}\n", b.dir.display())).unwrap();
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(&mut h);
    wait_idle(&mut h);
    let note = app(&h).ctl.run_lines_for_test(0);
    assert!(note.iter().any(|l| l.contains(&format!("Game folder is now {}", b.dir.display()))), "{note:?}");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(b.users.clone()), "read again with B");
    // The line gone: Auto, said too.
    std::fs::write(&file, "").unwrap();
    h.state_mut().as_mut().unwrap().ctl.refresh_accounts();
    wait_idle(&mut h);
    wait_idle(&mut h);
    let note = app(&h).ctl.run_lines_for_test(0);
    assert!(note.iter().any(|l| l.contains("Game folder is now Auto")), "{note:?}");
    assert_eq!(app(&h).ctl.layout_pc_users_for_test(), Some(auto.users.clone()), "read again with Auto's");
    let _ = std::fs::remove_dir_all(&root);
}

/// Accounts at 1920 x 1080 (cards and details) with Test Main's copy in `current/` open:
/// its card says "copy open", nothing says "editing", and the details say what is open,
/// with "Back to the live game", which opens the account live.
#[test]
fn copy_open_marks_its_card() {
    let (fs, l) = accounts_fs();
    let mut h = super::harness("home-copy-open", egui::vec2(1920.0, 1080.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs.clone(), l.clone());
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    let main = AccountId::fixture(Place::U0);
    super::accounts_tests::make_copies(&mut h, &fs, &l);
    super::accounts_tests::open_copy_folder(&mut h, &l, &main);
    show(&mut h, Screen::Accounts);
    assert!(shown(&h, "copy open"), "the card's mark");
    assert!(!shown(&h, "editing"), "not the account being edited");
    let card = h.get_by_role_and_label(Role::Button, "Open Test Main · Personal").rect();
    let mark = h.get_by_label("copy open").rect();
    assert!(card.contains_rect(mark), "on Test Main's card: {mark:?} {card:?}");
    assert!(shown(&h, "Open: Copy (not the live game)."), "the details: {:?}", visible_texts(&h).iter().filter(|t| t.starts_with("Open")).collect::<Vec<_>>());
    press_button(&mut h, "Back to the live game");
    wait_idle(&mut h);
    assert_eq!(app(&h).ws.as_ref().unwrap().session.source, SaveTarget::Game(main));
    show(&mut h, Screen::Accounts);
    assert!(shown(&h, "editing") && !shown(&h, "copy open"), "live now");
}

/// On a wide desktop window with no account open, the details say so and how to open one,
/// in the desktop's word; the first card, the one to click, also takes the keyboard focus.
#[test]
fn empty_details_say_click_on_desktop() {
    let (fs, l) = accounts_fs();
    let mut h = harness("home-details-empty", vec2(1280.0, 800.0));
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.set_phone_for_test();
    a.ctl.use_fs_for_test(fs, l);
    a.ctl.refresh_accounts();
    wait_idle(&mut h);
    h.state_mut().as_mut().unwrap().ws = None;
    h.run_steps(2);
    let card = h.query_all_by(|n| n.label().is_some_and(|l| l.starts_with("Open "))).next().expect("the first card");
    let card_rect = points(&h, card.rect());
    assert!(card.accesskit_node().data().supports_action(eframe::egui::accesskit::Action::Focus), "the first card is focusable");
    let note = points(&h, h.get_by_label("No account open.").rect());
    let how = points(&h, h.get_by_label("Click an account to edit it.").rect());
    assert!(card_rect.right() <= note.left() && how.top() >= note.bottom() - 0.5, "beside the cards, the how under it: {card_rect:?} {note:?} {how:?}");
    assert!(h.query_by_label_contains("Tap an account").is_none(), "no phone word on the desktop");
}

/// A card's ⋯ menu is headed by its account, not "Choose Option" (it is no game object),
/// and the entries that open a dialog end in "…": Copy, Backups and Delete.
#[test]
fn card_menu_is_headed_by_its_account_and_uses_ellipses() {
    let (fs, l) = accounts_fs();
    fs.put(&super::accounts_tests::backup_file(&l, &AccountId::fixture(Place::U0), "2026-12-05_10-00-00Z/entryswaps.dat"), b"x");
    let mut h = phone_on("home-more-heading", fs, l);
    press_label(&mut h, "More for Test Main · Personal");
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_none(), "not a game object's menu");
    let heading = h.query_all_by_role_and_label(Role::Label, "Test Main · Personal").next();
    assert!(heading.is_some(), "headed by its account");
    for entry in ["Copy settings to accounts\u{2026}", "Back up now", "Backups\u{2026}", "Remove from list", "Delete\u{2026}"] {
        assert!(h.query_by_role_and_label(Role::Button, entry).is_some(), "{entry}");
    }
    // Delete… opens its dialog.
    press_button(&mut h, "Delete\u{2026}");
    wait_idle(&mut h);
    assert!(h.query_by_label_contains("Delete Test Main · Personal").is_some(), "its dialog");
}

/// An account that never set a Shift-click swap has no entryswapsalt.dat: normal, so its
/// card says nothing about it. A missing entryswaps.dat is still said.
#[test]
fn missing_alt_file_is_not_a_status() {
    let (fs, l) = accounts_fs();
    fs.remove(&super::accounts_tests::game_file(&l, &AccountId::fixture(Place::U10), FileKind::EntrySwaps));
    let h = phone_on("home-missing-alt", fs, l);
    let missing: Vec<String> = visible_texts(&h).into_iter().filter(|t| t.starts_with("Missing")).collect();
    assert_eq!(missing, ["Missing entryswaps.dat"], "only Test Alt's swaps file, never the alt file");
}
