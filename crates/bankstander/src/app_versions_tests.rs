//! Files in a version bankstander doesn't know: the question to edit them anyway
//! ("Continue" / "Not now"), the answer kept, and the read-only state. Driven headless with egui_kittest:
//! on an in-memory phone layout, and on a scratch folder at the phone's and the
//! desktop's size.

use super::accounts_tests::{accounts_fs, open_game, phone_on};
use super::layout_tests::overflows;
use super::*;
use eframe::egui::accesskit::Role;
use osrs_sync::SaveTarget;
use std::sync::Arc;

/// A menu swap file in version 2 that reads cleanly with the known layout (lines A-Z, as
/// a save writes them, so a save of it changes only what was edited).
const SWAPS_V2: &[u8] = b"2\nAltar,Pray-at\nBanker,Bank,Talk-to\n";

const ASK_LINE: &str = "This menu swap file is version 2; Bankstander knows version 1.";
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

fn asked(h: &AppHarness) -> bool {
    h.query_by_label(ASK_LINE).is_some()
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

/// Opening an account whose swap file is in another version that reads cleanly asks once
/// whether to edit it; "Continue" is kept for that version (in later runs too), and the
/// file is edited and saved in its own version.
#[test]
fn continue_is_kept_and_the_file_is_saved_in_its_version() {
    let (mut h, fs, l) = opened_v2("versions-continue");
    assert!(asked(&h), "the question is asked");
    assert!(h.query_by_label("It reads cleanly. Edit it anyway?").is_some());
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), Some("2".into()));
    press_button(&mut h, "Continue");
    h.run_steps(2);
    assert!(!asked(&h));
    assert_eq!(session(&h).read_only(FileKind::EntrySwaps), None);
    let dir = crate::fonts::fonts_dir(&app(&h).cache_dir);
    assert!(crate::versions::Accepted::load(&dir).contains(crate::versions::Format::Swaps, "2"), "kept for later runs");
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
    a.ws = Some(Workspace { session: Session::load(&osrs_sync::LocalFs, &layout, source), layout });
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

/// Review PNGs of the question and the read-only state (`.superpowers/sdd/2026-12-16-followups/`,
/// git-ignored), on the phone (412x915 at x2.625) and the desktop (1920x1080), in each
/// font ("-rs" needs `BANKSTANDER_FONTS`).
#[test]
#[ignore = "renders with wgpu; run with --ignored to refresh the review PNGs"]
fn versions_screenshots() {
    use super::layout_tests::shot_at;
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.superpowers/sdd/2026-12-16-followups");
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
            a.labels.font = choice;
            let rs = a.fonts.clone();
            a.install_fonts(&ctx, rs);
            let w0 = a.ws.as_ref().unwrap();
            let (source, layout) = (w0.session.source.clone(), w0.layout.clone());
            let SaveTarget::Folder { dir: folder, .. } = &source else { panic!("a folder") };
            std::fs::write(folder.join("entryswaps.dat"), SWAPS_V2).unwrap();
            a.ws = Some(Workspace { session: Session::load(&osrs_sync::LocalFs, &layout, source), layout });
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
