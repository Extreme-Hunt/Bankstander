//! Choose Option menus (opened by a click, a hold or a release) and tooltips, placed
//! inside the safe area. A menu of a game object (an item, a tag, a swap) is headed
//! "Choose Option", as the game's are; one of the app's own (an account's) is headed by
//! what it acts on.

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, pos2, vec2, Color32, Frame, Id, Margin, Popup, PopupAnchor, PopupCloseBehavior, Pos2, Rect, Response,
    RectAlign, Sense, SetOpenCommand, Shadow, TextFormat, TextStyle, WidgetInfo, WidgetType,
};

use crate::ui::theme::{self, game_style, label_style};

use super::*;

/// The widest a popup (menu, tooltip) gets: the safe area less a small gap on each side.
fn popup_max_width(ctx: &egui::Context) -> f32 {
    (safe_rect(ctx).width() - 16.0).max(80.0)
}

/// Where a popup of `size` (last frame's; `None` before its first frame) goes beside
/// `anchor` so that it is within `safe`: the first of the menu placements that fits,
/// else the first one, moved inside. Returns the anchor to use and the placement.
fn place_popup(safe: Rect, anchor: Rect, gap: f32, size: Option<egui::Vec2>) -> (Rect, RectAlign) {
    let Some(size) = size else { return (anchor, RectAlign::BOTTOM_START) };
    let tries = std::iter::once(RectAlign::BOTTOM_START).chain(RectAlign::MENU_ALIGNS);
    let align = RectAlign::find_best_align(tries, safe, anchor, gap, size).unwrap_or(RectAlign::BOTTOM_START);
    let r = align.align_rect(&anchor, size, gap);
    // Nowhere fits: shift it in (the top-left edge wins when it is bigger than `safe`).
    let dx = (safe.right() - r.right()).min(0.0).max(safe.left() - r.left());
    let dy = (safe.bottom() - r.bottom()).min(0.0).max(safe.top() - r.top());
    (anchor.translate(vec2(dx, dy)), align)
}

/// One Choose Option line: a white verb (red when it destroys something) and a gold target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub verb: String,
    pub target: Option<String>,
    /// The verb is in danger ink ("Delete").
    pub danger: bool,
}

impl MenuEntry {
    /// `verb` ends in "…" when picking it opens a dialog; only in a menu with a heading
    /// of its own (the game's Choose Option menus never use one).
    pub fn new(verb: &str, target: Option<&str>) -> MenuEntry {
        MenuEntry { verb: verb.to_owned(), target: target.map(str::to_owned), danger: false }
    }

    /// An entry that destroys something: its verb is red.
    pub fn danger(verb: &str) -> MenuEntry {
        MenuEntry { danger: true, ..MenuEntry::new(verb, None) }
    }

    /// "Verb target", as read out.
    pub fn label(&self) -> String {
        match &self.target {
            Some(t) => format!("{} {t}", self.verb),
            None => self.verb.clone(),
        }
    }
}

/// A tooltip's widest box on a wide screen, and the room its text leaves for the box's
/// padding (4 pt a side) and margins.
const TOOLTIP_MAX_W: f32 = 360.0;
const TOOLTIP_PAD: f32 = 16.0;

/// The near-black box of menus and tooltips.
fn dark_box() -> Frame {
    Frame::new()
        .fill(theme::MENU_FILL)
        .stroke(edge(theme::BORDER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::same(theme::SPACE_XS as i8))
        .shadow(Shadow { offset: [0, 4], blur: 8, spread: 0, color: Color32::from_black_alpha(140) })
}

pub(super) fn menu_row_id(popup: Id, i: usize) -> Id {
    popup.with(("row", i))
}

/// Where the menu of `popup` opens (stored when it is opened).
fn menu_pos_id(popup: Id) -> Id {
    popup.with("at")
}

/// The pass in which a click on `resp` closed its open menu (that click is no tap).
fn closed_by_click_id(resp: &Response) -> Id {
    resp.id.with("menu-closed-by-click")
}

/// Is `resp`'s [`choose_option`] menu open? (A hold that opened it may turn into a
/// drag later; callers ignore that drag.)
pub fn menu_open(resp: &Response) -> bool {
    Popup::is_id_open(&resp.ctx, Popup::default_response_id(resp))
}

/// Was `resp` tapped/clicked, not counting the release of a hold that opened its
/// menu, nor a click that closed its open menu? Use it for the primary action of
/// anything that has a [`choose_option`] (call that first).
pub fn tapped(resp: &Response) -> bool {
    let pass = resp.ctx.cumulative_pass_nr();
    resp.clicked()
        && !resp.ctx.data(|d| d.get_temp::<bool>(hold_id(resp))).unwrap_or(false)
        && resp.ctx.data(|d| d.get_temp::<u64>(closed_by_click_id(resp))) != Some(pass)
}

/// The "Choose Option" menu of `resp`: opens at the pointer on a secondary click
/// (desktop), on [`menu_key`] under it, or when a touch is held still for [`theme::LONG_PRESS`]; releasing
/// that hold is not a click (see [`tapped`]). Returns the picked entry's index on
/// the frame it is clicked. "Cancel" is appended; it, a click on `resp` and a click
/// anywhere else close the menu. `entries` is only called while the menu is open.
pub fn choose_option(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::WhileHeld, None, entries)
}

/// [`choose_option`] for something [`drag_gesture`] drags. A secondary click opens it
/// at once, as there. On touch it never opens while the finger is down: it opens on
/// the release, at the press, if the press stayed within the touch slop and lasted
/// [`theme::LONG_PRESS`] (that release is not a tap). So a hold that moves drags.
pub fn choose_option_on_release(resp: &Response, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::OnRelease, None, entries)
}

/// [`choose_option`] for a "⋯" button, which has no other action: a tap opens (and
/// closes) the menu too. `heading`: what the menu acts on when that is no game object
/// (an account), in place of "Choose Option".
pub fn more_menu(resp: &Response, heading: Option<&str>, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::Tap, heading, entries)
}

/// [`more_menu`] for a dropdown (the session bar's account chip): it opens under `resp`,
/// at its left edge, whatever opened it (a tap, a click, Enter or Space).
pub fn dropdown_menu(resp: &Response, heading: Option<&str>, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    menu(resp, MenuOpen::Dropdown, heading, entries)
}

/// How a touch opens a [`menu`] (a secondary click always does).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuOpen {
    /// [`MenuOpen::Tap`], opening under the widget.
    Dropdown,
    /// A still hold of [`theme::LONG_PRESS`], while the finger is down.
    WhileHeld,
    /// The release of such a hold (see [`choose_option_on_release`]).
    OnRelease,
    /// A tap toggles it, and a hold opens it while held.
    Tap,
}

/// A touch press on something whose menu opens on release, kept while the finger is
/// down: where and when it began, and whether it has left the touch slop.
#[derive(Debug, Clone, Copy)]
struct ReleaseHold {
    origin: Pos2,
    start: f64,
    moved: bool,
}

fn release_hold_id(resp: &Response) -> Id {
    resp.id.with("release-hold")
}

/// Under [`MenuOpen::OnRelease`]: follows a touch press on `resp`, and on its release
/// returns where to open the menu if the press was a still hold of [`theme::LONG_PRESS`].
fn released_still(resp: &Response) -> Option<Pos2> {
    let ctx = &resp.ctx;
    let key = release_hold_id(resp);
    let slop = ctx.options(|o| o.input_options.max_click_dist);
    let (pressed, released, down, touch, now, origin, latest, start) = ctx.input(|i| {
        let p = &i.pointer;
        (p.any_pressed(), p.any_released(), p.any_down(), i.any_touches(), i.time, p.press_origin(), p.latest_pos(), p.press_start_time())
    });
    // A new press starts over (state from an earlier one may linger).
    let mut hold = if pressed { None } else { ctx.data(|d| d.get_temp::<ReleaseHold>(key)) };
    // egui's own long touch (0.8 s) lets go of `resp`; the press is followed from its start.
    if hold.is_none() && touch && resp.is_pointer_button_down_on() {
        hold = origin.map(|origin| ReleaseHold { origin, start: start.unwrap_or(now), moved: false });
    }
    let mut hold = hold?;
    if down {
        if latest.is_some_and(|p| p.distance(hold.origin) > slop) {
            hold.moved = true;
        }
        ctx.data_mut(|d| d.insert_temp(key, hold));
        return None;
    }
    ctx.data_mut(|d| d.remove::<ReleaseHold>(key));
    (released && !hold.moved && now - hold.start >= theme::LONG_PRESS).then_some(hold.origin)
}

/// Shift+F10 pressed while `resp` has the focus: the keyboard's way to open its
/// [`choose_option`] menu (consumed, so it opens one menu). egui 0.35 has no key for the
/// keyboard's Menu key, so that key can't be read.
pub fn menu_key(resp: &Response) -> bool {
    resp.has_focus() && resp.ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10))
}

/// The menu of `resp`, opened by a touch as `open` says, headed `heading` (else "Choose
/// Option").
fn menu(resp: &Response, open: MenuOpen, heading: Option<&str>, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    let place = menu_place(resp, open);
    menu_draw(resp, place, heading, entries)
}

/// What [`menu_place`] decided for this frame's menu.
struct MenuPlace {
    /// Open, close or toggle it (`None`: as it was).
    cmd: Option<SetOpenCommand>,
    /// Whether a click outside it closes it.
    close: PopupCloseBehavior,
    /// Where it opens (a point), and on which side of it.
    at: Rect,
    align: RectAlign,
}

/// Whether `resp`'s menu opens or closes this frame (by a hold, a release, a key, a
/// right click or a tap, as `open` says), and where: at the press, within the safe area.
fn menu_place(resp: &Response, open: MenuOpen) -> MenuPlace {
    let ctx = &resp.ctx;
    let popup = Popup::default_response_id(resp);
    let hold = hold_id(resp);
    let tap_opens = matches!(open, MenuOpen::Tap | MenuOpen::Dropdown);
    let (down, pressed, released) = ctx.input(|i| (i.pointer.any_down(), i.pointer.any_pressed(), i.pointer.any_released()));
    // A new press starts over, in case no frame ran between the hold's release and it.
    let holding = !pressed && ctx.data(|d| d.get_temp::<bool>(hold)).unwrap_or(false);
    let on_release = if open == MenuOpen::OnRelease { released_still(resp) } else { None };
    let mut open_at = None;
    let mut started = false;
    let mut cmd = None;
    if let Some(at) = on_release.filter(|_| !holding) {
        // The release of a still hold: its menu, at the press, and no tap.
        ctx.data_mut(|d| d.insert_temp(hold, true));
        started = true;
        open_at = Some(at);
        cmd = Some(SetOpenCommand::Bool(true));
    } else if open != MenuOpen::OnRelease && !holding && held_still(resp) {
        ctx.data_mut(|d| d.insert_temp(hold, true));
        started = true;
        open_at = ctx.input(|i| i.pointer.press_origin());
        cmd = Some(SetOpenCommand::Bool(true));
    } else if open == MenuOpen::OnRelease && resp.long_touched() {
        // egui's own long touch, while the finger is down: the release decides.
    } else if menu_key(resp) {
        // The keyboard: under the widget, as a dropdown opens.
        open_at = Some(resp.rect.left_bottom());
        cmd = Some(SetOpenCommand::Bool(true));
    } else if resp.secondary_clicked() {
        // Also egui's own long-touch, which comes later than ours: keep the spot.
        if !holding {
            open_at = resp.interact_pointer_pos();
        }
        cmd = Some(SetOpenCommand::Bool(true));
    } else if resp.clicked() && !holding {
        if Popup::is_id_open(ctx, popup) {
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|d| d.insert_temp(closed_by_click_id(resp), pass));
        }
        if tap_opens {
            open_at = resp.interact_pointer_pos();
        }
        cmd = Some(if tap_opens { SetOpenCommand::Toggle } else { SetOpenCommand::Bool(false) });
    }
    if open == MenuOpen::Dropdown && cmd.is_some() {
        open_at = Some(resp.rect.left_bottom());
    }
    if let Some(at) = open_at {
        ctx.data_mut(|d| d.insert_temp(menu_pos_id(popup), at));
    }
    // The release of the hold must not close the menu it opened.
    let close = if (holding || started) && released { PopupCloseBehavior::IgnoreClicks } else { PopupCloseBehavior::CloseOnClick };
    if (holding || started) && released {
        ctx.request_repaint(); // so the next pass clears the flag
    } else if !(holding || started) || !down {
        ctx.data_mut(|d| d.remove::<bool>(hold));
    }
    let at = ctx.data(|d| d.get_temp(menu_pos_id(popup))).unwrap_or(resp.rect.center());
    let size = ctx.memory(|m| m.area_rect(popup)).map(|r| r.size());
    let (at, align) = place_popup(safe_rect(ctx), Rect::from_min_size(at, egui::Vec2::ZERO), 0.0, size);
    MenuPlace { cmd, close, at, align }
}

/// Draws `resp`'s menu where `place` says: `heading` (else "Choose Option"), the entries
/// and "Cancel". The entry picked, if one was.
fn menu_draw(resp: &Response, place: MenuPlace, heading: Option<&str>, entries: impl FnOnce() -> Vec<MenuEntry>) -> Option<usize> {
    let ctx = &resp.ctx;
    let popup = Popup::default_response_id(resp);
    let MenuPlace { cmd, close, at, align } = place;
    let mut picked = None;
    let menu = Popup::menu(resp)
        .open_memory(cmd)
        .close_behavior(close)
        .anchor(PopupAnchor::Position(at.min))
        .align(align)
        .align_alternatives(&[])
        .frame(dark_box());
    menu.show(|ui| {
        let mut rows = entries();
        debug_assert!(heading.is_some() || rows.iter().all(|e| !e.verb.ends_with('\u{2026}')), "a Choose Option entry with a \"…\": {rows:?}");
        let n = rows.len();
        rows.push(MenuEntry::new("Cancel", None));
        let f = font(ui, game_style());
        let pad = theme::SPACE_S;
        // A long entry wraps rather than running off the screen (the box's margin too).
        let text_max = popup_max_width(ctx) - 2.0 * (pad + theme::SPACE_XS);
        let galleys: Vec<_> = rows
            .iter()
            .map(|e| {
                let mut job = LayoutJob::default();
                let fmt = |color| TextFormat { font_id: f.clone(), color, ..Default::default() };
                let verb = if e.danger { theme::DANGER } else { theme::MENU_VERB };
                job.append(&e.verb, 0.0, fmt(verb));
                if let Some(t) = &e.target {
                    job.append(t, 6.0, fmt(theme::GOLD_INK));
                }
                job.wrap.max_width = text_max;
                ui.painter().layout_job(job)
            })
            .collect();
        let heading = heading.unwrap_or("Choose Option");
        // An account's long name wraps, as a long entry does.
        let head = wrapped_galley(ui, heading, font(ui, label_style()), text_max);
        let width = galleys.iter().map(|g| g.size().x).fold(head.size().x, f32::max) + pad * 2.0;
        let (hr, hresp) = ui.allocate_exact_size(vec2(width, head.size().y + theme::SPACE_M), Sense::hover());
        hresp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, heading));
        ui.painter().galley(pos2(hr.left() + pad, hr.center().y - head.size().y / 2.0), head, theme::LABEL);
        ui.painter().hline(hr.x_range(), hr.bottom() - 0.5, edge(theme::BORDER));
        for (i, g) in galleys.into_iter().enumerate() {
            let h = min_touch().max(theme::SPACE_XXL).max(g.size().y + theme::SPACE_S);
            let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            let row = ui.interact(rect, menu_row_id(popup, i), Sense::click());
            row.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, rows[i].label()));
            if row.hovered() {
                ui.painter().rect_filled(rect, 0.0, theme::HOVER_FILL);
            }
            let pos = pos2(rect.left() + pad, rect.center().y - g.size().y / 2.0);
            ui.painter().galley(pos, g, theme::TEXT);
            if row.clicked() && i < n {
                picked = Some(i);
            }
        }
    });
    picked
}

/// A tooltip for `resp`: a dark box with a gold title and the body below. Shown on
/// hover with a mouse, and on press-and-hold on touch unless the hold opened a
/// menu (call [`choose_option`] for `resp` first), until the finger lets go or
/// moves off. On touch `resp` must sense clicks.
pub fn tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, label_style(), body)
}

/// A [`tooltip`] whose title is data (an item's name): the readable sans.
pub fn item_tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, TextStyle::Body, body)
}

/// A [`tooltip`] whose title is a game word (a tag name): the game face.
pub fn game_tooltip(resp: Response, title: &str, body: &str) -> Response {
    any_tooltip(resp, title, game_style(), body)
}

/// Desktop: a [`tooltip`] naming what `resp` does with its keyboard shortcut, "Save
/// (Ctrl+S)" (`keys` as on Windows; macOS reads "⌘S"), or only `what` when `keys` is
/// empty (an icon button saying what it is for). On the phone, which has no shortcuts
/// and no hover, nothing.
pub(crate) fn shortcut_tip(resp: Response, what: &str, keys: &str) -> Response {
    if android_like() {
        return resp;
    }
    let title = match keys {
        "" => what.to_owned(),
        _ if cfg!(target_os = "macos") => format!("{what} ({})", keys.replace("Ctrl+", "\u{2318}")),
        _ => format!("{what} ({keys})"),
    };
    tooltip(resp, &title, "")
}

fn any_tooltip(resp: Response, title: &str, title_style: TextStyle, body: &str) -> Response {
    let ctx = resp.ctx.clone();
    let show = |t: egui::Tooltip| {
        let mut t = t;
        // egui gives a widget's tooltip the popup id of its menu; showing (or hiding)
        // the tooltip under that id would close a Choose Option menu just opened.
        t.popup = t.popup.id(resp.id.with("tooltip")).frame(dark_box());
        // Beside the widget, within the safe area where it fits.
        let size = ctx.memory(|m| m.area_rect(egui::Tooltip::tooltip_id(resp.id, 0))).map(|r| r.size());
        let (_, align) = place_popup(safe_rect(&ctx), resp.rect, theme::SPACE_XS, size);
        t.popup = t.popup.align(align).align_alternatives(&[]);
        t.show(|ui| {
            // Wraps within the screen (and stays compact on a wide one).
            let max = popup_max_width(ui.ctx()).min(TOOLTIP_MAX_W) - TOOLTIP_PAD;
            let g = wrapped_galley(ui, title, font(ui, title_style.clone()), max);
            let (r, t) = ui.allocate_exact_size(g.size() + vec2(8.0, 2.0), Sense::hover());
            t.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title));
            ui.painter().galley(r.min + vec2(4.0, 1.0), g, theme::GOLD_INK);
            if !body.is_empty() {
                let g = wrapped_galley(ui, body, font(ui, TextStyle::Body), max);
                let (r, _) = ui.allocate_exact_size(g.size() + vec2(8.0, 2.0), Sense::hover());
                ui.painter().galley(r.min + vec2(4.0, 0.0), g, theme::TEXT);
            }
        });
    };
    if !ctx.input(|i| i.has_touch_screen()) {
        if !menu_open(&resp) {
            show(egui::Tooltip::for_enabled(&resp));
        }
        return resp;
    }
    let key = resp.id.with("held-tooltip");
    // Once the finger has left the slop the tooltip is off for the rest of the press,
    // though it comes back to where it began.
    let left = resp.id.with("tooltip-left");
    let down = ctx.input(|i| i.pointer.any_down());
    if !down {
        ctx.data_mut(|d| d.remove::<bool>(left));
    }
    let menu_open = Popup::is_id_open(&ctx, Popup::default_response_id(&resp));
    if held_still(&resp) && !menu_open && !ctx.data(|d| d.get_temp::<bool>(left)).unwrap_or(false) {
        ctx.data_mut(|d| d.insert_temp(key, true));
    }
    if ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false) {
        // Until the finger lets go, or moves off (a held draggable then drags).
        let slop = ctx.options(|o| o.input_options.max_click_dist);
        let still = ctx.input(|i| match (i.pointer.press_origin(), i.pointer.latest_pos()) {
            (Some(a), Some(b)) => a.distance(b) <= slop,
            _ => true,
        });
        if down && still {
            show(egui::Tooltip::for_widget(&resp));
        } else {
            ctx.data_mut(|d| {
                d.remove::<bool>(key);
                if down {
                    d.insert_temp(left, true);
                }
            });
        }
    }
    resp
}
