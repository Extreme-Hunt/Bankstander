//! Buttons: text, primary, action, danger, pencil, back, undo and more buttons, and
//! the checkbox.

use eframe::egui::{
    self, pos2, vec2, Color32, Frame, Galley, Id, Margin, Painter, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    TextStyle, Ui, WidgetInfo, WidgetType,
};

use crate::ui::layout::ACTION_MAX_W;
use crate::ui::theme::{self, label_style};

use super::*;

/// The painted size of a text button showing `g`.
fn button_visual(g: &Galley, min_width: f32) -> egui::Vec2 {
    vec2((g.size().x + theme::SPACE_L * 2.0).max(min_width), painted_h(theme::CONTROL_L, g.size().y))
}

/// The size of a button showing `g`: its hit slot (see [`touch_slot`]).
fn button_size(g: &Galley, min_width: f32) -> egui::Vec2 {
    button_visual(g, min_width).max(egui::Vec2::splat(min_touch()))
}

/// The height of a button (of one line of text).
pub(crate) fn button_height(ui: &Ui) -> f32 {
    button_size(&galley(ui, "0", font(ui, label_style()), 0.0), 0.0).y
}

/// The height of a wrapped row of buttons labelled `labels` in `width`.
pub(crate) fn button_row_height(ui: &Ui, labels: &[&str], width: f32) -> f32 {
    let gap = ui.spacing().item_spacing;
    let (mut x, mut rows, mut h) = (0.0, 1.0, 0.0f32);
    for l in labels {
        let s = button_size(&galley(ui, l, font(ui, label_style()), 0.0), 0.0);
        if x > 0.0 && x + s.x > width {
            rows += 1.0;
            x = 0.0;
        }
        x += s.x + gap.x;
        h = h.max(s.y);
    }
    rows * h + (rows - 1.0) * gap.y
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    /// The one main action of a view.
    Primary,
    /// Destroys something for good: red.
    Danger,
    /// A plain button that stands for a place, selected (as a selected segment) while
    /// that place shows: the gear on Settings. Read out with its state.
    Place(bool),
}

/// The ui's painter, but without the fade `Ui::disable` puts on everything: a disabled
/// widget paints its own disabled colours (see [`disabled_look`]), and a faded copy of
/// them would be darker than the palette says. An enabled ui's painter is kept as it
/// is, so a fading toast fades its buttons with it. (A disabled ui may be faded more
/// than once, so its fade can't be divided out: it goes whole; toasts hold no disabled
/// buttons.)
fn paint_as_is(ui: &Ui) -> egui::Painter {
    let mut p = ui.painter().clone();
    if !ui.is_enabled() {
        p.set_opacity(1.0);
    }
    p
}

/// Makes the egui widgets added to a disabled `ui` look like a disabled [`button`]: the
/// disabled fill, the control edge at half strength, the disabled ink, and no fade on top. egui
/// disables a ui by halving the opacity of everything and still draws its widgets in
/// their usual (`inactive`) colours, so those are set here, and the fade is switched
/// off. Does nothing in an enabled ui.
pub fn disabled_look(ui: &mut Ui) {
    if ui.is_enabled() {
        return;
    }
    ui.set_opacity(1.0);
    let w = &mut ui.visuals_mut().widgets;
    for v in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active] {
        v.bg_fill = theme::DISABLED_FILL;
        v.weak_bg_fill = theme::DISABLED_FILL;
        v.bg_stroke = edge(theme::EDGE_CONTROL.gamma_multiply(0.5));
        v.fg_stroke = edge(theme::DISABLED_INK);
    }
}

/// How big a button is painted.
#[derive(Clone, Copy, PartialEq)]
enum Size {
    /// A text button: [`theme::CONTROL_L`] tall, in a touch-sized slot.
    Text,
    /// A boxed icon button: square, [`theme::CONTROL_M`], in a touch-sized slot.
    Icon,
    /// As big as its slot ([`action_button`]): the thumb's main action.
    Full,
}

/// Plain, primary and danger buttons; `min_width` widens it (text stays centred). `name`
/// is what assistive tech (and the UI tests) read; usually `text`.
fn any_button(ui: &mut Ui, text: &str, name: &str, look: Look, min_width: f32) -> Response {
    sized_button(ui, text, name, look, min_width, Size::Text).1
}

/// [`any_button`] painted `size` big; returns the painted rect too.
fn sized_button(ui: &mut Ui, text: &str, name: &str, look: Look, min_width: f32, size: Size) -> (Rect, Response) {
    let g = galley(ui, text, font(ui, label_style()), 0.0);
    let (rect, resp) = match size {
        Size::Full => ui.allocate_exact_size(button_size(&g, min_width), Sense::click()),
        Size::Text => touch_slot(ui, button_visual(&g, min_width), Sense::click()),
        Size::Icon => touch_slot(ui, egui::Vec2::splat(painted_h(theme::CONTROL_M, g.size().y)), Sense::click()),
    };
    if size != Size::Full {
        note_painted(ui, name, rect);
    }
    resp.widget_info(|| match look {
        Look::Place(selected) => WidgetInfo::selected(WidgetType::Button, ui.is_enabled(), selected, name),
        _ => WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name),
    });
    if !ui.is_rect_visible(rect) {
        return (rect, resp);
    }
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    use theme::*;
    let primary = look == Look::Primary;
    let enabled = ui.is_enabled();
    // A disabled button's edge at full strength: a primary's gold is for selection and
    // focus only, so a disabled primary gets the plain control edge.
    let disabled_edge = match look {
        Look::Plain | Look::Primary | Look::Place(_) => EDGE_CONTROL,
        Look::Danger => DANGER,
    };
    let (fill, border, ink) = match (enabled, look) {
        // Disabled, whatever the look: the disabled fill (the ink reads on it, also on
        // the bar), the edge at half strength, the disabled ink.
        (false, _) => (DISABLED_FILL, disabled_edge.gamma_multiply(0.5), DISABLED_INK),
        (true, Look::Danger) if pressed => (INSET, DANGER, DANGER),
        (true, Look::Danger) if hovered => (DANGER_HOVER, DANGER, HEADING),
        (true, Look::Danger) => (DANGER_FILL, DANGER, HEADING),
        (true, _) if pressed => (INSET, LABEL, if primary { HEADING } else { GOLD_INK }),
        (true, Look::Primary) if hovered => (PRIMARY_HOVER, LABEL, HEADING),
        (true, Look::Primary) => (PRIMARY_FILL, PRIMARY_EDGE, HEADING),
        (true, Look::Place(true)) => (SELECTED_FILL, GOLD, GOLD_INK),
        (true, Look::Plain | Look::Place(false)) if hovered => (HOVER_FILL, LABEL, GOLD_INK),
        (true, Look::Plain | Look::Place(false)) => (BG, EDGE_CONTROL, LABEL),
    };
    let p = paint_as_is(ui);
    p.rect(rect, RADIUS, fill, edge(border), StrokeKind::Inside);
    if primary && enabled && !pressed {
        p.hline(rect.x_range().shrink(1.0), rect.top() + 0.5, edge(PRIMARY_TOP));
    }
    p.galley(centred(rect, &g), g, ink);
    (rect, resp)
}

pub fn button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Plain, 0.0)
}

/// A line of text that goes somewhere when tapped (a link, such as the change sheet's
/// areas): wrapped to the width it is given, in gold and underlined (a link not by its
/// colour alone), its hit slot that whole width and at least [`min_touch`] tall, the
/// focus ring round the text; read out as a button named by its text.
pub fn link_row(ui: &mut Ui, text: &str) -> Response {
    let width = ui.available_width();
    let g = wrapped_galley(ui, text, font(ui, label_style()), width);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, g.size().y.max(min_touch())), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
    let at = pos2(rect.left(), rect.center().y - g.size().y / 2.0);
    // Hovered, the line is thicker.
    let line = if resp.hovered() { 2.0 } else { 1.0 };
    for row in &g.rows {
        let r = row.rect().translate(at.to_vec2());
        ui.painter().hline(r.x_range(), r.bottom() - 1.0, Stroke::new(line, theme::GOLD_INK));
    }
    focus_ring(ui, &resp, Rect::from_min_size(at, g.size()));
    ui.painter().galley(at, g, theme::GOLD_INK);
    resp
}

/// The one main action of a view.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Primary, 0.0)
}

/// An action bar's main action: a primary button as wide as the bar, at most
/// [`ACTION_MAX_W`], centred in it.
pub fn action_button(ui: &mut Ui, text: &str) -> Response {
    let width = ui.available_width().min(ACTION_MAX_W);
    ui.vertical_centered(|ui| sized_button(ui, text, text, Look::Primary, width, Size::Full).1).inner
}

/// A button whose accessible name says more than its short `text`, e.g. "Game" read
/// as "Open Test Main · u0 game folder" in a list of accounts.
pub fn button_named(ui: &mut Ui, text: &str, name: &str) -> Response {
    any_button(ui, text, name, Look::Plain, 0.0)
}

/// A [`button_named`] for a place (the gear for Settings), drawn and read out
/// selected while `here`, that place, shows.
pub fn place_button(ui: &mut Ui, text: &str, name: &str, here: bool) -> Response {
    any_button(ui, text, name, Look::Place(here), 0.0)
}

/// The pencil button's text: room for the painted pencil.
const PENCIL_TEXT: &str = "    ";

/// How wide [`pencil_button`] is, so a row can keep room for it: its touch slot.
pub fn pencil_width() -> f32 {
    min_touch()
}

/// How wide a [`more_button`]'s slot is, so a row can place it before drawing it.
pub fn more_width(ui: &Ui) -> f32 {
    painted_h(theme::CONTROL_M, galley(ui, PENCIL_TEXT, font(ui, label_style()), 0.0).size().y).max(min_touch())
}

/// How wide a plain button reading `text` is, so a row can place it before drawing it.
pub fn button_width(ui: &Ui, text: &str) -> f32 {
    button_size(&galley(ui, text, font(ui, label_style()), 0.0), 0.0).x
}

/// The painted size of a [`pencil_button`].
fn pencil_visual() -> egui::Vec2 {
    egui::Vec2::splat(theme::CONTROL_M.min(min_touch()))
}

/// A pencil button (edit) at the right end of `band`, read out as `name`: the pencil
/// alone, with no box, on the band's centre line; on hover or press a fill behind it,
/// [`theme::CONTROL_M`] square. Its touch slot is [`min_touch`] square: centred on the
/// band, or in a band lower than that, ending with it and reaching up (so it stays off
/// the row below). The pencil is painted: not every font has "\u{270e}".
pub fn pencil_button(ui: &mut Ui, band: Rect, id: Id, name: &str) -> Response {
    let w = pencil_width();
    let top = (band.center().y - w / 2.0).min(band.bottom() - w);
    let slot = Rect::from_min_size(pos2(band.right() - w, top), egui::Vec2::splat(w));
    let rect = Rect::from_center_size(pos2(slot.center().x, band.center().y), pencil_visual());
    let resp = ui.interact(slot, id, Sense::click());
    paint_pencil(ui, rect, resp, name)
}

/// How far a [`pencil_button`]'s slot reaches above a band `band_h` high: what the band's
/// container must leave free above it.
pub fn pencil_reach(band_h: f32) -> f32 {
    (pencil_width() - band_h).max(0.0)
}

/// Paints the pencil into `rect` (with its hover fill and focus ring) and names `resp`.
fn paint_pencil(ui: &Ui, rect: Rect, resp: Response, name: &str) -> Response {
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    let p = paint_as_is(ui);
    if ui.is_enabled() && (resp.hovered() || resp.is_pointer_button_down_on()) {
        p.rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    focus_ring(ui, &resp, rect);
    // The body runs from the lower left to the upper right; a short stroke is the tip's base.
    p.line_segment([c + vec2(-5.0, 5.0), c + vec2(5.0, -5.0)], Stroke::new(3.0, ink));
    p.line_segment([c + vec2(-6.5, 6.5), c + vec2(-5.0, 5.0)], Stroke::new(1.5, ink));
    p.line_segment([c + vec2(-7.0, 7.0), c + vec2(-3.0, 7.0)], Stroke::new(1.0, ink));
    resp
}

/// A back button ("←"), read out as `name`. The arrow is painted, as the pencil is.
pub fn back_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    let p = paint_as_is(ui);
    let tip = c + vec2(-6.0, 0.0);
    let stroke = Stroke::new(2.0, ink);
    p.line_segment([tip, c + vec2(6.0, 0.0)], stroke);
    p.line_segment([tip, c + vec2(-1.0, -5.0)], stroke);
    p.line_segment([tip, c + vec2(-1.0, 5.0)], stroke);
    resp
}

/// An undo button ("↶"), read out as `name`. The arrow is painted: the fonts have no "↶".
pub fn undo_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center() + vec2(0.0, 1.0);
    let r = 6.0;
    // An arc over the top from the right, ending at the left in an arrowhead pointing down.
    let arc = (0..=12)
        .map(|k| {
            let a = std::f32::consts::PI * k as f32 / 12.0;
            c + vec2(r * a.cos(), -r * a.sin())
        })
        .collect();
    let p = paint_as_is(ui);
    p.add(egui::Shape::line(arc, Stroke::new(2.0, ink)));
    let end = c + vec2(-r, 0.0);
    p.add(egui::Shape::convex_polygon(vec![end + vec2(-4.0, -1.0), end + vec2(4.0, -1.0), end + vec2(0.0, 5.0)], ink, Stroke::NONE));
    resp
}

/// How big a [`close_button`] is painted.
const CLOSE_VISUAL: f32 = 20.0;

/// How wide a [`close_button`]'s slot is, so a row can keep room for it.
pub fn close_width() -> f32 {
    min_touch()
}

/// A close button ("×") centred on `centre`, read out as `name`: a small painted cross
/// ([`CLOSE_VISUAL`]) in a [`min_touch`] slot (painted: the fonts' "×" is thin). It takes
/// no room in the layout, so the row it sits in keeps its own height; the caller leaves
/// [`close_width`] free. Hover and press fill behind the cross; the focus ring shows for
/// the keyboard.
pub fn close_button(ui: &mut Ui, centre: egui::Pos2, name: &str) -> Response {
    let slot = Rect::from_center_size(centre, egui::Vec2::splat(close_width()));
    let rect = Rect::from_center_size(centre, egui::Vec2::splat(CLOSE_VISUAL));
    let resp = ui.interact(slot, ui.id().with(("close", name)), Sense::click());
    paint_cross(ui, &resp, rect, name, theme::TEXT);
    resp
}

/// A quiet "×" that removes something, read out as `name` ("Remove Gold ring"): the
/// [`close_button`]'s cross in muted ink, laid out in a [`touch_slot`]. A list puts it at
/// each row's right end, so the crosses line up.
pub fn remove_cross(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = touch_slot(ui, egui::Vec2::splat(CLOSE_VISUAL), Sense::click());
    let hot = resp.hovered() || resp.is_pointer_button_down_on();
    paint_cross(ui, &resp, rect, name, theme::muted_on(hot));
    resp
}

/// Names `resp` as a button and paints a cross in `ink` in `rect`, with the hover and
/// press fill behind it and the focus ring.
fn paint_cross(ui: &Ui, resp: &Response, rect: Rect, name: &str, ink: Color32) {
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), name));
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = paint_as_is(ui);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        p.rect_filled(rect, theme::RADIUS, theme::HOVER_FILL);
    }
    focus_ring(ui, resp, rect);
    let (c, d) = (rect.center(), CLOSE_VISUAL * 0.25);
    let stroke = Stroke::new(1.5, ink);
    p.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
    p.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
}

/// A "⋯" button (for a [`more_menu`]), read out as `name`. The dots are painted: the
/// fonts have no "⋯".
pub fn more_button(ui: &mut Ui, name: &str) -> Response {
    let (rect, resp) = sized_button(ui, PENCIL_TEXT, name, Look::Plain, 0.0, Size::Icon);
    let ink = if ui.is_enabled() { theme::TEXT } else { theme::DISABLED_INK };
    let c = rect.center();
    for dx in [-6.0, 0.0, 6.0] {
        paint_as_is(ui).circle_filled(c + vec2(dx, 0.0), 1.8, ink);
    }
    resp
}

/// A red button for an action that destroys something for good.
pub fn danger_button(ui: &mut Ui, text: &str) -> Response {
    any_button(ui, text, text, Look::Danger, 0.0)
}

/// [`danger_button`] with a fuller accessible name, as [`button_named`].
pub fn danger_button_named(ui: &mut Ui, text: &str, name: &str) -> Response {
    any_button(ui, text, name, Look::Danger, 0.0)
}

/// A framed note in the danger colour: `text` wrapped to the room there is, then a plain
/// `button` (enabled when `enabled`) below it. Returns whether the button was pressed.
pub fn danger_note(ui: &mut Ui, text: &str, button_text: &str, enabled: bool) -> bool {
    let mut pressed = false;
    Frame::new()
        .fill(theme::DANGER_FILL)
        .stroke(edge(theme::DANGER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(text).color(theme::DANGER)).wrap());
            ui.add_space(theme::SPACE_XS);
            pressed = ui.add_enabled(enabled, |ui: &mut Ui| button(ui, button_text)).clicked();
        });
    pressed
}

/// A 16 px inset mark and a label that wraps to the
/// room left; the whole row is the tap target. Paints the mark's state with `mark`.
fn tick_row(ui: &mut Ui, on: bool, text: &str, kind: WidgetType, mark: impl FnOnce(&Painter, Rect, bool)) -> Response {
    let gap = theme::SPACE_S;
    let g = wrapped_galley(ui, text, font(ui, TextStyle::Body), ui.available_width() - 16.0 - gap);
    let size = vec2(16.0 + gap + g.size().x, g.size().y.max(min_touch()));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    resp.widget_info(|| WidgetInfo::selected(kind, ui.is_enabled(), on, text));
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    let hovered = resp.hovered();
    focus_ring(ui, &resp, rect);
    let b = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(16.0, 16.0));
    mark(ui.painter(), b, hovered);
    let ink = if hovered { theme::TEXT } else { theme::LABEL };
    ui.painter().galley(pos2(b.right() + gap, rect.center().y - g.size().y / 2.0), g, ink);
    resp
}

fn mark_border(on: bool, hovered: bool) -> Color32 {
    if on {
        theme::GOLD
    } else if hovered {
        theme::HOVER_EDGE
    } else {
        theme::BORDER
    }
}

/// A 16 px inset box with a gold tick, and a label (wrapped if long).
pub fn checkbox(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let on = *value;
    let mut resp = tick_row(ui, on, text, WidgetType::Checkbox, |p, b, hovered| {
        p.rect(b, theme::RADIUS, theme::INSET, edge(mark_border(on, hovered)), StrokeKind::Inside);
        if on {
            let tick = [b.min + vec2(3.5, 8.0), b.min + vec2(6.5, 11.0), b.min + vec2(12.5, 4.5)];
            p.add(Shape::line(tick.to_vec(), Stroke::new(2.0, theme::GOLD)));
        }
    });
    if resp.clicked() {
        *value = !on;
        resp.mark_changed();
    }
    resp
}
