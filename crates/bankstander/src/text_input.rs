//! Text entry that works on both platforms.
//!
//! egui's own text fields can't receive the Android soft keyboard under NativeActivity,
//! so on Android text is typed into a native dialog (see `android.rs`): [`request`]
//! opens it, [`poll`] (once per frame) collects outcomes, and [`take`] hands a result to
//! the widget that asked. On desktop [`field`] is a normal egui `TextEdit`, and
//! [`request`] has no dialog, so it completes at once as cancelled.
//!
//! Requests are keyed by `egui::Id`, so any widget can own one.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use eframe::egui;

/// Request bookkeeping: each started id yields exactly one result.
#[derive(Debug, Default)]
pub struct Requests {
    pending: HashSet<u64>,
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
            self.done.insert(id, result);
        }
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

/// Parses a Java-side result: `"<id>:0"` (cancelled) or `"<id>:1<text>"`. Java prints
/// the id as a signed `long`.
pub fn decode(s: &str) -> Option<(u64, Option<String>)> {
    let (id, rest) = s.split_once(':')?;
    let id = id.parse::<i64>().ok()? as u64;
    match rest.as_bytes().first()? {
        b'0' if rest.len() == 1 => Some((id, None)),
        b'1' => Some((id, Some(rest[1..].to_string()))),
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

fn requests() -> std::sync::MutexGuard<'static, Requests> {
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

/// Collects finished dialogs. Call once per frame; keeps repainting while one is open.
pub fn poll(ctx: &egui::Context) {
    update_look(ctx);
    #[cfg(target_os = "android")]
    while let Some(s) = crate::android::poll_text_input() {
        match decode(&s) {
            Some((id, result)) => requests().finish(id, result),
            None => log::warn!("bad text input result {s:?}"),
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

/// A single-line text field: an egui `TextEdit` on desktop, a tappable box that opens
/// the native dialog on Android. The response is marked changed when `text` changes.
/// `id_salt` must be unique among the fields on screen.
pub fn field(ui: &mut egui::Ui, id_salt: &str, title: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    if !uses_dialog() {
        return ui.add(
            egui::TextEdit::singleline(text).id_salt(id_salt).hint_text(hint).desired_width(width).min_size(egui::vec2(0.0, 32.0)),
        );
    }
    // Not tied to the parent `Ui`: a field that moves (e.g. the swaps header scrolling
    // with the list once the screen is rotated) still gets its dialog's result. Each
    // `id_salt` is unique on its screen.
    let id = egui::Id::new(("text-field", id_salt));
    let mut changed = false;
    if let Some(Some(t)) = take(id) {
        if *text != t {
            *text = t;
            changed = true;
        }
    }
    let label = if text.is_empty() {
        egui::RichText::new(hint).weak()
    } else {
        egui::RichText::new(text.as_str())
    };
    let mut resp = ui.add(egui::Button::new(label).min_size(egui::vec2(width, 32.0)));
    if resp.clicked() {
        request(id, title, text);
    }
    if changed {
        resp.mark_changed();
    }
    resp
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
        assert_eq!(decode("42:1ranarr seed"), Some((42, Some("ranarr seed".into()))));
        assert_eq!(decode("42:1"), Some((42, Some(String::new()))));
        assert_eq!(decode("42:1a:b"), Some((42, Some("a:b".into()))));
        assert_eq!(decode("42:0"), Some((42, None)));
        assert_eq!(decode("-1:0"), Some((u64::MAX, None)), "Java longs are signed");
        assert_eq!(decode("42:0x"), None);
        assert_eq!(decode("42:"), None);
        assert_eq!(decode("x:0"), None);
        assert_eq!(decode("nocolon"), None);
    }

    #[test]
    fn ids_round_trip_through_java_long() {
        let id = egui::Id::new("search").value();
        let wire = format!("{}:0", id as i64);
        assert_eq!(decode(&wire), Some((id, None)));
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
