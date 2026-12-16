//! The look: Scim.GG's warm-brown tokens (see
//! `docs/superpowers/specs/references/scim-design-tokens.md`), 1px borders, 2px corners,
//! and the fonts. Original colours only; no Jagex interface art.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Shadow, Stroke, TextStyle,
};

// Surfaces.
pub const BG: Color32 = Color32::from_rgb(0x18, 0x14, 0x10);
pub const PANEL: Color32 = Color32::from_rgb(0x22, 0x1c, 0x14);
pub const BAR: Color32 = Color32::from_rgb(0x2a, 0x22, 0x1a);
pub const INSET: Color32 = Color32::from_rgb(0x0c, 0x0a, 0x06);
// Edges and hover.
pub const BORDER: Color32 = Color32::from_rgb(0x3e, 0x34, 0x28);
pub const HOVER_FILL: Color32 = Color32::from_rgb(0x3e, 0x38, 0x28);
pub const HOVER_EDGE: Color32 = Color32::from_rgb(0x6a, 0x5e, 0x4e);
// Ink.
pub const TEXT: Color32 = Color32::from_rgb(0xd3, 0xc2, 0xa3);
pub const LABEL: Color32 = Color32::from_rgb(0xc3, 0xa7, 0x77);
pub const MUTED: Color32 = Color32::from_rgb(0x9c, 0x87, 0x68);
/// Titles and open sections.
pub const HEADING: Color32 = Color32::from_rgb(0xe2, 0xce, 0xa3);
// Accent.
pub const GOLD: Color32 = Color32::from_rgb(0xcf, 0x8a, 0x3e);
pub const GOLD_INK: Color32 = Color32::from_rgb(0xe0, 0xa3, 0x5c);
pub const SELECTED_FILL: Color32 = Color32::from_rgb(0x35, 0x2c, 0x21);
// Primary button (one per view).
pub const PRIMARY_FILL: Color32 = Color32::from_rgb(0x31, 0x29, 0x20);
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0x3e, 0x34, 0x25);
pub const PRIMARY_EDGE: Color32 = Color32::from_rgb(0x9a, 0x85, 0x62);
pub const PRIMARY_TOP: Color32 = Color32::from_rgb(0xb7, 0x9d, 0x70);
// Status.
/// Error and refusal ink, and a destructive button's edge. It reads at 4.5:1 or better on
/// the plain surfaces and on DANGER_FILL, but not on HOVER_FILL, SELECTED_FILL or
/// DANGER_HOVER, so it is never text on those: rows don't turn red, and a hovered
/// destructive button's text is HEADING.
pub const DANGER: Color32 = Color32::from_rgb(0xcf, 0x71, 0x5f);
/// A destructive button's fill, and when hovered.
pub const DANGER_FILL: Color32 = Color32::from_rgb(0x3a, 0x1d, 0x16);
pub const DANGER_HOVER: Color32 = Color32::from_rgb(0x4d, 0x25, 0x1c);
pub const SUCCESS: Color32 = Color32::from_rgb(0x86, 0xb4, 0x6e);

/// Muted ink for text on a row that may be `hot` (hovered or selected): MUTED reads at
/// 4.5:1 or better on the plain surfaces but not on HOVER_FILL or SELECTED_FILL, where
/// the palette's next ink up, LABEL, does.
pub fn muted_on(hot: bool) -> Color32 {
    if hot {
        LABEL
    } else {
        MUTED
    }
}
/// Grimy herb labels (a leafy green that reads on the dark slots; RuneLite has none).
pub const GRIMY: Color32 = Color32::from_rgb(0x7f, 0xd0, 0x5c);
pub const WARNING: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x4a);
/// Choose Option menu and tooltips: a near-black box.
pub const MENU_FILL: Color32 = Color32::from_rgb(0x14, 0x11, 0x0c);
/// Verb ink in the Choose Option menu.
pub const MENU_VERB: Color32 = Color32::WHITE;
/// Modal backdrop, `rgba(8,6,4,.72)`.
pub const BACKDROP: Color32 = Color32::from_rgba_premultiplied(6, 4, 3, 184);
/// The hard text shadow under labels, buttons and titles.
pub const SHADOW: Color32 = Color32::BLACK;
/// Soft glow around a selected slot (`0 0 10px` gold).
pub const GLOW: Color32 = Color32::from_rgba_premultiplied(48, 32, 14, 60);

pub const RADIUS: u8 = 2;
/// Minimum size of anything tappable, in points (applied on Android).
pub const TOUCH: f32 = 48.0;
/// Seconds a touch is held still before it counts as a long-press (menu or tooltip).
/// Detected by `widgets` itself; egui's click timing is left at its default.
pub const LONG_PRESS: f64 = 0.5;
/// Seconds a touch is held still before it may drag what it is on (see
/// `widgets::drag_gesture`); a move before that scrolls.
pub const DRAG_HOLD: f64 = 0.25;

// Text sizes (points). The fallback fonts use these as they are; the RuneScape faces are
// snapped to the nearest crisp size (see `crisp_size`).
pub const TITLE_SIZE: f32 = 22.0;
pub const LABEL_SIZE: f32 = 16.0;
pub const BODY_SIZE: f32 = 15.0;
pub const SMALL_SIZE: f32 = 12.0;

const PIXELIFY: &[u8] = include_bytes!("../../assets/fonts/PixelifySans-Regular.ttf");

/// Font units per em of the RuneScape faces (`osrs_fonts`): one unit is one pixel.
pub const RS_EM_UNITS: f32 = 16.0;

/// RuneScape fonts built on the device (Task 10c); `None` uses the fallbacks.
#[derive(Debug, Clone, Default)]
pub struct RsFonts {
    pub plain11: Option<Vec<u8>>,
    pub plain12: Option<Vec<u8>>,
    pub bold12: Option<Vec<u8>>,
    pub quill8: Option<Vec<u8>>,
}

impl RsFonts {
    /// How many of the four faces are present.
    pub fn count(&self) -> usize {
        [&self.plain11, &self.plain12, &self.bold12, &self.quill8].iter().filter(|f| f.is_some()).count()
    }
}

/// The crisp point size nearest `target_pt` for a RuneScape face.
///
/// The rule: the faces are outlines of pixel bitmaps on a 16-unit em (one unit = one
/// bitmap pixel), so every edge lands on a physical pixel only when the em is a whole
/// multiple of 16 physical pixels: `size_pt * pixels_per_point = 16 * k`, k = 1, 2, 3...
/// We take the k nearest `target_pt` (at least 1), so `size_pt = 16 * k / pixels_per_point`.
/// The sizes change with `pixels_per_point`, so they are recomputed when it changes.
/// At a fractional scale (Windows 125%) the pixel grid still fits; only the window
/// layout in points gets odd sizes.
pub fn crisp_size(target_pt: f32, pixels_per_point: f32) -> f32 {
    let k = (target_pt * pixels_per_point / RS_EM_UNITS).round().max(1.0);
    RS_EM_UNITS * k / pixels_per_point
}

pub fn label_style() -> TextStyle {
    TextStyle::Name("label".into())
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

/// Font definitions: four named families, each RuneScape font first (if built), then
/// Pixelify Sans for titles and labels, then egui's default proportional chain.
fn definitions(rs: &RsFonts) -> FontDefinitions {
    let mut defs = FontDefinitions::default();
    defs.font_data.insert("pixelify".into(), Arc::new(FontData::from_static(PIXELIFY)));
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let chains: [(&str, &str, &Option<Vec<u8>>, bool); 4] = [
        ("title", "rs_quill8", &rs.quill8, true),
        ("label", "rs_bold12", &rs.bold12, true),
        ("body", "rs_plain12", &rs.plain12, false),
        ("small", "rs_plain11", &rs.plain11, false),
    ];
    for (fam, key, bytes, pixel) in chains {
        let mut chain = Vec::new();
        if let Some(b) = bytes {
            // No hinting and no subpixel shifts: the outlines are already on the pixel grid.
            let tweak = FontTweak { hinting: Some(false), subpixel_binning: Some(false), ..Default::default() };
            defs.font_data.insert(key.into(), Arc::new(FontData::from_owned(b.clone()).tweak(tweak)));
            chain.push(key.to_string());
        }
        if pixel {
            chain.push("pixelify".to_string());
        }
        chain.extend(fallback.iter().cloned());
        defs.families.insert(family(fam), chain);
    }
    defs
}

/// Installs the fonts and maps the text styles onto them, sized for the current scale.
pub fn install_fonts(ctx: &egui::Context, rs: &RsFonts) {
    ctx.set_fonts(definitions(rs));
    size_text(ctx, rs);
}

/// Text style sizes: a family led by a RuneScape face gets the crisp size nearest its
/// target (`crisp_size`); a fallback family keeps the target as it is.
pub fn text_styles(rs: &RsFonts, pixels_per_point: f32) -> std::collections::BTreeMap<TextStyle, FontId> {
    let size = |target: f32, face: &Option<Vec<u8>>| match face {
        Some(_) => crisp_size(target, pixels_per_point),
        None => target,
    };
    let body = FontId::new(size(BODY_SIZE, &rs.plain12), family("body"));
    [
        (TextStyle::Heading, FontId::new(size(TITLE_SIZE, &rs.quill8), family("title"))),
        (label_style(), FontId::new(size(LABEL_SIZE, &rs.bold12), family("label"))),
        (TextStyle::Body, body.clone()),
        (TextStyle::Button, body),
        (TextStyle::Small, FontId::new(size(SMALL_SIZE, &rs.plain11), family("small"))),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into()
}

/// Re-applies the text sizes for the current `pixels_per_point` (call when it changes).
pub fn size_text(ctx: &egui::Context, rs: &RsFonts) {
    let styles = text_styles(rs, ctx.pixels_per_point());
    ctx.all_styles_mut(|s| s.text_styles = styles.clone());
}

/// Applies the palette and the shape (1px borders, 2px corners, no blur).
pub fn apply(ctx: &egui::Context) {
    let r = CornerRadius::same(RADIUS);
    let edge = |c| Stroke::new(1.0, c);
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = INSET;
    v.faint_bg_color = BG;
    v.code_bg_color = INSET;
    v.weak_text_color = Some(MUTED);
    v.hyperlink_color = GOLD_INK;
    v.warn_fg_color = WARNING;
    v.error_fg_color = DANGER;
    v.window_stroke = edge(BORDER);
    v.window_corner_radius = r;
    v.menu_corner_radius = r;
    v.window_shadow = Shadow { offset: [0, 16], blur: 32, spread: 0, color: Color32::from_black_alpha(150) };
    v.popup_shadow = Shadow { offset: [0, 4], blur: 8, spread: 0, color: Color32::from_black_alpha(110) };
    v.selection.bg_fill = SELECTED_FILL;
    v.selection.stroke = edge(GOLD);
    v.text_cursor.stroke = edge(GOLD_INK);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = PANEL;
    w.noninteractive.weak_bg_fill = PANEL;
    w.noninteractive.bg_stroke = edge(BORDER);
    w.noninteractive.fg_stroke = edge(TEXT);
    w.inactive.bg_fill = BG;
    w.inactive.weak_bg_fill = BG;
    w.inactive.bg_stroke = edge(BORDER);
    w.inactive.fg_stroke = edge(LABEL);
    w.hovered.bg_fill = HOVER_FILL;
    w.hovered.weak_bg_fill = HOVER_FILL;
    w.hovered.bg_stroke = edge(HOVER_EDGE);
    w.hovered.fg_stroke = edge(GOLD_INK);
    w.active.bg_fill = INSET;
    w.active.weak_bg_fill = INSET;
    w.active.bg_stroke = edge(GOLD);
    w.active.fg_stroke = edge(GOLD_INK);
    w.open.bg_fill = SELECTED_FILL;
    w.open.weak_bg_fill = SELECTED_FILL;
    w.open.bg_stroke = edge(HOVER_EDGE);
    w.open.fg_stroke = edge(GOLD_INK);
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.corner_radius = r;
        s.expansion = 0.0;
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.visuals = v.clone();
        s.spacing.interact_size.y = s.spacing.interact_size.y.max(crate::ui::widgets::min_touch());
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.window_margin = egui::Margin::same(12);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.interaction.tooltip_delay = 0.4;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_is_48() {
        assert_eq!(TOUCH, 48.0, "48 dp minimum touch target on the phone");
    }

    /// WCAG contrast ratio of two opaque colours.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let lum = |c: Color32| {
            let ch = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// T8: muted text stays at WCAG AA (4.5:1) on every surface it is drawn on, hover and
    /// selected fills included.
    #[test]
    fn muted_text_reads_at_aa_on_every_fill() {
        for fill in [BG, PANEL, BAR, INSET] {
            assert!(contrast(muted_on(false), fill) >= 4.5, "{fill:?}");
        }
        for fill in [HOVER_FILL, SELECTED_FILL] {
            assert!(contrast(MUTED, fill) < 4.5, "why muted_on exists");
            assert!(contrast(muted_on(true), fill) >= 4.5, "{fill:?}");
        }
    }

    /// DANGER is text only where it reads at AA; a destructive button's own text is
    /// HEADING, hovered or not.
    #[test]
    fn danger_text_reads_at_aa_where_it_is_used() {
        for fill in [BG, PANEL, BAR, INSET, DANGER_FILL] {
            assert!(contrast(DANGER, fill) >= 4.5, "{fill:?}");
        }
        for fill in [HOVER_FILL, SELECTED_FILL, DANGER_HOVER] {
            assert!(contrast(DANGER, fill) < 4.5, "why DANGER is never text on {fill:?}");
        }
        for fill in [DANGER_FILL, DANGER_HOVER] {
            assert!(contrast(HEADING, fill) >= 4.5, "{fill:?}");
        }
    }

    fn families(ctx: &egui::Context) -> std::collections::BTreeMap<FontFamily, Vec<String>> {
        // Fonts set with `set_fonts` take effect at the start of the next pass.
        let _ = ctx.run_ui(Default::default(), |_| {});
        ctx.fonts(|f| f.definitions().families.clone())
    }

    #[test]
    fn apply_sets_palette() {
        let ctx = egui::Context::default();
        apply(&ctx);
        let v = ctx.global_style().visuals.clone();
        assert_eq!(v.panel_fill, PANEL);
        assert_eq!(v.window_fill, PANEL);
        assert_eq!(v.extreme_bg_color, INSET);
        assert_eq!(v.widgets.noninteractive.bg_stroke, Stroke::new(1.0, BORDER));
        assert_eq!(v.selection.stroke.color, GOLD);
    }

    #[test]
    fn install_fonts_without_rs_uses_fallbacks() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, &RsFonts::default());
        let fams = families(&ctx);
        for name in ["title", "label", "body", "small"] {
            assert!(fams.contains_key(&family(name)), "missing family {name}");
        }
        assert_eq!(fams[&family("label")][0], "pixelify");
        assert_eq!(fams[&family("title")][0], "pixelify");
        let prop = &fams[&FontFamily::Proportional];
        assert_eq!(&fams[&family("body")], prop, "body falls straight back to the default");
        assert_eq!(ctx.global_style().text_styles[&label_style()].family, family("label"));
        assert_eq!(ctx.global_style().text_styles[&TextStyle::Heading].family, family("title"));
    }

    #[test]
    fn install_fonts_with_rs_puts_rs_first() {
        let ctx = egui::Context::default();
        let rs = RsFonts { bold12: Some(PIXELIFY.to_vec()), plain12: Some(PIXELIFY.to_vec()), ..Default::default() };
        install_fonts(&ctx, &rs);
        let fams = families(&ctx);
        assert_eq!(fams[&family("label")][..2], ["rs_bold12", "pixelify"]);
        assert_eq!(fams[&family("body")][0], "rs_plain12");
        assert_eq!(fams[&family("title")][0], "pixelify", "no Quill 8: Pixelify first");
    }

    #[test]
    fn crisp_sizes_are_whole_em_multiples_in_pixels() {
        for ppp in [1.0, 1.25, 1.5, 2.0, 2.625, 3.0] {
            for target in [SMALL_SIZE, BODY_SIZE, LABEL_SIZE, TITLE_SIZE] {
                let px = crisp_size(target, ppp) * ppp;
                assert!((px / RS_EM_UNITS - (px / RS_EM_UNITS).round()).abs() < 1e-4, "{target}pt at {ppp}: {px}px");
                assert!(px >= RS_EM_UNITS);
            }
        }
        assert_eq!(crisp_size(BODY_SIZE, 1.0), 16.0);
        assert_eq!(crisp_size(BODY_SIZE, 2.0), 16.0);
        assert_eq!(crisp_size(TITLE_SIZE, 2.0), 24.0);
        assert_eq!(crisp_size(BODY_SIZE, 3.0), 16.0);
    }

    #[test]
    fn rs_faces_get_crisp_sizes_and_fallbacks_keep_theirs() {
        let rs = RsFonts { plain12: Some(Vec::new()), ..Default::default() };
        let st = text_styles(&rs, 2.0);
        assert_eq!(st[&TextStyle::Body].size, crisp_size(BODY_SIZE, 2.0));
        assert_eq!(st[&TextStyle::Heading].size, TITLE_SIZE, "Pixelify title keeps its size");
        assert_eq!(st[&label_style()].size, LABEL_SIZE);
    }
}
