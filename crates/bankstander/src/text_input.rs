//! Text entry that works on both platforms.
//!
//! egui's own text fields can't receive the Android soft keyboard under NativeActivity,
//! so on Android text is typed into a native dialog (see `android.rs`): [`request`]
//! opens it, [`poll`] (once per frame) collects outcomes, and [`take`] hands a result to
//! the widget that asked. On desktop [`field`] is a normal egui `TextEdit`, and
//! [`request`] has no dialog, so it completes at once as cancelled.
//!
//! While the dialog is open it sends every change as a live update, which [`field`]
//! applies at once (so lists filter as you type). The final result is the text to put
//! in the field: OK, the keyboard's Done and a tap outside the dialog keep the typed
//! text (the results behind it already show it); Cancel and Back make the Java side
//! send the text from before the dialog opened, so a cancelled dialog restores the
//! field the same way OK sets it.
//!
//! Every [`field`] with text shows a "×" at its right end that empties it.
//!
//! Requests are keyed by `egui::Id`, so any widget can own one.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use eframe::egui;

/// Request bookkeeping: each started id yields exactly one result, and any number of
/// live updates before it.
#[derive(Debug, Default)]
pub struct Requests {
    pending: HashSet<u64>,
    /// The latest live text per waiting id (rapid typing coalesces).
    live: HashMap<u64, String>,
    /// An add dialog's row taps not yet taken, oldest first.
    taps: HashMap<u64, Vec<(Option<i32>, String)>>,
    done: HashMap<u64, Option<String>>,
}

impl Requests {
    /// Marks `id` as waiting. False if it is already waiting or has an untaken result.
    pub fn start(&mut self, id: u64) -> bool {
        !self.done.contains_key(&id) && self.pending.insert(id)
    }
    /// Records the outcome (`None` = cancelled); ignored unless `id` is waiting.
    pub fn finish(&mut self, id: u64, result: Option<String>) {
        if self.pending.remove(&id) {
            // The result supersedes any live text not yet applied.
            self.live.remove(&id);
            self.done.insert(id, result);
        }
    }
    /// Records live text for `id`; ignored unless `id` is waiting.
    pub fn update(&mut self, id: u64, text: String) {
        if self.pending.contains(&id) {
            self.live.insert(id, text);
        }
    }
    /// The latest live text for `id` not yet taken.
    pub fn take_live(&mut self, id: u64) -> Option<String> {
        self.live.remove(&id)
    }
    /// Routes one queued event in its wire form (see [`decode`]). False if malformed.
    pub fn deliver(&mut self, wire: &str) -> bool {
        match decode(wire) {
            Some((id, Event::Live(t))) => self.update(id, t),
            Some((id, Event::Done(r))) => self.finish(id, r),
            Some((id, Event::Tap { id: item, label })) => {
                if self.pending.contains(&id) {
                    self.taps.entry(id).or_default().push((item, label));
                }
            }
            // An add dialog's close carries no text: the live text before it still counts.
            Some((id, Event::Closed)) => {
                if self.pending.remove(&id) {
                    self.done.insert(id, None);
                }
            }
            None => return false,
        }
        true
    }
    /// Applies `id`'s live text and result to `text`; true if `text` changed.
    pub fn apply(&mut self, id: u64, text: &mut String) -> bool {
        // Live text is drained first, so a result arriving with it wins.
        let live = self.take_live(id);
        let new = match (live, self.take(id)) {
            (_, Some(Some(t))) | (Some(t), _) => t,
            _ => return false,
        };
        let changed = *text != new;
        *text = new;
        changed
    }
    /// Drops everything about `id`: no longer waiting, and its live text, taps and
    /// result are gone (events arriving later are ignored).
    pub fn forget(&mut self, id: u64) {
        self.pending.remove(&id);
        self.live.remove(&id);
        self.taps.remove(&id);
        self.done.remove(&id);
    }
    /// The add dialog row taps for `id` not yet taken, oldest first.
    pub fn take_taps(&mut self, id: u64) -> Vec<(Option<i32>, String)> {
        self.taps.remove(&id).unwrap_or_default()
    }
    /// The outcome for `id`, once: `Some(Some(text))`, `Some(None)` if cancelled,
    /// `None` if there is none (yet).
    pub fn take(&mut self, id: u64) -> Option<Option<String>> {
        self.done.remove(&id)
    }
    pub fn is_pending(&self, id: u64) -> bool {
        self.pending.contains(&id)
    }
    pub fn any_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}

/// One event from the native dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The text as it is now, while the dialog stays open.
    Live(String),
    /// The dialog closed: `Some(text)` to put in the field (OK's text, or on Cancel the
    /// text from before it opened), `None` if it never opened.
    Done(Option<String>),
    /// An add dialog's row was tapped: the row's item id (if it has one) and label.
    Tap { id: Option<i32>, label: String },
    /// An add dialog closed (Done, Back or a tap outside).
    Closed,
}

/// Parses a Java-side event: `"<id>:2<text>"` (live), `"<id>:1<text>"` (closed, put
/// `text` in the field) or `"<id>:0"` (never opened); from an add dialog also
/// `"<id>:3<item id or nothing>:<label>"` (a row tapped) and `"<id>:4"` (closed). Java
/// prints the id as a signed `long`.
pub fn decode(s: &str) -> Option<(u64, Event)> {
    let (id, rest) = s.split_once(':')?;
    let id = id.parse::<i64>().ok()? as u64;
    match rest.as_bytes().first()? {
        b'0' if rest.len() == 1 => Some((id, Event::Done(None))),
        b'1' => Some((id, Event::Done(Some(rest[1..].to_string())))),
        b'2' => Some((id, Event::Live(rest[1..].to_string()))),
        b'3' => {
            let (item, label) = rest[1..].split_once(':')?;
            let item = if item.is_empty() { None } else { Some(item.parse::<i32>().ok()?) };
            Some((id, Event::Tap { id: item, label: label.to_string() }))
        }
        b'4' if rest.len() == 1 => Some((id, Event::Closed)),
        _ => None,
    }
}

/// How the native dialog is drawn, in physical pixels (Android sizes come in px): the
/// app's look at the app's scale. See `AndroidUi.showTextInput`.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogLook {
    /// Where the RuneScape fonts are; empty (or a missing file) uses the default typeface.
    pub fonts_dir: String,
    /// One point in pixels: borders, corners and the text shadow.
    pub px_per_point: f32,
    /// The title's text size (the app's label size, RuneScape Bold 12).
    pub title_px: f32,
    /// The field's and buttons' text size (the app's body size, RuneScape Plain 12).
    pub text_px: f32,
    /// The panel's width: the screen less the app's side margin.
    pub width_px: i32,
    /// The panel's inner margin.
    pub pad_px: i32,
    /// The smallest tappable height.
    pub touch_px: i32,
    /// How strongly the app behind is dimmed, 0 to 1: the backdrop's opacity.
    pub dim: f32,
}

impl DialogLook {
    /// The look on a screen `screen_w` points wide at `ppp` pixels per point, with the
    /// app's text sizes in points.
    pub fn new(fonts_dir: &str, ppp: f32, screen_w: f32, title_pt: f32, text_pt: f32) -> DialogLook {
        let px = |pt: f32| (pt * ppp).round() as i32;
        DialogLook {
            fonts_dir: fonts_dir.to_owned(),
            px_per_point: ppp,
            title_px: title_pt * ppp,
            text_px: text_pt * ppp,
            width_px: px(crate::ui::widgets::dialog_panel_width(screen_w)),
            pad_px: px(crate::ui::widgets::DIALOG_PAD),
            touch_px: px(crate::ui::widgets::min_touch()),
            dim: crate::ui::theme::BACKDROP.a() as f32 / 255.0,
        }
    }
}

static FONTS_DIR: Mutex<String> = Mutex::new(String::new());
static LOOK: Mutex<Option<DialogLook>> = Mutex::new(None);

/// Where the dialog finds the RuneScape fonts (the app's fonts folder).
pub fn set_fonts_dir(dir: &std::path::Path) {
    *FONTS_DIR.lock().unwrap_or_else(|e| e.into_inner()) = dir.to_string_lossy().into_owned();
}

/// The look of a dialog opened over `ctx`: its scale, screen width and text sizes.
fn look_of(ctx: &egui::Context, fonts_dir: &str) -> DialogLook {
    let size = |s: egui::TextStyle| ctx.global_style().text_styles.get(&s).map(|f| f.size);
    let title = size(crate::ui::theme::label_style()).unwrap_or(crate::ui::theme::LABEL_SIZE);
    let text = size(egui::TextStyle::Body).unwrap_or(crate::ui::theme::BODY_SIZE);
    DialogLook::new(fonts_dir, ctx.pixels_per_point(), ctx.content_rect().width(), title, text)
}

/// Keeps the look for the next dialog up to date.
fn update_look(ctx: &egui::Context) {
    let dir = FONTS_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(look_of(ctx, &dir));
}

/// The look of the next dialog (the last frame's).
pub fn look() -> Option<DialogLook> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

static REQUESTS: LazyLock<Mutex<Requests>> = LazyLock::new(Default::default);

pub(crate) fn requests() -> std::sync::MutexGuard<'static, Requests> {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// True where text is typed into a native dialog instead of an egui field.
pub fn uses_dialog() -> bool {
    cfg!(target_os = "android")
}

/// Asks the user for text; the result arrives through [`take`] with the same `id`.
/// Does nothing if `id` already has a request open.
pub fn request(id: egui::Id, title: &str, initial: &str) {
    let key = id.value();
    if !requests().start(key) {
        return;
    }
    #[cfg(target_os = "android")]
    let opened = crate::android::show_text_input(key, title, initial, look().as_ref());
    #[cfg(not(target_os = "android"))]
    let opened = {
        let _ = (title, initial);
        false
    };
    if !opened {
        requests().finish(key, None);
    }
}

/// Collects live updates and finished dialogs. Call once per frame, before the fields;
/// keeps repainting while a dialog is open, and at once when events arrive so the
/// screen follows the typing without a touch.
pub fn poll(ctx: &egui::Context) {
    update_look(ctx);
    #[cfg(target_os = "android")]
    {
        let mut any = false;
        while let Some(s) = crate::android::poll_text_input() {
            any = true;
            if !requests().deliver(&s) {
                log::warn!("bad text input event {s:?}");
            }
        }
        if any {
            ctx.request_repaint();
        }
    }
    if requests().any_pending() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// The outcome of `id`'s request, once (see [`Requests::take`]).
pub fn take(id: egui::Id) -> Option<Option<String>> {
    requests().take(id.value())
}

/// The width of the "×" that clears a field, in whole points.
const CLEAR_W_PT: i8 = 32;
/// The width of the "×" that clears a field: a 32-point hit target, as tall as the field.
pub const CLEAR_W: f32 = CLEAR_W_PT as f32;
/// The desktop field's text margin, and its right margin with room for the "×"
/// (computed in `i8` at compile time, so an overflow fails the build).
const TEXT_MARGIN: i8 = 4;
const TEXT_MARGIN_CLEAR: i8 = TEXT_MARGIN + CLEAR_W_PT;

/// A single-line text field: an egui `TextEdit` on desktop, a tappable box that opens
/// the native dialog on Android (live updates and the result are applied here). With
/// text, a "×" at its right end (accessible name "Clear <hint>") empties it without
/// opening the dialog. The response is the field's, marked changed when `text`
/// changes. `id_salt` must be unique among the fields on screen.
pub fn field(ui: &mut egui::Ui, id_salt: &str, title: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    field_in(ui, uses_dialog(), id_salt, title, text, hint, width)
}

/// [`field`], with `dialog` choosing the platform's form (tests and the desktop add
/// dialog use either).
pub(crate) fn field_in(ui: &mut egui::Ui, dialog: bool, id_salt: &str, title: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    // Not tied to the parent `Ui`: a field that moves (e.g. the swaps header scrolling
    // with the list once the screen is rotated) still gets its dialog's events. Each
    // `id_salt` is unique on its screen.
    let id = egui::Id::new(("text-field", id_salt));
    let mut changed = dialog && requests().apply(id.value(), text);
    // Room for the "×", taken from the text's side of the field.
    let has_x = !text.is_empty();
    let mut resp = if dialog {
        let label = if text.is_empty() {
            egui::RichText::new(hint).weak()
        } else {
            egui::RichText::new(text.as_str())
        };
        let button = if has_x {
            egui::Button::new((label, egui::Atom::custom(id.with("clear-room"), egui::vec2(CLEAR_W, 0.0))))
        } else {
            egui::Button::new(label)
        };
        let resp = ui.add(button.min_size(egui::vec2(width, 32.0)));
        if resp.clicked() {
            request(id, title, text);
        }
        resp
    } else {
        let right = if has_x { TEXT_MARGIN_CLEAR } else { TEXT_MARGIN };
        let m = egui::Margin { left: TEXT_MARGIN, right, top: 2, bottom: 2 };
        ui.add(egui::TextEdit::singleline(text).id_salt(id_salt).hint_text(hint).desired_width(width).margin(m).min_size(egui::vec2(0.0, 32.0)))
    };
    if !text.is_empty() && clear_button(ui, &resp, hint).clicked() {
        text.clear();
        changed = true;
    }
    if changed {
        resp.mark_changed();
    }
    resp
}

/// The "×" over the right end of `field`: [`CLEAR_W`] wide and as tall as the field,
/// so it never takes taps meant for a row above or below (32x32 on the phone, whose
/// fields are at least 32 tall). Added after the field, so it is on top and a tap on
/// it never reaches the field.
fn clear_button(ui: &mut egui::Ui, field: &egui::Response, hint: &str) -> egui::Response {
    use crate::ui::theme;
    let r = field.rect;
    let rect = egui::Rect::from_min_max(egui::pos2(r.right() - CLEAR_W, r.top()), r.max);
    let x = ui.interact(rect, field.id.with("clear"), egui::Sense::click());
    x.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Clear {hint}")));
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if x.hovered() {
            p.rect_filled(rect.shrink(2.0), theme::RADIUS, theme::HOVER_FILL);
        }
        let ink = if x.hovered() || x.is_pointer_button_down_on() { theme::LABEL } else { theme::MUTED };
        let s = egui::Stroke::new(2.0, ink);
        let c = rect.center();
        let d = 4.5;
        p.line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], s);
        p.line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], s);
    }
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_result_per_request() {
        let mut r = Requests::default();
        assert!(r.start(7));
        assert!(!r.start(7), "already waiting");
        assert!(r.is_pending(7) && r.any_pending());
        assert_eq!(r.take(7), None);
        r.finish(7, Some("ranarr".into()));
        r.finish(7, None); // a second outcome is ignored
        assert!(!r.any_pending());
        assert!(!r.start(7), "result not taken yet");
        assert_eq!(r.take(7), Some(Some("ranarr".into())));
        assert_eq!(r.take(7), None);
        assert!(r.start(7), "free again");
    }

    #[test]
    fn finish_without_request_is_ignored() {
        let mut r = Requests::default();
        r.finish(3, Some("x".into()));
        assert_eq!(r.take(3), None);
    }

    #[test]
    fn cancel_is_some_none() {
        let mut r = Requests::default();
        r.start(1);
        r.finish(1, None);
        assert_eq!(r.take(1), Some(None));
    }

    #[test]
    fn dialog_look_matches_the_app() {
        // A 412-point phone at 2.625 px per point, RuneScape sizes 16/2.625*k.
        let ppp = 2.625;
        let l = DialogLook::new("/data/x/cache/fonts", ppp, 412.0, 32.0 / ppp, 48.0 / ppp);
        assert_eq!(l.fonts_dir, "/data/x/cache/fonts");
        assert_eq!(l.width_px, ((412.0 - 24.0) * ppp).round() as i32, "the screen less the side gap");
        assert_eq!(l.pad_px, (16.0 * ppp).round() as i32);
        assert!((l.text_px - 48.0).abs() < 1e-3, "body text in px");
        assert!((l.title_px - 32.0).abs() < 1e-3);
        assert_eq!(l.touch_px, (crate::ui::widgets::min_touch() * ppp).round() as i32);
        // The dim behind it is the app's backdrop: Android dims in black, and the
        // backdrop is within a few levels of black, so only its strength is passed.
        let b = crate::ui::theme::BACKDROP;
        assert!((l.dim - b.a() as f32 / 255.0).abs() < 1e-6, "dim {}", l.dim);
        assert!(b.r().max(b.g()).max(b.b()) <= 8, "the backdrop is near black: {b:?}");
        // Wide screens cap it like the app's dialogs.
        assert_eq!(DialogLook::new("", 1.0, 915.0, 16.0, 16.0).width_px, 528 + 32);
    }

    #[test]
    fn look_uses_the_app_text_sizes() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx, &Default::default());
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(412.0, 915.0))),
            ..Default::default()
        };
        let mut l = None;
        let _ = ctx.run_ui(raw, |ui| {
            poll(ui.ctx());
            l = Some(look_of(ui.ctx(), "fonts-here"));
        });
        let l = l.unwrap();
        assert_eq!(l.fonts_dir, "fonts-here");
        assert_eq!(l.text_px, crate::ui::theme::BODY_SIZE, "no RuneScape fonts: the body target, at 1 px per point");
        assert_eq!(l.title_px, crate::ui::theme::LABEL_SIZE);
        assert_eq!(l.width_px, 412 - 24);
        assert!(look().is_some(), "poll keeps a look for the next dialog");
    }

    #[test]
    fn decodes_results() {
        let done = |t: &str| Event::Done(Some(t.into()));
        assert_eq!(decode("42:1ranarr seed"), Some((42, done("ranarr seed"))));
        assert_eq!(decode("42:1"), Some((42, done(""))));
        assert_eq!(decode("42:1a:b"), Some((42, done("a:b"))));
        assert_eq!(decode("42:0"), Some((42, Event::Done(None))));
        assert_eq!(decode("-1:0"), Some((u64::MAX, Event::Done(None))), "Java longs are signed");
        assert_eq!(decode("42:0x"), None);
        assert_eq!(decode("42:"), None);
        assert_eq!(decode("42:3x"), None);
        assert_eq!(decode("x:0"), None);
        assert_eq!(decode("nocolon"), None);
    }

    #[test]
    fn decode_live_update_event() {
        assert_eq!(decode("42:2ran"), Some((42, Event::Live("ran".into()))));
        assert_eq!(decode("42:2"), Some((42, Event::Live(String::new()))), "Clear sends empty text");
        assert_eq!(decode("-1:2a:b"), Some((u64::MAX, Event::Live("a:b".into()))));
        // Live text reaches the field while the dialog is open; the latest wins.
        let mut r = Requests::default();
        assert!(r.start(42));
        assert!(r.deliver("42:2r") && r.deliver("42:2ran"));
        let mut text = "old".to_owned();
        assert!(r.apply(42, &mut text));
        assert_eq!(text, "ran");
        assert!(!r.apply(42, &mut text), "nothing new");
        assert!(r.is_pending(42), "still open");
        assert!(r.deliver("42:1ranarr"));
        assert!(r.apply(42, &mut text));
        assert_eq!(text, "ranarr");
        assert!(!r.any_pending());
        // Not waiting: ignored.
        assert!(r.deliver("42:2late"));
        assert!(!r.apply(42, &mut text));
        assert!(!r.deliver("42:9"));
    }

    #[test]
    fn decode_add_dialog_events() {
        let tap = |id: Option<i32>, label: &str| Event::Tap { id, label: label.into() };
        assert_eq!(decode("42:35295:Ranarr seed"), Some((42, tap(Some(5295), "Ranarr seed"))));
        assert_eq!(decode("42:3:Hide “Bandos*”"), Some((42, tap(None, "Hide “Bandos*”"))), "a row without an id");
        assert_eq!(decode("42:3-7:a:b"), Some((42, tap(Some(-7), "a:b"))), "the label keeps its colons");
        assert_eq!(decode("-1:4"), Some((u64::MAX, Event::Closed)));
        assert_eq!(decode("42:4x"), None);
        assert_eq!(decode("42:3x:Ranarr"), None, "a bad id");
        assert_eq!(decode("42:35295"), None, "no label part");
        // Taps and the close reach a waiting add dialog; live text before the close is kept.
        let mut r = Requests::default();
        assert!(r.start(42));
        assert!(r.deliver("42:2ran") && r.deliver("42:35295:Ranarr seed") && r.deliver("42:4"));
        assert_eq!(r.take_taps(42), vec![(Some(5295), "Ranarr seed".to_owned())]);
        assert_eq!(r.take_taps(42), vec![]);
        assert_eq!(r.take_live(42).as_deref(), Some("ran"), "typed just before the close");
        assert_eq!(r.take(42), Some(None), "closed");
        assert!(!r.any_pending());
        // Not waiting: ignored.
        assert!(r.deliver("42:35295:Ranarr seed"));
        assert_eq!(r.take_taps(42), vec![]);
    }

    #[test]
    fn cancel_restores_original() {
        // Java sends the text from before the dialog opened as the result of Cancel.
        let mut r = Requests::default();
        let mut text = "ranarr".to_owned();
        r.start(5);
        r.deliver("5:2toad");
        assert!(r.apply(5, &mut text));
        assert_eq!(text, "toad", "the list filters live");
        r.deliver("5:2");
        r.apply(5, &mut text);
        assert_eq!(text, "", "Clear in the dialog");
        r.deliver("5:2snap");
        r.deliver("5:1ranarr"); // Cancel, before the live text was applied
        assert!(r.apply(5, &mut text));
        assert_eq!(text, "ranarr", "back to the text from before");
        assert_eq!(r.take(5), None);
        // A dialog that never opened leaves the field as it is.
        r.start(5);
        r.deliver("5:0");
        assert!(!r.apply(5, &mut text));
        assert_eq!(text, "ranarr");
        assert!(r.start(5), "free again");
    }

    #[test]
    fn ids_round_trip_through_java_long() {
        let id = egui::Id::new("search").value();
        let wire = format!("{}:0", id as i64);
        assert_eq!(decode(&wire), Some((id, Event::Done(None))));
    }

    /// One frame of `field_in` over `text` with input `events`.
    fn frame(ctx: &egui::Context, dialog: bool, salt: &str, text: &mut String, events: Vec<egui::Event>) -> egui::Response {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut out = None;
        let _ = ctx.run_ui(raw, |ui| {
            let resp = field_in(ui, dialog, salt, "Search names", text, "Search names", 300.0);
            out = Some(resp);
        });
        out.unwrap()
    }

    fn click_at(p: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        vec![vec![egui::Event::PointerMoved(p)], vec![press(true)], vec![press(false)], vec![]]
    }

    #[test]
    fn clear_does_not_open_the_dialog() {
        for dialog in [true, false] {
            let ctx = egui::Context::default();
            let salt = if dialog { "clear-test-dialog" } else { "clear-test-desktop" };
            let mut text = "ranarr".to_owned();
            let resp = frame(&ctx, dialog, salt, &mut text, vec![]);
            let x = egui::pos2(resp.rect.right() - CLEAR_W / 2.0, resp.rect.center().y);
            let mut changed = false;
            for events in click_at(x) {
                let resp = frame(&ctx, dialog, salt, &mut text, events);
                changed |= resp.changed();
                assert!(!resp.clicked(), "the tap is the x's, not the field's");
            }
            assert_eq!(text, "", "dialog: {dialog}");
            assert!(changed, "marked changed like a typed edit");
            // A tap on the field itself still opens the dialog (on desktop: completes as cancelled).
            if dialog {
                text = "ranarr".into();
                let resp = frame(&ctx, dialog, salt, &mut text, vec![]);
                let mut clicked = false;
                for events in click_at(resp.rect.left_center() + egui::vec2(20.0, 0.0)) {
                    clicked |= frame(&ctx, dialog, salt, &mut text, events).clicked();
                }
                assert!(clicked, "the field opens the dialog");
                assert_eq!(text, "ranarr");
            }
        }
    }

    #[test]
    fn live_events_change_the_field() {
        let ctx = egui::Context::default();
        let salt = "live-test";
        let key = egui::Id::new(("text-field", salt)).value();
        let mut text = String::new();
        frame(&ctx, true, salt, &mut text, vec![]);
        assert!(requests().start(key));
        requests().deliver(&format!("{}:2ran", key as i64));
        let resp = frame(&ctx, true, salt, &mut text, vec![]);
        assert_eq!(text, "ran");
        assert!(resp.changed());
        requests().deliver(&format!("{}:1", key as i64));
        let resp = frame(&ctx, true, salt, &mut text, vec![]);
        assert_eq!(text, "");
        assert!(resp.changed());
        assert!(!requests().is_pending(key));
    }

    #[test]
    fn desktop_request_completes_as_cancelled() {
        if uses_dialog() {
            return;
        }
        let id = egui::Id::new("desktop-request-test");
        request(id, "t", "i");
        assert_eq!(take(id), Some(None));
    }
}
