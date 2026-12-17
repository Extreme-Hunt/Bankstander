//! Shared styled components (Scim.GG recipes, see `ui::theme`) used by every screen.
//! Each is a thin painter over egui.
//!
//! In parts: [`touch`] sizes, [`chip`]s and option rows, [`button`]s, [`dialog`]s, Choose
//! Option [`menu`]s and tooltips, the [`drag`] gesture, [`nav`]igation and item [`slot`]s.
//! Everything is re-exported here, so callers name `widgets::…`.

mod touch;
mod chip;
mod button;
mod dialog;
mod menu;
mod drag;
mod nav;
mod slot;
#[cfg(test)]
mod tests;

pub(crate) use touch::*;
pub(crate) use chip::*;
pub(crate) use button::*;
pub(crate) use dialog::*;
pub(crate) use menu::*;
pub(crate) use drag::*;
pub(crate) use nav::*;
pub(crate) use slot::*;

use std::sync::Arc;

use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Color32, FontId, Frame, Galley, Margin, Pos2, Rect, Response, Sense, Stroke, TextFormat, TextStyle, Ui,
};

use crate::ui::theme::{self, label_style};

/// The font of `style`; the default proportional font if `install_fonts` hasn't run.
fn font(ui: &Ui, style: TextStyle) -> FontId {
    ui.style().text_styles.get(&style).cloned().unwrap_or_else(|| FontId::proportional(theme::BODY_SIZE))
}

fn edge(c: Color32) -> Stroke {
    Stroke::new(1.0, c)
}

/// One line of text, coloured when painted (`painter.galley(pos, g, colour)`).
fn galley(ui: &Ui, text: &str, font: FontId, letter_spacing: f32) -> Arc<Galley> {
    let format = TextFormat { font_id: font, color: Color32::PLACEHOLDER, extra_letter_spacing: letter_spacing, ..Default::default() };
    ui.painter().layout_job(LayoutJob::single_section(text.to_owned(), format))
}

/// Text wrapped to `width` (a word longer than that is broken), coloured when painted.
fn wrapped_galley(ui: &Ui, text: &str, font: FontId, width: f32) -> Arc<Galley> {
    let format = TextFormat { font_id: font, color: Color32::PLACEHOLDER, ..Default::default() };
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    job.wrap.max_width = width.max(1.0);
    ui.painter().layout_job(job)
}

fn centred(rect: Rect, g: &Galley) -> Pos2 {
    rect.center() - g.size() / 2.0
}

/// A section title: `label` style, as written (sentence case).
fn section_title(ui: &mut Ui, text: &str, color: Color32) {
    let g = galley(ui, text, font(ui, label_style()), 0.0);
    let (rect, _) = ui.allocate_exact_size(g.size(), Sense::hover());
    ui.painter().galley(rect.min, g, color);
}

/// A framed section: PANEL fill, 1px BORDER, optional title.
pub fn panel(ui: &mut Ui, title: Option<&str>, add: impl FnOnce(&mut Ui)) -> Response {
    Frame::new()
        .fill(theme::PANEL)
        .stroke(edge(theme::BORDER))
        .corner_radius(theme::RADIUS)
        .inner_margin(Margin::symmetric(theme::SPACE_M as i8, theme::SPACE_S as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(t) = title {
                section_title(ui, t, theme::LABEL);
                ui.add_space(theme::SPACE_XS);
            }
            add(ui);
        })
        .response
}

/// A message in place of a screen's editor (nothing open, or the file can't be shown).
pub fn note(ui: &mut Ui, text: egui::RichText) {
    Frame::new().inner_margin(Margin::same(theme::SPACE_M as i8)).show(ui, |ui| {
        ui.label(text);
    });
}

/// Small muted text: a hint or a detail line.
pub fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).small().color(theme::MUTED));
}
