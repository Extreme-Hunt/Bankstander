use super::*;
use std::cell::{Cell, RefCell};

use eframe::egui::{pos2, vec2, Event, PointerButton, Pos2, RawInput, Shape, TouchDeviceId, TouchId, TouchPhase};

use crate::settings::DragHold;
use crate::ui::theme::game_style;

/// A headless egui with the theme applied and a clock.
struct Harness {
    ctx: egui::Context,
    t: f64,
    size: egui::Vec2,
    /// The shapes of the last frame.
    shapes: Vec<egui::epaint::ClippedShape>,
    /// How soon the last frame asked to be repainted.
    repaint_in: std::time::Duration,
}

impl Harness {
    fn new() -> Harness {
        Harness::sized(vec2(400.0, 800.0))
    }

    fn sized(size: egui::Vec2) -> Harness {
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), crate::ui::theme::FontChoice::RuneScape);
        Harness { ctx, t: 0.0, size, shapes: Vec::new(), repaint_in: std::time::Duration::MAX }
    }

    fn run(&mut self, events: Vec<Event>, dt: f64, mut f: impl FnMut(&mut Ui)) {
        self.t += dt;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.t),
            events,
            ..Default::default()
        };
        let out = self.ctx.run_ui(raw, |ui| f(ui));
        self.repaint_in = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(std::time::Duration::MAX);
        self.shapes = out.shapes;
    }

    /// The texts of the last frame that reach past the screen's left or right edge.
    fn texts_off_screen(&self) -> Vec<String> {
        let mut out = Vec::new();
        for cs in &self.shapes {
            if let Shape::Text(t) = &cs.shape {
                let r = t.visual_bounding_rect();
                if r.left() < -0.5 || r.right() > self.size.x + 0.5 {
                    out.push(format!("{:?} at x {:.0}..{:.0}", t.galley.text(), r.left(), r.right()));
                }
            }
        }
        out
    }

    fn rect(&self, id: egui::Id) -> Rect {
        self.ctx.read_response(id).unwrap_or_else(|| panic!("no widget {id:?}")).rect
    }

    /// Moves to `pos` and clicks `button` there, a frame per step; `f` draws each frame.
    fn click(&mut self, pos: Pos2, button: PointerButton, mut f: impl FnMut(&mut Ui)) {
        let b = |pressed| Event::PointerButton { pos, button, pressed, modifiers: Default::default() };
        self.run(vec![Event::PointerMoved(pos)], 0.05, &mut f);
        self.run(vec![b(true)], 0.05, &mut f);
        self.run(vec![b(false)], 0.05, &mut f);
    }
}

/// Text in the game's face that fits stays whole; too long, it is cut to the width
/// with an ellipsis in the sans, in the colour of the text it follows.
#[test]
fn one_row_cuts_with_a_sans_ellipsis() {
    let mut h = Harness::new();
    h.run(vec![], 0.1, |ui| {
        let game = game_style().resolve(ui.style());
        let body = egui::TextStyle::Body.resolve(ui.style()).family;
        let mut job = LayoutJob::default();
        job.append("Deposit-All", 0.0, TextFormat::simple(game.clone(), theme::GOLD_INK));
        job.append(" \u{b7} Deposit-5 \u{b7} Deposit-10", 0.0, TextFormat::simple(game, theme::MUTED));
        let (whole, cut) = one_row(ui, job.clone(), 1000.0);
        assert!(!cut && whole.text() == job.text, "{:?}", whole.text());
        let (g, cut) = one_row(ui, job.clone(), 120.0);
        assert!(cut && g.size().x <= 120.0 + 0.5, "{:?} is {} wide", g.text(), g.size().x);
        assert!(g.text().ends_with(" \u{2026}") || g.text().ends_with('\u{2026}'), "{:?}", g.text());
        let last = g.job.sections.last().unwrap();
        assert_eq!(last.format.font_id.family, body, "the mark in the sans");
        assert_eq!(last.format.color, theme::MUTED, "in the colour of the text before it");
        assert!(job.text.starts_with(g.text().trim_end_matches('\u{2026}')), "{:?}", g.text());
    });
}

fn tabs_test(draw: fn(&mut Ui, &mut u8, &[(u8, &str)]) -> bool) {
    let opts = [(1u8, "One"), (2, "Two"), (3, "Three")];
    let mut h = Harness::new();
    let value = Cell::new(1u8);
    let changes = RefCell::new(Vec::new());
    let base = Cell::new(egui::Id::NULL);
    let frame = |ui: &mut Ui| {
        base.set(ui.next_auto_id());
        let mut v = value.get();
        changes.borrow_mut().push(draw(ui, &mut v, &opts));
        value.set(v);
    };
    h.run(vec![], 0.1, frame);
    let first = h.rect(segment_id(base.get(), 0)).center();
    let second = h.rect(segment_id(base.get(), 1)).center();
    changes.borrow_mut().clear();
    h.click(second, PointerButton::Primary, frame);
    assert_eq!(*changes.borrow(), [false, false, true]);
    assert_eq!(value.get(), 2);
    changes.borrow_mut().clear();
    h.click(second, PointerButton::Primary, frame);
    assert_eq!(*changes.borrow(), [false, false, false], "clicking the active one changes nothing");
    h.click(first, PointerButton::Primary, frame);
    assert_eq!(value.get(), 1);
}

#[test]
fn segmented_click_changes_value() {
    tabs_test(segmented);
}

#[test]
fn underline_tabs_click_changes_value() {
    tabs_test(|ui, v, o| underline_tabs_named(ui, v, o, |l| l.to_owned()));
}

fn entries() -> Vec<MenuEntry> {
    vec![
        MenuEntry::new("Remove", Some("Rune pouch")),
        MenuEntry::new("Examine", Some("Rune pouch")),
    ]
}

/// Draws a button with a Choose Option menu; records its id and what was picked.
fn menu_frame<'a>(id: &'a mut egui::Id, picked: &'a mut Vec<Option<usize>>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.add_space(40.0);
        let r = ui.button("Rune pouch");
        *id = r.id;
        picked.push(choose_option(&r, entries));
    }
}

fn is_open(h: &Harness, id: egui::Id) -> bool {
    egui::Popup::is_id_open(&h.ctx, id.with("popup"))
}

#[test]
fn choose_option_secondary_click_opens_and_picks() {
    let mut h = Harness::new();
    let (mut id, mut picked) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    let button = h.rect(id).center();
    h.click(button, PointerButton::Secondary, menu_frame(&mut id, &mut picked));
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    assert!(is_open(&h, id), "secondary click opens the menu");
    let popup = id.with("popup");
    for i in 0..3 {
        assert!(h.ctx.read_response(menu_row_id(popup, i)).is_some(), "row {i} (2 entries + Cancel)");
    }
    let row1 = h.rect(menu_row_id(popup, 1)).center();
    picked.clear();
    h.click(row1, PointerButton::Primary, menu_frame(&mut id, &mut picked));
    assert_eq!(picked, [None, None, Some(1)]);
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    assert!(!is_open(&h, id), "picking closes the menu");

    h.click(button, PointerButton::Secondary, menu_frame(&mut id, &mut picked));
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    assert!(is_open(&h, id));
    let cancel = h.rect(menu_row_id(popup, 2)).center();
    picked.clear();
    h.click(cancel, PointerButton::Primary, menu_frame(&mut id, &mut picked));
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    assert!(picked.iter().all(Option::is_none), "Cancel picks nothing: {picked:?}");
    assert!(!is_open(&h, id), "Cancel closes the menu");
}

#[test]
fn choose_option_long_press_opens_on_touch() {
    let mut h = Harness::new();
    let (mut id, mut picked) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    let pos = h.rect(id).center();
    let touch = |phase| Event::Touch {
        device_id: TouchDeviceId(1),
        id: TouchId(1),
        phase,
        pos,
        force: None,
    };
    let press = Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() };
    h.run(vec![touch(TouchPhase::Start), Event::PointerMoved(pos), press], 0.05, menu_frame(&mut id, &mut picked));
    for _ in 0..6 {
        h.run(vec![], 0.1, menu_frame(&mut id, &mut picked));
    }
    assert!(is_open(&h, id), "held 600 ms without moving opens the menu");
    assert!(picked.iter().all(Option::is_none));
}

/// What the two-button frame saw on one pass.
#[derive(Default, Clone, Copy, Debug, PartialEq)]
struct Seen {
    tapped: bool,
    other_clicked: bool,
}

/// A button with a Choose Option menu above a plain "Other" button.
fn pair_frame<'a>(ids: &'a mut (egui::Id, egui::Id), seen: &'a mut Vec<Seen>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.add_space(40.0);
        let r = ui.button("Rune pouch");
        choose_option(&r, entries);
        let tapped = tapped(&r);
        ui.add_space(200.0);
        let o = ui.button("Other");
        *ids = (r.id, o.id);
        seen.push(Seen { tapped, other_clicked: o.clicked() });
    }
}

fn touch_at(pos: Pos2, phase: TouchPhase) -> Event {
    Event::Touch { device_id: TouchDeviceId(1), id: TouchId(1), phase, pos, force: None }
}

fn button_at(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

/// Touches `pos`, holds it for `secs` (frames of 0.1 s) and lets go.
fn touch_hold(h: &mut Harness, pos: Pos2, secs: f64, mut f: impl FnMut(&mut Ui)) {
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, &mut f);
    for _ in 0..(secs / 0.1).round() as usize {
        h.run(vec![], 0.1, &mut f);
    }
    h.run(vec![touch_at(pos, TouchPhase::End), button_at(pos, false), Event::PointerGone], 0.05, &mut f);
    h.run(vec![], 0.1, &mut f);
}

/// A menu as a draggable runs it: [`choose_option_on_release`] or [`choose_option`].
type MenuFn = fn(&Response, fn() -> Vec<MenuEntry>) -> Option<usize>;

fn on_release(r: &Response, e: fn() -> Vec<MenuEntry>) -> Option<usize> {
    choose_option_on_release(r, e)
}

fn while_held(r: &Response, e: fn() -> Vec<MenuEntry>) -> Option<usize> {
    choose_option(r, e)
}

/// What the draggable square saw on one pass.
#[derive(Debug, Clone, Copy, PartialEq)]
struct DragSeen {
    gesture: DragGesture,
    tapped: bool,
    picked: Option<usize>,
    /// Its menu was open after the pass.
    open: bool,
}

/// A draggable square on a touch phone, with its menu run by `menu`; records its id
/// and what each frame saw.
fn menu_drag_frame<'a>(menu: MenuFn, id: &'a mut egui::Id, seen: &'a mut Vec<DragSeen>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.ctx().set_os(egui::os::OperatingSystem::Android);
        ui.add_space(40.0);
        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
        *id = r.id;
        let picked = menu(&r, entries);
        let gesture = drag_gesture_held(ui, &r, test_hold(ui.ctx()));
        let tapped = tapped(&r);
        seen.push(DragSeen { gesture, tapped, picked, open: menu_open(&r) });
    }
}

/// A draggable square on a touch phone whose menu opens on release; records its id
/// and each frame's gesture.
fn drag_frame<'a>(id: &'a mut egui::Id, seen: &'a mut Vec<DragGesture>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.ctx().set_os(egui::os::OperatingSystem::Android);
        ui.add_space(40.0);
        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
        *id = r.id;
        choose_option_on_release(&r, entries);
        seen.push(drag_gesture_held(ui, &r, test_hold(ui.ctx())));
    }
}

/// Touches the square, holds it still for `hold` s (frames of 0.05 s), then moves
/// it down by each of `moves` (a frame each) and lets go where it is; returns what
/// was seen from the touch on.
fn touch_sequence(menu: MenuFn, hold: f64, moves: &[f32]) -> Vec<DragSeen> {
    touch_sequence_with(DragHold::default(), menu, hold, moves)
}

/// Makes `hold` the hold the test squares of `h`'s context drag with.
fn set_hold(h: &Harness, hold: DragHold) {
    h.ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-hold"), hold));
}

/// The hold [`set_hold`] gave (Short unless set).
fn test_hold(ctx: &egui::Context) -> DragHold {
    ctx.data(|d| d.get_temp(egui::Id::new("test-hold"))).unwrap_or_default()
}

/// [`touch_sequence`] with "Hold before dragging" set to `setting`.
fn touch_sequence_with(setting: DragHold, menu: MenuFn, hold: f64, moves: &[f32]) -> Vec<DragSeen> {
    let mut h = Harness::new();
    set_hold(&h, setting);
    let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, menu_drag_frame(menu, &mut id, &mut seen));
    let pos = h.rect(id).center();
    seen.clear();
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
    for _ in 0..(hold / 0.05).round() as usize {
        h.run(vec![], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
    }
    let mut end = pos;
    for &dy in moves {
        end = pos + vec2(0.0, dy);
        h.run(vec![touch_at(end, TouchPhase::Move), Event::PointerMoved(end)], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
    }
    h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, menu_drag_frame(menu, &mut id, &mut seen));
    h.run(vec![], 0.1, menu_drag_frame(menu, &mut id, &mut seen));
    seen
}

/// Touches the square, holds it still for `hold` s (frames of 0.05 s), then moves
/// 30 points over two frames; returns the gestures seen from the touch on.
fn touch_drag_gestures(hold: f64) -> Vec<DragGesture> {
    touch_drag_gestures_with(DragHold::default(), hold)
}

/// [`touch_drag_gestures`] with "Hold before dragging" set to `setting`.
fn touch_drag_gestures_with(setting: DragHold, hold: f64) -> Vec<DragGesture> {
    let mut h = Harness::new();
    set_hold(&h, setting);
    let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, drag_frame(&mut id, &mut seen));
    let pos = h.rect(id).center();
    seen.clear();
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, drag_frame(&mut id, &mut seen));
    for _ in 0..(hold / 0.05).round() as usize {
        h.run(vec![], 0.05, drag_frame(&mut id, &mut seen));
    }
    for dy in [15.0, 30.0] {
        let p = pos + vec2(0.0, dy);
        h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, drag_frame(&mut id, &mut seen));
    }
    let end = pos + vec2(0.0, 30.0);
    h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, drag_frame(&mut id, &mut seen));
    seen
}

#[test]
fn touch_drag_arms_after_a_250_ms_hold() {
    use DragGesture::*;
    let seen = touch_drag_gestures(0.3);
    // seen[k]: held k × 0.05 s, then two moves and the release.
    assert_eq!(seen[..5], [None; 5], "not armed before 0.25 s: {seen:?}");
    assert_eq!(seen[6..], [Armed, Started, Dragging, Released], "{seen:?}");
}

/// A draggable with no menu (a handle), on a touch phone.
fn handle_frame<'a>(id: &'a mut egui::Id, seen: &'a mut Vec<DragGesture>) -> impl FnMut(&mut Ui) + 'a {
    move |ui: &mut Ui| {
        ui.ctx().set_os(egui::os::OperatingSystem::Android);
        ui.add_space(40.0);
        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
        *id = r.id;
        seen.push(drag_gesture_held(ui, &r, test_hold(ui.ctx())));
    }
}

#[test]
fn an_armed_handle_stops_asking_for_repaints_after_the_menu_time() {
    let mut h = Harness::new();
    let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, handle_frame(&mut id, &mut seen));
    let pos = h.rect(id).center();
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, handle_frame(&mut id, &mut seen));
    for _ in 0..6 {
        h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
    }
    assert_eq!(seen.last(), Some(&DragGesture::Armed), "{seen:?}");
    assert!(h.repaint_in < std::time::Duration::from_millis(300), "still waiting for the menu time: {:?}", h.repaint_in);
    for _ in 0..8 {
        h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
    }
    assert_eq!(seen.last(), Some(&DragGesture::Armed), "{seen:?}");
    // egui's own click timer may ask for a later repaint; ours was an immediate one.
    assert!(h.repaint_in >= std::time::Duration::from_millis(30), "a resting finger on a handle asks for no repaints of its own: {:?}", h.repaint_in);
}

#[test]
fn a_secondary_press_never_arms() {
    let mut h = Harness::new();
    let (mut id, mut seen) = (egui::Id::NULL, Vec::new());
    h.run(vec![], 0.1, handle_frame(&mut id, &mut seen));
    let pos = h.rect(id).center();
    let secondary = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Default::default() };
    seen.clear();
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), secondary(true)], 0.05, handle_frame(&mut id, &mut seen));
    for _ in 0..8 {
        h.run(vec![], 0.05, handle_frame(&mut id, &mut seen));
    }
    assert!(seen.iter().all(|g| *g == DragGesture::None), "{seen:?}");
}

/// "Hold before dragging: Off": a move past the slop drags at once; a quick tap is
/// still a tap, and a still hold still opens the menu on its release.
#[test]
fn hold_off_drags_at_once_and_keeps_taps_and_menus() {
    use DragGesture::*;
    let seen = touch_drag_gestures_with(DragHold::OFF, 0.0);
    assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
    let seen = touch_sequence_with(DragHold::OFF, on_release, 0.05, &[]);
    assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "a tap: {seen:?}");
    assert!(seen.iter().all(|s| !s.open && s.gesture != Started), "{seen:?}");
    let seen = touch_sequence_with(DragHold::OFF, on_release, 0.6, &[]);
    assert!(seen.last().unwrap().open, "the menu on the release: {seen:?}");
    assert!(seen.iter().all(|s| !s.tapped && s.gesture != Started), "{seen:?}");
}

/// "Long": armed after 0.5 s, not at 0.25 s.
#[test]
fn hold_long_arms_after_500_ms() {
    use DragGesture::*;
    let seen = touch_drag_gestures_with(DragHold::from_ms(500).unwrap(), 0.3);
    assert!(seen.iter().all(|g| *g == None), "not armed at 0.3 s: {seen:?}");
    let seen = touch_drag_gestures_with(DragHold::from_ms(500).unwrap(), 0.55);
    assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
    assert_eq!(DragHold::default().ms(), 250);
    assert_eq!([DragHold::OFF.secs(), DragHold::default().secs(), DragHold::from_ms(500).unwrap().secs()], [0.0, 0.25, 0.5]);
    assert_eq!(DragHold::from_ms(1000).map(DragHold::ms), Some(1000));
    assert!(DragHold::from_ms(1001).is_none(), "0 to 1000 ms");
}

/// At 0 on a touch screen, swipes on items drag them: the scroll bar shows at rest,
/// slim at the edge, takes no width from the items, and dragging it scrolls.
#[test]
fn hold_zero_scroll_bar_shows_and_scrolls_on_touch() {
    let mut h = Harness::new();
    let offset = Cell::new(0.0);
    let items = RefCell::new(Vec::new());
    let frame = |ui: &mut Ui| {
        ui.ctx().set_os(egui::os::OperatingSystem::Android);
        items.borrow_mut().clear();
        let out = hold_bars(ui, test_hold(ui.ctx()), |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for _ in 0..40 {
                    let (_, r) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), drag_sense(ui, Sense::click_and_drag()));
                    drag_gesture_held(ui, &r, test_hold(ui.ctx()));
                    items.borrow_mut().push(r.rect);
                }
            })
        });
        offset.set(out.state.offset.y);
    };
    h.run(vec![], 0.1, frame);
    let at_250 = items.borrow().clone();
    assert_eq!(bars_shown_for_test(&h.ctx), 0, "egui's own bar at 250");
    set_hold(&h, DragHold::OFF);
    h.run(vec![], 0.1, frame);
    h.run(vec![], 0.1, frame);
    assert_eq!(*items.borrow(), at_250, "the same width at 0");
    assert_eq!(bars_shown_for_test(&h.ctx), 1);
    let style = zero_hold_scroll_style();
    assert!(style.floating && style.floating_allocated_width == 0.0, "takes no width: {style:?}");
    assert!((4.0..=6.0).contains(&style.floating_width) && style.dormant_handle_opacity > 0.0, "slim, shown at rest: {style:?}");
    assert_eq!(h.ctx.global_style().spacing.scroll, egui::style::ScrollStyle::default(), "only that scroll area's style");
    // Down the bar at the very edge.
    let from = pos2(h.size.x - 2.0, 30.0);
    h.run(vec![touch_at(from, TouchPhase::Start), Event::PointerMoved(from), button_at(from, true)], 0.05, frame);
    for dy in [20.0, 60.0, 120.0] {
        let p = from + vec2(0.0, dy);
        h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, frame);
    }
    let end = from + vec2(0.0, 120.0);
    h.run(vec![touch_at(end, TouchPhase::End), button_at(end, false), Event::PointerGone], 0.05, frame);
    h.run(vec![], 0.1, frame);
    assert!(offset.get() > 100.0, "the bar scrolled: {}", offset.get());
}

#[test]
fn touch_moved_before_250_ms_is_no_drag() {
    let seen = touch_drag_gestures(0.1);
    assert!(seen.iter().all(|g| *g == DragGesture::None), "{seen:?}");
}

/// A draggable whose menu opens while held: the menu at 0.5 s disarms the hold.
#[test]
fn while_held_menu_disarms_at_500_ms() {
    let seen = touch_sequence(while_held, 0.6, &[15.0, 30.0]);
    assert!(seen.iter().all(|s| s.gesture != DragGesture::Started), "{seen:?}");
    assert!(seen.iter().any(|s| s.open), "the menu opened while held: {seen:?}");
}

/// Held still for 0.6 s and let go: the menu opens on the release, not before; the
/// release is no tap and picks nothing.
#[test]
fn release_menu_opens_on_a_still_release_after_500_ms() {
    let seen = touch_sequence(on_release, 0.6, &[]);
    let (held, after) = seen.split_at(seen.len() - 2);
    assert!(held.iter().all(|s| !s.open), "not open while held: {seen:?}");
    assert!(after.iter().all(|s| s.open), "open after the release: {seen:?}");
    assert!(seen.iter().all(|s| !s.tapped && s.picked.is_none()), "{seen:?}");
    assert_eq!(held.last().map(|s| s.gesture), Some(DragGesture::Armed), "still armed at the release: {seen:?}");
}

/// Held for 0.6 s, then moved: it drags, and the menu never opens.
#[test]
fn release_menu_hold_then_move_drags() {
    use DragGesture::*;
    let seen = touch_drag_gestures(0.6);
    assert!(seen.ends_with(&[Started, Dragging, Released]), "{seen:?}");
    let seen = touch_sequence(on_release, 0.6, &[15.0, 30.0]);
    assert!(seen.iter().all(|s| !s.open && !s.tapped), "{seen:?}");
    assert_eq!(seen.iter().filter(|s| s.gesture == Started).count(), 1, "{seen:?}");
}

/// Past egui's own long-touch time (0.8 s) a held, armed square still drags.
#[test]
fn release_menu_hold_past_egui_long_touch_then_move_drags() {
    let seen = touch_sequence(on_release, 1.0, &[15.0, 30.0]);
    assert!(seen.iter().all(|s| !s.open), "{seen:?}");
    let g: Vec<_> = seen.iter().map(|s| s.gesture).collect();
    assert!(g.contains(&DragGesture::Started) && g.contains(&DragGesture::Released), "{g:?}");
    // And let go still after 1 s: the menu.
    let seen = touch_sequence(on_release, 1.0, &[]);
    assert!(seen.last().unwrap().open, "{seen:?}");
}

/// Let go after 0.3 s: a tap, and no menu.
#[test]
fn release_menu_short_hold_is_a_tap() {
    let seen = touch_sequence(on_release, 0.3, &[]);
    assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
    assert!(seen.iter().all(|s| !s.open), "{seen:?}");
}

/// The touch slop is egui's click distance.
fn slop() -> f32 {
    egui::InputOptions::default().max_click_dist
}

#[test]
fn drift_within_slop_still_opens_the_menu_on_release() {
    let half = slop() / 2.0;
    // Drifts half the slop over the 0.6 s hold.
    let seen = touch_sequence(on_release, 0.3, &[half / 2.0, half, half, half, half, half]);
    assert!(seen[..seen.len() - 2].iter().all(|s| !s.open), "not while held: {seen:?}");
    assert!(seen.last().unwrap().open, "a drift within the slop: {seen:?}");
    assert!(seen.iter().all(|s| s.gesture != DragGesture::Started && !s.tapped), "{seen:?}");
    // Past the slop once armed: a drag.
    let seen = touch_sequence(on_release, 0.3, &[slop() + 2.0, slop() + 10.0]);
    assert!(seen.iter().any(|s| s.gesture == DragGesture::Started), "{seen:?}");
    assert!(seen.iter().all(|s| !s.open), "{seen:?}");
    // Past the slop before arming: neither (the scroll area's).
    let seen = touch_sequence(on_release, 0.1, &[slop() + 2.0, slop() + 10.0]);
    assert!(seen.iter().all(|s| s.gesture == DragGesture::None && !s.open && !s.tapped), "{seen:?}");
}

/// A draggable's tooltip shows while it is held still, and goes once the hold drags.
#[test]
fn a_held_tooltip_goes_when_the_hold_drags() {
    let mut h = Harness::new();
    let id = Cell::new(egui::Id::NULL);
    let frame = |ui: &mut Ui| {
        ui.ctx().set_os(egui::os::OperatingSystem::Android);
        ui.add_space(40.0);
        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
        id.set(r.id);
        choose_option_on_release(&r, entries);
        let r = tooltip(r, "Left-click", "A left-click picks this option.");
        drag_gesture_held(ui, &r, test_hold(ui.ctx()));
    };
    let shown = |h: &Harness| h.shapes.iter().any(|cs| matches!(&cs.shape, Shape::Text(t) if t.galley.text() == "Left-click"));
    h.run(vec![], 0.1, frame);
    let pos = h.rect(id.get()).center();
    h.run(vec![touch_at(pos, TouchPhase::Start), Event::PointerMoved(pos), button_at(pos, true)], 0.05, frame);
    for _ in 0..12 {
        h.run(vec![], 0.05, frame);
    }
    assert!(shown(&h), "shown while held still");
    for dy in [15.0, 30.0] {
        let p = pos + vec2(0.0, dy);
        h.run(vec![touch_at(p, TouchPhase::Move), Event::PointerMoved(p)], 0.05, frame);
    }
    assert!(!shown(&h), "gone while it drags");
    // Back at where it began, still down: it stays gone for the press.
    h.run(vec![touch_at(pos, TouchPhase::Move), Event::PointerMoved(pos)], 0.05, frame);
    for _ in 0..4 {
        h.run(vec![], 0.05, frame);
    }
    assert!(!shown(&h), "gone for the rest of the press");
}

#[test]
fn release_menu_secondary_click_opens_at_once() {
    // A mouse on the desktop.
    let mut h = Harness::new();
    let (id, seen) = (Cell::new(egui::Id::NULL), RefCell::new(Vec::new()));
    let frame = |ui: &mut Ui| {
        ui.add_space(40.0);
        let (_, r) = ui.allocate_exact_size(vec2(60.0, 60.0), drag_sense(ui, Sense::click_and_drag()));
        id.set(r.id);
        let picked = choose_option_on_release(&r, entries);
        let gesture = drag_gesture_held(ui, &r, test_hold(ui.ctx()));
        seen.borrow_mut().push(DragSeen { gesture, tapped: tapped(&r), picked, open: menu_open(&r) });
    };
    h.run(vec![], 0.1, frame);
    let pos = h.rect(id.get()).center();
    seen.borrow_mut().clear();
    h.click(pos, PointerButton::Secondary, frame);
    let seen = seen.into_inner();
    assert!(seen.last().unwrap().open, "open on the click's pass: {seen:?}");
    assert!(seen.iter().all(|s| !s.tapped), "{seen:?}");
}

#[test]
fn releasing_a_hold_keeps_its_menu_open_and_is_not_a_tap() {
    let mut h = Harness::new();
    let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    let pos = h.rect(ids.0).center();
    seen.clear();
    // 0.6 s: past our long-press, still short of egui's 0.8 s click limit.
    touch_hold(&mut h, pos, 0.6, pair_frame(&mut ids, &mut seen));
    assert!(is_open(&h, ids.0), "the hold's release leaves its menu open");
    assert!(seen.iter().all(|s| !s.tapped), "{seen:?}");
}

#[test]
fn quick_touch_tap_is_a_tap_and_opens_no_menu() {
    let mut h = Harness::new();
    let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    let pos = h.rect(ids.0).center();
    seen.clear();
    touch_hold(&mut h, pos, 0.1, pair_frame(&mut ids, &mut seen));
    assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
    assert!(!is_open(&h, ids.0));
    // A second tap after a hold is a tap again.
    touch_hold(&mut h, pos, 0.6, pair_frame(&mut ids, &mut seen));
    h.click(h.rect(menu_row_id(ids.0.with("popup"), 2)).center(), PointerButton::Primary, pair_frame(&mut ids, &mut seen));
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen)); // the closed menu leaves the hit test
    assert!(!is_open(&h, ids.0), "Cancel closed it");
    seen.clear();
    touch_hold(&mut h, pos, 0.1, pair_frame(&mut ids, &mut seen));
    assert_eq!(seen.iter().filter(|s| s.tapped).count(), 1, "{seen:?}");
}

#[test]
fn slow_desktop_click_on_a_button_still_clicks() {
    let mut h = Harness::new();
    let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    let pos = h.rect(ids.1).center();
    seen.clear();
    h.run(vec![Event::PointerMoved(pos), button_at(pos, true)], 0.05, pair_frame(&mut ids, &mut seen));
    for _ in 0..7 {
        h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    }
    h.run(vec![button_at(pos, false)], 0.05, pair_frame(&mut ids, &mut seen));
    assert_eq!(seen.iter().filter(|s| s.other_clicked).count(), 1, "a 0.7 s mouse click is a click: {seen:?}");
}

/// A click outside closes the menu, and egui still delivers it to the widget
/// under the pointer (the menu does not swallow it).
#[test]
fn outside_click_closes_menu_and_reaches_the_widget_below() {
    let mut h = Harness::new();
    let (mut ids, mut seen) = ((egui::Id::NULL, egui::Id::NULL), Vec::new());
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    let (menu_btn, other) = (h.rect(ids.0).center(), h.rect(ids.1).center());
    h.click(menu_btn, PointerButton::Secondary, pair_frame(&mut ids, &mut seen));
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    assert!(is_open(&h, ids.0));
    let menu = h.ctx.read_response(ids.0.with("popup")).unwrap().rect;
    assert!(!menu.contains(other), "the other button is outside the menu");
    seen.clear();
    h.click(other, PointerButton::Primary, pair_frame(&mut ids, &mut seen));
    h.run(vec![], 0.1, pair_frame(&mut ids, &mut seen));
    assert!(!is_open(&h, ids.0), "an outside click closes the menu");
    assert_eq!(seen.iter().filter(|s| s.other_clicked).count(), 1, "{seen:?}");
}

#[test]
fn slot_and_chip_meet_min_touch() {
    let mut h = Harness::new();
    let mut heights = Vec::new();
    h.run(vec![], 0.1, |ui| {
        heights.push(item_slot(ui, 10.0, false, |_, _| {}).rect.height());
        heights.push(chip(ui, "x", ChipKind::Normal, false).rect.height());
        heights.push(chip(ui, "x", ChipKind::Hidden, true).rect.height());
    });
    assert!(heights.iter().all(|&h| h >= min_touch()), "{heights:?} < {}", min_touch());
}

const LONG: &str = "Deprioritise every option of this very long swap name that runs on and on";

#[test]
fn segmented_wraps_its_segments_when_too_wide() {
    let opts = [(0u8, "All"), (1, "Withdraw-All-but-1"), (2, "Deposit-Inventory"), (3, "NPC/object"), (4, "Item")];
    let mut h = Harness::new();
    let base = Cell::new(egui::Id::NULL);
    let area = Rect::from_min_size(pos2(10.0, 10.0), vec2(240.0, 600.0));
    let frame = |ui: &mut Ui| {
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            base.set(ui.next_auto_id());
            let mut v = 1u8;
            segmented(ui, &mut v, &opts);
        });
    };
    h.run(vec![], 0.1, frame);
    h.run(vec![], 0.1, frame);
    for i in 0..opts.len() {
        let r = h.rect(segment_id(base.get(), i));
        assert!(r.left() >= area.left() - 0.5 && r.right() <= area.right() + 0.5, "segment {i} at {r:?}, room {area:?}");
        assert!(r.height() >= min_touch());
    }
    assert!(h.rect(segment_id(base.get(), 4)).top() > h.rect(segment_id(base.get(), 0)).top(), "wrapped onto a second row");
    assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
}

#[test]
fn menu_with_long_entries_fits_a_narrow_screen() {
    let mut h = Harness::sized(vec2(320.0, 640.0));
    let id = Cell::new(egui::Id::NULL);
    let mut frame = |ui: &mut Ui| {
        ui.add_space(40.0);
        let r = ui.button("Rune pouch");
        id.set(r.id);
        choose_option(&r, || vec![MenuEntry::new("Deprioritise", Some(LONG)), MenuEntry::new("Examine", Some("Rune pouch"))]);
    };
    h.run(vec![], 0.1, &mut frame);
    let at = h.rect(id.get()).center();
    h.click(at, PointerButton::Secondary, &mut frame);
    h.run(vec![], 0.1, &mut frame);
    h.run(vec![], 0.1, &mut frame);
    let screen = Rect::from_min_size(Pos2::ZERO, h.size).expand(0.5);
    let popup = id.get().with("popup");
    assert!(is_open(&h, id.get()));
    for i in 0..3 {
        let r = h.rect(menu_row_id(popup, i));
        assert!(screen.contains_rect(r), "row {i} at {r:?}");
        assert!(r.height() >= min_touch());
    }
    assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
}

/// A menu opened just above the navigation bar opens upwards, within the safe area.
#[test]
fn menu_stays_within_the_safe_area() {
    let mut h = Harness::sized(vec2(400.0, 800.0));
    let safe = Rect::from_min_max(pos2(0.0, 24.0), pos2(400.0, 752.0));
    let id = Cell::new(egui::Id::NULL);
    let mut frame = |ui: &mut Ui| {
        set_safe_rect(ui.ctx(), safe);
        // Room below for the menu on the screen, not above the bar.
        ui.add_space(600.0);
        let r = ui.button("Rune pouch");
        id.set(r.id);
        choose_option(&r, entries);
    };
    h.run(vec![], 0.1, &mut frame);
    let at = h.rect(id.get()).center();
    assert!(at.y > 600.0, "{at:?}");
    h.click(at, PointerButton::Secondary, &mut frame);
    for _ in 0..3 {
        h.run(vec![], 0.1, &mut frame);
    }
    assert!(is_open(&h, id.get()));
    let menu = h.ctx.read_response(id.get().with("popup")).unwrap().rect;
    assert!(safe.expand(0.5).contains_rect(menu), "menu {menu:?} within {safe:?}");
    assert!(menu.bottom() <= at.y + 0.5, "opened upwards from the press: {menu:?}");
    assert!(at.y + menu.height() < 800.0, "it would fit below on the whole screen: {at:?} {menu:?}");
}

#[test]
fn tooltip_with_a_long_body_fits_a_narrow_screen() {
    let mut h = Harness::sized(vec2(320.0, 640.0));
    let id = Cell::new(egui::Id::NULL);
    let mut frame = |ui: &mut Ui| {
        ui.add_space(40.0);
        let r = ui.button("Rune pouch");
        id.set(r.id);
        tooltip(r, "Rune pouch", LONG);
    };
    h.run(vec![], 0.1, &mut frame);
    let at = h.rect(id.get()).center();
    h.run(vec![Event::PointerMoved(at)], 0.1, &mut frame);
    for _ in 0..8 {
        h.run(vec![], 0.1, &mut frame);
    }
    assert!(h.shapes.iter().any(|cs| matches!(&cs.shape, Shape::Text(t) if t.galley.text().contains("very long"))), "tooltip shown");
    assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
}

#[test]
fn confirm_with_a_long_title_fits_and_keeps_its_buttons_on_screen() {
    let mut h = Harness::sized(vec2(320.0, 400.0));
    let lines: Vec<String> = (0..40).map(|i| format!("current/file_{i}.dat -> u10 file_{i}.dat")).collect();
    let title = "Save to /storage/emulated/0/Documents/bankstander/a/very/deep/folder/current/u0-5555555555555555555/?";
    for _ in 0..4 {
        h.run(vec![], 0.1, |ui| {
            confirm_choice(ui.ctx(), title, &lines, &["Save"]);
        });
    }
    assert!(h.texts_off_screen().is_empty(), "{:?}", h.texts_off_screen());
    let screen = Rect::from_min_size(Pos2::ZERO, h.size).expand(0.5);
    let mut buttons = 0;
    for cs in &h.shapes {
        if let Shape::Text(t) = &cs.shape {
            if ["Save", "Cancel"].contains(&t.galley.text()) {
                buttons += 1;
                assert!(screen.contains_rect(t.visual_bounding_rect()), "{:?} at {:?}", t.galley.text(), t.visual_bounding_rect());
            }
        }
    }
    assert!(buttons >= 2, "both buttons drawn");
}

#[test]
fn chip_name_carries_the_state() {
    assert_eq!(chip_name("Deposit-All", ChipKind::LeftClick), "Deposit-All, left-click");
    assert_eq!(chip_name("Trade", ChipKind::Hidden), "Trade, hidden");
    assert_eq!(chip_name("Wield", ChipKind::Normal), "Wield");
    assert_eq!(chip_name("+ custom", ChipKind::Add), "+ custom");
}

#[test]
fn focus_ring_draws_only_when_focused() {
    let mut painted = [false; 2];
    for (k, focus) in [false, true].into_iter().enumerate() {
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            let r = ui.button("Go");
            if focus {
                r.request_focus();
            }
            painted[k] = focus_ring(ui, &r, r.rect);
        });
        h.run();
        h.run();
    }
    assert_eq!(painted, [false, true]);
}

/// The ring is 2 px of FOCUS drawn 2 px outside the painted box: a gap of the surface
/// between the control's own edge and the ring, so a gold or primary edge never merges
/// with it.
#[test]
fn focus_ring_has_a_gap() {
    let visual = Cell::new(egui::Rect::NOTHING);
    let mut h = egui_kittest::Harness::new_ui(|ui| {
        let r = ui.button("Go");
        r.request_focus();
        visual.set(r.rect);
        focus_ring(ui, &r, r.rect);
    });
    h.run();
    h.run();
    let rects = h.output().shapes.iter().filter_map(|cs| match &cs.shape {
        Shape::Rect(r) => Some(r.clone()),
        _ => None,
    });
    let rings: Vec<_> = rects.filter(|r| r.stroke.color == theme::FOCUS && r.fill == Color32::TRANSPARENT).collect();
    assert_eq!(rings.len(), 1, "one ring: {rings:?}");
    let ring = &rings[0];
    assert_eq!(ring.stroke.width, 2.0);
    assert_eq!(ring.stroke_kind, egui::StrokeKind::Outside);
    assert_eq!(ring.rect, visual.get().expand(2.0), "2 px out from the visual");
    assert_ne!(ring.stroke.color, theme::GOLD, "never gold");
}

/// A compact control is painted small, centred in a slot grown to the touch size.
#[test]
fn touch_slot_paints_small_and_hits_big() {
    let _phone = phone_touch_for_test();
    let got = RefCell::new(Vec::new());
    let mut h = egui_kittest::Harness::new_ui(|ui| {
        got.borrow_mut().clear();
        for size in [vec2(60.0, 28.0), vec2(20.0, 28.0)] {
            let (visual, resp) = touch_slot(ui, size, Sense::click());
            got.borrow_mut().push((visual, resp.rect));
        }
    });
    h.run();
    drop(h);
    let got = got.into_inner();
    let (visual, slot) = got[0];
    assert_eq!(slot.size(), vec2(60.0, 48.0));
    assert_eq!(visual.size(), vec2(60.0, 28.0));
    assert_eq!(visual.center(), slot.center());
    assert_eq!(got[1].1.width(), 48.0, "a narrow visual gets a touch-wide slot");
    assert_eq!(got[1].0.center(), got[1].1.center());
}

#[test]
fn touch_rect_stays_in_its_room() {
    let _phone = phone_touch_for_test();
    let visual = Rect::from_min_size(pos2(100.0, 100.0), vec2(28.0, 28.0));
    let room = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0));
    let r = touch_rect(visual, room);
    assert_eq!(r.size(), vec2(48.0, 48.0));
    assert_eq!(r.center(), visual.center());
    let low = Rect::from_min_max(pos2(0.0, 94.0), pos2(400.0, 134.0));
    let r = touch_rect(visual, low);
    assert_eq!(r.height(), 40.0, "clipped by its room");
    assert_eq!(r.width(), 48.0);
}

#[test]
fn painted_h_is_the_token_on_the_phone_and_the_slot_on_the_desktop() {
    {
        let _phone = phone_touch_for_test();
        assert_eq!(painted_h(theme::CONTROL_L, 18.0), 36.0);
    }
    assert_eq!(min_touch(), 28.0);
    assert_eq!(painted_h(theme::CONTROL_L, 18.0), 28.0);
    assert_eq!(painted_h(theme::CONTROL_S, 26.0), 34.0);
}

/// The words a hint uses follow the platform: a tap and a hold on the phone, a click and
/// a right-click on the desktop.
#[test]
fn tap_word_follows_the_platform() {
    assert_eq!((tap_word(), more_word()), ("Click", "right-click"));
    {
        let _phone = phone_touch_for_test();
        assert_eq!((tap_word(), more_word()), ("Tap", "hold"));
    }
    assert_eq!(tap_word(), "Click", "the desktop's again once the guard is gone");
}

/// A shortcut tooltip's keys, macOS's ⌘ too, are in the face its title is written in
/// (both font choices), so none shows as an empty box.
#[test]
fn shortcut_keys_have_glyphs() {
    for choice in [crate::ui::theme::FontChoice::RuneScape, crate::ui::theme::FontChoice::NotoSans] {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx, &crate::fonts::RsFonts::default(), choice);
        let _ = ctx.run_ui(Default::default(), |_| {});
        let font = theme::label_style().resolve(&ctx.global_style());
        let missing: String = "Ctrl+S,1234Z\u{2318}".chars().filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&font, c))).collect();
        assert!(missing.is_empty(), "{choice:?}: no glyph for {missing:?}");
    }
}

/// A link row (the change sheet's areas) is underlined at rest, so it does not read as a
/// link by its colour alone, and shows the focus ring when focused.
#[test]
fn link_row_is_underlined_and_ringed() {
    for focus in [false, true] {
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            let r = link_row(ui, "Bank tags: farming");
            if focus {
                r.request_focus();
            }
        });
        h.run();
        h.run();
        let shapes: Vec<_> = h.output().shapes.iter().map(|cs| cs.shape.clone()).collect();
        let underline = shapes.iter().any(|s| matches!(s, Shape::LineSegment { stroke, .. } if stroke.color == theme::GOLD_INK));
        assert!(underline, "focused {focus}: underlined");
        let ring = shapes.iter().any(|s| matches!(s, Shape::Rect(r) if r.stroke.color == theme::FOCUS && r.stroke.width == 2.0));
        assert_eq!(ring, focus, "a ring only when focused");
    }
}
