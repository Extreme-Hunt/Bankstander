//! The queue of events from the phone's native views: the text fields of
//! `text_input` and the add dialogs of `add_dialog`. Java posts each event as a line
//! (see [`decode`]); [`requests`] keeps them per request until their owner takes them.
//! It also keeps the look the next native add dialog is drawn with ([`look`]).

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};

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
    /// Records the outcome (`None` = never opened); ignored unless `id` is waiting.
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
            // Its result: `None` copied, `Some(why)` not.
            Some((id, Event::Copied(r))) => self.finish(id, r.err()),
            None => return false,
        }
        true
    }
    /// [`Requests::deliver`], logging a malformed event by its length only: its text is
    /// what the user typed.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn deliver_or_log(&mut self, wire: &str) {
        if !self.deliver(wire) {
            log::warn!("bad text input event ({} bytes)", wire.len());
        }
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
    /// The outcome for `id`, once: `Some(Some(text))`, `Some(None)` if it never opened
    /// (or an add dialog closed), `None` if there is none (yet).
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

/// One event from the native side.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The text as it is now, while typing goes on.
    Live(String),
    /// Typing ended: `Some(text)`, the text to put in the field; `None` if the native
    /// field never showed.
    Done(Option<String>),
    /// An add dialog's row was tapped: the row's item id (if it has one) and label.
    Tap { id: Option<i32>, label: String },
    /// An add dialog closed (Done, Back or a tap outside).
    Closed,
    /// "Copy log": the phone's clipboard took the text, or why it didn't.
    Copied(Result<(), String>),
}

/// Parses a Java-side event: `"<id>:2<text>"` (live), `"<id>:1<text>"` (ended, put
/// `text` in the field) or `"<id>:0"` (never shown); from an add dialog also
/// `"<id>:3<item id or nothing>:<label>"` (a row tapped) and `"<id>:4"` (closed); from
/// "Copy log" `"<id>:5"` (copied) or `"<id>:6<why>"` (not). Java prints the id as a
/// signed `long`.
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
        b'5' if rest.len() == 1 => Some((id, Event::Copied(Ok(())))),
        b'6' => Some((id, Event::Copied(Err(rest[1..].to_string())))),
        _ => None,
    }
}

/// How the native add dialog is drawn, in physical pixels (Android sizes come in px):
/// the app's look at the app's scale. See `AndroidUi.showAddDialog`.
#[derive(Debug, Clone, PartialEq)]
pub struct DialogLook {
    /// Where the RuneScape fonts are; empty (or a missing file) uses the default typeface.
    pub fonts_dir: String,
    /// One point in pixels: borders, corners and the text shadow.
    pub px_per_point: f32,
    /// The title's text size (the app's label size, RuneScape Bold 12).
    pub title_px: f32,
    /// The buttons' text size (the app's game-word size, RuneScape Plain 12).
    pub text_px: f32,
    /// The size of data and prose (the search box, item names and ids, the hint, the
    /// limit note): the app's sans body size, drawn in the system sans.
    pub body_px: f32,
    /// The panel's width: the screen less the app's side margin.
    pub width_px: i32,
    /// The panel's inner margin.
    pub pad_px: i32,
    /// The smallest tappable height.
    pub touch_px: i32,
    /// How strongly the app behind is dimmed, 0 to 1: the backdrop's opacity.
    pub dim: f32,
    /// The border of buttons and fields (the app's EDGE_CONTROL), as `0xAARRGGBB`.
    pub edge_control: i32,
    /// The primary button's fill (the app's PRIMARY_FILL), as `0xAARRGGBB`.
    pub primary_fill: i32,
}

impl DialogLook {
    /// The look on a screen `screen_w` points wide at `ppp` pixels per point, with the
    /// app's text sizes in points.
    pub fn new(fonts_dir: &str, ppp: f32, screen_w: f32, title_pt: f32, text_pt: f32, body_pt: f32) -> DialogLook {
        let px = |pt: f32| (pt * ppp).round() as i32;
        DialogLook {
            fonts_dir: fonts_dir.to_owned(),
            px_per_point: ppp,
            title_px: title_pt * ppp,
            text_px: text_pt * ppp,
            body_px: body_pt * ppp,
            width_px: px(crate::ui::widgets::dialog_panel_width(screen_w)),
            pad_px: px(crate::ui::widgets::DIALOG_PAD),
            touch_px: px(crate::ui::widgets::min_touch()),
            dim: crate::ui::theme::BACKDROP.a() as f32 / 255.0,
            edge_control: crate::text_input::argb(crate::ui::theme::EDGE_CONTROL),
            primary_fill: crate::text_input::argb(crate::ui::theme::PRIMARY_FILL),
        }
    }
}

static FONTS_DIR: Mutex<String> = Mutex::new(String::new());
static LOOK: Mutex<Option<DialogLook>> = Mutex::new(None);

pub(crate) fn fonts_dir() -> String {
    FONTS_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Where the native fields find the RuneScape fonts (the app's fonts folder).
pub fn set_fonts_dir(dir: &std::path::Path) {
    *FONTS_DIR.lock().unwrap_or_else(|e| e.into_inner()) = dir.to_string_lossy().into_owned();
}

/// The look of a dialog opened over `ctx`: its scale, screen width and text sizes.
pub(crate) fn look_of(ctx: &egui::Context, fonts_dir: &str) -> DialogLook {
    let size = |s: egui::TextStyle| ctx.global_style().text_styles.get(&s).map(|f| f.size);
    let title = size(crate::ui::theme::label_style()).unwrap_or(crate::ui::theme::LABEL_SIZE);
    // The buttons draw in RuneScape Plain 12: the game face's (crisp) size.
    let text = size(crate::ui::theme::game_style()).unwrap_or(crate::ui::theme::BODY_SIZE);
    // Data and prose draw in the system sans at the app's body size (as resolved: in the
    // RuneScape faces their crisp size), the size of the field text they come from.
    let body = size(egui::TextStyle::Body).unwrap_or(crate::ui::theme::BODY_SIZE);
    DialogLook::new(fonts_dir, ctx.pixels_per_point(), ctx.content_rect().width(), title, text, body)
}

/// Keeps the look for the next dialog up to date.
pub(crate) fn update_look(ctx: &egui::Context) {
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(look_of(ctx, &fonts_dir()));
}

/// The look of the next dialog (the last frame's).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn look() -> Option<DialogLook> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

static REQUESTS: LazyLock<Mutex<Requests>> = LazyLock::new(Default::default);

pub(crate) fn requests() -> std::sync::MutexGuard<'static, Requests> {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner())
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

    /// "Copy log" on the phone: Java answers when the clipboard took the text (`5`) or
    /// why it didn't (`6<why>`); the outcome is the request's result.
    #[test]
    fn a_copy_reports_whether_it_was_copied() {
        assert_eq!(decode("7:5"), Some((7, Event::Copied(Ok(())))));
        assert_eq!(decode("7:6java.lang.SecurityException: no"), Some((7, Event::Copied(Err("java.lang.SecurityException: no".into())))));
        assert_eq!(decode("7:5x"), None, "a copy carries no text");
        let mut r = Requests::default();
        r.start(7);
        assert!(r.deliver("7:6no clipboard"));
        assert_eq!(r.take(7), Some(Some("no clipboard".into())), "failed, with why");
        r.start(8);
        assert!(r.deliver("8:5"));
        assert_eq!(r.take(8), Some(None), "copied");
    }

    /// A malformed event is logged by its size only, never with what the user typed.
    #[test]
    fn bad_event_is_logged_without_its_text() {
        crate::test_log::init();
        let mut r = Requests::default();
        r.deliver_or_log("not an event: secret tag name 9183");
        let lines = crate::test_log::lines();
        assert!(lines.iter().any(|l| l == "bad text input event (34 bytes)"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("secret tag name 9183")));
    }

    #[test]
    fn finish_without_request_is_ignored() {
        let mut r = Requests::default();
        r.finish(3, Some("x".into()));
        assert_eq!(r.take(3), None);
    }

    #[test]
    fn never_shown_is_some_none() {
        let mut r = Requests::default();
        r.start(1);
        r.finish(1, None);
        assert_eq!(r.take(1), Some(None));
    }

    #[test]
    fn dialog_look_matches_the_app() {
        // A 412-point phone at 2.625 px per point, RuneScape sizes 16/2.625*k.
        let ppp = 2.625;
        let l = DialogLook::new("/data/x/cache/fonts", ppp, 412.0, 32.0 / ppp, 48.0 / ppp, 15.0);
        assert_eq!(l.fonts_dir, "/data/x/cache/fonts");
        assert_eq!(l.width_px, ((412.0 - 24.0) * ppp).round() as i32, "the screen less the side gap");
        assert_eq!(l.pad_px, (16.0 * ppp).round() as i32);
        assert!((l.text_px - 48.0).abs() < 1e-3, "button text in px");
        assert!((l.body_px - 15.0 * ppp).abs() < 1e-3, "data and prose in px");
        assert!((l.title_px - 32.0).abs() < 1e-3);
        assert_eq!(l.touch_px, (crate::ui::widgets::min_touch() * ppp).round() as i32);
        // The dim behind it is the app's backdrop: Android dims in black, and the
        // backdrop is within a few levels of black, so only its strength is passed.
        let b = crate::ui::theme::BACKDROP;
        assert!((l.dim - b.a() as f32 / 255.0).abs() < 1e-6, "dim {}", l.dim);
        assert!(b.r().max(b.g()).max(b.b()) <= 8, "the backdrop is near black: {b:?}");
        // Wide screens cap it like the app's dialogs.
        assert_eq!(DialogLook::new("", 1.0, 915.0, 16.0, 16.0, 15.0).width_px, 528 + 32);
    }

    #[test]
    fn look_carries_the_control_edge_and_primary_fill() {
        let l = DialogLook::new("", 1.0, 412.0, 16.0, 16.0, 15.0);
        assert_eq!(l.edge_control as u32, 0xff7a6a52);
        assert_eq!(l.primary_fill as u32, 0xff5a3d1c);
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
        assert_eq!(decode("42:2"), Some((42, Event::Live(String::new()))), "the × sends empty text");
        assert_eq!(decode("-1:2a:b"), Some((u64::MAX, Event::Live("a:b".into()))));
        // Live text reaches the field while typing goes on; the latest wins.
        let mut r = Requests::default();
        assert!(r.start(42));
        assert!(r.deliver("42:2r") && r.deliver("42:2ran"));
        let mut text = "old".to_owned();
        assert!(r.apply(42, &mut text));
        assert_eq!(text, "ran");
        assert!(!r.apply(42, &mut text), "nothing new");
        assert!(r.is_pending(42), "still typing");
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
    fn the_final_text_wins_over_live_text_not_yet_applied() {
        let mut r = Requests::default();
        let mut text = "ranarr".to_owned();
        r.start(5);
        r.deliver("5:2toad");
        assert!(r.apply(5, &mut text));
        assert_eq!(text, "toad", "the list filters live");
        r.deliver("5:2snap");
        r.deliver("5:1snapdragon");
        assert!(r.apply(5, &mut text));
        assert_eq!(text, "snapdragon");
        assert_eq!(r.take(5), None);
        // A native field that never showed leaves the field as it is.
        r.start(5);
        r.deliver("5:0");
        assert!(!r.apply(5, &mut text));
        assert_eq!(text, "snapdragon");
        assert!(r.start(5), "free again");
    }

    #[test]
    fn ids_round_trip_through_java_long() {
        let id = egui::Id::new("search").value();
        let wire = format!("{}:0", id as i64);
        assert_eq!(decode(&wire), Some((id, Event::Done(None))));
    }
}
