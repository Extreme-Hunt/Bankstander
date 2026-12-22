//! Size classes shared by every screen: computed once per frame from the safe rect
//! (insets removed) in `App::layout` and handed down in a [`Room`]. No screen measures
//! its own breakpoint.

use eframe::egui::{self, pos2, vec2, Rect, Ui, Vec2};

/// From this width (points of the safe rect): Medium.
pub const MEDIUM_MIN: f32 = 600.0;
/// From this width: Expanded.
pub const EXPANDED_MIN: f32 = 1024.0;
/// Below this height the view is `short` (a phone in landscape).
pub const SHORT_BELOW: f32 = 480.0;
/// From this width (and not Compact) the Swaps line editor is a pane beside the list.
pub const SWAPS_PANE_MIN: f32 = 840.0;
/// From this width (and not Compact) the bank's side panel sits beside the grid: its 340
/// pt beside the tag strip leave the grid's eight columns cells of at least 28 pt (37 at
/// 720). Narrower, on Medium too, it stays below the grid (beside it, cells were 19 pt at
/// 600, 24 at 640).
pub const BANK_SIDE_MIN: f32 = 720.0;
/// The widest single column of text and controls.
pub const READABLE_W: f32 = 720.0;
/// The widest editor column (the Swaps option rows, and the Expanded editor pane with
/// its header, so the header's ⋯ and Done end where the rows end).
pub const EDITOR_W: f32 = 560.0;
/// The widest two-column screen (Accounts at Expanded).
pub const TWO_COLUMN_W: f32 = 1200.0;
/// The widest an action bar's primary button gets.
pub const ACTION_MAX_W: f32 = 360.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeClass {
    /// Below [`MEDIUM_MIN`]: a phone in portrait.
    Compact,
    /// [`MEDIUM_MIN`] up to [`EXPANDED_MIN`]: a phone in landscape, a small window.
    Medium,
    /// From [`EXPANDED_MIN`]: a desktop window, a tablet in landscape.
    Expanded,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub class: SizeClass,
    /// Less than [`SHORT_BELOW`] high.
    pub short: bool,
    /// The safe rect's width, in points.
    pub width: f32,
}

impl Size {
    /// The size class of a safe rect of size `safe`.
    pub fn of(safe: Vec2) -> Size {
        let class = if safe.x >= EXPANDED_MIN {
            SizeClass::Expanded
        } else if safe.x >= MEDIUM_MIN {
            SizeClass::Medium
        } else {
            SizeClass::Compact
        };
        Size { class, short: safe.y < SHORT_BELOW, width: safe.x }
    }

    pub fn compact(self) -> bool {
        self.class == SizeClass::Compact
    }

    pub fn expanded(self) -> bool {
        self.class == SizeClass::Expanded
    }

    /// The Swaps line editor opens in a pane beside the list (else as a page).
    pub fn swaps_pane(self) -> bool {
        !self.compact() && self.width >= SWAPS_PANE_MIN
    }

    /// The bank's side panel goes beside the grid (else below it); see [`BANK_SIDE_MIN`].
    pub fn bank_side_beside(self) -> bool {
        !self.compact() && self.width >= BANK_SIDE_MIN
    }

    /// The screen's action goes into the top bar, keeping the height for the content.
    pub fn action_on_top(self) -> bool {
        self.short && !self.compact()
    }
}

/// The width of the action's slot in the top bar (see [`Size::action_on_top`]).
pub const TOP_SLOT_W: f32 = 160.0;
/// The least the account chip keeps in a one-row top bar, to be read.
pub const CHIP_MIN_W: f32 = 80.0;

/// Where the session bar keeps what it last measured of itself ([`note_session_bar`]).
fn session_bar_id() -> egui::Id {
    egui::Id::new("top-bar-session-measured")
}

/// The session bar measured itself: `fixed` wide without its account chip (Undo, the
/// change count, Save and the gaps between them), and the chip `chip` wide uncut and
/// `least` at its narrowest (its line 2, which is never cut but for a copy's account). A
/// change asks for another frame, so the top bar is laid out again by it.
pub fn note_session_bar(ctx: &egui::Context, fixed: f32, chip: f32, least: f32) {
    let id = session_bar_id();
    if ctx.data(|d| d.get_temp::<(f32, f32, f32)>(id)) != Some((fixed, chip, least)) {
        ctx.data_mut(|d| d.insert_temp(id, (fixed, chip, least)));
        ctx.request_repaint();
    }
}

/// The top bar (Medium, Expanded) is one row when, in the `left` points after the tabs and
/// the gear (as drawn this frame), the action's `slot` (if it is there) and the session
/// bar (`session`) fit, `gap` apart: its buttons as it measured them last frame, and its
/// account chip whole or at least [`CHIP_MIN_W`] of it (or its narrowest, when wider). Else they are a second row under
/// the tabs. Before the session bar was first measured: two rows (it measures itself
/// there, and the next frame lays the bar out again). Nothing measured depends on the
/// choice, so it never flickers.
pub fn one_row_top_bar(ctx: &egui::Context, left: f32, gap: f32, slot: bool, session: bool) -> bool {
    let mut need = 0.0;
    if slot {
        need += TOP_SLOT_W + gap;
    }
    if session {
        let Some((fixed, chip, least)) = ctx.data(|d| d.get_temp::<(f32, f32, f32)>(session_bar_id())) else { return false };
        need += chip.min(CHIP_MIN_W.max(least)) + gap + fixed;
    }
    need <= left
}

/// What a screen gets to lay itself out by.
#[derive(Clone, Debug)]
pub struct Room {
    pub size: Size,
    /// Where the screen's action goes in the top bar, when it goes there (see
    /// [`Size::action_on_top`]); `None`: in an action bar at the bottom.
    pub top_slot: Option<Rect>,
    /// What the running job does: the job strip's label.
    pub job: Option<String>,
}

impl Room {
    /// The room of a safe rect of size `safe`, with no top-bar slot and no job.
    pub fn of(safe: Vec2) -> Room {
        Room { size: Size::of(safe), top_slot: None, job: None }
    }
}

/// `add` in a column at most `max_w` wide, centred in the available width.
pub fn readable<R>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let w = room.width().min(max_w);
    // From the top (the height may be unbounded, in a scroll area).
    let rect = Rect::from_min_size(pos2(room.center().x - w / 2.0, room.top()), vec2(w, room.height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), add).inner
}

/// "Interface size" steps (see `settings::UI_SCALES`).
pub use crate::settings::UI_SCALES;
/// The narrowest a step may leave the screen, in points: a 412 dp phone keeps 125 %
/// (330 pt), not 150 % (275 pt); a 360 or 384 dp phone 110 % (327, 349 pt), not 125 %
/// (288 pt: the session bar's account chip is cut to a letter there).
pub const MIN_SCALED_WIDTH: f32 = 320.0;
/// The least height a step may leave the screen, in points: a phone in landscape keeps
/// its two-row top bar (~120 pt; Medium, short: the action is in it) and three touch rows
/// under it, not the ~190 pt in all 200 % left a 412 dp phone.
pub const MIN_SCALED_HEIGHT: f32 = 270.0;
/// What the phone's system bars are taken to cover of its shorter side in landscape, in
/// points: a status bar (24–40) and a bottom navigation (gestures ~16–24; three buttons
/// go to the side in landscape). A fixed allowance, not the insets read: those are missing
/// at start and stale for a moment after a turn, and the steps must not change then.
pub const PHONE_BARS: f32 = 56.0;

/// The size the desktop window opens at, in points: 1280×800 (Expanded), less where the
/// monitor (points at 100 %; `None` while unknown) is not that much larger, by
/// [`WINDOW_MARGIN`].
#[cfg(not(target_os = "android"))]
pub fn first_window_size(monitor: Option<Vec2>) -> Vec2 {
    let first = vec2(1280.0, 800.0);
    monitor.map_or(first, |m| first.min(m - WINDOW_MARGIN))
}

/// How much smaller than its monitor a desktop window is kept, in points: the height's
/// share covers a title bar (about 40) and a taskbar (about 48).
#[cfg(not(target_os = "android"))]
pub const WINDOW_MARGIN: Vec2 = vec2(48.0, 96.0);

/// The "Interface size" steps for a screen `size` points at 100 %: those that leave it at
/// least [`MIN_SCALED_WIDTH`] wide and [`MIN_SCALED_HEIGHT`] tall, and 100 % always.
pub fn ui_scales_for(size: Vec2) -> Vec<u16> {
    // Half a point of slack: a size read back through a zoom and egui's rounding (640 dp
    // at 150 % is 639.98) still counts.
    let fits = |side: f32, p: u16, least: f32| side * 100.0 / f32::from(p) >= least - 0.5;
    UI_SCALES.into_iter().filter(|&p| p == 100 || (fits(size.x, p, MIN_SCALED_WIDTH) && fits(size.y, p, MIN_SCALED_HEIGHT))).collect()
}

/// The "Interface size" steps offered now (see [`ui_scales_for`]): on the phone of its
/// shorter side (see [`phone_room`]), on the desktop of the monitor (see [`monitor_size`];
/// a narrow window keeps its size), all of them while no monitor size is known.
pub fn offered_scales(ctx: &egui::Context) -> Vec<u16> {
    let size = if crate::ui::widgets::android_like() { Some(phone_room(ctx)) } else { monitor_size(ctx) };
    match size {
        Some(s) => ui_scales_for(s),
        None => UI_SCALES.to_vec(),
    }
}

/// The phone's room for [`ui_scales_for`], in points at 100 %: its screen's shorter side
/// as the width (portrait's), and that side less [`PHONE_BARS`] as the height (landscape's).
/// So the steps are the same either way up and known from the first frame: turning the
/// phone, or the insets arriving, never changes the zoom. The screen is in points at the
/// zoom in use (egui rescales it on the pass that changes the zoom, and `zoom_factor`
/// changes only after that pass), so this doesn't move with the zoom.
fn phone_room(ctx: &egui::Context) -> Vec2 {
    let s = ctx.viewport_rect().size() * ctx.zoom_factor();
    let short = s.x.min(s.y);
    vec2(short, short - PHONE_BARS)
}

/// What [`note_monitor`] saw: the frame it last ran in, the zoom egui-winit gave that
/// frame's monitor size at, the zoom of its last pass, and the monitor's size in points
/// at 100 %.
#[derive(Clone, Copy)]
struct MonitorSeen {
    frame: u64,
    input_zoom: f32,
    last_zoom: f32,
    size: Option<Vec2>,
}

fn monitor_seen_id() -> egui::Id {
    egui::Id::new("layout-monitor-width")
}

/// Notes the monitor's width in points at 100 %; call at the start of every pass.
///
/// egui-winit gives the monitor's size once per frame, before its first pass, in points
/// at the zoom then: the last pass of the frame before's (a zoom set in a pass applies
/// only at the next pass, and egui rescales only the screen rect, never the monitor's
/// size). So the size is unzoomed with that zoom, not the zoom in use: on the pass after
/// a change (the next frame's first, or a second pass of the same frame after a
/// `request_discard`) the zoom in use is wrong by new/old, and a size picked from it
/// would change the zoom again, for ever. On the first pass ever nothing has changed the
/// zoom yet. A frame with no monitor size keeps the width noted before. Re-check on an
/// egui upgrade (the `lagging_monitor_step` test and `two_pass_frame` model it).
pub fn note_monitor(ctx: &egui::Context) {
    let (frame, zoom) = (ctx.cumulative_frame_nr(), ctx.zoom_factor());
    let seen: Option<MonitorSeen> = ctx.data(|d| d.get_temp(monitor_seen_id()));
    let input_zoom = match seen {
        Some(s) if s.frame == frame => s.input_zoom,
        Some(s) => s.last_zoom,
        None => zoom,
    };
    let given = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 0.0 && m.y > 0.0);
    let size = given.map(|m| m * input_zoom).or(seen.and_then(|s| s.size));
    ctx.data_mut(|d| d.insert_temp(monitor_seen_id(), MonitorSeen { frame, input_zoom, last_zoom: zoom, size }));
}

/// The monitor's size in points at 100 % (the system's scale only), as [`note_monitor`]
/// last noted it; `None` while no monitor size is known.
pub fn monitor_size(ctx: &egui::Context) -> Option<Vec2> {
    ctx.data(|d| d.get_temp::<MonitorSeen>(monitor_seen_id())).and_then(|s| s.size)
}

/// The width of [`monitor_size`].
pub fn monitor_width(ctx: &egui::Context) -> Option<f32> {
    monitor_size(ctx).map(|s| s.x)
}

/// The step used for the pick `pct` where `offered` are offered: the largest offered
/// step not above it (100 % at least). The pick itself is kept.
pub fn fit_scale(pct: u16, offered: &[u16]) -> u16 {
    offered.iter().copied().filter(|&s| s <= pct).max().unwrap_or(100)
}

/// From this monitor width in points at the system's scale (or, with no monitor size, the
/// window's at start), the size never picked is 125 % (decided once: resizing never
/// changes it).
pub const WIDE_SCALE_FROM: f32 = 2200.0;

/// The interface size for a screen `width` points wide at the system's scale, until one
/// is picked: 125 % on a wide desktop (elements read as tiny there at 100 %), else 100 %.
pub fn auto_scale(width: f32) -> u16 {
    if width >= WIDE_SCALE_FROM {
        125
    } else {
        100
    }
}

/// The next interface size of `offered` up (`up`) or down from `pct` (a step, or
/// between steps), staying at the ends.
pub fn step_scale(pct: u16, up: bool, offered: &[u16]) -> u16 {
    let (lo, hi) = (offered.first().copied().unwrap_or(100), offered.last().copied().unwrap_or(100));
    if up {
        offered.iter().copied().find(|&s| s > pct).unwrap_or(hi)
    } else {
        offered.iter().rev().copied().find(|&s| s < pct).unwrap_or(lo)
    }
}

/// `add` in a column at most `max_w` wide at the left of the available width: a detail
/// pane beside a list keeps its content (and its header's buttons) next to the list,
/// and the room past it stays plain background.
pub fn left_column<R>(ui: &mut Ui, max_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_rect_before_wrap();
    let rect = Rect::from_min_size(room.min, vec2(room.width().min(max_w), room.height()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), add).inner
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(w: f32) -> SizeClass {
        Size::of(vec2(w, 800.0)).class
    }

    #[test]
    fn classes_at_the_edges() {
        assert_eq!(class(599.0), SizeClass::Compact);
        assert_eq!(class(600.0), SizeClass::Medium);
        assert_eq!(class(1023.0), SizeClass::Medium);
        assert_eq!(class(1024.0), SizeClass::Expanded);
        assert!(Size::of(vec2(915.0, 479.0)).short);
        assert!(!Size::of(vec2(915.0, 480.0)).short);
        let s = Size::of(vec2(700.0, 500.0));
        assert_eq!(s.width, 700.0);
        assert!(!s.compact() && !s.expanded());
        assert!(Size::of(vec2(599.0, 800.0)).compact());
        assert!(Size::of(vec2(1024.0, 800.0)).expanded());
    }

    #[test]
    fn swaps_pane_from_840() {
        assert!(!Size::of(vec2(839.0, 800.0)).swaps_pane());
        assert!(Size::of(vec2(840.0, 800.0)).swaps_pane());
        // Never on Compact, whatever the width says.
        let narrow = Size { class: SizeClass::Compact, short: false, width: 900.0 };
        assert!(!narrow.swaps_pane());
    }

    #[test]
    fn bank_side_beside_from_720() {
        assert!(!Size::of(vec2(600.0, 800.0)).bank_side_beside());
        assert!(!Size::of(vec2(719.0, 800.0)).bank_side_beside());
        assert!(Size::of(vec2(720.0, 800.0)).bank_side_beside());
        let narrow = Size { class: SizeClass::Compact, short: false, width: 900.0 };
        assert!(!narrow.bank_side_beside());
    }

    #[test]
    fn action_on_top_only_when_short_and_wide_enough() {
        assert!(Size::of(vec2(915.0, 412.0)).action_on_top());
        assert!(!Size::of(vec2(412.0, 915.0)).action_on_top());
        assert!(!Size::of(vec2(500.0, 400.0)).action_on_top());
    }

    #[test]
    fn one_row_top_bar_fits_what_was_measured() {
        let ctx = egui::Context::default();
        let gap = 8.0;
        // Unmeasured: two rows, unless there is no session bar to place.
        assert!(!one_row_top_bar(&ctx, 2000.0, gap, false, true));
        assert!(one_row_top_bar(&ctx, 0.0, gap, false, false));
        assert!(one_row_top_bar(&ctx, TOP_SLOT_W + gap, gap, true, false));
        assert!(!one_row_top_bar(&ctx, TOP_SLOT_W + gap - 1.0, gap, true, false));
        // A short account name needs only its own width.
        note_session_bar(&ctx, 200.0, 50.0, 50.0);
        assert!(one_row_top_bar(&ctx, 50.0 + gap + 200.0, gap, false, true));
        assert!(!one_row_top_bar(&ctx, 50.0 + gap + 199.0, gap, false, true));
        note_session_bar(&ctx, 200.0, 300.0, 60.0);
        let bar = CHIP_MIN_W + gap + 200.0;
        assert!(one_row_top_bar(&ctx, bar, gap, false, true));
        assert!(!one_row_top_bar(&ctx, bar - 1.0, gap, false, true));
        assert!(one_row_top_bar(&ctx, bar + TOP_SLOT_W + gap, gap, true, true));
        assert!(!one_row_top_bar(&ctx, bar + TOP_SLOT_W + gap - 1.0, gap, true, true));
        // A chip whose narrowest is wider (a copy's line 2) keeps that.
        note_session_bar(&ctx, 200.0, 300.0, 170.0);
        assert!(one_row_top_bar(&ctx, 170.0 + gap + 200.0, gap, false, true));
        assert!(!one_row_top_bar(&ctx, 170.0 + gap + 199.0, gap, false, true));
    }

    #[test]
    fn readable_is_a_centred_capped_column() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 600.0))), ..Default::default() };
        let mut got = None;
        let _ = ctx.run_ui(input, |ui| {
            let outer = ui.available_rect_before_wrap();
            let inner = readable(ui, READABLE_W, |ui| ui.available_rect_before_wrap());
            let narrow = readable(ui, 2000.0, |ui| ui.available_width());
            got = Some((outer, inner, narrow));
        });
        let (outer, inner, narrow) = got.unwrap();
        assert_eq!(inner.width(), READABLE_W);
        assert!((inner.center().x - outer.center().x).abs() < 0.5, "centred: {inner:?} in {outer:?}");
        assert_eq!(narrow, outer.width(), "never wider than the room");
    }

    #[test]
    fn interface_size_steps_and_default() {
        assert_eq!(auto_scale(2199.0), 100);
        assert_eq!(auto_scale(2200.0), 125);
        assert_eq!(auto_scale(3440.0), 125);
        let all = UI_SCALES;
        assert_eq!(all[..], [100, 110, 125, 150, 200]);
        assert_eq!(step_scale(100, true, &all), 110);
        assert_eq!(step_scale(110, true, &all), 125);
        assert_eq!(step_scale(150, true, &all), 200);
        assert_eq!(step_scale(200, true, &all), 200, "stays at the top");
        assert_eq!(step_scale(100, false, &all), 100, "stays at the bottom");
        assert_eq!(step_scale(125, false, &all), 110);
        assert_eq!(step_scale(150, false, &all), 125);
        assert_eq!(step_scale(115, true, &all), 125, "between steps: the next one");
        assert_eq!(step_scale(115, false, &all), 110);
        assert_eq!(step_scale(125, true, &[100, 125]), 125, "stays at the top offered");
        assert_eq!(step_scale(150, false, &[100, 125]), 125);
    }

    #[test]
    #[cfg(not(target_os = "android"))]
    fn first_window_size_fits_the_monitor() {
        assert_eq!(first_window_size(None), vec2(1280.0, 800.0));
        assert_eq!(first_window_size(Some(vec2(1920.0, 1080.0))), vec2(1280.0, 800.0));
        assert_eq!(first_window_size(Some(vec2(1366.0, 768.0))), vec2(1280.0, 672.0));
        assert_eq!(first_window_size(Some(vec2(1024.0, 768.0))), vec2(976.0, 672.0));
    }

    /// `w` points wide and tall enough for every step.
    fn wide(w: f32) -> Vec<u16> {
        ui_scales_for(vec2(w, 2000.0))
    }

    /// The steps that leave at least 320 pt wide: a 360 or 384 dp phone 100/110, a 412 dp
    /// phone 100/110/125, a 600 pt tablet up to 150, 800 pt and wider all five; 100 %
    /// always.
    #[test]
    fn interface_size_steps_fit_the_width() {
        assert_eq!(wide(360.0), [100, 110]);
        assert_eq!(wide(384.0), [100, 110]);
        assert_eq!(wide(412.0), [100, 110, 125]);
        assert_eq!(wide(600.0), [100, 110, 125, 150]);
        assert_eq!(wide(800.0), UI_SCALES);
        assert_eq!(wide(1280.0), UI_SCALES);
        assert_eq!(wide(640.0), UI_SCALES, "exactly 320 at 200 %");
        assert_eq!(wide(639.98), UI_SCALES, "320 to rounding (a 640 dp screen read back at 150 %)");
        assert_eq!(wide(638.0), [100, 110, 125, 150], "under 320");
        assert_eq!(wide(351.0), [100], "under 320 at 110 %");
        assert_eq!(wide(200.0), [100], "100 % always");
        assert_eq!(fit_scale(150, &[100, 125]), 125, "the largest offered step under the pick");
        assert_eq!(fit_scale(125, &[100, 125]), 125);
        assert_eq!(fit_scale(200, &UI_SCALES), 200);
        assert_eq!(fit_scale(200, &[100]), 100);
    }

    /// The steps that also leave at least 270 pt tall: a 412 dp phone in landscape (its
    /// insets off, 364 pt) up to 125 %, not the 150 % or 200 % its width allows; with no
    /// insets (412 pt) 150 %. 100 % always.
    #[test]
    fn interface_size_steps_fit_the_height() {
        assert_eq!(ui_scales_for(vec2(867.0, 364.0)), [100, 110, 125]);
        assert_eq!(ui_scales_for(vec2(915.0, 412.0)), [100, 110, 125, 150]);
        assert_eq!(ui_scales_for(vec2(1920.0, 540.0)), UI_SCALES, "exactly 270 at 200 %");
        assert_eq!(ui_scales_for(vec2(1920.0, 500.0)), [100, 110, 125, 150]);
        assert_eq!(ui_scales_for(vec2(1920.0, 200.0)), [100], "100 % always");
    }

    /// On the phone the steps follow the screen's shorter side only (points at 100 %,
    /// whatever the zoom), not its orientation or system bars: a 412 dp phone 100/110/125
    /// either way up, a 360 dp one 100/110, a 600 dp tablet up to 150.
    #[test]
    fn phone_steps_follow_the_shorter_side() {
        let _phone = crate::ui::widgets::phone_touch_for_test();
        let ctx = egui::Context::default();
        let offered = |size: Vec2| {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size / ctx.zoom_factor())), ..Default::default() };
            let mut got = Vec::new();
            let _ = ctx.run_ui(input, |ui| got = offered_scales(ui.ctx()));
            got
        };
        assert_eq!(offered(vec2(412.0, 915.0)), [100, 110, 125]);
        assert_eq!(offered(vec2(915.0, 412.0)), [100, 110, 125], "landscape: the same");
        assert_eq!(offered(vec2(360.0, 800.0)), [100, 110]);
        assert_eq!(offered(vec2(800.0, 360.0)), [100, 110]);
        assert_eq!(offered(vec2(600.0, 960.0)), [100, 110, 125, 150]);
        ctx.set_zoom_factor(1.25);
        let _ = ctx.run_ui(egui::RawInput::default(), |_| {});
        assert_eq!(offered(vec2(915.0, 412.0)), [100, 110, 125], "at 125 % too");
    }

    /// Runs one frame of a minimal app that wants `pick` % and gets the steps the noted
    /// monitor offers, with the monitor `w` points wide at 100 % given as egui-winit gives
    /// it: in points at the zoom before the frame (read once, before its first pass). The
    /// first pass asks for a second (`request_discard`); the zoom is set on the last pass,
    /// so the next frame's first pass applies it. True if the frame changed the zoom.
    fn two_pass_frame(ctx: &egui::Context, w: Option<f32>, pick: u16) -> bool {
        let z = ctx.zoom_factor();
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().monitor_size = w.map(|w| vec2(w / z, 1080.0 / z));
        let mut changed = false;
        let _ = ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            note_monitor(&ctx);
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("test: a second pass");
                return;
            }
            let want = f32::from(fit_scale(pick, &offered_scales(&ctx))) / 100.0;
            if want != ctx.zoom_factor() {
                ctx.set_zoom_factor(want);
                changed = true;
            }
        });
        changed
    }

    /// Frames of two passes with the zoom changing between frames: 200 % on a 540 pt
    /// monitor settles at 150 % and stays.
    #[test]
    fn noted_monitor_settles_with_two_pass_frames() {
        let ctx = egui::Context::default();
        let changes: Vec<bool> = (0..12).map(|_| two_pass_frame(&ctx, Some(540.0), 200)).collect();
        assert_eq!(ctx.zoom_factor(), 1.5, "{changes:?}");
        assert!(changes[3..].iter().all(|c| !c), "settled: {changes:?}");
        assert_eq!(monitor_width(&ctx), Some(540.0));
    }

    /// A frame with no monitor size keeps the width noted before.
    #[test]
    fn noted_monitor_survives_a_frame_without_one() {
        let ctx = egui::Context::default();
        for _ in 0..3 {
            two_pass_frame(&ctx, Some(540.0), 200);
        }
        assert_eq!(ctx.zoom_factor(), 1.5);
        assert!(!two_pass_frame(&ctx, None, 200), "no monitor size: no change");
        assert_eq!(monitor_width(&ctx), Some(540.0));
        assert_eq!(ctx.zoom_factor(), 1.5);
    }

    #[test]
    fn left_column_is_a_capped_column_at_the_left() {
        let ctx = egui::Context::default();
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(1000.0, 600.0))), ..Default::default() };
        let mut got = None;
        let _ = ctx.run_ui(input, |ui| {
            let outer = ui.available_rect_before_wrap();
            let inner = left_column(ui, READABLE_W, |ui| ui.available_rect_before_wrap());
            let narrow = left_column(ui, 2000.0, |ui| ui.available_width());
            got = Some((outer, inner, narrow));
        });
        let (outer, inner, narrow) = got.unwrap();
        assert_eq!(inner.width(), READABLE_W);
        assert_eq!(inner.left(), outer.left(), "at the left: {inner:?} in {outer:?}");
        assert_eq!(narrow, outer.width(), "never wider than the room");
    }
}
