//! The add dialog: a title, a text box with live typing, the results for what is typed
//! (a sprite, the name, the id in muted text, a ✓ when already there, a warning line
//! under the name when the row has one), then Clear search and Done.
//! Tapping a result adds it and the dialog stays open; Done, Back and a tap outside
//! close it (what was added stays added). With an empty box it shows a short hint.
//! Where a tapped result is picked and closes the dialog (Swaps' New swap), Done is a
//! plain "Cancel" instead.
//!
//! The caller holds an [`AddDialog`], calls [`AddDialog::open`], then [`AddDialog::show`]
//! every frame while it is open with the rows for the current [`AddDialog::query`]
//! (worked out by the caller: `ItemDb::search`, name suggestions...), and acts on the
//! [`AddEvent`]s it returns.
//!
//! On desktop it is an egui modal (see `widgets::modal`). On Android it is a native
//! dialog (`AndroidUi.showAddDialog`): the rows are pushed to it whenever they change,
//! and its typing, row taps and close come back through the text fields' event queue
//! (see `native_bus::decode`). A tap names its row by item id and label rather than by
//! position, so a tap on a row list that Rust has since replaced still finds its row
//! (or none, and is dropped) instead of hitting whatever now sits at that position.

use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use eframe::egui::{self, pos2, vec2, Rect, RichText, Sense, Ui, WidgetInfo, WidgetType};

use crate::text_input;
use crate::ui::{picker, theme, widgets};

/// An item's icon by id, as `Icons::texture` gives it (`None` while it loads, or if
/// there is none): the rows draw from the one texture map the whole app shares.
pub(crate) type Icon<'a> = dyn FnMut(i32) -> Option<egui::TextureHandle> + 'a;

/// One result row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AddRow {
    pub label: String,
    /// The item id, shown muted on the right (`None`: a row that isn't an item, such as
    /// "Hide “Bandos*”").
    pub id: Option<i32>,
    /// The sprite's file (the RuneLite icon cache), if it has one yet: for the Android
    /// native dialog, which reads it in Java (the desktop rows draw through [`Icon`]).
    pub icon: Option<PathBuf>,
    /// Marked with a ✓: already there (the bank: in the open tag; Ground: already hidden).
    pub ticked: bool,
    /// A warning on a second line under the label (Ground: a name the game doesn't
    /// know), in WARNING; read out after the label.
    pub note: Option<String>,
}

impl AddRow {
    /// What its sprite's slot shows while it has no sprite (see `picker::fallback_letters`).
    pub fn letters(&self) -> String {
        picker::fallback_letters(&self.label)
    }
}

/// What happened in the dialog this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddEvent {
    /// The text box changed; this is its text now.
    Query(String),
    /// Row `i` of this frame's rows was tapped.
    Tapped(usize),
    /// The dialog closed (Done, Back or a tap outside). Nothing is undone.
    Closed,
}

/// The closing button of a dialog whose taps add (Bank, Ground items): it stays open
/// over one add after another, and this ends it.
pub(crate) const DONE: &str = "Done";

/// An add dialog the caller keeps while it is open.
#[derive(Default)]
pub struct AddDialog {
    open: Option<Open>,
}

struct Open {
    salt: String,
    /// The key its native events carry: new for every opening, so events from an
    /// earlier dialog (dropped before its close came back) never reach this one.
    key: u64,
    title: String,
    hint: String,
    /// The closing button's label (see [`AddDialog::open`]).
    close: String,
    query: String,
    /// Native: the dialog was asked for.
    started: bool,
    /// Native: the title or hint changed since it was sent.
    reheaded: bool,
    /// Native: the hash of the rows last sent.
    pushed: Option<u64>,
    /// Desktop: scroll the list back to the top (the query changed).
    scroll_top: bool,
    /// Desktop: focus the text box on the next frame.
    focus: bool,
}

/// The native dialog, as [`AddDialog::show`] drives it (tests use their own).
trait Native {
    /// Opens it, its closing button labelled `close`; false if it could not be opened.
    fn show(&mut self, key: u64, title: &str, hint: &str, query: &str, close: &str) -> bool;
    /// Replaces its rows; `cut`: matches were cut at the limit (see [`limit_note`]).
    fn set_rows(&mut self, key: u64, rows: &[AddRow], cut: bool);
    /// Replaces an open one's title and hint.
    fn set_heading(&mut self, key: u64, title: &str, hint: &str);
    /// Closes it without reporting back (its owner is gone). Only Android has one to
    /// close.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn close(&mut self, key: u64);
}

#[cfg(target_os = "android")]
struct Android;

#[cfg(target_os = "android")]
impl Native for Android {
    fn show(&mut self, key: u64, title: &str, hint: &str, query: &str, close: &str) -> bool {
        crate::android::show_add_dialog(key, title, hint, query, close, crate::native_bus::look().as_ref())
    }
    fn set_rows(&mut self, key: u64, rows: &[AddRow], cut: bool) {
        crate::android::set_add_rows(key, rows, cut);
    }
    fn set_heading(&mut self, key: u64, title: &str, hint: &str) {
        crate::android::set_add_heading(key, title, hint);
    }
    fn close(&mut self, key: u64) {
        crate::android::close_add_dialog(key);
    }
}

/// What to say under a result list: that its matches stop at the limit, when some were
/// `cut` (see `picker::first_matches`; a row that isn't a match, such as "Hide “x”",
/// doesn't count). The egui modal and the native dialog both use this.
pub(crate) fn limit_note(cut: bool) -> Option<&'static str> {
    cut.then_some(picker::LIMIT_NOTE)
}

impl AddDialog {
    /// Opens the dialog with an empty box. `salt` must be unique among the dialogs and
    /// text fields on screen. `close` labels the button that closes it: [`DONE`] (the
    /// primary button) where taps add and the dialog stays open, else (Swaps' pick,
    /// "Cancel") a plain one.
    pub fn open(&mut self, salt: &str, title: &str, hint: &str, close: &str) {
        static OPENINGS: AtomicU64 = AtomicU64::new(0);
        let n = OPENINGS.fetch_add(1, Ordering::Relaxed);
        // Replacing an open one drops it as `Drop` does.
        self.forget();
        self.open = Some(Open {
            key: egui::Id::new(("add-dialog", salt, n)).value(),
            salt: salt.to_owned(),
            title: title.to_owned(),
            hint: hint.to_owned(),
            close: close.to_owned(),
            query: String::new(),
            started: false,
            reheaded: false,
            pushed: None,
            scroll_top: false,
            focus: true,
        });
    }

    /// Replaces an open dialog's title and hint (nothing to do while closed).
    pub fn set_heading(&mut self, title: &str, hint: &str) {
        let Some(o) = self.open.as_mut() else { return };
        if o.title != title || o.hint != hint {
            title.clone_into(&mut o.title);
            hint.clone_into(&mut o.hint);
            o.reheaded = true;
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// What is typed in the box ("" when closed).
    pub fn query(&self) -> &str {
        self.open.as_ref().map_or("", |o| o.query.as_str())
    }

    /// Shows the dialog with `rows` (the results for [`Self::query`]; `cut`: their
    /// matches were cut at the limit, see `picker::first_matches`); call every frame
    /// while it is open, after `text_input::poll`. Returns this frame's events; after
    /// [`AddEvent::Closed`] it is closed.
    pub fn show(&mut self, ctx: &egui::Context, rows: &[AddRow], cut: bool, icon: &mut Icon) -> Vec<AddEvent> {
        #[cfg(target_os = "android")]
        {
            let _ = (ctx, icon);
            self.show_native(&mut Android, rows, cut)
        }
        #[cfg(not(target_os = "android"))]
        self.show_modal(ctx, rows, cut, icon)
    }

    /// Forgets an open dialog that is going away without its close: its request and
    /// queued events are dropped (late ones then reach nothing), and the native dialog
    /// is dismissed without reporting back.
    fn forget(&mut self) {
        let Some(o) = self.open.take() else { return };
        if o.started {
            crate::native_bus::requests().forget(o.key);
            #[cfg(target_os = "android")]
            Android.close(o.key);
        }
    }

    /// The native dialog: opens it on the first frame, turns its queued events into
    /// [`AddEvent`]s and sends the rows when they changed.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    fn show_native(&mut self, native: &mut dyn Native, rows: &[AddRow], cut: bool) -> Vec<AddEvent> {
        let Some(o) = self.open.as_mut() else { return Vec::new() };
        let key = o.key;
        let mut events = Vec::new();
        if !o.started {
            o.started = true;
            o.reheaded = false;
            if crate::native_bus::requests().start(key) && !native.show(key, &o.title, &o.hint, &o.query, &o.close) {
                crate::native_bus::requests().finish(key, None);
            }
        }
        let mut reqs = crate::native_bus::requests();
        for (id, label) in reqs.take_taps(key) {
            if let Some(i) = rows.iter().position(|r| r.id == id && r.label == label) {
                events.push(AddEvent::Tapped(i));
            }
        }
        if let Some(t) = reqs.take_live(key) {
            if t != o.query {
                o.query.clone_from(&t);
                events.push(AddEvent::Query(t));
            }
        }
        if reqs.take(key).is_some() {
            self.open = None;
            events.push(AddEvent::Closed);
            return events;
        }
        drop(reqs);
        if std::mem::take(&mut o.reheaded) {
            native.set_heading(key, &o.title, &o.hint);
        }
        let hash = rows_hash(rows, cut);
        if o.pushed != Some(hash) {
            native.set_rows(key, rows, cut);
            o.pushed = Some(hash);
        }
        events
    }

    /// The egui modal, at the top of the safe area and as tall as it, so the list fills
    /// the room down to the buttons and nothing moves as the results change.
    #[cfg_attr(target_os = "android", allow(dead_code))]
    fn show_modal(&mut self, ctx: &egui::Context, rows: &[AddRow], cut: bool, icon: &mut Icon) -> Vec<AddEvent> {
        let Some(o) = self.open.as_mut() else { return Vec::new() };
        let mut events = Vec::new();
        let id = egui::Id::new(("add-dialog", o.salt.as_str()));
        let modal = widgets::modal(ctx, id, true, |ui, screen| {
            let width = widgets::dialog_width(screen.width());
            ui.set_width(width);
            widgets::dialog_title(ui, &o.title, width);
            ui.add_space(theme::SPACE_S);
            let field = text_input::field_in(ui, false, &o.salt, &mut o.query, &o.title, width);
            if std::mem::take(&mut o.focus) {
                field.request_focus();
            }
            if field.changed() {
                events.push(AddEvent::Query(o.query.clone()));
                o.scroll_top = true;
            }
            ui.add_space(theme::SPACE_S);
            let buttons = widgets::button_row_height(ui, &["Clear search", &o.close], width);
            let bottom = screen.bottom() - widgets::DIALOG_GAP - widgets::DIALOG_PAD - buttons - theme::SPACE_M;
            let list_h = (bottom - ui.cursor().top()).max(48.0);
            let room = Rect::from_min_size(ui.cursor().min, vec2(width, list_h));
            ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| {
                ui.set_min_size(room.size());
                if o.query.trim().is_empty() {
                    ui.add(egui::Label::new(RichText::new(&o.hint).small().color(theme::MUTED)).wrap());
                    return;
                }
                let mut list = egui::ScrollArea::vertical().id_salt(id.with("list")).auto_shrink([false, false]);
                if std::mem::take(&mut o.scroll_top) {
                    list = list.vertical_scroll_offset(0.0);
                }
                list.show(ui, |ui| {
                    for (i, r) in rows.iter().enumerate() {
                        if result_row(ui, icon, r, Sense::click()).clicked() {
                            events.push(AddEvent::Tapped(i));
                        }
                    }
                    if let Some(note) = limit_note(cut) {
                        widgets::muted(ui, note);
                    }
                });
            });
            ui.add_space(theme::SPACE_M);
            ui.horizontal(|ui| {
                if widgets::button(ui, "Clear search").clicked() && !o.query.is_empty() {
                    o.query.clear();
                    o.scroll_top = true;
                    events.push(AddEvent::Query(String::new()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let look = if o.close == DONE { widgets::primary_button } else { widgets::button };
                    if look(ui, &o.close).clicked() {
                        events.push(AddEvent::Closed);
                    }
                });
            });
        });
        if modal.should_close() && !events.contains(&AddEvent::Closed) {
            events.push(AddEvent::Closed);
        }
        if events.contains(&AddEvent::Closed) {
            self.open = None;
        }
        events
    }
}

/// An open dialog dropped by its owner (e.g. the screen went away) is closed with it.
impl Drop for AddDialog {
    fn drop(&mut self) {
        self.forget();
    }
}

fn rows_hash(rows: &[AddRow], cut: bool) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    rows.hash(&mut h);
    cut.hash(&mut h);
    h.finish()
}

/// One result row in the picker's look: the sprite's slot, the name, a ✓ when ticked
/// and the id, and the row's note on a line under them, sensing `sense` (the bank's
/// inspector drags its rows too). Its accessible name is the label, then the note
/// (selected when ticked).
pub(crate) fn result_row(ui: &mut Ui, icon: &mut Icon, r: &AddRow, sense: Sense) -> egui::Response {
    let note_h = r.note.as_ref().map_or(0.0, |_| ui.text_style_height(&egui::TextStyle::Small) + theme::SPACE_XS);
    let h = widgets::row_min().max(ui.text_style_height(&egui::TextStyle::Body) + note_h + 2.0 * theme::SPACE_S);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
    resp.widget_info(|| {
        let name = match &r.note {
            Some(n) => format!("{}. {n}", r.label),
            None => r.label.clone(),
        };
        WidgetInfo::selected(WidgetType::Button, true, r.ticked, name)
    });
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    // Tab reaches the row (in the add dialog, and in the inspector beside the bank).
    widgets::focus_ring(ui, &resp, rect);
    let slot = Rect::from_min_size(rect.min, vec2(widgets::row_min(), widgets::row_min())).shrink(picker::ICON_INSET);
    if r.id.is_some() {
        let tex = r.id.and_then(&mut *icon);
        widgets::paint_item_slot(ui, slot, hovered, false, |p, s| {
            if let Some(tex) = tex {
                // The sprite's 36x32 box, at whole-pixel scale when it fits.
                let at = picker::sprite_rect(s, tex.size_vec2(), ui.ctx().pixels_per_point());
                p.image(tex.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
            } else {
                picker::paint_letters(ui.ctx(), p, s, &r.letters());
            }
        });
    }
    let right = r.id.map(|i| i.to_string()).unwrap_or_default();
    let text_x = slot.right() + theme::SPACE_M;
    // With a note, the name's line is the row less the note's line, which goes under it.
    let line = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - note_h));
    picker::paint_row_text(ui, line, text_x, &r.label, &right, r.ticked, hovered);
    if let Some(note) = &r.note {
        let small = egui::TextStyle::Small.resolve(ui.style());
        let mut job = egui::text::LayoutJob::single_section(note.clone(), egui::TextFormat::simple(small, theme::WARNING));
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - theme::SPACE_S - text_x).max(1.0));
        let g = ui.painter().layout_job(job);
        ui.painter().galley(pos2(text_x, line.bottom() - theme::SPACE_XS), g, theme::WARNING);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        shown: Vec<(u64, String, String, String)>,
        pushes: Vec<Vec<AddRow>>,
        cuts: Vec<bool>,
        headings: Vec<(String, String)>,
        closes: Vec<String>,
        opens: bool,
    }

    impl Native for Fake {
        fn show(&mut self, key: u64, title: &str, hint: &str, query: &str, close: &str) -> bool {
            self.shown.push((key, title.into(), hint.into(), query.into()));
            self.closes.push(close.into());
            self.opens
        }
        fn set_rows(&mut self, _key: u64, rows: &[AddRow], cut: bool) {
            self.pushes.push(rows.to_vec());
            self.cuts.push(cut);
        }
        fn set_heading(&mut self, _key: u64, title: &str, hint: &str) {
            self.headings.push((title.into(), hint.into()));
        }
        fn close(&mut self, _key: u64) {}
    }

    fn rows(labels: &[(&str, Option<i32>)]) -> Vec<AddRow> {
        labels.iter().map(|&(l, id)| AddRow { label: l.into(), id, icon: None, ticked: false, note: None }).collect()
    }

    #[test]
    fn native_dialog_routes_events_and_pushes_changed_rows() {
        let mut native = Fake { opens: true, ..Default::default() };
        let mut d = AddDialog::default();
        d.open("native-route-test", "Add to farming", "Type a name.", DONE);
        let first = rows(&[("Ranarr seed", Some(5295)), ("Ranarr weed", Some(257))]);
        assert_eq!(d.show_native(&mut native, &first, false), vec![]);
        let key = native.shown[0].0;
        assert_eq!(native.shown, vec![(key, "Add to farming".into(), "Type a name.".into(), String::new())]);
        let wire = |s: &str| assert!(crate::native_bus::requests().deliver(&format!("{}:{s}", key as i64)));
        assert_eq!(native.pushes, vec![first.clone()]);
        // The same rows again are not sent again; changed ones are.
        d.show_native(&mut native, &first, false);
        assert_eq!(native.pushes.len(), 1);
        let mut ticked = first.clone();
        ticked[1].ticked = true;
        d.show_native(&mut native, &ticked, false);
        assert_eq!(native.pushes.len(), 2, "a ✓ is a change");
        d.show_native(&mut native, &ticked, true);
        assert_eq!(native.cuts, [false, false, true], "so is a cut list");
        // Typing, and taps that name their row: one still listed (now at another
        // position) and one no longer listed.
        wire("2ran");
        wire("3257:Ranarr weed");
        wire("399:Gone");
        let now = rows(&[("Hide “ran”", None), ("Ranarr weed", Some(257))]);
        assert_eq!(d.show_native(&mut native, &now, false), vec![AddEvent::Tapped(1), AddEvent::Query("ran".into())]);
        assert_eq!(d.query(), "ran");
        wire("3:Hide “ran”");
        wire("4");
        assert_eq!(d.show_native(&mut native, &now, false), vec![AddEvent::Tapped(0), AddEvent::Closed]);
        assert!(!d.is_open());
        assert!(!crate::native_bus::requests().is_pending(key));
        assert_eq!(native.shown.len(), 1, "opened once");
    }

    #[test]
    fn dropping_an_open_dialog_forgets_it_and_a_reopen_shows_a_new_one() {
        let mut native = Fake { opens: true, ..Default::default() };
        let mut d = AddDialog::default();
        d.open("native-drop-test", "Add", "Hint", DONE);
        d.show_native(&mut native, &[], false);
        let old = native.shown[0].0;
        assert!(crate::native_bus::requests().is_pending(old));
        // Typing and a tap that were queued but never shown.
        let wire = |key: u64, s: &str| crate::native_bus::requests().deliver(&format!("{}:{s}", key as i64));
        wire(old, "2ran");
        wire(old, "3:Hide “ran”");
        drop(d);
        assert!(!crate::native_bus::requests().is_pending(old), "forgotten");
        assert_eq!(crate::native_bus::requests().take_live(old), None);
        assert_eq!(crate::native_bus::requests().take_taps(old), vec![]);
        // The old dialog's close arriving late reaches nothing.
        wire(old, "4");
        let mut d = AddDialog::default();
        d.open("native-drop-test", "Add", "Hint", DONE);
        assert_eq!(d.show_native(&mut native, &[], false), vec![], "no Closed at once");
        assert_eq!(native.shown.len(), 2, "a new dialog shows");
        let new = native.shown[1].0;
        assert_ne!(new, old, "each opening has its own key");
        wire(old, "4");
        wire(old, "2late");
        assert_eq!(d.show_native(&mut native, &[], false), vec![], "the old dialog's events reach nothing");
        assert!(d.is_open());
        wire(new, "4");
        assert_eq!(d.show_native(&mut native, &[], false), vec![AddEvent::Closed]);
        // A closed dialog dropped has nothing to forget.
        drop(d);
        assert!(!crate::native_bus::requests().is_pending(new));
    }

    /// A new title or hint reaches an open native dialog, once.
    #[test]
    fn native_dialog_is_sent_a_changed_heading() {
        let mut native = Fake { opens: true, ..Default::default() };
        let mut d = AddDialog::default();
        d.open("native-heading-test", "Add \u{b7} 1 free", "Hint", DONE);
        d.show_native(&mut native, &[], false);
        d.set_heading("Add \u{b7} 1 free", "Hint");
        d.show_native(&mut native, &[], false);
        assert_eq!(native.headings, vec![], "unchanged: nothing sent");
        d.set_heading("Add \u{b7} 0 free", "Full");
        d.show_native(&mut native, &[], false);
        d.show_native(&mut native, &[], false);
        assert_eq!(native.headings, [("Add \u{b7} 0 free".to_owned(), "Full".to_owned())]);
    }

    #[test]
    fn limit_note_only_for_cut_matches() {
        assert_eq!(limit_note(true), Some(picker::LIMIT_NOTE));
        assert_eq!(limit_note(false), None);
        let found: Vec<i32> = (0..=picker::LIMIT as i32).collect();
        assert_eq!(picker::first_matches(&found), (&found[..picker::LIMIT], true));
        assert_eq!(picker::first_matches(&found[..picker::LIMIT]), (&found[..picker::LIMIT], false));
    }

    /// Swaps' dialog only picks (a tapped row closes it), so its button is Cancel; the
    /// label reaches the native dialog.
    #[test]
    fn swaps_close_label_is_cancel() {
        let mut native = Fake { opens: true, ..Default::default() };
        let mut d = AddDialog::default();
        d.open("native-close-test", "New swap", "Hint", "Cancel");
        d.show_native(&mut native, &[], false);
        assert_eq!(native.closes, ["Cancel"]);
        let mut d = AddDialog::default();
        d.open("native-close-done-test", "Add", "Hint", DONE);
        d.show_native(&mut native, &[], false);
        assert_eq!(native.closes, ["Cancel", "Done"]);
    }

    #[test]
    fn native_dialog_that_cannot_open_closes() {
        let mut native = Fake::default();
        let mut d = AddDialog::default();
        d.open("native-fail-test", "Add", "Hint", DONE);
        assert_eq!(d.show_native(&mut native, &[], false), vec![AddEvent::Closed]);
        assert!(!d.is_open());
    }
}
