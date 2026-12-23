//! The real screens driven headless with egui_kittest: synthetic input goes into the
//! app's own event queue only. A scratch folder of the test fixtures is opened, so
//! nothing in the repo is ever read or written.
//!
//! `screenshots` (ignored by default: needs a GPU adapter) renders PNGs for review:
//! `cargo test -p bankstander screenshots -- --ignored`.

use super::*;
use crate::session::Session;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_kittest::Harness;
use eframe::egui::{vec2, Event, PointerButton, Rect, TouchDeviceId, TouchId, TouchPhase};
use osrs_sync::{AccountId, FileInfo, FileKind, Layout, MemFs, Place, StatusRow};

/// The osrs-formats u0 test fixtures under the game's file names.
pub(super) const FIXTURES: [(&str, &[u8]); 3] = [
    ("entryswaps.dat", crate::test_support::SWAPS),
    ("entryswapsalt.dat", crate::test_support::SWAPS_ALT),
    ("preferences2.dat", crate::test_support::PREFS),
];

/// The fixture called `name` in [`FIXTURES`].
pub(super) fn fixture(name: &str) -> Vec<u8> {
    FIXTURES.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no fixture {name}")).1.to_vec()
}

/// A scratch copy of the main account, `.../bankstander/current/u0-<id>/`, holding the
/// [`FIXTURES`].
fn scratch_current(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join("bankstander-ui-tests").join(format!("{tag}-{}", std::process::id()));
    let dir = root.join("bankstander").join("current").join(AccountId::fixture(Place::U0).key());
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in FIXTURES {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    dir
}

fn open(ctx: &egui::Context, tag: &str) -> App {
    open_dir(ctx, scratch_current(tag))
}

/// The app with the copy in `dir` open (as [`open`] makes it).
fn open_dir(ctx: &egui::Context, dir: PathBuf) -> App {
    let mut app = App::styled(ctx, dir.parent().unwrap().join("cache"), None, crate::icons::offline);
    let (target, layout) = osrs_sync::SaveTarget::for_folder(&dir, None, None).unwrap();
    app.ws = Some(Workspace::load(&osrs_sync::LocalFs, layout, target));
    app.session_changed();
    app
}

type AppHarness = Harness<'static, Option<App>>;

/// The app is made before its first frame (as `App::new` is), so the theme and fonts
/// are in place when the first frame starts.
fn with_app(builder: egui_kittest::HarnessBuilder<Option<App>>, tag: &str) -> AppHarness {
    with_app_made(builder, |ctx| open(ctx, tag))
}

/// [`with_app`] with the app `make` builds.
fn with_app_made(builder: egui_kittest::HarnessBuilder<Option<App>>, make: impl FnOnce(&egui::Context) -> App) -> AppHarness {
    let draw = |ui: &mut egui::Ui, app: &mut Option<App>| {
        if let Some(a) = app {
            // The whole window, as eframe gives it (the harness's root has a margin).
            let full = ui.ctx().content_rect();
            let mut root = ui.new_child(egui::UiBuilder::new().max_rect(full));
            root.set_clip_rect(full);
            a.frame_ui(&mut root);
        }
    };
    let mut h = builder.with_step_dt(0.1).build_ui_state(draw, None);
    *h.state_mut() = Some(make(&h.ctx));
    h
}

fn harness(tag: &str, size: egui::Vec2) -> AppHarness {
    with_app(Harness::builder().with_size(size), tag)
}

/// A node's rect in points (AccessKit bounds are in physical pixels).
fn points(h: &AppHarness, r: Rect) -> Rect {
    let ppp = h.ctx.pixels_per_point();
    Rect::from_min_max((r.min.to_vec2() / ppp).to_pos2(), (r.max.to_vec2() / ppp).to_pos2())
}

/// Moves to `pos` and clicks `button` there.
fn click(h: &AppHarness, pos: egui::Pos2, button: PointerButton) {
    h.hover_at(pos);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
    }
}

fn app(h: &AppHarness) -> &App {
    h.state().as_ref().unwrap()
}

fn swaps(h: &AppHarness) -> osrs_formats::SwapFile {
    app(h).ws.as_ref().unwrap().session.swaps().ok().unwrap().clone()
}

fn dirty(h: &AppHarness) -> Vec<FileKind> {
    app(h).ws.as_ref().unwrap().session.dirty()
}

fn to_swaps(h: &mut AppHarness) {
    h.run_steps(1);
    let tab = points(h, h.get_by_label("Swaps").rect());
    click(h, tab.center(), PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(h).screen, Screen::Swaps);
}

/// The rect of line `i`'s name and of its chip showing `text` (the first one below the name).
fn line_rects(h: &AppHarness, i: usize) -> (Rect, Vec<Rect>) {
    let f = swaps(h);
    let l = &f.lines[i];
    let name = points(h, h.get_all_by_label(&l.name).next().unwrap().rect());
    let chips = l
        .options
        .iter()
        .enumerate()
        .map(|(k, o)| {
            let shown = o.strip_prefix('-').unwrap_or(o);
            let kind = crate::ui::swaps::chip_kind(&l.options, k);
            h.get_all_by_label(&crate::ui::widgets::chip_name(shown, kind))
                .map(|n| points(h, n.rect()))
                .filter(|r| r.top() >= name.bottom() - 1.0)
                .min_by(|a, b| a.top().total_cmp(&b.top()))
                .unwrap()
        })
        .collect();
    (name, chips)
}

fn first_line_with_options(h: &AppHarness, n: usize) -> usize {
    swaps(h).lines.iter().position(|l| l.options.len() >= n && l.options.iter().all(|o| !o.starts_with('-'))).unwrap()
}

/// A finger event at `pos` with the pointer events egui-winit sends alongside it. A
/// finger means the phone: the OS is set to Android, as on the device.
fn finger(h: &AppHarness, phase: TouchPhase, pos: egui::Pos2) {
    h.ctx.set_os(egui::os::OperatingSystem::Android);
    h.event(Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None });
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    match phase {
        TouchPhase::Start => {
            h.event(Event::PointerMoved(pos));
            h.event(button(true));
        }
        TouchPhase::Move => h.event(Event::PointerMoved(pos)),
        TouchPhase::End | TouchPhase::Cancel => {
            h.event(button(false));
            h.event(Event::PointerGone);
        }
    }
}

/// A finger put on `from`, held still for `hold` steps (0.1 s each), moved to `to` over
/// three steps and lifted there.
fn finger_drag(h: &mut AppHarness, from: egui::Pos2, to: egui::Pos2, hold: usize) {
    finger(h, TouchPhase::Start, from);
    h.run_steps(hold);
    for k in 1..=3 {
        finger(h, TouchPhase::Move, from + (to - from) * (k as f32 / 3.0));
        h.run_steps(1);
    }
    finger(h, TouchPhase::End, to);
    h.run_steps(2);
}

/// A quick swipe: [`finger_drag`] that moves after 0.1 s, before a drag can arm.
fn flick(h: &mut AppHarness, from: egui::Pos2, to: egui::Pos2) {
    finger_drag(h, from, to, 1);
}

#[test]
fn screen_tabs_switch_screens() {
    let mut h = harness("tabs", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    assert!(h.query_by_label("Shift-click swaps file").is_some());
    h.get_by_label("Accounts").click();
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Accounts);
    // The gear is not a tab: it opens Settings.
    press_button(&mut h, "Settings");
    assert_eq!(app(&h).screen, Screen::Settings);
}

#[test]
fn back_goes_to_accounts_tab() {
    let mut h = harness("back-tab", vec2(412.0, 915.0));
    to_swaps(&mut h);
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 0, "one step per press");
    assert!(dirty(&h).is_empty(), "nothing changed");
}

#[test]
fn back_on_accounts_requests_background() {
    let mut h = harness("back-background", vec2(412.0, 915.0));
    h.run_steps(2);
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
    assert_eq!(app(&h).backgrounded, 1);
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).backgrounded, 2, "each press");
}

#[test]
fn back_ignored_while_busy() {
    let mut h = harness("back-busy", vec2(412.0, 915.0));
    wait_idle(&mut h);
    let _held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).backgrounded, 0, "on Accounts: stays");
    to_swaps(&mut h);
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Swaps, "stays on Swaps");
    assert_eq!(app(&h).backgrounded, 0);
}

/// A job that finishes while another screen is shown is taken in there: the app is not
/// left busy, so Back works again without a visit to Accounts.
#[test]
fn job_finishing_on_another_screen_frees_back() {
    let mut h = harness("job-other-screen", vec2(412.0, 915.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    h.state_mut().as_mut().unwrap().ctl.refresh_status();
    wait_idle(&mut h);
    assert_eq!(app(&h).screen, Screen::Swaps, "never shown Accounts");
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts, "Back works");
}

/// Back closes an open Choose Option menu, and only that.
#[test]
fn back_closes_menu_first() {
    let mut h = harness("back-menu", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let before = swaps(&h);
    let name = before.lines[0].name.clone();
    h.get_all_by_label(&name).next().unwrap().click_secondary();
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "menu open");
    accounts_tests::back(&mut h);
    assert!(h.query_by_label("Choose Option").is_none(), "menu closed");
    assert_eq!(app(&h).screen, Screen::Swaps, "still on Swaps");
    assert_eq!(swaps(&h), before, "nothing picked");
    assert!(dirty(&h).is_empty());
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts, "the next press goes to Accounts");
}

/// Back on the phone with a line's editor open closes the editor and stays on Swaps; the
/// next Back goes to Accounts.
#[test]
fn back_closes_editor_then_leaves() {
    let mut h = harness("back-editor", vec2(412.0, 915.0));
    to_swaps(&mut h);
    let before = swaps(&h);
    swaps_tests::edit_line(&mut h, 0);
    assert!(h.query_by_label("Done").is_some(), "the editor is open");
    accounts_tests::back(&mut h);
    assert!(h.query_by_label("Done").is_none(), "Back closed the editor");
    assert_eq!(app(&h).screen, Screen::Swaps, "still on Swaps");
    assert_eq!(swaps(&h), before, "nothing changed");
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts, "the next press goes to Accounts");
    assert_eq!(app(&h).backgrounded, 0);
}

/// Back closes the "+ New swap…" panel first.
#[test]
fn back_closes_new_swap_panel() {
    let mut h = swaps_tests::swaps_harness("back-new-swap", vec2(412.0, 915.0), Some(sample_menus(2778)));
    swaps_tests::guided_add(&mut h, "Ranarr seed");
    assert!(h.query_by_label("Add swap").is_some(), "the panel is open");
    accounts_tests::back(&mut h);
    assert!(h.query_by_label("Add swap").is_none(), "Back closed the panel");
    assert!(h.query_by_label("+ New swap\u{2026}").is_some(), "its button is back");
    assert_eq!(app(&h).screen, Screen::Swaps);
    assert!(dirty(&h).is_empty(), "nothing added");
    accounts_tests::back(&mut h);
    assert_eq!(app(&h).screen, Screen::Accounts);
}

/// Desktop Escape closes the innermost mode the same way, but never changes screen nor
/// backgrounds the app. In a text field Escape first only drops the field's focus.
#[test]
fn escape_closes_editor_and_stays() {
    let escape = |h: &mut AppHarness| {
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    };
    let mut h = harness("escape-editor", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    swaps_tests::edit_line(&mut h, 0);
    assert!(h.query_by_label("Done").is_some(), "the editor is open");
    ctrl(&mut h, egui::Key::F);
    assert!(h.ctx.text_edit_focused(), "the search has the focus");
    escape(&mut h);
    assert!(!h.ctx.text_edit_focused(), "Escape dropped the focus");
    assert!(h.query_by_label("Done").is_some(), "and only that");
    escape(&mut h);
    assert!(h.query_by_label("Done").is_none(), "Escape closed the editor");
    assert_eq!(app(&h).screen, Screen::Swaps);
    escape(&mut h);
    assert_eq!(app(&h).screen, Screen::Swaps, "Escape never changes screen");
    accounts_tests::show(&mut h, Screen::Accounts);
    escape(&mut h);
    assert_eq!(app(&h).backgrounded, 0, "nor backgrounds the app");
}

#[test]
fn secondary_click_on_line_opens_menu_and_deletes_it() {
    let mut h = harness("menu", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let before = swaps(&h);
    let name = before.lines[0].name.clone();
    h.get_all_by_label(&name).next().unwrap().click_secondary();
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "menu open");
    assert!(h.query_all_by_label(&format!("Edit {name}")).next().is_some());
    assert!(h.query_by_label("Cancel").is_some());
    h.get_by_label(&format!("Delete line {name}")).click();
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_none(), "menu closed");
    assert_eq!(swaps(&h).lines.len(), before.lines.len() - 1);
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

#[test]
fn long_press_on_chip_opens_menu_and_does_not_drag() {
    let mut h = harness("long-press", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let i = first_line_with_options(&h, 2);
    let (_, chips) = line_rects(&h, i);
    let pos = chips[0].center();
    let touch = |phase| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None };
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(touch(TouchPhase::Start));
    h.event(Event::PointerMoved(pos));
    h.event(button(true));
    h.run_steps(6); // 0.6 s held still: past our long-press, short of egui's 0.8 s click limit
    assert!(h.query_by_label("Choose Option").is_none(), "a chip is dragged: no menu while held");
    h.event(touch(TouchPhase::End));
    h.event(button(false));
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_some(), "the still hold's release opens it");
    assert!(dirty(&h).is_empty(), "no drag, no toggle");
}

#[test]
fn quick_touch_tap_on_chip_opens_the_editor() {
    let mut h = harness("tap", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let i = first_line_with_options(&h, 2);
    let before = swaps(&h).lines[i].options.clone();
    let (_, chips) = line_rects(&h, i);
    let pos = chips[1].center();
    let touch = |phase| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None };
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(touch(TouchPhase::Start));
    h.event(Event::PointerMoved(pos));
    h.event(button(true));
    h.run_steps(1);
    h.event(touch(TouchPhase::End));
    h.event(button(false));
    h.run_steps(2);
    assert!(h.query_by_label("Choose Option").is_none(), "a tap opens no menu");
    assert_eq!(swaps(&h).lines[i].options, before, "a tap moves nothing");
    assert!(h.query_all_by_label(&format!("Back to the game's order {}", before[1])).next().is_some(), "a tap opens the line's editor");
    assert!(dirty(&h).is_empty());
}

/// Whether the button labelled `label` is enabled.
fn button_enabled(h: &AppHarness, label: &str) -> bool {
    !h.get_all_by_role_and_label(egui::accesskit::Role::Button, label).next().unwrap().accesskit_node().is_disabled()
}

/// Shows Settings (behind the gear) and lets it settle.
pub(super) fn to_settings(h: &mut AppHarness) {
    h.state_mut().as_mut().unwrap().screen = Screen::Settings;
    h.run_steps(2);
}

fn to_accounts(h: &mut AppHarness) {
    h.run_steps(1);
    h.get_by_label("Accounts").click();
    h.run_steps(3);
    assert_eq!(app(h).screen, Screen::Accounts);
}

#[test]
fn save_disabled_without_changes() {
    let mut h = harness("save-disabled", vec2(1000.0, 720.0));
    to_accounts(&mut h);
    assert!(dirty(&h).is_empty());
    assert!(!button_enabled(&h, "Save"), "nothing to save");
    // Edit, then edit back by hand to the loaded bytes (no Discard).
    let before = swaps(&h);
    let first = before.lines[0].name.clone();
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_swaps(&mut w.session, false, |f| {
        f.lines[0].name = format!("{first}x");
    });
    h.run_steps(2);
    assert!(button_enabled(&h, "Save"), "an edit");
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_swaps(&mut w.session, false, |f| {
        f.lines[0].name = first;
    });
    h.run_steps(2);
    assert_eq!(swaps(&h), before);
    assert!(!button_enabled(&h, "Save"), "edited back: nothing to save");
}

#[test]
fn cant_save_disables_the_save_button() {
    let mut h = harness("cant-save", vec2(1000.0, 720.0));
    to_accounts(&mut h);
    let w = h.state_mut().as_mut().unwrap().ws.as_mut().unwrap();
    crate::test_support::edit_swaps(&mut w.session, false, |f| {
        f.lines[0].options[0] = "a,b".into();
    });
    h.run_steps(2);
    assert!(app(&h).ws.as_ref().unwrap().session.encode().is_err(), "the edit can't be encoded");
    assert!(!button_enabled(&h, "Save"), "Save is greyed");
    ctrl(&mut h, egui::Key::S);
    assert!(!app(&h).ctl.busy_for_test(), "Ctrl+S doesn't save it either");
}

#[test]
fn dragging_a_chip_reorders_options() {
    let mut h = harness("drag", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let i = first_line_with_options(&h, 2);
    let before = swaps(&h).lines[i].options.clone();
    let (_, chips) = line_rects(&h, i);
    let (from, to) = (chips[0].center(), chips[1].center());
    h.hover_at(from);
    h.drag_at(from);
    h.hover_at(from + vec2(12.0, 0.0));
    h.hover_at(to);
    h.hover_at(to);
    h.drop_at(to);
    h.run_steps(2);
    let after = &swaps(&h).lines[i].options;
    assert_eq!(after[0], before[1]);
    assert_eq!(after[1], before[0]);
    assert_eq!(dirty(&h), [FileKind::EntrySwaps]);
}

#[test]
fn hovering_left_click_chip_shows_tooltip() {
    let mut h = harness("tooltip", vec2(1000.0, 720.0));
    to_swaps(&mut h);
    let (_, chips) = line_rects(&h, 0);
    h.hover_at(chips[0].center());
    h.run_steps(8);
    assert!(h.query_by_label("Left-click").is_some(), "tooltip shown");
    assert!(dirty(&h).is_empty());
}

#[test]
fn failed_font_refresh_shows_error_in_results_and_keeps_fonts() {
    let mut h = harness("fonts-failed", vec2(1000.0, 720.0));
    to_settings(&mut h);
    h.run_steps(1);
    assert!(h.query_by_label("Refresh fonts").is_some(), "button in Settings");
    let before = h.ctx.fonts(|f| f.definitions().clone());
    let e = "Could not build the fonts: download failed: archive.openrs2.org: timed out";
    h.state_mut().as_mut().unwrap().ctl.finish_fonts_for_test(Err(crate::fonts::RefreshError { message: e.into(), kept: true }));
    h.run_steps(3);
    assert_eq!(h.query_all_by_label(e).count(), 2, "error in Results, and in a toast");
    assert!(h.query_by_label("The current fonts are kept; Refresh fonts tries again.").is_some());
    assert_eq!(app(&h).display.fonts.count(), 0);
    assert_eq!(h.ctx.fonts(|f| f.definitions().clone()), before, "fonts not reinstalled");
}

/// Steps until the Accounts screen is idle (a job runs on a real thread).
fn wait_idle(h: &mut AppHarness) {
    crate::test_support::wait_until("Accounts screen still busy", || {
        h.run_steps(1);
        !app(h).ctl.busy_for_test()
    });
    h.run_steps(2);
}

/// [`wait_idle`] with the app's clock held still: each poll is a frame, and each frame
/// would add the harness's 0.1 s, so a slow job (a loaded machine) would age a toast
/// past its time while the test only waits. For tests that keep a toast across a job.
fn wait_idle_still(h: &mut AppHarness) {
    wait_still(h, "Accounts screen still busy", |h| !app(h).ctl.busy_for_test());
    h.run_steps(2);
}

/// Runs a frame at a time until `done` says yes (see `test_support::wait_until`), with
/// the app's clock held where it is: waiting on a thread (a job, a draft's writer) takes
/// no frame time, however slow the machine. The clock runs on afterwards (the harness
/// keeps a time it is given for every later frame, so it is handed back).
fn wait_still(h: &mut AppHarness, what: &str, mut done: impl FnMut(&mut AppHarness) -> bool) {
    let now = h.ctx.input(|i| i.time);
    crate::test_support::wait_until(what, || {
        h.input_mut().time = Some(now);
        h.run_steps(1);
        done(h)
    });
    h.input_mut().time = None;
}

/// Settings › Results › "Copy log" puts the log's last lines on the clipboard, newest
/// last, even before anything ran.
#[test]
fn copy_log_copies_the_last_lines() {
    let mut h = harness("copy-log", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    let dir = crate::file_log::dir_for(&app(&h).cache_dir);
    std::fs::create_dir_all(&dir).unwrap();
    let lines: String = (0..300).map(|i| format!("2026-12-17 09:00:00+01:00 INFO  t: line {i}\n")).collect();
    std::fs::write(dir.join("log.txt"), lines).unwrap();
    to_swaps(&mut h);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    let at = bring_into_view(&mut h, "Results").center();
    click(&h, at, PointerButton::Primary);
    let at = bring_into_view(&mut h, "Copy log").center();
    click(&h, at, PointerButton::Primary);
    h.step();
    let copied = h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    });
    let copied = copied.expect("copied");
    assert!(copied.trim_end().ends_with("line 299"), "{copied}");
    assert_eq!(copied.lines().count(), 200, "the last 200 lines");
    assert!(copied.lines().next().unwrap().ends_with("line 100"));
}

/// On the phone the copy happens on Java's UI thread, which answers later: "Copied…"
/// shows only once it says the clipboard took it; a failure is a Failed toast.
#[test]
fn copy_log_says_copied_only_when_the_phone_did() {
    let mut h = harness("copy-log-answer", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    press_button(&mut h, "Settings");
    h.run_steps(2);
    accounts_tests::show_results(&mut h);
    let key = 0x00c0_9e10_9001_u64;
    h.state_mut().as_mut().unwrap().settings.await_copy_for_test(key, 200);
    h.run_steps(2);
    assert!(h.query_by_label_contains("Copied the last").is_none(), "not before the phone answers");
    assert!(crate::native_bus::requests().deliver(&format!("{}:6java.lang.SecurityException: denied", key as i64)));
    h.run_steps(2);
    assert!(h.query_by_label_contains("Copied the last").is_none(), "not when it failed");
    let toasts = app(&h).toasts.texts_for_test();
    assert!(toasts.iter().any(|t| t == "Could not copy the log: java.lang.SecurityException: denied"), "{toasts:?}");
    let key = key + 1;
    h.state_mut().as_mut().unwrap().settings.await_copy_for_test(key, 200);
    assert!(crate::native_bus::requests().deliver(&format!("{}:5", key as i64)));
    h.run_steps(2);
    assert!(h.query_by_label("Copied the last 200 lines.").is_some(), "copied");
}

#[test]
fn panicking_job_leaves_screen_idle_and_shows_failure() {
    let mut h = harness("job-panic", vec2(1000.0, 720.0));
    wait_idle(&mut h); // the start-up status read
    h.state_mut().as_mut().unwrap().ctl.start_panicking_job_for_test("boom in a job");
    wait_idle(&mut h);
    assert!(h.query_by_label("Stopped with an error: boom in a job").is_some(), "failure in Results");
}

/// A job's panic message is in Results, but no log line holds it (it may quote what the
/// user typed); the panic hook's own line, debug builds only, is not this code's.
#[test]
fn a_job_panic_shows_its_message_but_logs_none() {
    crate::test_log::init();
    let mut h = harness("job-panic-log", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    h.state_mut().as_mut().unwrap().ctl.start_panicking_job_for_test("secret tag 5521");
    wait_idle(&mut h);
    assert!(h.query_by_label("Stopped with an error: secret tag 5521").is_some(), "failure in Results");
    let lines = crate::test_log::lines();
    assert!(lines.iter().any(|l| l == "stopped with an error (panic)"), "logged that it stopped");
    assert!(!lines.iter().any(|l| l.contains("secret tag 5521") && !l.starts_with("panic at ")), "{lines:?}");
}

#[test]
fn vanished_job_leaves_screen_idle_and_shows_failure() {
    let mut h = harness("job-vanished", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    h.state_mut().as_mut().unwrap().ctl.start_vanished_job_for_test();
    wait_idle(&mut h);
    assert!(h.query_by_label("Stopped without a result.").is_some(), "failure in Results");
}

/// Settings > Display > "Font": RuneScape (the default) or Noto Sans, switched at once
/// and saved; with RuneScape chosen but not built, a note says Noto Sans is used.
#[test]
fn font_choice_switches_every_text_and_is_saved() {
    let mut h = harness("font-choice", vec2(1000.0, 720.0));
    to_settings(&mut h);
    h.run_steps(1);
    let lead = |h: &AppHarness, fam: &str| h.ctx.fonts(|f| f.definitions().families[&egui::FontFamily::Name(fam.into())][0].clone());
    let note = "The RuneScape fonts aren't built yet: Noto Sans is used until they are.";
    assert!(h.query_by_label(note).is_some(), "none built: the note");
    let f = || Some(osrs_fonts::testutil::sample_ttf());
    let rs = crate::fonts::RsFonts { plain11: f(), plain12: f(), bold12: f() };
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().install_fonts(&ctx, rs);
    h.run_steps(2);
    assert!(h.query_by_label(note).is_none(), "built: no note");
    assert_eq!(lead(&h, "body"), "rs_plain12");
    let toggled = |h: &AppHarness, l: &str| h.get_by_label(l).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(toggled(&h, "Font RuneScape"), "the default");
    let at = points(&h, h.get_by_label("Font Noto Sans").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(app(&h).display.settings.font, theme::FontChoice::NotoSans);
    for fam in ["title", "label", "game", "body", "small", "overlay"] {
        assert_eq!(lead(&h, fam), "noto_sans", "{fam}");
    }
    assert!(toggled(&h, "Font Noto Sans"));
    assert!(app(&h).saved_display_text().contains("font=noto_sans\n"), "saved");
    let at = points(&h, h.get_by_label("Font RuneScape").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert_eq!(lead(&h, "label"), "rs_bold12", "back without a restart");
}

/// Settings, on a screen of `ppp` pixels per point at Interface size `pct`, with the
/// RuneScape faces in use.
fn font_settings(tag: &str, ppp: f32, pct: u16) -> AppHarness {
    let mut h = with_app(Harness::builder().with_size(vec2(1000.0, 1600.0)).with_pixels_per_point(ppp), tag);
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(pct);
    to_settings(&mut h);
    let f = || Some(osrs_fonts::testutil::sample_ttf());
    let ctx = h.ctx.clone();
    h.state_mut().as_mut().unwrap().install_fonts(&ctx, crate::fonts::RsFonts { plain11: f(), plain12: f(), bold12: f() });
    h.run_steps(3);
    h
}

/// At 1.25 px per point (Windows 125 %) no Interface size puts the RuneScape font on
/// whole pixels: the note says so, naming the display scaling, and offers no step. It is
/// gone when Noto Sans is chosen.
#[test]
fn font_note_is_honest_at_125() {
    let note = "At your display scaling (125 %) the RuneScape font can't sit on whole pixels; Noto Sans is sharper.";
    let mut h = font_settings("font-note-125", 1.25, 100);
    assert!(h.query_by_label(note).is_some(), "the note");
    assert!(h.query_by_label_contains("crisp at").is_none(), "no step offered");
    let at = points(&h, h.get_by_label("Font Noto Sans").rect()).center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(3);
    assert!(h.query_by_label(note).is_none(), "not when Noto Sans is chosen");
}

/// Where some offered Interface size is crisp but the one in use isn't, the note names
/// those steps; at a crisp size there is no note (U6).
#[test]
fn font_note_names_the_crisp_steps() {
    let both = "RuneScape text is crisp at 100 % and 200 %; Noto Sans is sharper at this size.";
    let h = font_settings("font-note-soft", 1.0, 125);
    assert!(h.query_by_label(both).is_some());
    let three = "RuneScape text is crisp at 100 %, 150 % and 200 %; Noto Sans is sharper at this size.";
    let h = font_settings("font-note-three", 2.0, 125);
    assert!(h.query_by_label(three).is_some());
    for (ppp, pct) in [(1.0, 100), (2.0, 100)] {
        let h = font_settings(&format!("font-note-{ppp}"), ppp, pct);
        assert!(h.query_by_label_contains("sharper").is_none(), "{ppp} at {pct} %");
    }
}

/// At start, with no RuneScape font built, one toast offers to build the fonts and menus
/// (U11); either answer is kept, so a restart offers nothing. Build starts both.
#[test]
fn first_start_offers_to_build_fonts_once() {
    let offer = "Build the RuneScape fonts and game menus from the game cache (about 3 MB download)?";
    let mut h = harness("build-offer", vec2(1000.0, 720.0));
    h.state_mut().as_mut().unwrap().offer_build();
    h.run_steps(2);
    assert_eq!(h.query_all_by_label(offer).count(), 1, "one offer");
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Build").is_some());
    press_button(&mut h, "Not now");
    h.run_steps(2);
    assert!(h.query_by_label(offer).is_none(), "answered");
    assert!(app(&h).saved_display().build_offered, "kept");
    // A restart, on the same settings.
    let cache = app(&h).cache_dir.clone();
    let mut again = App::styled(&h.ctx, cache, None, crate::icons::offline);
    again.offer_build();
    assert!(again.toasts.texts_for_test().is_empty(), "offered once: {:?}", again.toasts.texts_for_test());
    // Build: the fonts' refresh and the menus' build both start.
    let mut h = harness("build-offer-build", vec2(1000.0, 720.0));
    h.state_mut().as_mut().unwrap().offer_build();
    h.run_steps(2);
    bank_tests::wait_sync_idle(&mut h);
    // Both requests wait at a gate this test holds until it has seen them running, so
    // neither can end (offline) within the step that checks they started.
    static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    fn gate() {
        while !OPEN.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    /// Opens the gate however the test ends, so no request waits on.
    struct Release;
    impl Drop for Release {
        fn drop(&mut self) {
            OPEN.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let release = Release;
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.fonts_fetch = || {
        gate();
        Err(osrs_fonts::FontError::Http("archive.openrs2.org: no network".into()))
    };
    let held_offline = |v: &osrs_menus::Validators| {
        gate();
        offline(v)
    };
    a.menus.source = crate::menus::Source { caches_json: held_offline, build: |_| Err(osrs_menus::MenuError::Http("archive.openrs2.org: no network".into())) };
    press_button(&mut h, "Build");
    h.run_steps(1);
    assert!(app(&h).saved_display().build_offered, "kept");
    assert!(app(&h).menus_busy(), "the menus' build started");
    assert_eq!(app(&h).ctl.job_label_any(), Some("Downloading the RuneScape fonts…"), "the fonts' refresh started");
    // Let go: both end, offline.
    drop(release);
    crate::test_support::wait_until("the fonts and menus requests end", || {
        h.run_steps(1);
        !app(&h).menus_busy() && app(&h).ctl.job_label_any().is_none()
    });
}

/// Build pressed while a job runs: the fonts' refresh waits for it, and another toast's
/// button pressed meanwhile doesn't drop it (the offer isn't made again).
#[test]
fn build_offer_while_busy_still_refreshes_the_fonts() {
    static FETCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let mut h = harness("build-offer-busy", vec2(1000.0, 720.0));
    bank_tests::wait_sync_idle(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.fonts_fetch = || {
        FETCHED.store(true, std::sync::atomic::Ordering::SeqCst);
        Err(osrs_fonts::FontError::Http("archive.openrs2.org: no network".into()))
    };
    a.menus.source = crate::menus::Source { caches_json: offline, build: |_| Err(osrs_menus::MenuError::Http("archive.openrs2.org: no network".into())) };
    a.offer_build();
    h.run_steps(2);
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    h.run_steps(2); // the job strip moves the toast up
    press_button(&mut h, "Build");
    h.run_steps(1);
    let a = h.state_mut().as_mut().unwrap();
    a.ctl.toast_action(&mut a.ws, crate::controller::ToastAction::ShowResults);
    drop(held);
    bank_tests::wait_sync_idle(&mut h);
    assert!(FETCHED.load(std::sync::atomic::Ordering::SeqCst), "the fonts' refresh ran");
}

#[test]
fn successful_font_refresh_installs_the_fonts() {
    let mut h = harness("fonts-ok", vec2(1000.0, 720.0));
    to_settings(&mut h);
    h.run_steps(1);
    let fams = |h: &AppHarness| h.ctx.fonts(|f| f.definitions().families.clone());
    assert_eq!(fams(&h)[&egui::FontFamily::Name("game".into())][0], "noto_sans", "none built: Noto Sans");
    let ttf = osrs_fonts::testutil::sample_ttf();
    let line = format!("Built RuneScape-Plain-12.ttf ({} KB)", ttf.len().div_ceil(1024));
    let built = osrs_fonts::Face::ALL.iter().map(|&f| (f, ttf.clone())).collect();
    h.state_mut().as_mut().unwrap().ctl.finish_fonts_for_test(Ok(built));
    h.run_steps(3);
    assert!(h.query_by_label(&line).is_some(), "{line} in Results");
    assert_eq!(app(&h).display.fonts.count(), 3);
    // In use at once, no restart.
    assert_eq!(fams(&h)[&egui::FontFamily::Name("game".into())][0], "rs_plain12");
    assert_eq!(fams(&h)[&egui::FontFamily::Name("body".into())][0], "rs_plain12");
}

// ---- Game menus ------------------------------------------------------------------

/// A small index: one item, one NPC.
pub(super) fn sample_menus(cache_id: u32) -> osrs_menus::MenuIndex {
    // Slots as in the live cache (2778): option 1 empty, Wear is option 2.
    let cloak = osrs_menus::ItemMenus::from_ops(["", "Wear", "Monastery Teleport", "Farm Teleport", "Drop"], &["Kandarin Monastery", "Ardougne Farm"]);
    let banker = vec!["Talk-to".into(), "Bank".into(), "Collect".into()];
    osrs_menus::MenuIndex::from_parts(cache_id, Some(243), [("Ardougne cloak 3".into(), cloak)], [("Banker".into(), banker)])
}

fn caches_2778(_: &osrs_menus::Validators) -> Result<osrs_menus::CachesJson, osrs_menus::MenuError> {
    let json = r#"[{"id": 2778, "game": "oldschool", "environment": "live", "builds": [{"major": 243}], "timestamp": "2026-12-01T10:15:04Z"}]"#;
    Ok(osrs_menus::CachesJson::Changed { json: json.into(), validators: Default::default() })
}

/// The same, once the refresh test opens its gate: until then the job is running.
fn held_caches_2778(since: &osrs_menus::Validators) -> Result<osrs_menus::CachesJson, osrs_menus::MenuError> {
    REFRESH_GATE.pass();
    caches_2778(since)
}
static REFRESH_GATE: crate::test_support::Gate = crate::test_support::Gate::new();

/// The same, for the start-up check test.
fn held_check_caches_2778(since: &osrs_menus::Validators) -> Result<osrs_menus::CachesJson, osrs_menus::MenuError> {
    CHECK_GATE.pass();
    caches_2778(since)
}
static CHECK_GATE: crate::test_support::Gate = crate::test_support::Gate::new();

/// Steps until the menus job is done (it runs on a real thread).
fn wait_menus(h: &mut AppHarness) {
    crate::test_support::wait_until("menus job still running", || {
        h.run_steps(1);
        !app(h).menus_busy()
    });
    h.run_steps(2);
}

/// An app over a cache folder whose saved fonts are `ttf` (every face).
fn app_with_saved_fonts(ctx: &egui::Context, tag: &str, ttf: &[u8]) -> App {
    let cache = scratch_current(tag).parent().unwrap().join("cache");
    let dir = crate::fonts::fonts_dir(&cache);
    std::fs::create_dir_all(&dir).unwrap();
    for face in osrs_fonts::Face::ALL {
        std::fs::write(osrs_fonts::font_path(&dir, face), ttf).unwrap();
    }
    App::styled(ctx, cache, None, crate::icons::offline)
}

/// Runs the app's polling until the start-up font rebuild is done.
fn wait_fonts(ctx: &egui::Context, a: &mut App) {
    crate::test_support::wait_until("font rebuild still running", || {
        a.poll_fonts(ctx);
        a.display.fonts_rx.is_none()
    });
}

fn current_fonts() -> Result<Vec<(osrs_fonts::Face, Vec<u8>)>, osrs_fonts::FontError> {
    Ok(osrs_fonts::Face::ALL.iter().map(|&f| (f, osrs_fonts::testutil::sample_ttf())).collect())
}

static OLD_FONT_FETCHES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Fonts saved by an older build are used, and rebuilt once in the background; the new
/// ones are saved and installed, and nothing is said about it.
#[test]
fn old_saved_fonts_rebuild_themselves_once() {
    use std::sync::atomic::Ordering::SeqCst;
    let ctx = egui::Context::default();
    let mut a = app_with_saved_fonts(&ctx, "fonts-old", &osrs_fonts::testutil::old_ttf());
    assert_eq!(a.display.fonts.count(), 3, "the old fonts are used meanwhile");
    a.display.fonts_fetch = || {
        OLD_FONT_FETCHES.fetch_add(1, SeqCst);
        current_fonts()
    };
    a.rebuild_old_fonts(&ctx);
    assert!(a.display.fonts_rx.is_some(), "the rebuild runs in the background");
    a.rebuild_old_fonts(&ctx);
    wait_fonts(&ctx, &mut a);
    assert_eq!(OLD_FONT_FETCHES.load(SeqCst), 1, "built once");
    assert!(a.display.fonts.plain12.as_deref().is_some_and(osrs_fonts::is_current), "the new fonts installed");
    let saved = crate::fonts::load(&crate::fonts::fonts_dir(&a.cache_dir));
    assert!(saved.plain12.as_deref().is_some_and(osrs_fonts::is_current), "and saved");
    assert!(a.ctl.results().is_empty(), "quiet: nothing in Results");
    a.rebuild_old_fonts(&ctx);
    assert!(a.display.fonts_rx.is_none(), "current now: not again");
    assert_eq!(OLD_FONT_FETCHES.load(SeqCst), 1);
}

/// Current saved fonts, or none, start no rebuild.
#[test]
fn current_or_missing_fonts_start_no_rebuild() {
    let ctx = egui::Context::default();
    let mut a = app_with_saved_fonts(&ctx, "fonts-current", &osrs_fonts::testutil::sample_ttf());
    a.display.fonts_fetch = || unreachable!("no rebuild");
    a.rebuild_old_fonts(&ctx);
    assert!(a.display.fonts_rx.is_none());
    let mut b = open(&ctx, "fonts-none");
    assert_eq!(b.display.fonts.count(), 0);
    b.display.fonts_fetch = || unreachable!("no rebuild");
    b.rebuild_old_fonts(&ctx);
    assert!(b.display.fonts_rx.is_none(), "never built: Refresh fonts builds them");
}

/// A rebuild that fails (offline) keeps the old fonts and only logs it.
#[test]
fn failed_font_rebuild_keeps_the_old_fonts_quietly() {
    let ctx = egui::Context::default();
    let old = osrs_fonts::testutil::old_ttf();
    let mut a = app_with_saved_fonts(&ctx, "fonts-offline", &old);
    a.display.fonts_fetch = || Err(osrs_fonts::FontError::Http("archive.openrs2.org: timed out".into()));
    a.rebuild_old_fonts(&ctx);
    wait_fonts(&ctx, &mut a);
    assert_eq!(a.display.fonts.plain12.as_deref(), Some(&old[..]), "the old fonts stay in use");
    assert!(a.ctl.results().is_empty(), "nothing in Results");
}

/// Scrolls the screen (mouse wheel over its middle) until the first node labelled
/// `label` is wholly on screen, below the top bar and above the bottom navigation (which
/// would take the click); its rect in points.
fn bring_into_view(h: &mut AppHarness, label: &str) -> Rect {
    let mut screen = h.ctx.content_rect();
    let panel = |id: &str| egui::PanelState::load(&h.ctx, egui::Id::new(id)).map(|p| p.outer_rect);
    // Only the panels drawn now (a panel's state outlives it): the top bar, and on Compact
    // the navigation.
    let compact = app(h).room_for_test().size.compact();
    if let Some(bar) = panel("top") {
        screen.min.y = screen.min.y.max(bar.bottom());
    }
    if let Some(nav) = panel("nav").filter(|_| compact) {
        screen.max.y = screen.max.y.min(nav.top());
    }
    let mut last = None;
    for _ in 0..20 {
        // A row of a long list that is not in view isn't laid out at all: scroll down to it.
        let Some(node) = h.query_all_by_label(label).next() else {
            h.hover_at(screen.center());
            h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -400.0), phase: TouchPhase::Move, modifiers: Default::default() });
            h.run_steps(3);
            continue;
        };
        let r = points(h, node.rect());
        // On screen and settled (wheel scrolling glides).
        if screen.contains_rect(r) && last == Some(r) {
            return r;
        }
        last = Some(r);
        if screen.contains_rect(r) {
            h.run_steps(2);
            continue;
        }
        let dy = (screen.center().y - r.center().y).clamp(-400.0, 400.0);
        h.hover_at(screen.center());
        h.event(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, dy), phase: TouchPhase::Move, modifiers: Default::default() });
        h.run_steps(3);
    }
    panic!("{label:?} can't be scrolled into view");
}

/// Clicks the first button labelled `label` where it is (no scrolling: e.g. one in the
/// session bar or a dialog) and runs a frame.
fn press_button(h: &mut AppHarness, label: &str) {
    let n = h.query_all_by_role_and_label(egui::accesskit::Role::Button, label).next().unwrap_or_else(|| panic!("no {label:?} button"));
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(1);
}

/// Opens the change sheet: taps the session bar's change count ("• 1 change").
fn open_changes(h: &mut AppHarness) {
    let n = h
        .query_all_by(|n| n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.starts_with("• ")))
        .next()
        .expect("the change count");
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(2);
}

/// Discards the open session's changes: the change sheet's Discard (the sheet is the
/// confirmation).
fn discard_changes(h: &mut AppHarness) {
    open_changes(h);
    press_button(h, "Discard");
    h.run_steps(2);
}

/// Clicks the button labelled `label` and runs a frame.
fn press_label(h: &mut AppHarness, label: &str) {
    let at = bring_into_view(h, label).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(1);
}

/// T23 (ACC-L12): "Keep at least 5 backups." waits until the number is done with: not
/// while it is typed, but once the field loses focus or Apply is pressed (Apply then
/// keeps the setting as it was).
#[test]
fn keep_backups_waits_for_apply() {
    let (fs, l) = accounts_tests::accounts_fs();
    let mut h = accounts_tests::phone_on("keep-waits", fs, l);
    accounts_tests::show(&mut h, Screen::Settings);
    const RULE: &str = "Keep at least 5 backups.";
    let shown = |h: &AppHarness| h.query_all_by_label(RULE).next().is_some();
    press_label(&mut h, "Custom");
    h.run_steps(2);
    let field = |h: &mut AppHarness| {
        // The number field is the last text field above Apply (one scroll, so the rects agree).
        let apply = bring_into_view(h, "Apply").top();
        let f = h.query_all_by_role(egui::accesskit::Role::TextInput).map(|n| points(h, n.rect())).filter(|r| r.top() < apply).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        f.center()
    };
    let at = field(&mut h);
    bank_tests::retype(&mut h, at, "3");
    assert!(!shown(&h), "not while typing");
    // Apply: refused, and now it says why.
    press_label(&mut h, "Apply");
    h.run_steps(2);
    assert!(shown(&h), "after Apply");
    assert_eq!(app(&h).ctl.keep_for_test(), Some(osrs_sync::retention::Keep::Forever), "nothing applied");
    // Typing again: it waits again, then shows when the field loses focus.
    let at = field(&mut h);
    bank_tests::retype(&mut h, at, "4");
    assert!(!shown(&h), "typing again");
    h.key_press(egui::Key::Tab);
    h.run_steps(2);
    assert!(shown(&h), "after the field loses focus");
    // A valid number takes it away.
    let at = field(&mut h);
    bank_tests::retype(&mut h, at, "6");
    assert!(!shown(&h));
}

/// T23 (ACC-L7): "Item labels" heads the herb and plant ticks and Label length in
/// Display, after Interface size and before the hold settings.
#[test]
fn item_labels_head_their_settings() {
    let mut h = harness("item-labels", vec2(1000.0, 720.0));
    to_settings(&mut h);
    let top = |h: &AppHarness, l: &str| points(h, h.get_by_label(l).rect()).top();
    let head = top(&h, "Item labels");
    assert!(top(&h, "Interface size") < head);
    for l in ["Herb seeds", "Tree seedlings and saplings", "Label length"] {
        assert!(head < top(&h, l), "{l} under the heading");
    }
    assert!(top(&h, "Label length") < h.query_all_by_label_contains("hold before dragging").map(|n| points(&h, n.rect()).top()).fold(f32::INFINITY, f32::min));
}

const STATUS_2778: &str = "Game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC";

#[test]
fn refresh_menus_button_builds_saves_and_installs_the_menus() {
    let mut h = harness("menus-ok", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    h.run_steps(1);
    assert!(h.query_by_label("Game menus not built yet; Build makes them (until then, options come from the swap file)").is_some());
    h.state_mut().as_mut().unwrap().menus.source =
        crate::menus::Source { caches_json: held_caches_2778, build: |_| Ok(sample_menus(2778)) };
    // Never built: the button says Build, as the start-up offer does (ACC-L8).
    assert!(h.query_by_label("Refresh menus").is_none());
    press_label(&mut h, "Build menus");
    assert!(app(&h).menus.rx.is_some(), "the build runs in the background");
    h.run_steps(1);
    assert!(h.query_by_label("Building the game menus…").is_some(), "busy line");
    assert!(h.get_by_label("Build menus").accesskit_node().is_disabled(), "one run at a time");
    REFRESH_GATE.open();
    wait_menus(&mut h);
    let line = "Built the game menus from cache 2778 (build 243): 1\u{a0}item, 1\u{a0}NPC";
    assert!(h.query_by_label(line).is_some(), "{line} in Results");
    assert!(h.query_by_label(STATUS_2778).is_some(), "status");
    assert_eq!(app(&h).menus.index.as_deref(), Some(&sample_menus(2778)));
    let dir = crate::menus::menus_dir(&app(&h).cache_dir);
    assert_eq!(osrs_menus::load_index(&dir), Some(sample_menus(2778)), "saved beside the fonts");
    assert!(h.query_by_label("Refresh menus").is_some() && h.query_by_label("Build menus").is_none(), "built: Refresh from now on");
}

#[test]
fn failed_menu_refresh_keeps_the_menus_and_shows_the_error() {
    let mut h = harness("menus-failed", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2777)));
    a.menus.source = crate::menus::Source {
        caches_json: caches_2778,
        build: |_| Err(osrs_menus::MenuError::Http("archive.openrs2.org: timed out".into())),
    };
    h.run_steps(1);
    press_label(&mut h, "Refresh menus");
    wait_menus(&mut h);
    let e = "Could not build the menus: download failed: archive.openrs2.org: timed out";
    assert!(h.query_by_label(e).is_some(), "error in Results");
    assert!(h.query_by_label("The current menus are kept; Refresh menus tries again.").is_some());
    assert_eq!(app(&h).menus.index.as_deref(), Some(&sample_menus(2777)), "menus unchanged");
}

#[test]
fn menus_job_that_panics_or_vanishes_is_reported() {
    let mut h = harness("menus-panic", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    h.state_mut().as_mut().unwrap().menus.source =
        crate::menus::Source { caches_json: |_| panic!("boom in menus"), build: |_| unreachable!() };
    h.run_steps(1);
    press_label(&mut h, "Build menus");
    wait_menus(&mut h);
    assert!(h.query_by_label("Stopped with an error: boom in menus").is_some(), "failure in Results");
    let (tx, rx) = std::sync::mpsc::channel::<crate::menus::MenusJob>();
    drop(tx);
    h.state_mut().as_mut().unwrap().menus.rx = Some(rx);
    wait_menus(&mut h);
    assert!(h.query_by_label("Stopped without a result.").is_some(), "failure in Results");
    assert!(app(&h).menus.index.is_none());
}

#[test]
fn start_up_check_is_quiet_when_the_menus_are_current() {
    let mut h = harness("menus-current", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2778)));
    a.menus.source = crate::menus::Source { caches_json: held_check_caches_2778, build: |_| unreachable!() };
    a.refresh_menus(&ctx, false);
    h.run_steps(1);
    assert!(h.query_by_label("Checking for newer game menus…").is_some(), "busy line");
    CHECK_GATE.open();
    wait_menus(&mut h);
    assert_eq!(app(&h).ctl.log_len_for_test(), 0, "nothing in Results");
    assert!(h.query_by_label(STATUS_2778).is_some());
}

fn offline(_: &osrs_menus::Validators) -> Result<osrs_menus::CachesJson, osrs_menus::MenuError> {
    Err(osrs_menus::MenuError::Http("archive.openrs2.org: no network".into()))
}

/// Offline at start-up with menus saved: no red Results entry, a quiet status note.
/// Without saved menus, or on "Refresh menus", the failure is still reported.
#[test]
fn offline_start_up_check_is_quiet_when_menus_exist() {
    let mut h = harness("menus-offline", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2778)));
    a.menus.source = crate::menus::Source { caches_json: offline, build: |_| unreachable!() };
    a.refresh_menus(&ctx, false);
    wait_menus(&mut h);
    assert_eq!(app(&h).ctl.log_len_for_test(), 0, "nothing in Results");
    assert!(h.query_by_label("Couldn't check for newer menus").is_some(), "quiet note");
    assert!(h.query_by_label(STATUS_2778).is_some(), "the menus are kept");

    press_label(&mut h, "Refresh menus");
    wait_menus(&mut h);
    assert_eq!(app(&h).ctl.log_len_for_test(), 1, "a failed Refresh is reported");

    // Without menus there is nothing to check: no download, nothing reported.
    let mut h = harness("menus-offline-none", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.menus.source = crate::menus::Source { caches_json: |_| panic!("no check without menus"), build: |_| unreachable!() };
    a.refresh_menus(&ctx, false);
    assert!(!app(&h).menus_busy(), "no job");
    h.run_steps(2);
    assert_eq!(app(&h).ctl.log_len_for_test(), 0);
    assert!(h.query_by_label("Game menus not built yet; Build makes them (until then, options come from the swap file)").is_some());
}

/// A newer cache found at start-up is offered, not downloaded; "Update menus" builds it.
#[test]
fn start_up_offers_newer_menus_and_builds_them_only_when_asked() {
    let mut h = harness("menus-offer", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2777)));
    a.menus.source = crate::menus::Source { caches_json: caches_2778, build: |_| Ok(sample_menus(2778)) };
    a.refresh_menus(&ctx, false);
    wait_menus(&mut h);
    let offer = "Newer game menus are out (cache 2778). Updating downloads a few MB.";
    assert!(h.query_by_label(offer).is_some(), "offered");
    assert_eq!(app(&h).menus.index.as_deref(), Some(&sample_menus(2777)), "nothing built unasked");
    assert_eq!(app(&h).ctl.log_len_for_test(), 0, "nothing in Results");
    press_label(&mut h, "Update menus");
    wait_menus(&mut h);
    assert_eq!(app(&h).menus.index.as_deref(), Some(&sample_menus(2778)), "built when asked");
    assert!(h.query_by_label(STATUS_2778).is_some());
    assert!(h.query_by_label(offer).is_none(), "no longer offered");
    assert!(h.query_by_label("Update menus").is_none());
}

/// A node's rect in points, by its accessible label.
fn rect_of(h: &AppHarness, label: &str) -> Rect {
    points(h, h.get_by_label(label).rect())
}

/// Settings with saved menus (cache 2777) and a newer cache (2778) offered, `w` points
/// wide (a phone's while the caller holds `phone_touch_for_test`'s guard).
fn offer_settings(tag: &str, w: f32) -> AppHarness {
    let mut h = harness(tag, vec2(w, 1600.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    a.menus.index = Some(std::sync::Arc::new(sample_menus(2777)));
    a.menus.source = crate::menus::Source { caches_json: caches_2778, build: |_| Ok(sample_menus(2778)) };
    a.refresh_menus(&ctx, false);
    wait_menus(&mut h);
    h
}

/// "Item list, fonts and menus" is one row per resource: its name in a column, what is in
/// use beside it, its button at the right. The names and the statuses each start at one
/// x, the buttons end at one x (read out with their row: "Refresh item list", "Refresh
/// fonts"). A newer cache turns the Menus row's button into "Update" (read "Update
/// menus"; there is no "Refresh menus" beside it), in the same place, never after the
/// status's text, and the offer is a line under the row. While the menus build, a
/// spinner and what runs take the status's place and the button ("Refresh menus") is
/// disabled, still at the right.
#[test]
fn settings_resource_rows_line_up() {
    for (w, phone) in [(1000.0, false), (412.0, true)] {
        let _phone = phone.then(crate::ui::widgets::phone_touch_for_test);
        let tag = format!("resource-rows-{w}");
        let mut h = offer_settings(&tag, w);
        let offer = crate::menus::offer(2778);
        assert!(h.query_by_label(&offer).is_some(), "{tag}: offered");
        assert!(h.query_by_label("Refresh menus").is_none(), "{tag}: one button for the menus");
        let names = ["Item list", "Fonts", "Menus"].map(|l| rect_of(&h, l));
        let buttons = ["Refresh item list", "Refresh fonts", "Update menus"].map(|l| rect_of(&h, l));
        assert_eq!(h.get_by_label("Update menus").accesskit_node().label().as_deref(), Some("Update menus"));
        let status = rect_of(&h, &crate::menus::status(Some(&sample_menus(2777))));
        for (n, b) in names.iter().zip(&buttons) {
            assert!((n.left() - names[0].left()).abs() < 0.5, "{tag}: names start at one x: {names:?}");
            assert!((b.right() - buttons[0].right()).abs() < 0.5, "{tag}: buttons end at one x: {buttons:?}");
            assert!(n.top() >= b.top() - 0.5 && n.top() < b.bottom(), "{tag}: name {n:?} beside its button {b:?}");
        }
        let update = buttons[2];
        assert!(status.left() > names[2].right(), "{tag}: the status after the name column");
        assert!(status.right() <= update.left() + 0.5, "{tag}: the status {status:?} ends before Update {update:?}");
        assert!(rect_of(&h, &offer).top() >= update.bottom() - 0.5, "{tag}: the offer under the row");
        assert!((rect_of(&h, &offer).left() - status.left()).abs() < 0.5, "{tag}: under the status");

        let a = h.state_mut().as_mut().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        a.menus.rx = Some(rx);
        a.menus.forced = true;
        h.run_steps(2);
        assert!(h.query_by_label("Building the game menus…").is_some(), "{tag}: the busy line");
        assert!(h.get_by_label("Refresh menus").accesskit_node().is_disabled(), "{tag}: disabled while busy");
        assert!((rect_of(&h, "Refresh menus").right() - buttons[0].right()).abs() < 0.5, "{tag}: busy, still at the right");
        drop(tx);
        h.state_mut().as_mut().unwrap().menus.rx = None;
        h.run_steps(1);
    }
}

/// While a resource is busy its spinner stands beside the whole of what runs: wrapped,
/// the text's lines start after the spinner (a hanging indent), not under it. A running
/// "Refresh fonts" shows its spinner and line in the Fonts row, its button disabled.
#[test]
fn settings_resource_rows_show_what_runs_beside_the_spinner() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = offer_settings("resource-rows-busy", 412.0);
    let column = rect_of(&h, &crate::menus::status(Some(&sample_menus(2777)))).left();
    let a = h.state_mut().as_mut().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    a.menus.rx = Some(rx);
    a.menus.forced = true;
    let fonts = a.ctl.hold_fonts_job_for_test();
    h.run_steps(2);
    let busy = rect_of(&h, "Building the game menus…");
    assert!(busy.left() >= column + 10.0, "the text {busy:?} after the spinner, not under it (column {column})");
    assert!(h.get_by_label("Refresh fonts").accesskit_node().is_disabled());
    let row = rect_of(&h, "Fonts");
    let line = h.query_all_by_label("Downloading the RuneScape fonts…").map(|n| points(&h, n.rect())).find(|r| r.top() < row.bottom() + 0.5 && r.bottom() > row.top() - 0.5);
    let line = line.unwrap_or_else(|| panic!("the fonts' run in the Fonts row {row:?}"));
    assert!(line.left() >= column + 10.0, "beside its spinner: {line:?}");
    drop((tx, fonts));
}

/// On a phone too narrow for a button beside the status, each button goes under its
/// status, starting where the status starts (never after its text); the rows still read
/// name, status, button.
#[test]
fn settings_resource_rows_stack_on_a_narrow_phone() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let h = offer_settings("resource-rows-narrow", 320.0);
    let status = rect_of(&h, &crate::menus::status(Some(&sample_menus(2777))));
    let update = rect_of(&h, "Update menus");
    assert!(update.top() >= status.bottom() - 0.5, "Update {update:?} under the status {status:?}");
    assert!((update.left() - status.left()).abs() < 0.5, "Update {update:?} starts where the status {status:?} does");
    let offer = rect_of(&h, &crate::menus::offer(2778));
    assert!(offer.top() >= update.bottom() - 0.5, "the offer under the row");
    let fonts = rect_of(&h, "Refresh fonts");
    let menus = rect_of(&h, "Menus");
    assert!(fonts.bottom() <= menus.top() + 0.5, "the Fonts row's button before the Menus row");
}

/// The saved menus are read off the UI thread: the app draws without them, and they
/// are in use (and checked) once read.
#[test]
fn saved_menus_are_read_in_the_background() {
    let mut h = harness("menus-load", vec2(1000.0, 1400.0));
    to_settings(&mut h);
    let ctx = h.ctx.clone();
    let a = h.state_mut().as_mut().unwrap();
    crate::menus::save_index(&crate::menus::menus_dir(&a.cache_dir), &sample_menus(2778)).unwrap();
    assert!(a.menus.index.is_none(), "not read while the app is made");
    a.menus.source = crate::menus::Source { caches_json: caches_2778, build: |_| unreachable!() };
    a.load_menus(&ctx);
    assert!(app(&h).menus_busy());
    wait_menus(&mut h);
    assert_eq!(app(&h).menus.index.as_deref(), Some(&sample_menus(2778)));
    assert!(h.query_by_label(STATUS_2778).is_some());
    let dir = crate::menus::menus_dir(&app(&h).cache_dir);
    assert!(dir.join("menus-checked.txt").is_file(), "and checked");
}

// ---- Screenshots -----------------------------------------------------------------

/// Writes `h`'s frame as `name` in the editor's review folder (`.superpowers/shots/editor/`,
/// git-ignored).
fn save(h: &mut AppHarness, name: &str) {
    let img = h.render().expect("wgpu render");
    let path = crate::test_support::review_png_dir("editor").join(name);
    img.save(&path).unwrap();
    eprintln!("wrote {}", path.display());
}

/// Status rows and a finished Pull, shown in Results.
fn with_sync_content(app: &mut App) {
    let fs = MemFs::new();
    let l = Layout::android_default();
    for p in [Place::U0, Place::U10] {
        let a = AccountId::fixture(p);
        let base = a.base(&l).unwrap().to_string_lossy().replace('\\', "/");
        for k in FileKind::ALL {
            fs.put(&format!("{base}/{}", k.file_name()), b"data");
            fs.put(&l.current_path(&a, k).to_string_lossy(), b"old");
        }
    }
    let at = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(22, 45, 5).unwrap().and_utc();
    let report = crate::test_support::pull_every(&fs, &l, at);
    let status = FileKind::ALL
        .iter()
        .map(|&kind| StatusRow { account: AccountId::fixture(Place::Pc), kind, info: Ok(Some(FileInfo { size: 1234, modified: None })) })
        .collect();
    app.ctl.show_for_test(status, "Pull", "22:45:05", l.sync_dir.clone(), report);
}

fn shot_harness(tag: &str, size: egui::Vec2, ppp: f32) -> AppHarness {
    let mut h = with_app(Harness::builder().with_size(size).with_pixels_per_point(ppp).wgpu(), tag);
    let a = h.state_mut().as_mut().unwrap();
    with_sync_content(a);
    // The real item count, if this machine has the item list cached (read only).
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let items = PathBuf::from(local).join("bankstander").join("cache").join("items.json");
        if let Ok(db) = osrs_items::load_cache(&items) {
            a.items.db = db;
        }
    }
    h
}

#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn screenshots() {
    let mut h = shot_harness("shot-wide", vec2(1000.0, 720.0), 1.0);
    h.run_steps(2);
    save(&mut h, "task-10b-sync.png");
    h.state_mut().as_mut().unwrap().ctl.scroll_to_results_for_test();
    h.run_steps(3);
    save(&mut h, "task-10b-sync-results.png");
    to_swaps(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-10b-swaps.png");

    let (name, chips) = line_rects(&h, 0);
    h.hover_at(chips[0].center());
    h.run_steps(8);
    save(&mut h, "task-10b-tooltip.png");

    click(&h, name.center(), PointerButton::Secondary);
    h.run_steps(3);
    save(&mut h, "task-10b-swaps-menu.png");

    // Phone-ish: ~420 dp wide at 2x.
    let mut h = shot_harness("shot-narrow", vec2(420.0, 900.0), 2.0);
    h.run_steps(2);
    save(&mut h, "task-10b-sync-narrow.png");
    to_swaps(&mut h);
    h.remove_cursor();
    h.run_steps(2);
    save(&mut h, "task-10b-swaps-narrow.png");
    let name = swaps_tests::line_anchor(&h, &swaps(&h).lines[0].name);
    click(&h, name.center(), PointerButton::Secondary);
    h.run_steps(3);
    save(&mut h, "task-10b-swaps-menu-narrow.png");
}

/// Installs the RuneScape fonts from `BANKSTANDER_FONTS` (a scratch dir outside the
/// repo), building them there first if it has none.
fn with_rs_fonts(h: &mut AppHarness) {
    let dir = PathBuf::from(std::env::var_os("BANKSTANDER_FONTS").expect("set BANKSTANDER_FONTS to a scratch dir"));
    // The three faces the text uses (Quill 8 is no longer built).
    if !crate::fonts::load(&dir).usable() || crate::fonts::outdated(&crate::fonts::load(&dir)) {
        crate::fonts::refresh(&dir, osrs_fonts::fetch_fonts).expect("building the fonts");
    }
    let rs = crate::fonts::load(&dir);
    assert!(rs.usable(), "the RuneScape fonts in {}", dir.display());
    theme::install_fonts(&h.ctx, &rs, crate::ui::theme::FontChoice::RuneScape);
    let ppp = h.ctx.pixels_per_point();
    let a = h.state_mut().as_mut().unwrap();
    a.display.fonts = rs;
    a.display.fonts_ppp = ppp;
}

#[test]
#[ignore = "renders with wgpu; needs BANKSTANDER_FONTS=<scratch dir> and downloads the fonts there if missing"]
// Not named `*screenshots`: that filter runs the shots that need nothing set up.
fn font_shots_needs_env() {
    let runs = [("fonts-wide", vec2(1000.0, 720.0), 1.0, ""), ("fonts-narrow", vec2(420.0, 900.0), 2.0, "-narrow")];
    for (tag, size, ppp, suffix) in runs {
        let mut h = shot_harness(tag, size, ppp);
        with_rs_fonts(&mut h);
        h.run_steps(2);
        save(&mut h, &format!("task-10c-fonts-sync{suffix}.png"));
        // A failed refresh in Results, below the Refresh buttons.
        let e = "Could not build the fonts: download failed: archive.openrs2.org: timed out";
        h.state_mut().as_mut().unwrap().ctl.finish_fonts_for_test(Err(crate::fonts::RefreshError { message: e.into(), kept: true }));
        h.run_steps(4);
        save(&mut h, &format!("task-10c-fonts-results{suffix}.png"));
        to_swaps(&mut h);
        h.remove_cursor();
        h.run_steps(2);
        let (name, _) = line_rects(&h, 0);
        click(&h, name.center(), PointerButton::Secondary);
        h.run_steps(3);
        save(&mut h, &format!("task-10c-fonts{suffix}.png"));
    }
}

/// Every AccessKit label and value in the last frame.
pub(super) fn texts(h: &AppHarness) -> Vec<String> {
    let mut v = Vec::new();
    for n in h.query_all_by(|_| true) {
        let a = n.accesskit_node();
        v.extend(a.label());
        v.extend(a.value());
    }
    v
}

/// Clicks the button `label` if one is shown (and runs frames): whether there was one.
fn press_if_shown(h: &mut AppHarness, label: &str) -> bool {
    let Some(n) = h.query_all_by_role_and_label(egui::accesskit::Role::Button, label).next() else { return false };
    let at = points(h, n.rect()).center();
    click(h, at, PointerButton::Primary);
    h.run_steps(3);
    true
}

/// What every screen shows that a hint could be in, as "scene: text": Accounts, both swap
/// files and the New swap dialog, Bank (its grid, the inspector's two tabs where it shows,
/// the Add items dialog where that opens it), Ground items and its add dialog, Settings.
fn hint_texts(h: &mut AppHarness) -> Vec<String> {
    // The item list, so the bank's searches show their hints.
    h.state_mut().as_mut().unwrap().items.db = bank_tests::bank_db();
    let mut out = Vec::new();
    let take = |h: &AppHarness, scene: &str, out: &mut Vec<String>| out.extend(texts(h).into_iter().map(|t| format!("{scene}: {t}")));
    let close = |h: &mut AppHarness| {
        for b in ["Cancel", "Done"] {
            if press_if_shown(h, b) {
                return;
            }
        }
    };
    for (screen, name) in [(Screen::Accounts, "accounts"), (Screen::Swaps, "swaps"), (Screen::Bank, "bank"), (Screen::Ground, "ground"), (Screen::Settings, "settings")] {
        accounts_tests::show(h, screen);
        take(h, name, &mut out);
        match screen {
            Screen::Swaps => {
                press_label(h, "Shift-click swaps file");
                h.run_steps(2);
                take(h, "shift-click swaps", &mut out);
                press_label(h, "Swaps file");
                h.run_steps(2);
                assert!(press_if_shown(h, "+ New swap\u{2026}"), "the New swap dialog opens");
                take(h, "new swap dialog", &mut out);
                close(h);
            }
            Screen::Bank => {
                if press_if_shown(h, "Bank swaps") {
                    take(h, "bank swaps tab", &mut out);
                    assert!(press_if_shown(h, "Add items"), "the inspector's other tab");
                    take(h, "add items tab", &mut out);
                }
                if press_if_shown(h, "+ Add items\u{2026}") {
                    take(h, "add items dialog", &mut out);
                    close(h);
                }
                assert!(press_if_shown(h, "New tag"), "the new tag's icon picker");
                take(h, "new tag", &mut out);
                close(h);
            }
            Screen::Ground => {
                assert!(press_if_shown(h, "+ Hide items\u{2026}"), "the add dialog opens");
                take(h, "ground add dialog", &mut out);
                close(h);
            }
            _ => {}
        }
    }
    out
}

/// The desktop's hints say Click and right-click: no label starts with "Tap" or names a
/// tap, nor offers "hold or right-click".
#[test]
fn no_tap_on_desktop_hints() {
    let mut h = harness("no-tap-desktop", vec2(1280.0, 800.0));
    h.run_steps(2);
    let found: Vec<String> = hint_texts(&mut h)
        .into_iter()
        .filter(|t| {
            let text = t.split_once(": ").map_or(t.as_str(), |(_, t)| t).to_lowercase();
            text.starts_with("tap") || text.contains(" tap ") || text.contains("hold or")
        })
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The phone's hints say Tap and hold: none names a right-click or a click.
#[test]
fn no_right_click_on_phone_hints() {
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("no-right-click-phone", vec2(412.0, 915.0));
    h.run_steps(2);
    let found: Vec<String> = hint_texts(&mut h)
        .into_iter()
        .filter(|t| {
            let text = t.split_once(": ").map_or(t.as_str(), |(_, t)| t).to_lowercase();
            text.contains("right-click") || text.starts_with("click") || text.contains(" click ")
        })
        .collect();
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[path = "app_bank_tests.rs"]
mod bank_tests;

#[path = "app_ground_tests.rs"]
mod ground_tests;

/// Settings names the build: the version and the git commit it was built from
/// (e.g. "v0.1.0 · 672e980"), so builds can be told apart on the phone.
#[test]
fn settings_shows_build_label() {
    let mut h = harness("sync-build-label", vec2(412.0, 915.0));
    h.run_steps(2);
    assert_eq!(app(&h).screen, Screen::Accounts);
    press_button(&mut h, "Settings");
    assert_eq!(app(&h).screen, Screen::Settings);
    let want = format!("v{} · ", env!("CARGO_PKG_VERSION"));
    let text = crate::BUILD_LABEL;
    assert!(h.query_by_label(text).is_some(), "{text:?} is shown");
    let commit = text.strip_prefix(&want).unwrap_or_else(|| panic!("{text:?}"));
    // A build from uncommitted changes says so.
    let sha = commit.strip_suffix("-dirty").unwrap_or(commit);
    assert!(commit == "unknown" || (sha.len() >= 7 && sha.chars().all(|c| c.is_ascii_hexdigit())), "{text:?}");
}

/// "Licences" beside the build label shows the third-party notices the app carries;
/// Close (a list asks nothing to cancel: R3-UI-3) closes them.
#[test]
fn settings_licences_shows_the_notices() {
    // Tall enough for the whole Settings screen: the label is at its foot.
    let mut h = harness("sync-licences", vec2(412.0, 3000.0));
    to_settings(&mut h);
    h.run_steps(2);
    let notice = "Copyright (c) 2016-2017, Adam <Adam@sigterm.info> All rights reserved.";
    assert!(h.query_by_label(notice).is_none());
    bank_tests::tap_on(&mut h, "Licences", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(notice).is_some(), "RuneLite's notice is shown");
    assert!(
        h.query_by_label("Item data: OSRS Wiki (CC BY-NC-SA 3.0). Item icons and herb labels: RuneLite.").is_some(),
        "where the item data comes from"
    );
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Cancel").is_none(), "no Cancel");
    // Only the paragraphs in view are laid out (P3-1: there are over a thousand).
    let paras = crate::notices::paragraphs();
    let set: std::collections::HashSet<&str> = paras.iter().map(String::as_str).collect();
    let shown = |h: &AppHarness| h.query_all_by(|n| n.label().or_else(|| n.value()).is_some_and(|l| set.contains(l.as_str()))).count();
    let last = |h: &AppHarness| h.query_all_by_label(paras.last().unwrap()).next().is_some();
    assert!((1..=40).contains(&shown(&h)), "{} of {} paragraphs laid out", shown(&h), paras.len());
    // Where they were measured to be: one under the other, the item gap apart.
    let gap = h.ctx.global_style().spacing.item_spacing.y;
    let stacked = |h: &AppHarness| {
        let mut rects: Vec<egui::Rect> = h.query_all_by(|n| n.label().or_else(|| n.value()).is_some_and(|l| set.contains(l.as_str()))).map(|n| points(h, n.rect())).collect();
        rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
        // A paragraph may be read out by more than one node: one rect each.
        rects.dedup();
        for w in rects.windows(2) {
            assert!((w[1].top() - w[0].bottom() - gap).abs() < 0.5, "{:?} then {:?}: not {gap} apart", w[0], w[1]);
        }
    };
    stacked(&h);
    // Scrolled to the end: the last paragraph, the crates' lists on the way.
    let at = points(&h, h.get_by_label(notice).rect()).center();
    let mut crates = false;
    for _ in 0..400 {
        h.hover_at(at);
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -2000.0), phase: egui::TouchPhase::Move, modifiers: Default::default() });
        h.run_steps(2);
        crates |= h.query_by_label_contains("- eframe 0.35.0").is_some();
        if last(&h) {
            break;
        }
    }
    assert!(crates, "and the crates");
    assert!(last(&h), "the end is reached");
    assert!(shown(&h) <= 40, "still a screenful: {}", shown(&h));
    stacked(&h);
    bank_tests::tap_on(&mut h, "Close", PointerButton::Primary);
    h.run_steps(2);
    assert!(h.query_by_label(notice).is_none(), "closed");
}

#[path = "app_layout_tests.rs"]
mod layout_tests;

#[path = "app_adaptive_tests.rs"]
mod adaptive_tests;

#[path = "app_swaps_tests.rs"]
mod swaps_tests;

#[path = "app_accounts_tests.rs"]
mod accounts_tests;

#[path = "app_add_tests.rs"]
mod add_tests;

#[path = "app_drafts_tests.rs"]
mod drafts_tests;

#[path = "app_retention_tests.rs"]
mod retention_tests;

#[path = "app_session_bar_tests.rs"]
mod session_bar_tests;

#[path = "app_backups_tests.rs"]
mod backups_tests;

/// A line's edit button is a pencil on the name's row, with no separate Edit row.
#[test]
fn edit_is_inline_pencil() {
    let mut h = harness("edit-inline-pencil", swaps_tests::CARDS);
    to_swaps(&mut h);
    let i = first_line_with_options(&h, 3);
    let (name, chips) = line_rects(&h, i);
    let line_name = swaps(&h).lines[i].name.clone();
    let role = eframe::egui::accesskit::Role::Button;
    assert!(h.query_all_by_role_and_label(role, "Edit").next().is_none(), "no bare Edit");
    let edit = h
        .query_all_by_role_and_label(role, &format!("Edit {line_name}"))
        .map(|n| points(&h, n.rect()))
        .filter(|r| r.top() >= name.top() - crate::ui::widgets::min_touch())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    assert!((edit.center().y - name.center().y).abs() < 1.0, "the pencil {edit:?} is on the name row {name:?}");
    assert!(edit.left() >= name.right(), "after the name");
    assert!(edit.height() >= crate::ui::widgets::min_touch() - 0.5, "a touch target: {edit:?}");
    let chips_top = chips.iter().map(|r| r.top()).fold(f32::MAX, f32::min);
    assert!(edit.bottom() <= chips_top + 0.5, "above the chips, not a row of its own below them");
}

#[test]
fn manual_refresh_blocked_while_items_load() {
    let ctx = egui::Context::default();
    let dir = scratch_current("refresh-blocked");
    let mut app = App::styled(&ctx, dir.parent().unwrap().join("cache"), None, crate::icons::offline);
    // A load is running (nothing sent yet).
    let (hold, rx) = std::sync::mpsc::channel();
    app.items.rx = Some(rx);
    assert!(app.items_busy());
    app.load_db(&ctx, true);
    // Still the first load's channel: no second download was started.
    hold.send(Err("first".into())).unwrap();
    assert_eq!(app.items.rx.as_ref().unwrap().try_recv().unwrap().unwrap_err(), "first");
    // Once it is done, a load may start again.
    app.items.rx = None;
    assert!(!app.items_busy());
}

/// The viewport commands the last frame asked for.
fn viewport_commands(h: &AppHarness) -> Vec<egui::ViewportCommand> {
    h.output().viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
}

/// Asks for the window to close, as its close button does.
fn request_close(h: &mut AppHarness) {
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
}

/// Closing the window while a job runs is put off: the close is cancelled, the screen
/// says what it waits for, and the window closes by itself once the job is done.
#[test]
#[cfg(not(target_os = "android"))]
fn close_while_busy_waits_then_closes() {
    let mut h = harness("close-busy", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    let held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    request_close(&mut h);
    assert!(viewport_commands(&h).contains(&egui::ViewportCommand::CancelClose), "{:?}", viewport_commands(&h));
    h.run_steps(1);
    assert!(h.query_by_label("Will close when this finishes: Holding…").is_some(), "the note");
    assert!(!viewport_commands(&h).contains(&egui::ViewportCommand::Close), "not closed yet");
    drop(held);
    let mut closed = false;
    crate::test_support::wait_until("the window never closed", || {
        h.run_steps(1);
        closed |= viewport_commands(&h).contains(&egui::ViewportCommand::Close);
        closed
    });
    h.run_steps(1);
    assert!(h.query_by_label("Will close when this finishes: Holding…").is_none(), "note gone");
}

/// With nothing running, the close goes through untouched.
#[test]
#[cfg(not(target_os = "android"))]
fn close_when_idle_is_not_cancelled() {
    let mut h = harness("close-idle", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    request_close(&mut h);
    assert!(!viewport_commands(&h).contains(&egui::ViewportCommand::CancelClose));
}

/// Runs a frame of a window `window` points large on a monitor `monitor` points large,
/// and gets the sizes the app asked the window to take.
#[cfg(not(target_os = "android"))]
fn window_resizes(h: &mut AppHarness, window: egui::Vec2, monitor: egui::Vec2, maximized: bool) -> Vec<egui::Vec2> {
    h.set_size(window);
    let v = h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    v.monitor_size = Some(monitor);
    v.maximized = Some(maximized);
    h.step();
    viewport_commands(h).into_iter().filter_map(|c| match c {
        egui::ViewportCommand::InnerSize(s) => Some(s),
        _ => None,
    }).collect()
}

/// A window too large for its monitor is brought inside it, once: a later resize is the
/// user's. One that fits, or a maximized one, is left as it is.
#[test]
#[cfg(not(target_os = "android"))]
fn window_is_clamped_to_the_monitor_once() {
    let small = vec2(1366.0, 768.0);
    let mut h = harness("window-clamp", vec2(1280.0, 800.0));
    assert_eq!(window_resizes(&mut h, vec2(1280.0, 800.0), small, false), [vec2(1280.0, 672.0)]);
    assert_eq!(window_resizes(&mut h, vec2(1360.0, 760.0), small, false), [egui::Vec2::ZERO; 0], "once");
    for (tag, window, monitor, maximized) in [
        ("window-fits", vec2(1800.0, 980.0), vec2(1920.0, 1080.0), false),
        ("window-maximized", vec2(1920.0, 1001.0), vec2(1920.0, 1080.0), true),
    ] {
        let mut h = harness(tag, window);
        assert_eq!(window_resizes(&mut h, window, monitor, maximized), [egui::Vec2::ZERO; 0], "{tag}");
    }
    // At Interface size 125 % egui-winit gives the window and the monitor in zoomed
    // points, and takes the size asked for in them.
    let mut h = harness("window-zoomed", vec2(1280.0, 800.0));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(125);
    h.run_steps(3);
    assert_eq!(h.ctx.zoom_factor(), 1.25);
    // A window that fits at 100 % (1250×650) is left alone: its 1000×520 zoomed points
    // are not mistaken for its size, nor the monitor's for the monitor's.
    assert_eq!(window_resizes(&mut h, vec2(1000.0, 520.0), small / 1.25, false), [egui::Vec2::ZERO; 0], "fits");
    let mut h = harness("window-zoomed-large", vec2(1280.0, 800.0));
    h.state_mut().as_mut().unwrap().display.settings.ui_scale = Some(125);
    h.run_steps(3);
    assert_eq!(window_resizes(&mut h, vec2(1024.0, 640.0), small / 1.25, false), [vec2(1280.0, 672.0) / 1.25]);
}

/// One edit on the open session, so there is something to save.
fn edit_swaps(h: &mut AppHarness) {
    let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
    crate::test_support::edit_swaps(s, false, |f| {
        f.lines.remove(0);
    });
    h.run_steps(2);
}

fn ctrl(h: &mut AppHarness, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, key);
    h.run_steps(3);
}

fn modal_open(h: &AppHarness) -> bool {
    h.ctx.memory(|m| m.top_modal_layer().is_some())
}

#[test]
fn ctrl_s_saves_at_once() {
    let mut h = harness("ctrl-s", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    edit_swaps(&mut h);
    ctrl(&mut h, egui::Key::S);
    assert!(!modal_open(&h), "no confirm");
    wait_idle(&mut h);
    assert!(dirty(&h).is_empty(), "saved");
    assert_eq!(app(&h).screen, Screen::Swaps);
}

#[test]
fn ctrl_s_does_nothing_without_changes() {
    let mut h = harness("ctrl-s-none", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    let runs = app(&h).ctl.log_len_for_test();
    ctrl(&mut h, egui::Key::S);
    assert!(!app(&h).ctl.busy_for_test(), "no changes: nothing runs");
    assert_eq!(app(&h).ctl.log_len_for_test(), runs);
}

#[test]
fn ctrl_s_does_nothing_while_busy() {
    let mut h = harness("ctrl-s-busy", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    edit_swaps(&mut h);
    let _held = h.state_mut().as_mut().unwrap().ctl.start_held_job_for_test();
    ctrl(&mut h, egui::Key::S);
    assert_eq!(app(&h).ctl.job_label_any(), Some("Holding…"), "the running job is left alone");
    assert!(!dirty(&h).is_empty(), "not saved");
}

#[test]
fn ctrl_digits_switch_screens() {
    let mut h = harness("ctrl-digits", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    for (key, screen) in [
        (egui::Key::Num2, Screen::Swaps),
        (egui::Key::Num3, Screen::Bank),
        (egui::Key::Num4, Screen::Ground),
        (egui::Key::Num1, Screen::Accounts),
    ] {
        ctrl(&mut h, key);
        assert_eq!(app(&h).screen, screen);
    }
}

#[test]
fn ctrl_f_focuses_search() {
    use eframe::egui::accesskit::Role;
    let mut h = harness("ctrl-f", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    // The search box is the only text field on Swaps and on Ground items.
    let focused = |h: &AppHarness| h.query_all_by_role(Role::TextInput).any(|n| n.accesskit_node().is_focused());
    for (key, hint) in [(egui::Key::Num2, "swaps"), (egui::Key::Num4, "ground items")] {
        ctrl(&mut h, key);
        assert!(!focused(&h), "{hint}: not before Ctrl+F");
        ctrl(&mut h, egui::Key::F);
        assert!(focused(&h), "{hint}: Ctrl+F focuses the search");
    }
    for key in [egui::Key::Num3, egui::Key::Num1] {
        ctrl(&mut h, key);
        ctrl(&mut h, egui::Key::F);
        assert!(!focused(&h), "Ctrl+F changes nothing on {key:?}");
    }
}

/// Ctrl+F on a screen without a search field (Swaps with no account open) is not kept
/// for a later visit.
#[test]
fn focus_search_cleared_on_screen_change() {
    use eframe::egui::accesskit::Role;
    let mut h = harness("ctrl-f-linger", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    let focused = |h: &AppHarness| h.query_all_by_role(Role::TextInput).any(|n| n.accesskit_node().is_focused());
    let ws = h.state_mut().as_mut().unwrap().ws.take();
    ctrl(&mut h, egui::Key::Num2);
    ctrl(&mut h, egui::Key::F);
    ctrl(&mut h, egui::Key::Num1);
    h.state_mut().as_mut().unwrap().ws = ws;
    ctrl(&mut h, egui::Key::Num2);
    assert!(!focused(&h), "the old Ctrl+F doesn't land on the next visit");
    ctrl(&mut h, egui::Key::F);
    assert!(focused(&h), "a new one does");
}

#[test]
fn ctrl_s_does_nothing_while_another_screens_dialog_is_open() {
    let mut h = harness("ctrl-s-modal", vec2(1000.0, 720.0));
    wait_idle(&mut h);
    edit_swaps(&mut h);
    ctrl(&mut h, egui::Key::Num4);
    ground_tests::open_ground_add(&mut h, "Gold");
    assert!(h.query_by_label(crate::ui::ground::ADD_TITLE).is_some(), "the add dialog is open");
    ctrl(&mut h, egui::Key::S);
    assert!(!app(&h).ctl.busy_for_test(), "no save under the add dialog");
    assert!(!dirty(&h).is_empty());
}

/// The text a shortcut tooltip shows for `keys` written as on Windows ("Ctrl+S").
fn keys_shown(keys: &str) -> String {
    if cfg!(target_os = "macos") { keys.replace("Ctrl+", "\u{2318}") } else { keys.to_owned() }
}

/// Hovers the widget labelled `label` until its tooltip has had time to show; whether a
/// label containing `text` is then on screen.
fn hover_shows(h: &mut AppHarness, label: &str, text: &str) -> bool {
    let at = points(h, h.get_all_by_label(label).next().unwrap_or_else(|| panic!("no {label:?}")).rect()).center();
    h.hover_at(at);
    h.run_steps(8);
    // A tooltip's title is a label, its text its value (the widget hovered is a button
    // of its own name).
    let shown = h.query_all_by(|n| n.role() == egui::accesskit::Role::Label && n.value().is_some_and(|l| l.contains(text))).next().is_some();
    h.hover_at(egui::pos2(1.0, 799.0));
    h.run_steps(3);
    shown
}

/// On the desktop Save, Undo, the four screen tabs and the gear say their shortcut when
/// hovered ("Save (Ctrl+S)"); on the phone, which has no keyboard shortcuts, none do.
#[test]
fn save_and_tabs_have_shortcut_tooltips() {
    let mut h = harness("shortcut-tips", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    edit_swaps(&mut h);
    for (label, keys) in [("Save", "Ctrl+S"), ("Undo", "Ctrl+Z"), ("Accounts", "Ctrl+1"), ("Swaps", "Ctrl+2"), ("Bank", "Ctrl+3"), ("Ground items", "Ctrl+4"), ("Settings", "Ctrl+,")] {
        let tip = format!("{label} ({})", keys_shown(keys));
        assert!(hover_shows(&mut h, label, &tip), "{label}: {tip:?}");
    }
    swaps_tests::edit_line(&mut h, 0);
    let more = format!("More for {}", swaps(&h).lines[0].name);
    assert!(hover_shows(&mut h, &more, &more), "the editor's ⋯ says what it is for");
    drop(h);
    let _phone = crate::ui::widgets::phone_touch_for_test();
    let mut h = harness("shortcut-tips-phone", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    to_swaps(&mut h);
    edit_swaps(&mut h);
    for label in ["Save", "Swaps", "Settings"] {
        assert!(!hover_shows(&mut h, label, "Ctrl+"), "{label}: no shortcut on the phone");
    }
}

/// The gear is drawn and read out selected while Settings shows (it is where you are),
/// and Ctrl+, goes there.
#[test]
fn gear_is_selected_on_settings() {
    let mut h = harness("gear-selected", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    let gear = |h: &AppHarness| h.get_by_role_and_label(egui::accesskit::Role::Button, "Settings").accesskit_node().toggled() == Some(egui::accesskit::Toggled::True);
    assert!(!gear(&h), "not on Settings");
    ctrl(&mut h, egui::Key::Comma);
    assert_eq!(app(&h).screen, Screen::Settings, "Ctrl+, opens Settings");
    assert!(gear(&h), "selected on Settings");
    ctrl(&mut h, egui::Key::Num2);
    assert!(!gear(&h), "not once another screen shows");
}

/// A folding section header says whether it is open (AccessKit `expanded`), and the
/// state follows a click.
#[test]
fn collapsible_exposes_expanded() {
    let mut h = harness("collapsible-expanded", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    to_settings(&mut h);
    let results = |h: &AppHarness| h.get_by_label("Results").accesskit_node().data().is_expanded();
    assert_eq!(results(&h), Some(false), "Results starts folded");
    let at = bring_into_view(&mut h, "Results").center();
    click(&h, at, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(results(&h), Some(true), "open once clicked");
}

#[path = "app_accounts_home_tests.rs"]
mod accounts_home_tests;

#[path = "app_wording_tests.rs"]
mod wording_tests;

#[path = "app_versions_tests.rs"]
mod versions_tests;

#[path = "app_visual_tests.rs"]
mod visual_tests;

#[path = "app_readme_shots_tests.rs"]
mod readme_shots_tests;

/// Settings: setup first (the folders), then the appearance sections, Results last and
/// closed; on the phone, without the folders, Display first.
#[test]
fn settings_puts_folders_first_and_results_last() {
    const PHONE: [&str; 4] = ["Display", "Item list, fonts and menus", "Keep backups", "Results"];
    let in_order = |h: &AppHarness, headers: &[&str]| {
        // Section titles are painted text, not all AccessKit nodes.
        let tops: Vec<f32> = headers.iter().map(|l| adaptive_tests::painted_rects(h, l).first().unwrap_or_else(|| panic!("no {l:?}")).top()).collect();
        assert!(tops.windows(2).all(|w| w[0] < w[1]), "{headers:?}: {tops:?}");
        assert!(h.query_by_label("Copy log").is_none(), "Results starts closed");
    };
    let mut h = harness("settings-order", vec2(1280.0, 800.0));
    wait_idle(&mut h);
    accounts_tests::show(&mut h, Screen::Settings);
    in_order(&h, &[["Game folder", "Backups folder"].as_slice(), &PHONE].concat());
    let (fs, l) = accounts_tests::accounts_fs();
    let mut h = accounts_tests::phone_on("settings-order-phone", fs, l);
    accounts_tests::show(&mut h, Screen::Settings);
    assert!(["Game folder", "Backups folder"].iter().all(|l| adaptive_tests::painted_rects(&h, l).is_empty()));
    in_order(&h, &PHONE);
}
