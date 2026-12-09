//! Text entry that works on both platforms.
//!
//! On desktop [`field`] is a normal egui `TextEdit`. egui's own text fields can't
//! receive the Android soft keyboard under NativeActivity, so on the phone a tap on a
//! [`field`] lays the phone's own text field exactly over it (see `android.rs`,
//! `AndroidUi.showInline`) and the text is typed in place: same box, same look, the
//! keyboard up. While it is there, [`field`] keeps it on the box every frame (it follows
//! scrolling and resizing) and ends typing when the box is no longer drawn or has left
//! the screen. Only one field is typed in at a time.
//!
//! Every change comes back as a live update, which [`field`] applies at once (so lists
//! filter as you type), then one final result with the text when typing ends: the
//! keyboard's Done, Back, a tap outside the box (which then also reaches the app), or
//! [`field`] ending it. [`poll`] (once per frame, before the fields) collects them.
//!
//! The same event queue carries the add dialog's events (see `add_dialog`).
//!
//! Every [`field`] with text shows a "×" at its right end that empties it, and keeps
//! typing going if it was.
//!
//! Requests are keyed by `egui::Id`, so any widget can own one.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};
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
}

/// Parses a Java-side event: `"<id>:2<text>"` (live), `"<id>:1<text>"` (ended, put
/// `text` in the field) or `"<id>:0"` (never shown); from an add dialog also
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

fn fonts_dir() -> String {
    FONTS_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Where the native fields find the RuneScape fonts (the app's fonts folder).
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
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(look_of(ctx, &fonts_dir()));
}

/// The look of the next dialog (the last frame's).
pub fn look() -> Option<DialogLook> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

static REQUESTS: LazyLock<Mutex<Requests>> = LazyLock::new(Default::default);

pub(crate) fn requests() -> std::sync::MutexGuard<'static, Requests> {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// True where [`field`] is typed in through the phone's own text field.
pub fn uses_native() -> bool {
    cfg!(target_os = "android")
}

/// Where the native field goes, in physical pixels `[left, top, right, bottom]` from
/// the top left of the app's window: `window` is the part of the box that shows (the
/// native field never covers the status bar, or anything a scroll area clips), `field`
/// the whole box (the native field is drawn at that place and cut to `window`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InlineRects {
    pub window: [i32; 4],
    pub field: [i32; 4],
}

/// The native field over a box at `field` (points) where `visible` shows (the safe area
/// within the field's clip rect), at `ppp` pixels per point; `None` if none of it shows.
pub fn inline_rects(field: egui::Rect, visible: egui::Rect, ppp: f32) -> Option<InlineRects> {
    let px = |r: egui::Rect| [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| (v * ppp).round() as i32);
    let (f, v) = (px(field), px(visible));
    let window = [f[0].max(v[0]), f[1].max(v[1]), f[2].min(v[2]), f[3].min(v[3])];
    (window[0] < window[2] && window[1] < window[3]).then_some(InlineRects { window, field: f })
}

/// The native field's look, in physical pixels and ARGB colours: the egui box it
/// covers, with the focused edge.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldLook {
    pub fonts_dir: String,
    pub px_per_point: f32,
    /// The text size (the field's button text).
    pub text_px: f32,
    /// The text's left margin.
    pub pad_px: i32,
    /// The "×" at the right end: [`CLEAR_W`].
    pub clear_px: i32,
    pub fill: i32,
    pub ink: i32,
    pub hint_ink: i32,
    /// The border while typing (the app's focused edge).
    pub edge: i32,
}

/// `c` as Android's `0xAARRGGBB`.
fn argb(c: egui::Color32) -> i32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    i32::from_be_bytes([a, r, g, b])
}

impl FieldLook {
    /// The look of a [`field`] drawn in `ui`.
    pub fn of(ui: &egui::Ui) -> FieldLook {
        let ppp = ui.ctx().pixels_per_point();
        let v = ui.visuals();
        let size = ui.style().text_styles.get(&egui::TextStyle::Button).map_or(crate::ui::theme::BODY_SIZE, |f| f.size);
        FieldLook {
            fonts_dir: fonts_dir(),
            px_per_point: ppp,
            text_px: size * ppp,
            pad_px: (ui.spacing().button_padding.x * ppp).round() as i32,
            clear_px: (CLEAR_W * ppp).round() as i32,
            fill: argb(v.widgets.inactive.weak_bg_fill),
            ink: argb(v.widgets.inactive.text_color()),
            hint_ink: argb(v.weak_text_color()),
            edge: argb(v.selection.stroke.color),
        }
    }
}

/// The phone's own text field laid over a [`field`] while it is typed in (Android:
/// `AndroidUi.showInline`; tests use a fake). Only one shows at a time.
pub(crate) trait Native: Send {
    /// Shows it over field `key` (ending any other) with `text`, the keyboard up.
    /// False if it could not be shown.
    fn show(&mut self, key: u64, at: InlineRects, text: &str, hint: &str, look: &FieldLook) -> bool;
    /// Moves it with its box.
    fn move_to(&mut self, key: u64, at: InlineRects);
    /// Replaces its text (the "×" emptied the field).
    fn set_text(&mut self, key: u64, text: &str);
    /// Ends typing in `key`: it goes, and its text comes back as the final result.
    fn hide(&mut self, key: u64);
    /// How far up from the bottom of the window the keyboard reaches, in pixels (0:
    /// none, or unknown).
    fn keyboard_px(&mut self) -> i32;
}

pub(crate) type NativeRef = Arc<Mutex<dyn Native>>;

fn native_id() -> egui::Id {
    egui::Id::new("text-input-native")
}

/// Uses `native` for the phone form of the fields in `ctx` (tests).
#[cfg(test)]
pub(crate) fn set_native(ctx: &egui::Context, native: NativeRef) {
    ctx.data_mut(|d| d.insert_temp(native_id(), native));
}

/// The native field for `ctx`: a test's, else the platform's (none on desktop).
fn native(ctx: &egui::Context) -> Option<NativeRef> {
    ctx.data(|d| d.get_temp::<NativeRef>(native_id())).or_else(platform_native)
}

#[cfg(target_os = "android")]
fn platform_native() -> Option<NativeRef> {
    struct Android;
    impl Native for Android {
        fn show(&mut self, key: u64, at: InlineRects, text: &str, hint: &str, look: &FieldLook) -> bool {
            crate::android::show_inline(key, at, text, hint, look)
        }
        fn move_to(&mut self, key: u64, at: InlineRects) {
            crate::android::move_inline(key, at);
        }
        fn set_text(&mut self, key: u64, text: &str) {
            crate::android::set_inline_text(key, text);
        }
        fn hide(&mut self, key: u64) {
            crate::android::hide_inline(key);
        }
        fn keyboard_px(&mut self) -> i32 {
            crate::android::keyboard_px()
        }
    }
    static ANDROID: LazyLock<NativeRef> = LazyLock::new(|| Arc::new(Mutex::new(Android)));
    Some(ANDROID.clone())
}

#[cfg(not(target_os = "android"))]
fn platform_native() -> Option<NativeRef> {
    None
}

/// Calls `f` on `ctx`'s native field, if there is one.
fn with_native<T>(ctx: &egui::Context, f: impl FnOnce(&mut dyn Native) -> T) -> Option<T> {
    let n = native(ctx)?;
    let mut n = n.lock().unwrap_or_else(|e| e.into_inner());
    Some(f(&mut *n))
}

/// Typing in one field: a session. Each has its own key, so the end of an earlier one
/// never reaches a later one in the same field.
#[derive(Debug, Clone)]
struct Session {
    /// The field's id (`egui::Id` value).
    field: u64,
    /// The key its native events carry.
    key: u64,
    /// The field's text as this session last set it (or found it at the start).
    last: String,
    /// Where the native field was last put.
    at: InlineRects,
    /// The field was drawn this frame.
    drawn: bool,
    /// Where the box was when it was last scrolled up above the keyboard (a scroll
    /// area moves it a frame later, so it is asked once).
    scrolled_from: Option<egui::Rect>,
}

/// A session the app ended itself (its field wasn't drawn, left the screen, or a
/// dialog opened over it), waiting for its final text.
#[derive(Debug, Clone)]
struct Leftover {
    field: u64,
    key: u64,
    /// The field's text when it ended: the final text is applied only over that.
    last: String,
}

/// The typing state of one `egui::Context`.
#[derive(Debug, Clone, Default)]
struct Editing {
    session: Option<Session>,
    leftovers: Vec<Leftover>,
    /// The keyboard's height in pixels, read once per frame while typing.
    keyboard_px: i32,
}

/// The session keys handed out and not yet done with, by the context they were handed
/// out in, so a key its context no longer waits for is forgotten (see [`follow_inline`]).
static INLINE_KEYS: Mutex<Vec<(egui::Context, u64)>> = Mutex::new(Vec::new());

fn inline_keys() -> std::sync::MutexGuard<'static, Vec<(egui::Context, u64)>> {
    INLINE_KEYS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Done with session `key`: its request and anything still queued for it go.
fn drop_key(key: u64) {
    requests().forget(key);
    inline_keys().retain(|(_, k)| *k != key);
}

fn editing_id() -> egui::Id {
    egui::Id::new("text-input-editing")
}

fn editing(ctx: &egui::Context) -> Editing {
    ctx.data(|d| d.get_temp::<Editing>(editing_id())).unwrap_or_default()
}

fn set_editing(ctx: &egui::Context, e: Editing) {
    ctx.data_mut(|d| d.insert_temp(editing_id(), e));
}

/// Ends the session in `e` from the app's side: the native field goes, and its final
/// text is kept for the field (see [`Leftover`]).
fn end_session(ctx: &egui::Context, e: &mut Editing) {
    if let Some(s) = e.session.take() {
        with_native(ctx, |n| n.hide(s.key));
        e.leftovers.push(Leftover { field: s.field, key: s.key, last: s.last });
    }
    e.keyboard_px = 0;
}

/// At the start of a frame: typing in a field that wasn't drawn last frame ends, and
/// session keys that nothing waits for any more (e.g. this context's state was
/// dropped) are forgotten, so they never keep a field from taking taps or keep frames
/// coming.
fn follow_inline(ctx: &egui::Context) {
    let mut e = editing(ctx);
    match e.session.as_mut() {
        Some(s) if !s.drawn => end_session(ctx, &mut e),
        Some(s) => {
            s.drawn = false;
            e.keyboard_px = with_native(ctx, |n| n.keyboard_px()).unwrap_or(0);
        }
        None => {}
    }
    let mine: Vec<u64> = e.session.iter().map(|s| s.key).chain(e.leftovers.iter().map(|l| l.key)).collect();
    let stale: Vec<u64> = inline_keys().iter().filter(|(c, k)| c == ctx && !mine.contains(k)).map(|(_, k)| *k).collect();
    for k in stale {
        drop_key(k);
    }
    set_editing(ctx, e);
}

/// Starts typing in field `field` at `at`, ending typing in any other field.
fn start_inline(ui: &egui::Ui, field: u64, at: InlineRects, text: &str, hint: &str) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SESSIONS: AtomicU64 = AtomicU64::new(0);
    let ctx = ui.ctx();
    let mut e = editing(ctx);
    end_session(ctx, &mut e);
    // An earlier session of this field that ended is superseded.
    for l in e.leftovers.iter().filter(|l| l.field == field) {
        drop_key(l.key);
    }
    e.leftovers.retain(|l| l.field != field);
    let key = egui::Id::new(("inline", field, SESSIONS.fetch_add(1, Ordering::Relaxed))).value();
    requests().start(key);
    inline_keys().push((ctx.clone(), key));
    let look = FieldLook::of(ui);
    if with_native(ctx, |n| n.show(key, at, text, hint, &look)) == Some(true) {
        e.session = Some(Session { field, key, last: text.to_owned(), at, drawn: true, scrolled_from: None });
        ctx.request_repaint();
    } else {
        drop_key(key);
    }
    set_editing(ctx, e);
}

/// Applies what came back for field `field` to `text`: the session's live and final
/// text, and the final text of a session the app ended (only if `text` is still what
/// that session left; anything since wins). True if `text` changed.
fn apply_inline(ctx: &egui::Context, field: u64, text: &mut String) -> bool {
    let mut e = editing(ctx);
    let mut changed = false;
    if let Some(s) = e.session.as_mut().filter(|s| s.field == field) {
        let key = s.key;
        let ended = {
            let mut r = requests();
            changed = r.apply(key, text);
            !r.is_pending(key)
        };
        s.last.clone_from(text);
        if ended {
            // Ended on the phone (Done, Back, a tap outside): nothing left to hide.
            e.session = None;
            drop_key(key);
        }
    }
    let mut kept = Vec::new();
    for l in std::mem::take(&mut e.leftovers) {
        if l.field != field {
            kept.push(l);
            continue;
        }
        let done = {
            let mut r = requests();
            r.take_live(l.key);
            r.take(l.key)
        };
        match done {
            None => kept.push(l),
            Some(result) => {
                if let Some(t) = result.filter(|t| *text == l.last && t != text) {
                    *text = t;
                    changed = true;
                }
                drop_key(l.key);
            }
        }
    }
    e.leftovers = kept;
    set_editing(ctx, e);
    changed
}

/// While field `field` (drawn at `rect`) is typed in: keeps the native field on it, or
/// ends typing when none of it shows or a dialog is open over it. A box under the
/// keyboard is scrolled up above it (when it is in a scroll area).
fn keep_inline(ui: &egui::Ui, rect: egui::Rect) {
    let ctx = ui.ctx();
    let mut e = editing(ctx);
    let keyboard_px = e.keyboard_px;
    let Some(s) = e.session.as_mut() else { return };
    let ppp = ctx.pixels_per_point();
    let keyboard = keyboard_px.max(0) as f32 / ppp;
    let above = ctx.content_rect().bottom() - keyboard;
    if keyboard > 0.0 && rect.bottom() > above && s.scrolled_from != Some(rect) {
        s.scrolled_from = Some(rect);
        // Scrolled so that the box plus the part of the clip rect under the keyboard
        // fits: the box ends just above the keyboard. At once, so the native field
        // moves once.
        let under = (ui.clip_rect().bottom() - above).max(0.0);
        ui.scroll_to_rect_animation(rect.with_max_y(rect.bottom() + under), None, egui::style::ScrollAnimation::none());
    }
    let visible = ui.clip_rect().intersect(crate::ui::widgets::safe_rect(ctx));
    let covered = ctx.memory(|m| m.top_modal_layer()).is_some_and(|l| l != ui.layer_id());
    match inline_rects(rect, visible, ppp).filter(|_| !covered) {
        Some(at) => {
            if s.at != at {
                with_native(ctx, |n| n.move_to(s.key, at));
                s.at = at;
            }
            s.drawn = true;
        }
        None => end_session(ctx, &mut e),
    }
    set_editing(ctx, e);
}

/// While a field is typed in, the keyboard's height in points, else 0: a scroll area
/// holding text fields ends with this much room, so a field near its end can still be
/// scrolled up above the keyboard.
pub fn keyboard_room(ctx: &egui::Context) -> f32 {
    let e = editing(ctx);
    if e.session.is_some() {
        e.keyboard_px.max(0) as f32 / ctx.pixels_per_point()
    } else {
        0.0
    }
}

/// While a native field or dialog is open, its events are looked for this often in
/// the [`IDLE_AFTER`] seconds after the last one arrived (typing goes on)...
const POLL_TYPING: Duration = Duration::from_millis(100);
/// ...and this often after that (the keyboard is up but no one types), so an idle
/// screen is redrawn at most 4 times a second.
const POLL_IDLE: Duration = Duration::from_millis(250);
const IDLE_AFTER: f64 = 2.0;

/// How long until the native side's events are looked for again, at `now` (seconds),
/// the last of them having arrived at `last`.
fn poll_interval(now: f64, last: Option<f64>) -> Duration {
    match last {
        Some(t) if now - t < IDLE_AFTER => POLL_TYPING,
        _ => POLL_IDLE,
    }
}

/// Where the time of the last native event is kept.
fn last_event_id() -> egui::Id {
    egui::Id::new("text-input-last-event")
}

/// Notes that native events arrived just now.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn note_events(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(last_event_id(), now));
}

/// Collects live updates, ended typing and add dialog events, and ends typing in a
/// field no longer drawn. Call once per frame, before the fields; keeps looking for
/// events while anything is open ([`poll_interval`]), and repaints at once when they
/// arrive so the screen follows the typing without a touch.
pub fn poll(ctx: &egui::Context) {
    update_look(ctx);
    #[cfg(target_os = "android")]
    {
        let mut any = false;
        while let Some(s) = crate::android::poll_text_input() {
            any = true;
            requests().deliver_or_log(&s);
        }
        if any {
            note_events(ctx);
            ctx.request_repaint();
        }
    }
    follow_inline(ctx);
    if requests().any_pending() {
        let last = ctx.data(|d| d.get_temp::<f64>(last_event_id()));
        ctx.request_repaint_after(poll_interval(ctx.input(|i| i.time), last));
    }
}

/// The width of the "×" that clears a field, in whole points.
const CLEAR_W_PT: i8 = 32;
/// The width of the "×" that clears a field: a 32-point hit target, as tall as the field.
pub const CLEAR_W: f32 = CLEAR_W_PT as f32;
/// The desktop field's text margin, and its right margin with room for the "×"
/// (computed in `i8` at compile time, so an overflow fails the build).
const TEXT_MARGIN: i8 = 4;
const TEXT_MARGIN_CLEAR: i8 = TEXT_MARGIN + CLEAR_W_PT;

/// A single-line text field: an egui `TextEdit` on desktop; on the phone a box that a
/// tap types in through the phone's own field laid over it (live updates and the result
/// are applied here). With text, a "×" at its right end (accessible name "Clear
/// <hint>") empties it. The response is the field's, marked changed when `text`
/// changes. `id_salt` must be unique among the fields on screen.
pub fn field(ui: &mut egui::Ui, id_salt: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    // The phone form wherever there is a native field (tests give the app one).
    let phone = native(ui.ctx()).is_some();
    field_in(ui, phone, id_salt, text, hint, width)
}

/// [`field`], with `phone` choosing the platform's form (tests and the desktop add
/// dialog use either).
pub(crate) fn field_in(ui: &mut egui::Ui, phone: bool, id_salt: &str, text: &mut String, hint: &str, width: f32) -> egui::Response {
    // Not tied to the parent `Ui`: a field that moves (e.g. the swaps header scrolling
    // with the list once the screen is rotated) still gets its events. Each `id_salt` is
    // unique on its screen.
    let id = egui::Id::new(("text-field", id_salt));
    let field = id.value();
    let mut changed = phone && apply_inline(ui.ctx(), field, text);
    let typing = |ui: &egui::Ui| phone && editing(ui.ctx()).session.is_some_and(|s| s.field == field);
    // Room for the "×", taken from the text's side of the field.
    let has_x = !text.is_empty();
    let mut resp = if phone {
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
        if typing(ui) {
            keep_inline(ui, resp.rect);
        } else if resp.clicked() {
            let visible = ui.clip_rect().intersect(crate::ui::widgets::safe_rect(ui.ctx()));
            if let Some(at) = inline_rects(resp.rect, visible, ui.ctx().pixels_per_point()) {
                start_inline(ui, field, at, text, hint);
            }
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
        if typing(ui) {
            let mut e = editing(ui.ctx());
            if let Some(s) = e.session.as_mut() {
                s.last.clear();
                with_native(ui.ctx(), |n| n.set_text(s.key, ""));
            }
            set_editing(ui.ctx(), e);
        }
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

/// A fake native field for tests: records what it is asked to do.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;

    /// What the fake native field was asked to do.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) enum Call {
        Show(u64, InlineRects, String, String),
        Move(u64, InlineRects),
        Text(u64, String),
        Hide(u64),
    }

    #[derive(Default)]
    pub(crate) struct Fake {
        pub calls: Vec<Call>,
        /// The keyboard's height in pixels.
        pub keyboard: i32,
    }

    impl Native for Fake {
        fn show(&mut self, key: u64, at: InlineRects, text: &str, hint: &str, _look: &FieldLook) -> bool {
            self.calls.push(Call::Show(key, at, text.into(), hint.into()));
            true
        }
        fn move_to(&mut self, key: u64, at: InlineRects) {
            self.calls.push(Call::Move(key, at));
        }
        fn set_text(&mut self, key: u64, text: &str) {
            self.calls.push(Call::Text(key, text.into()));
        }
        fn hide(&mut self, key: u64) {
            self.calls.push(Call::Hide(key));
        }
        fn keyboard_px(&mut self) -> i32 {
            self.keyboard
        }
    }

    /// Gives `ctx` a fake native field: its text fields take the phone form.
    pub(crate) fn install(ctx: &egui::Context) -> Arc<Mutex<Fake>> {
        let fake = Arc::new(Mutex::new(Fake::default()));
        set_native(ctx, fake.clone());
        fake
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, Pos2, Rect};

    #[test]
    fn idle_open_field_is_polled_at_most_four_times_a_second() {
        assert_eq!(poll_interval(10.0, None), POLL_IDLE);
        assert_eq!(poll_interval(10.0, Some(9.5)), POLL_TYPING, "typing");
        assert_eq!(poll_interval(10.0, Some(10.0 - IDLE_AFTER)), POLL_IDLE);
        assert!(POLL_IDLE >= Duration::from_millis(250));
        // A frame with a native field open (a request waiting) asks for the next
        // frame after the idle interval, or the typing one just after an event.
        const ID: u64 = u64::MAX - 17;
        requests().start(ID);
        let ctx = egui::Context::default();
        let delay = |t: f64, typed: bool| {
            let input = egui::RawInput { time: Some(t), ..Default::default() };
            let out = ctx.run_ui(input, |ui| {
                if typed {
                    note_events(ui.ctx());
                }
                poll(ui.ctx());
            });
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        let _ = delay(0.5, false); // a context's first frame asks for another at once
        let idle = delay(1.0, false);
        let typing = delay(2.0, true);
        let later = delay(2.0 + IDLE_AFTER + 0.1, false);
        requests().forget(ID);
        // egui asks a frame's predicted time (1/60 s) early.
        let near = |d: Duration, want: Duration| d <= want && d + Duration::from_millis(20) >= want;
        assert!(near(idle, POLL_IDLE), "{idle:?}");
        assert!(near(typing, POLL_TYPING), "{typing:?}");
        assert!(near(later, POLL_IDLE), "{later:?}");
    }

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
    fn field_look_is_the_box_it_covers() {
        let ctx = egui::Context::default();
        crate::ui::theme::apply(&ctx);
        crate::ui::theme::install_fonts(&ctx, &Default::default());
        let mut l = None;
        let _ = ctx.run_ui(Default::default(), |ui| l = Some(FieldLook::of(ui)));
        let l = l.unwrap();
        use crate::ui::theme;
        assert_eq!(l.fill, argb(theme::BG));
        assert_eq!(l.ink, argb(theme::LABEL));
        assert_eq!(l.hint_ink, argb(theme::MUTED));
        assert_eq!(l.edge, argb(theme::GOLD));
        assert_eq!(argb(theme::GOLD) as u32, 0xffcf8a3e);
        assert_eq!(l.text_px, theme::BODY_SIZE);
        assert_eq!(l.pad_px, 12);
        assert_eq!(l.clear_px, CLEAR_W as i32);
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

    #[test]
    fn inline_rects_are_in_pixels_within_the_safe_area() {
        let ppp = 2.625;
        let px = |v: f32| (v * ppp).round() as i32;
        // The safe area: below a 24-point status bar, above a 25-point navigation bar.
        let safe = Rect::from_min_max(pos2(0.0, 24.0), pos2(412.0, 890.0));
        let f = Rect::from_min_max(pos2(10.0, 100.0), pos2(310.0, 144.0));
        let at = inline_rects(f, safe, ppp).unwrap();
        assert_eq!(at.field, [px(10.0), px(100.0), px(310.0), px(144.0)]);
        assert_eq!(at.window, at.field, "all of it shows");
        // Partly under the status bar: only the part below it shows; the box keeps its place.
        let up = f.translate(vec2(0.0, -90.0));
        let at = inline_rects(up, safe, ppp).unwrap();
        assert_eq!(at.field, [px(10.0), px(10.0), px(310.0), px(54.0)]);
        assert_eq!(at.window, [px(10.0), px(24.0), px(310.0), px(54.0)]);
        // Partly past the right edge, and partly under the navigation bar.
        let at = inline_rects(f.translate(vec2(200.0, 760.0)), safe, ppp).unwrap();
        assert_eq!(at.window, [px(210.0), px(860.0), px(412.0), px(890.0)]);
        // Gone: none of it shows.
        assert_eq!(inline_rects(f.translate(vec2(0.0, -120.0)), safe, ppp), None, "just under the status bar");
        assert_eq!(inline_rects(f.translate(vec2(0.0, 800.0)), safe, ppp), None);
        assert_eq!(inline_rects(f, Rect::NOTHING, ppp), None);
    }

    use super::fake::{Call, Fake};

    const SCREEN: Rect = Rect { min: Pos2::ZERO, max: pos2(400.0, 300.0) };

    fn phone_ctx() -> (egui::Context, Arc<Mutex<Fake>>) {
        let ctx = egui::Context::default();
        let fake = super::fake::install(&ctx);
        (ctx, fake)
    }

    fn calls(fake: &Arc<Mutex<Fake>>) -> Vec<Call> {
        std::mem::take(&mut fake.lock().unwrap().calls)
    }

    /// The session key of the one `Show` in `calls`.
    fn shown(calls: &[Call]) -> u64 {
        match calls {
            [Call::Show(k, ..)] => *k,
            c => panic!("expected one show: {c:?}"),
        }
    }

    fn wire(key: u64, s: &str) {
        assert!(requests().deliver(&format!("{}:{s}", key as i64)));
    }

    /// One frame on the phone: `poll`, then each field at its place (none: not drawn).
    fn phone_frame(ctx: &egui::Context, fields: &mut [(&str, &mut String, Pos2)], events: Vec<egui::Event>) -> Vec<egui::Response> {
        phone_frame_with(ctx, fields, events, |_| {})
    }

    /// [`phone_frame`], then `after` on the screen.
    fn phone_frame_with(
        ctx: &egui::Context,
        fields: &mut [(&str, &mut String, Pos2)],
        events: Vec<egui::Event>,
        after: impl Fn(&mut egui::Ui),
    ) -> Vec<egui::Response> {
        let raw = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
        let mut out = Vec::new();
        let _ = ctx.run_ui(raw, |ui| {
            poll(ui.ctx());
            out.clear();
            for (salt, text, at) in fields.iter_mut() {
                let room = Rect::from_min_size(*at, vec2(300.0, 40.0));
                let resp = ui.scope_builder(egui::UiBuilder::new().max_rect(room), |ui| field_in(ui, true, salt, text, "Search names", 300.0));
                out.push(resp.inner);
            }
            after(ui);
        });
        out
    }

    /// The frames of a tap at `p` on one field; true if any frame marked it changed.
    fn tap_field(ctx: &egui::Context, salt: &str, text: &mut String, at: Pos2, p: Pos2) -> bool {
        let mut changed = false;
        for events in click_at(p) {
            changed |= phone_frame(ctx, &mut [(salt, text, at)], events)[0].changed();
        }
        changed
    }

    /// Where the native field goes over `r` on the test screen (1 px per point).
    fn rects(r: Rect) -> InlineRects {
        inline_rects(r, SCREEN, 1.0).unwrap()
    }

    #[test]
    fn a_tap_types_in_place_and_the_native_field_follows_the_box() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-follow-test";
        let mut text = "ranarr".to_owned();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        assert_eq!(calls(&fake), vec![], "nothing until a tap");
        tap_field(&ctx, salt, &mut text, at, r.left_center() + vec2(20.0, 0.0));
        let c = calls(&fake);
        let key = shown(&c);
        assert_eq!(c, vec![Call::Show(key, rects(r), "ranarr".into(), "Search names".into())]);
        assert!(requests().is_pending(key));
        // Drawn in the same place: nothing to do; moved: the native field follows.
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(calls(&fake), vec![]);
        let at2 = pos2(20.0, 80.0);
        let r2 = phone_frame(&ctx, &mut [(salt, &mut text, at2)], vec![])[0].rect;
        assert_eq!(calls(&fake), vec![Call::Move(key, rects(r2))]);
        phone_frame(&ctx, &mut [(salt, &mut text, at2)], vec![]);
        assert_eq!(calls(&fake), vec![], "moved once");
        // A frame without the field: typing ends at the start of the next one.
        phone_frame(&ctx, &mut [], vec![]);
        phone_frame(&ctx, &mut [], vec![]);
        assert_eq!(calls(&fake), vec![Call::Hide(key)]);
        phone_frame(&ctx, &mut [], vec![]);
        assert_eq!(calls(&fake), vec![], "hidden once");
        // The text typed before the end reaches the field when it shows again.
        wire(key, "1ranarr seed");
        let resp = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "ranarr seed");
        assert!(resp[0].changed());
        assert!(!requests().is_pending(key));
        assert_eq!(calls(&fake), vec![], "no longer typing: not moved");
        // A box that leaves the screen ends typing at once.
        tap_field(&ctx, salt, &mut text, at, r.left_center() + vec2(20.0, 0.0));
        let key = shown(&calls(&fake));
        phone_frame(&ctx, &mut [(salt, &mut text, pos2(20.0, -60.0))], vec![]);
        assert_eq!(calls(&fake), vec![Call::Hide(key)]);
        wire(key, "1ranarr seed");
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert!(!requests().is_pending(key));
    }

    #[test]
    fn a_late_final_text_does_not_overwrite_a_change_made_since() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-late-test";
        let mut text = String::new();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        tap_field(&ctx, salt, &mut text, at, r.center());
        let key = shown(&calls(&fake));
        wire(key, "2ran");
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "ran");
        // The field goes (e.g. another screen); the app then clears it.
        phone_frame(&ctx, &mut [], vec![]);
        phone_frame(&ctx, &mut [], vec![]);
        assert_eq!(calls(&fake), vec![Call::Hide(key)]);
        text.clear();
        wire(key, "1ranarr");
        let resp = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "", "the app's change since wins");
        assert!(!resp[0].changed());
        assert!(!requests().is_pending(key), "done with");
    }

    #[test]
    fn a_dialog_opening_over_the_field_ends_typing_keeping_the_text() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-modal-test";
        let mut text = String::new();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        tap_field(&ctx, salt, &mut text, at, r.center());
        let key = shown(&calls(&fake));
        wire(key, "2toad");
        let modal = |ui: &mut egui::Ui| {
            egui::Modal::new(egui::Id::new("inline-modal-test-dialog")).show(ui.ctx(), |ui| ui.label("A dialog"));
        };
        for _ in 0..3 {
            phone_frame_with(&ctx, &mut [(salt, &mut text, at)], vec![], modal);
        }
        assert_eq!(text, "toad");
        assert_eq!(calls(&fake), vec![Call::Hide(key)], "typing ended under the dialog");
        wire(key, "1toad");
        phone_frame_with(&ctx, &mut [(salt, &mut text, at)], vec![], modal);
        assert_eq!(text, "toad", "kept");
        assert!(!requests().is_pending(key));
        // A field inside the dialog is typed in as usual.
        let inside = "inline-modal-test-inside";
        let mut t2 = String::new();
        let run = |t2: &mut String, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
            let mut rect = Rect::NOTHING;
            let _ = ctx.run_ui(raw, |ui| {
                poll(ui.ctx());
                egui::Modal::new(egui::Id::new("inline-modal-test-dialog")).show(ui.ctx(), |ui| {
                    rect = field_in(ui, true, inside, t2, "Search names", 200.0).rect;
                });
            });
            rect
        };
        let mut fr = Rect::NOTHING;
        for _ in 0..3 {
            fr = run(&mut t2, vec![]);
        }
        for events in click_at(fr.center()) {
            run(&mut t2, events);
        }
        let k2 = shown(&calls(&fake));
        for _ in 0..3 {
            run(&mut t2, vec![]);
        }
        assert_eq!(calls(&fake), vec![], "still typing in the dialog");
        wire(k2, "1");
        run(&mut t2, vec![]);
    }

    #[test]
    fn keys_nothing_waits_for_are_forgotten() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-forget-test";
        let mut text = String::new();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        tap_field(&ctx, salt, &mut text, at, r.center());
        let key = shown(&calls(&fake));
        assert!(requests().is_pending(key));
        // The context's typing state is lost (its memory was reset).
        ctx.data_mut(|d| d.remove::<Editing>(editing_id()));
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert!(!requests().is_pending(key), "forgotten, so no frames are kept coming for it");
        wire(key, "1late");
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "", "its late events reach nothing");
        // The field takes taps again.
        tap_field(&ctx, salt, &mut text, at, r.center());
        let k2 = shown(&calls(&fake));
        assert_ne!(k2, key, "a new session");
        wire(k2, "1");
        phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
    }

    #[test]
    fn live_and_final_text_update_the_string() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-live-test";
        let mut text = String::new();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        tap_field(&ctx, salt, &mut text, at, r.center());
        let key = shown(&calls(&fake));
        wire(key, "2ran");
        let resp = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "ran");
        assert!(resp[0].changed(), "changed like a typed edit");
        assert!(requests().is_pending(key), "still typing");
        wire(key, "2rana");
        wire(key, "1ranarr");
        let resp = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![]);
        assert_eq!(text, "ranarr");
        assert!(resp[0].changed());
        assert!(!requests().is_pending(key));
        // Typing ended on the phone (Done, Back, a tap outside): nothing to hide or move.
        phone_frame(&ctx, &mut [(salt, &mut text, pos2(20.0, 90.0))], vec![]);
        phone_frame(&ctx, &mut [], vec![]);
        phone_frame(&ctx, &mut [], vec![]);
        assert_eq!(calls(&fake), vec![]);
    }

    #[test]
    fn clear_works_while_typing_and_keeps_it_going() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-clear-test";
        let mut text = "ranarr".to_owned();
        let at = pos2(20.0, 40.0);
        let r = phone_frame(&ctx, &mut [(salt, &mut text, at)], vec![])[0].rect;
        let x = pos2(r.right() - CLEAR_W / 2.0, r.center().y);
        // Not typing: the × only empties the field.
        assert!(tap_field(&ctx, salt, &mut text, at, x), "marked changed");
        assert_eq!(text, "");
        assert_eq!(calls(&fake), vec![], "the × does not start typing");
        // Typing: the × empties both, and typing goes on.
        text = "ranarr".into();
        tap_field(&ctx, salt, &mut text, at, r.left_center() + vec2(20.0, 0.0));
        let key = shown(&calls(&fake));
        assert!(tap_field(&ctx, salt, &mut text, at, x));
        assert_eq!(text, "");
        assert_eq!(calls(&fake), vec![Call::Text(key, String::new())]);
        assert!(requests().is_pending(key));
        let r2 = phone_frame(&ctx, &mut [(salt, &mut text, pos2(20.0, 60.0))], vec![])[0].rect;
        assert_eq!(calls(&fake), vec![Call::Move(key, rects(r2))], "still typing");
        wire(key, "1");
        phone_frame(&ctx, &mut [(salt, &mut text, pos2(20.0, 60.0))], vec![]);
    }

    #[test]
    fn one_field_is_typed_in_at_a_time() {
        let (ctx, fake) = phone_ctx();
        let (a, b) = ("inline-one-a", "inline-one-b");
        let (mut ta, mut tb) = ("ranarr".to_owned(), String::new());
        let (pa, pb) = (pos2(20.0, 40.0), pos2(20.0, 140.0));
        let frame = |ta: &mut String, tb: &mut String, events| phone_frame(&ctx, &mut [(a, ta, pa), (b, tb, pb)], events);
        let rs = frame(&mut ta, &mut tb, vec![]);
        let (ra, rb) = (rs[0].rect, rs[1].rect);
        for events in click_at(ra.left_center() + vec2(20.0, 0.0)) {
            frame(&mut ta, &mut tb, events);
        }
        let ka = shown(&calls(&fake));
        for events in click_at(rb.center()) {
            frame(&mut ta, &mut tb, events);
        }
        let c = calls(&fake);
        let kb = shown(&c[1..]);
        assert_eq!(c, vec![Call::Hide(ka), Call::Show(kb, rects(rb), String::new(), "Search names".into())]);
        // The first field's text still arrives.
        wire(ka, "1ranarr seed");
        wire(kb, "2toad");
        frame(&mut ta, &mut tb, vec![]);
        assert_eq!((ta.as_str(), tb.as_str()), ("ranarr seed", "toad"));
        assert_eq!(calls(&fake), vec![]);
        wire(kb, "1toad");
        frame(&mut ta, &mut tb, vec![]);
    }

    #[test]
    fn a_box_under_the_keyboard_is_scrolled_above_it() {
        let (ctx, fake) = phone_ctx();
        let salt = "inline-keyboard-test";
        let mut text = String::new();
        // The field low on the screen, at the end of a scroll area (with the keyboard's room).
        let frame = |text: &mut String, events| {
            let raw = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
            let mut rect = Rect::NOTHING;
            let _ = ctx.run_ui(raw, |ui| {
                poll(ui.ctx());
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(250.0);
                    rect = field_in(ui, true, salt, text, "Search names", 300.0).rect;
                    ui.add_space(keyboard_room(ui.ctx()));
                });
            });
            rect
        };
        let r = frame(&mut text, vec![]);
        assert!(r.bottom() > 280.0, "{r:?}");
        for events in click_at(r.center()) {
            frame(&mut text, events);
        }
        let key = shown(&calls(&fake));
        // The keyboard comes up over the bottom 120 points.
        fake.lock().unwrap().keyboard = 120;
        let mut r = r;
        for _ in 0..4 {
            r = frame(&mut text, vec![]);
        }
        assert!(r.bottom() <= 180.5 && r.bottom() > 170.0, "just above the keyboard: {r:?}");
        let moved = calls(&fake);
        assert_eq!(moved.last(), Some(&Call::Move(key, rects(r))), "the native field went with it: {moved:?}");
        wire(key, "1");
        frame(&mut text, vec![]);
        assert_eq!(keyboard_room(&ctx), 0.0, "no room once typing ended");
    }

    fn click_at(p: egui::Pos2) -> Vec<Vec<egui::Event>> {
        let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        vec![vec![egui::Event::PointerMoved(p)], vec![press(true)], vec![press(false)], vec![]]
    }

    /// One frame of the desktop field over `text` with input `events`.
    fn desktop_frame(ctx: &egui::Context, salt: &str, text: &mut String, events: Vec<egui::Event>) -> egui::Response {
        let raw = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
        let mut out = None;
        let _ = ctx.run_ui(raw, |ui| out = Some(field_in(ui, false, salt, text, "Search names", 300.0)));
        out.unwrap()
    }

    #[test]
    fn desktop_clear_empties_the_field() {
        let ctx = egui::Context::default();
        let salt = "clear-test-desktop";
        let mut text = "ranarr".to_owned();
        let resp = desktop_frame(&ctx, salt, &mut text, vec![]);
        let x = egui::pos2(resp.rect.right() - CLEAR_W / 2.0, resp.rect.center().y);
        let mut changed = false;
        for events in click_at(x) {
            let resp = desktop_frame(&ctx, salt, &mut text, events);
            changed |= resp.changed();
            assert!(!resp.clicked(), "the tap is the x's, not the field's");
        }
        assert_eq!(text, "");
        assert!(changed, "marked changed like a typed edit");
    }
}
