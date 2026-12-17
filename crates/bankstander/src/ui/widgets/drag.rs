//! The drag gesture: a hold before a drag on a touch screen, and the scroll bars
//! while one may start.

use eframe::egui::{self, Id, Response, Sense, Stroke, StrokeKind, Ui};

use crate::settings::DragHold;
use crate::ui::theme;

use super::*;

/// Set while the press that opened `resp`'s menu by holding is still down or is
/// being released, so that release is not also a click.
pub(super) fn hold_id(resp: &Response) -> Id {
    resp.id.with("held")
}

/// Is a touch on `resp` being held still for at least [`theme::LONG_PRESS`]? Asks
/// for a repaint while it might become one, so it fires without other input.
pub(super) fn held_still(resp: &Response) -> bool {
    if !resp.is_pointer_button_down_on() {
        return false;
    }
    let slop = resp.ctx.options(|o| o.input_options.max_click_dist);
    let (touch, held, still) = resp.ctx.input(|i| {
        let p = &i.pointer;
        let held = p.press_start_time().map_or(0.0, |t| i.time - t);
        let still = match (p.press_origin(), p.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) <= slop,
            _ => false,
        };
        (i.any_touches(), held, still)
    });
    if !touch || !still {
        return false;
    }
    if held < theme::LONG_PRESS {
        resp.ctx.request_repaint_after_secs((theme::LONG_PRESS - held) as f32);
        return false;
    }
    true
}

/// The sense of something [`drag_gesture`] drags: `mouse` (its drag sense) with a mouse;
/// click only on a touch screen, so a swipe that starts on it goes to the enclosing
/// `ScrollArea` until a hold hands the drag over.
pub fn drag_sense(ui: &Ui, mouse: Sense) -> Sense {
    if touch_screen(ui.ctx()) {
        Sense::click()
    } else {
        mouse
    }
}

/// What a draggable's press is doing this frame (see [`drag_gesture`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragGesture {
    None,
    /// Held long enough: a move now drags it (painted lifted).
    Armed,
    /// The drag begins (one frame).
    Started,
    Dragging,
    /// The drag ends: drop it (one frame).
    Released,
}

/// Where a press on a draggable is, kept between frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hold {
    Waiting,
    Armed,
    Dragging,
    /// Moved too soon, or its menu opened: no drag this press.
    Off,
}

/// The scroll bar of a scroll area whose draggables drag at once (a hold of 0, touch):
/// shown at rest, slim at the content's edge, taking no width from it, so the layout is
/// the same whatever the hold. Ruling: its hit area is narrower than a finger (48 dp);
/// it is a second way to scroll, the first being a swipe that starts off the draggables
/// (an empty slot, a gap, the padding).
pub fn zero_hold_scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        floating: true,
        bar_width: 8.0,
        floating_allocated_width: 0.0,
        floating_width: 5.0,
        handle_min_length: 32.0,
        bar_inner_margin: 0.0,
        bar_outer_margin: 0.0,
        foreground_color: false,
        dormant_background_opacity: 0.0,
        dormant_handle_opacity: 1.0,
        active_background_opacity: 0.0,
        active_handle_opacity: 1.0,
        interact_background_opacity: 0.0,
        interact_handle_opacity: 1.0,
        ..egui::style::ScrollStyle::solid()
    }
}

#[cfg(test)]
fn bars_id() -> Id {
    Id::new("widgets-bars-shown")
}

/// Runs `add` (which shows one scroll area) with the scroll bar its draggables' `hold`
/// calls for: at 0 on a touch screen, [`zero_hold_scroll_style`]; otherwise egui's own.
pub fn hold_bars<R>(ui: &mut Ui, hold: DragHold, add: impl FnOnce(&mut Ui) -> R) -> R {
    let zero = touch_screen(ui.ctx()) && hold == DragHold::OFF;
    ui.scope(|ui| {
        if zero {
            ui.spacing_mut().scroll = zero_hold_scroll_style();
            #[cfg(test)]
            {
                let pass = ui.ctx().cumulative_pass_nr();
                ui.ctx().data_mut(|d| {
                    let (at, n) = d.get_temp_mut_or_default::<(u64, usize)>(bars_id());
                    if *at != pass {
                        *at = pass;
                        *n = 0;
                    }
                    *n += 1;
                });
            }
        }
        add(ui)
    })
    .inner
}

/// Tests: how many scroll areas showed [`zero_hold_scroll_style`] bars in the last pass.
#[cfg(test)]
pub(crate) fn bars_shown_for_test(ctx: &egui::Context) -> usize {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(u64, usize)>(bars_id())).filter(|(at, _)| *at + 1 >= pass).map(|(_, n)| n).unwrap_or_default()
}

/// Escape (or Back, which becomes one) while one of this caller's drags is in progress
/// (`dragging`): true, and the key is taken, so that press cancels the drag and nothing
/// else (no closing of a mode; see `App::back_fallback`). The caller drops its drag.
pub fn escape_cancels_drag(ctx: &egui::Context, dragging: bool) -> bool {
    dragging && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// [`drag_gesture_held`] with the default hold ([`DragHold::DEFAULT_MS`]): for what no
/// setting covers (the editor's ≡ handles).
pub fn drag_gesture(ui: &Ui, resp: &Response) -> DragGesture {
    drag_gesture_held(ui, resp, DragHold::default())
}

/// The one drag gesture for everything that can be dragged (sensed with [`drag_sense`]).
/// With a mouse it is egui's own drag. On a touch screen a press must be held still for
/// `hold` (the screen's "hold before dragging" setting) first: then it is `Armed` (taking the drag from the scroll area)
/// and the first move beyond the touch slop starts the drag. A move before that leaves
/// the touch to the scroll area. Armed, it stays armed until the release: a
/// [`choose_option_on_release`] menu opens only then, if it never moved. (A
/// [`choose_option`] menu opening while held, at [`theme::LONG_PRESS`], disarms it.)
/// Call it after the widget's menu.
pub fn drag_gesture_held(ui: &Ui, resp: &Response, hold_for: DragHold) -> DragGesture {
    let ctx = ui.ctx();
    if !touch_screen(ctx) {
        // A drag after a right-click opened the menu is no drag.
        return if resp.drag_started() && !menu_open(resp) {
            DragGesture::Started
        } else if resp.drag_stopped() {
            DragGesture::Released
        } else if resp.dragged() {
            DragGesture::Dragging
        } else {
            DragGesture::None
        };
    }
    let key = resp.id.with("drag-hold");
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let (pressed, touch, primary, held, moved) = ctx.input(|i| {
        let p = &i.pointer;
        let held = p.press_start_time().map_or(0.0, |t| i.time - t);
        let moved = match (p.press_origin(), p.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) > slop,
            _ => false,
        };
        (p.any_pressed(), i.any_touches(), p.primary_down(), held, moved)
    });
    // A new press starts over (state from an earlier one may linger).
    let hold = if pressed { None } else { ctx.data(|d| d.get_temp::<Hold>(key)) };
    // egui's own long touch (a still hold of 0.8 s) lets go of an armed press: take it
    // back, so a long hold still drags when it moves.
    let retaken = hold == Some(Hold::Armed) && primary && resp.long_touched();
    if retaken {
        ctx.set_dragged_id(resp.id);
    }
    if resp.drag_stopped() && !retaken {
        ctx.data_mut(|d| d.remove::<Hold>(key));
        return if hold == Some(Hold::Dragging) { DragGesture::Released } else { DragGesture::None };
    }
    if !resp.is_pointer_button_down_on() && !retaken {
        ctx.data_mut(|d| d.remove::<Hold>(key));
        return DragGesture::None;
    }
    let (next, gesture) = match hold.unwrap_or(Hold::Waiting) {
        Hold::Off => (Hold::Off, DragGesture::None),
        Hold::Dragging => (Hold::Dragging, DragGesture::Dragging),
        _ if menu_open(resp) => {
            if ctx.dragged_id() == Some(resp.id) {
                ctx.stop_dragging();
            }
            (Hold::Off, DragGesture::None)
        }
        Hold::Armed if moved => (Hold::Dragging, DragGesture::Started),
        Hold::Armed => (Hold::Armed, DragGesture::Armed),
        Hold::Waiting if moved => (Hold::Off, DragGesture::None),
        Hold::Waiting => {
            // A mouse on a touch screen needs no hold.
            let wait = if touch { hold_for.secs() } else { 0.0 };
            if !primary {
                // Only the primary button drags (a hybrid device's secondary press is a menu's).
                (Hold::Off, DragGesture::None)
            } else if held >= wait {
                // From the scroll area, which has had the press so far.
                ctx.set_dragged_id(resp.id);
                (Hold::Armed, DragGesture::Armed)
            } else {
                ctx.request_repaint_after_secs((wait - held) as f32);
                (Hold::Waiting, DragGesture::None)
            }
        }
    };
    ctx.data_mut(|d| d.insert_temp(key, next));
    if gesture == DragGesture::Armed {
        // Lifted: a gold ring says a move now drags it.
        ui.painter().rect_stroke(resp.rect, theme::RADIUS, Stroke::new(2.0, theme::GOLD), StrokeKind::Inside);
        // Painted lifted until the menu's hold time, when it may disarm; after that a
        // finger resting on a handle (no menu) needs no repaints.
        if held < theme::LONG_PRESS {
            ctx.request_repaint_after_secs((theme::LONG_PRESS - held) as f32);
        }
    }
    gesture
}
