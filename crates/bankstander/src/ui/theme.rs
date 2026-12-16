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
// The bank's sunken cells (grid and tag strip), as in RS3's bank: a fill a little darker
// than PANEL, a dark top/left edge and a light bottom/right one.
pub const SLOT_FILL: Color32 = Color32::from_rgb(0x19, 0x14, 0x0e);
pub const SLOT_SHADE: Color32 = Color32::from_rgb(0x0a, 0x08, 0x05);
/// 1.8:1 on PANEL: the cell's visible outline.
pub const SLOT_LIGHT: Color32 = Color32::from_rgb(0x52, 0x45, 0x34);
// Edges and hover.
/// Passive frames (panels, cards, dividers).
pub const BORDER: Color32 = Color32::from_rgb(0x3e, 0x34, 0x28);
/// Edges of controls (buttons, inputs, chips): 3:1 or better on BG and PANEL.
pub const EDGE_CONTROL: Color32 = Color32::from_rgb(0x7a, 0x6a, 0x52);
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
pub const PRIMARY_FILL: Color32 = Color32::from_rgb(0x5a, 0x3d, 0x1c);
pub const PRIMARY_HOVER: Color32 = Color32::from_rgb(0x6a, 0x4a, 0x24);
pub const PRIMARY_EDGE: Color32 = GOLD;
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
/// A disabled control's ink (about 2.9:1, on purpose: it reads as unavailable).
pub const DISABLED_INK: Color32 = Color32::from_rgb(0x6a, 0x5e, 0x4e);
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
/// Watered tree seedling labels (a water blue; RuneLite has none).
pub const WATERED: Color32 = Color32::from_rgb(0x6f, 0xb8, 0xe8);
/// Warnings, and the unsaved-changes pill's ink.
pub const WARNING: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x4a);
/// The unsaved-changes pill's fill (WARNING on it reads at AA).
pub const UNSAVED_FILL: Color32 = Color32::from_rgb(0x3a, 0x2e, 0x12);
/// Choose Option menu and tooltips: a near-black box.
pub const MENU_FILL: Color32 = Color32::from_rgb(0x14, 0x11, 0x0c);
/// Verb ink in the Choose Option menu.
pub const MENU_VERB: Color32 = Color32::WHITE;
/// Modal backdrop, `rgba(8,6,4,.72)`.
pub const BACKDROP: Color32 = Color32::from_rgba_premultiplied(6, 4, 3, 184);
/// The hard 1 px text shadow, on imagery only (herb labels, grid overlays).
pub const SHADOW: Color32 = Color32::BLACK;
/// Soft glow around a selected slot (`0 0 10px` gold).
pub const GLOW: Color32 = Color32::from_rgba_premultiplied(48, 32, 14, 60);

pub const RADIUS: u8 = 2;
/// Minimum size of anything tappable, in points (applied on Android).
pub const TOUCH: f32 = 48.0;
/// The band of a wrapped row of chips or filter pills, and of a swap card's name, on the
/// phone: their hit slots fill it, side by side, never overlapping (`widgets::row_touch`).
pub const TOUCH_ROW: f32 = 40.0;
/// Seconds a touch is held still before it counts as a long-press (menu or tooltip).
/// Detected by `widgets` itself; egui's click timing is left at its default.
pub const LONG_PRESS: f64 = 0.5;
/// Seconds a touch is held still before it may drag what it is on (see
/// `widgets::drag_gesture`); a move before that scrolls.
pub const DRAG_HOLD: f64 = 0.25;

// Spacing: a 4-point scale.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_S: f32 = 8.0;
pub const SPACE_M: f32 = 12.0;
pub const SPACE_L: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_XXL: f32 = 32.0;

// Compact controls (painted heights on the phone; a control's hit slot stays at least
// `TOUCH`; see `widgets::painted_h`).
/// Chips, filter pills, the unsaved pill.
pub const CONTROL_S: f32 = 28.0;
/// The boxed icon buttons (back, undo, more), painted square.
pub const CONTROL_M: f32 = 32.0;
/// Text buttons and option rows.
pub const CONTROL_L: f32 = 36.0;

// Text sizes (points). Noto Sans uses these as they are; the RuneScape faces are snapped
// to a crisp size (see `crisp_size`).
pub const TITLE_SIZE: f32 = 22.0;
pub const LABEL_SIZE: f32 = 16.0;
pub const BODY_SIZE: f32 = 15.0;
/// Meta text (counts, timestamps, hints): at least 13 pt.
pub const SMALL_SIZE: f32 = 13.0;
/// Text painted over item sprites (herb labels, overlays).
pub const OVERLAY_SIZE: f32 = 12.0;

/// The app's plain font: Noto Sans Regular (OFL 1.1, bundled). Every text is in it when
/// "Font" is Noto Sans or the RuneScape fonts aren't built, and it is the per-glyph
/// fallback under the RuneScape faces.
const NOTO_SANS: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");
/// Symbols neither face has: the ⚙ and ⏷ of the chrome (emoji-icon-font, MIT) and emoji
/// in names typed by the user (Noto Emoji, OFL 1.1), as egui's default fonts had them.
const EMOJI_ICONS: &[u8] = include_bytes!("../../assets/fonts/emoji-icon-font.ttf");
const NOTO_EMOJI: &[u8] = include_bytes!("../../assets/fonts/NotoEmoji-Regular.ttf");

/// The plain chain: Noto Sans, then the symbol fonts.
const PLAIN: [&str; 3] = ["noto_sans", "noto_emoji", "emoji_icons"];

/// Font units per em of the RuneScape faces (`osrs_fonts`): one unit is one pixel.
pub const RS_EM_UNITS: f32 = 16.0;

/// Settings > Display > "Font": the RuneScape faces (the default) or Noto Sans for every
/// text. Android's native text fields keep the system font either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontChoice {
    #[default]
    RuneScape,
    NotoSans,
}

/// RuneScape fonts built on the device (Task 10c); `None` uses Noto Sans.
#[derive(Debug, Clone, Default)]
pub struct RsFonts {
    pub plain11: Option<Vec<u8>>,
    pub plain12: Option<Vec<u8>>,
    pub bold12: Option<Vec<u8>>,
    pub quill8: Option<Vec<u8>>,
}

impl RsFonts {
    /// How many of the four faces are present.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        [&self.plain11, &self.plain12, &self.bold12, &self.quill8].iter().filter(|f| f.is_some()).count()
    }

    /// Whether the faces the text roles use (Plain 11, Plain 12, Bold 12) are all there
    /// and parse: only then can "Font: RuneScape" apply.
    pub fn usable(&self) -> bool {
        [&self.plain11, &self.plain12, &self.bold12].iter().all(|f| f.as_deref().is_some_and(osrs_fonts::font_parses))
    }
}

/// Whether the text is in the RuneScape faces: chosen, and all usable (else Noto Sans,
/// whatever the choice).
pub fn rs_in_use(rs: &RsFonts, choice: FontChoice) -> bool {
    choice == FontChoice::RuneScape && rs.usable()
}

/// The point size of a RuneScape face for a text role of `target_pt` (its Noto Sans
/// size), on a screen of `native_ppp` physical pixels per point before Interface size.
///
/// The faces are outlines of pixel bitmaps on a 16-unit em (one unit = one bitmap
/// pixel), so every edge lands on a physical pixel only when the em is a whole multiple
/// of 16 physical pixels: `size_pt * native_ppp = 16 * k`, k = 1, 2, 3... We take the
/// smallest such size not below the target, so the text is never smaller than in Noto
/// Sans, unless that is more than a quarter above it: then the one below (at least 1).
/// On the desktop (1 px per point) every role is 16 pt (titles too: 32 would be 45 %
/// over their 22); on the phone (x2.625) body, buttons, game words and labels are
/// 18.3 pt, titles 24.4 pt, meta text and overlays 12.2 pt.
///
/// Interface size is not in `native_ppp`: it scales these sizes by exactly its factor
/// (egui's zoom), so the text stays crisp at 100 % and 200 % and is a little soft at
/// 125 % and 150 %. The sizes change with `native_ppp`, so they are recomputed when it
/// changes.
pub fn crisp_size(target_pt: f32, native_ppp: f32) -> f32 {
    let target_px = target_pt * native_ppp;
    let up = (target_px / RS_EM_UNITS).ceil().max(1.0);
    let k = if RS_EM_UNITS * up <= 1.25 * target_px { up } else { (up - 1.0).max(1.0) };
    RS_EM_UNITS * k / native_ppp
}

/// The physical pixels per point of the screen, before Interface size (egui's zoom).
pub fn native_ppp(ctx: &egui::Context) -> f32 {
    ctx.pixels_per_point() / ctx.zoom_factor()
}

/// Chrome: buttons, tabs, screen and section titles (Bold 12).
pub fn label_style() -> TextStyle {
    TextStyle::Name("label".into())
}

/// Game words: swap chips and option rows, tag names, the Choose Option menu (Plain 12).
pub fn game_style() -> TextStyle {
    TextStyle::Name("game".into())
}

/// Text over item sprites: herb labels and overlays (Plain 11).
pub fn overlay_style() -> TextStyle {
    TextStyle::Name("overlay".into())
}

fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

/// The families by role, and the RuneScape face each leads with when those are in use:
/// titles, chrome and buttons in Bold 12, body, game words and monospace in Plain 12,
/// meta text and overlays in Plain 11.
const ROLES: [(&str, &str); 6] =
    [("title", "rs_bold12"), ("label", "rs_bold12"), ("game", "rs_plain12"), ("body", "rs_plain12"), ("small", "rs_plain11"), ("overlay", "rs_plain11")];

/// Font definitions: Noto Sans and the symbol fonts; with the RuneScape faces in use
/// (`rs_in_use`) each role's family leads with its face, falling back per glyph to the
/// plain chain (so "…", "⏷" and the like come from it); else every family is the plain
/// chain. egui's own Proportional and Monospace are the plain chain too.
fn definitions(rs: &RsFonts, choice: FontChoice) -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    // The symbol fonts scaled down as egui's own defaults have them.
    let scaled = |scale| FontTweak { scale, ..Default::default() };
    defs.font_data.insert("noto_sans".into(), Arc::new(FontData::from_static(NOTO_SANS)));
    defs.font_data.insert("noto_emoji".into(), Arc::new(FontData::from_static(NOTO_EMOJI).tweak(scaled(0.81))));
    defs.font_data.insert("emoji_icons".into(), Arc::new(FontData::from_static(EMOJI_ICONS).tweak(scaled(0.90))));
    let plain: Vec<String> = PLAIN.iter().map(|s| s.to_string()).collect();
    defs.families.insert(FontFamily::Proportional, plain.clone());
    defs.families.insert(FontFamily::Monospace, plain.clone());
    let on = rs_in_use(rs, choice);
    if on {
        // No hinting and no subpixel shifts: the outlines are already on the pixel grid.
        let tweak = FontTweak { hinting: Some(false), subpixel_binning: Some(false), ..Default::default() };
        for (key, bytes) in [("rs_plain11", &rs.plain11), ("rs_plain12", &rs.plain12), ("rs_bold12", &rs.bold12)] {
            if let Some(b) = bytes {
                defs.font_data.insert(key.into(), Arc::new(FontData::from_owned(b.clone()).tweak(tweak.clone())));
            }
        }
    }
    for (fam, face) in ROLES {
        let mut chain = if on { vec![face.to_string()] } else { Vec::new() };
        chain.extend(plain.iter().cloned());
        defs.families.insert(family(fam), chain);
    }
    defs
}

/// Installs the fonts for `choice` and maps the text styles onto them, sized for the
/// current scale.
pub fn install_fonts(ctx: &egui::Context, rs: &RsFonts, choice: FontChoice) {
    ctx.set_fonts(definitions(rs, choice));
    size_text(ctx, rs, choice);
}

/// Text style sizes, in points (Interface size scales them all alike): with the RuneScape
/// faces in use each gets its crisp size for its target (`crisp_size`) at `native_ppp`;
/// in Noto Sans the targets as they are.
pub fn text_styles(rs: &RsFonts, choice: FontChoice, native_ppp: f32) -> std::collections::BTreeMap<TextStyle, FontId> {
    let on = rs_in_use(rs, choice);
    let size = |target: f32| if on { crisp_size(target, native_ppp) } else { target };
    let id = |target: f32, fam: &str| FontId::new(size(target), family(fam));
    [
        (TextStyle::Heading, id(TITLE_SIZE, "title")),
        (label_style(), id(LABEL_SIZE, "label")),
        (game_style(), id(BODY_SIZE, "game")),
        (overlay_style(), id(OVERLAY_SIZE, "overlay")),
        (TextStyle::Body, id(BODY_SIZE, "body")),
        (TextStyle::Button, id(BODY_SIZE, "body")),
        (TextStyle::Small, id(SMALL_SIZE, "small")),
        (TextStyle::Monospace, id(SMALL_SIZE, "body")),
    ]
    .into()
}

/// Re-applies the text sizes for the screen's scale (call when [`native_ppp`] changes).
pub fn size_text(ctx: &egui::Context, rs: &RsFonts, choice: FontChoice) {
    let styles = text_styles(rs, choice, native_ppp(ctx));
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
    w.inactive.bg_stroke = edge(EDGE_CONTROL);
    w.inactive.fg_stroke = edge(LABEL);
    w.hovered.bg_fill = HOVER_FILL;
    w.hovered.weak_bg_fill = HOVER_FILL;
    w.hovered.bg_stroke = edge(LABEL);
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
        s.spacing.item_spacing = egui::vec2(SPACE_S, SPACE_S);
        s.spacing.button_padding = egui::vec2(SPACE_M, SPACE_XS);
        s.spacing.window_margin = egui::Margin::same(SPACE_M as i8);
        s.spacing.menu_margin = egui::Margin::same(SPACE_S as i8);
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

    /// The bank's sunken cells: a fill a little darker than the panel, a dark top/left
    /// edge and a light bottom/right one. On the panel this dark, no darker edge can
    /// reach 1.5:1 (black is 1.24:1), so the light edge carries the cell's outline. The
    /// gold selection box stays well apart from all three.
    #[test]
    fn slot_cells_read_on_the_panel() {
        let lum = |c: Color32| contrast(c, Color32::BLACK);
        assert!(lum(SLOT_SHADE) < lum(SLOT_FILL) && lum(SLOT_FILL) < lum(PANEL), "sunken: darker than the panel, its shade darker still");
        assert!(contrast(SLOT_LIGHT, PANEL) >= 1.5, "{}", contrast(SLOT_LIGHT, PANEL));
        assert!(contrast(SLOT_LIGHT, SLOT_SHADE) >= 2.0, "a visible bevel");
        for c in [SLOT_FILL, SLOT_SHADE, SLOT_LIGHT] {
            assert!(contrast(GOLD, c) >= 3.0, "{c:?}");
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

    /// Every RuneScape face "built" (the test face stands in for each).
    fn built() -> RsFonts {
        let f = || Some(osrs_fonts::testutil::sample_ttf());
        RsFonts { plain11: f(), plain12: f(), bold12: f(), quill8: f() }
    }

    const ROLE_NAMES: [&str; 6] = ["title", "label", "game", "body", "small", "overlay"];

    /// Noto Sans everywhere: chosen, or the RuneScape fonts not built (or not all of the
    /// three in use, or not parsing) whatever the choice. Every family is the plain chain:
    /// Noto Sans, then the symbol fonts; no Ubuntu, no Pixelify.
    #[test]
    fn noto_sans_everywhere_without_usable_rs_fonts_or_when_chosen() {
        let broken = RsFonts { plain11: Some(b"not a font".to_vec()), ..built() };
        let partial = RsFonts { bold12: None, ..built() };
        let cases = [
            ("none built", RsFonts::default(), FontChoice::RuneScape),
            ("one broken", broken, FontChoice::RuneScape),
            ("Bold 12 missing", partial, FontChoice::RuneScape),
            ("Noto Sans chosen", built(), FontChoice::NotoSans),
        ];
        for (case, rs, choice) in cases {
            assert!(!rs_in_use(&rs, choice), "{case}");
            let ctx = egui::Context::default();
            install_fonts(&ctx, &rs, choice);
            let fams = families(&ctx);
            let plain: Vec<String> = PLAIN.iter().map(|s| s.to_string()).collect();
            assert_eq!(fams[&FontFamily::Proportional], plain, "{case}");
            assert_eq!(fams[&FontFamily::Monospace], plain, "{case}");
            for name in ROLE_NAMES {
                assert_eq!(fams[&family(name)], plain, "{case}: {name}");
            }
            let data = ctx.fonts(|f| f.definitions().font_data.keys().cloned().collect::<Vec<_>>());
            assert_eq!(data, ["emoji_icons", "noto_emoji", "noto_sans"], "{case}: only the bundled fonts");
            let st = ctx.global_style().text_styles.clone();
            assert_eq!(st[&TextStyle::Body], FontId::new(BODY_SIZE, family("body")), "{case}: sizes as they are");
            assert_eq!(st[&label_style()], FontId::new(LABEL_SIZE, family("label")), "{case}");
        }
    }

    /// "Font: RuneScape" with the faces built: every text style is in a RuneScape face
    /// (titles, chrome and buttons Bold 12; body, game words and monospace Plain 12; meta
    /// text and overlays Plain 11), each falling back per glyph to the plain chain.
    #[test]
    fn runescape_choice_puts_a_face_first_in_every_role() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, &built(), FontChoice::RuneScape);
        let fams = families(&ctx);
        for (name, face) in ROLES {
            let chain = &fams[&family(name)];
            assert_eq!(chain[0], face, "{name}");
            assert_eq!(chain[1..], PLAIN.map(String::from), "{name} falls back to Noto Sans and the symbols");
        }
        let st = ctx.global_style().text_styles.clone();
        let lead = |s: &TextStyle| fams[&st[s].family][0].clone();
        assert_eq!(lead(&TextStyle::Heading), "rs_bold12");
        assert_eq!(lead(&label_style()), "rs_bold12");
        assert_eq!(lead(&TextStyle::Body), "rs_plain12");
        assert_eq!(lead(&TextStyle::Button), "rs_plain12");
        assert_eq!(lead(&TextStyle::Monospace), "rs_plain12");
        assert_eq!(lead(&game_style()), "rs_plain12");
        assert_eq!(lead(&TextStyle::Small), "rs_plain11");
        assert_eq!(lead(&overlay_style()), "rs_plain11");
    }

    /// Every symbol the UI draws as text is in Noto Sans or a symbol font of the chain
    /// (Noto Sans has no "⏷" or "⚙"; the RuneScape faces fall back to the chain too).
    #[test]
    fn ui_symbols_are_in_the_plain_chain() {
        use skrifa::MetadataProvider;
        let fonts = [NOTO_SANS, NOTO_EMOJI, EMOJI_ICONS].map(|b| skrifa::FontRef::new(b).unwrap());
        for c in "…·•×é\u{a0}“”⏷⚙\u{1f600}".chars() {
            let at = fonts.iter().position(|f| f.charmap().map(c).is_some());
            assert!(at.is_some(), "{c:?} is in no font of the chain");
            if c.is_ascii_alphanumeric() || "…·•×é\u{a0}“”".contains(c) {
                assert_eq!(at, Some(0), "{c:?} comes from Noto Sans");
            }
        }
    }

    /// A RuneScape face has no "…" (the cache's glyph there is something else): in game
    /// text, egui's own cut included, it comes from the next font in the family.
    #[test]
    fn game_text_ellipsis_falls_back_from_the_rs_face() {
        let ctx = egui::Context::default();
        install_fonts(&ctx, &built(), FontChoice::RuneScape);
        let _ = families(&ctx);
        let font = game_style().resolve(&ctx.global_style());
        let galley = ctx.fonts_mut(|f| f.layout_no_wrap("Backups\u{2026}".into(), font, Color32::WHITE));
        let glyphs = &galley.rows[0].glyphs;
        let (b, mark) = (&glyphs[0], glyphs.last().unwrap());
        assert_eq!(mark.chr, '\u{2026}');
        assert_ne!(
            (mark.font_face_ascent, mark.font_face_height),
            (b.font_face_ascent, b.font_face_height),
            "the \"…\" is not the RuneScape face's"
        );
    }

    /// The spacing steps are the 4-pt scale, and the style is built from them; rows are
    /// not raised to touch height here (each control keeps its own minimum).
    #[test]
    fn spacing_tokens_are_the_scale() {
        let steps = [SPACE_XS, SPACE_S, SPACE_M, SPACE_L, SPACE_XL, SPACE_XXL];
        assert_eq!(steps, [4.0, 8.0, 12.0, 16.0, 24.0, 32.0]);
        let ctx = egui::Context::default();
        apply(&ctx);
        let sp = ctx.style_of(egui::Theme::Dark).spacing.clone();
        let on_scale = |v: f32| steps.contains(&v);
        for v in [sp.item_spacing.x, sp.item_spacing.y, sp.button_padding.x, sp.button_padding.y] {
            assert!(on_scale(v), "{v} is not a step");
        }
        for m in [sp.window_margin, sp.menu_margin] {
            assert!([m.left, m.right, m.top, m.bottom].iter().all(|&v| on_scale(v as f32)), "{m:?}");
        }
        assert!(sp.interact_size.y < crate::ui::widgets::min_touch(), "static rows are not padded to touch height");
    }

    /// Step 4 tokens (review 2, proposal A), and AA for the text they carry.
    #[test]
    fn step4_tokens() {
        assert_eq!(PRIMARY_FILL, Color32::from_rgb(0x5a, 0x3d, 0x1c));
        assert_eq!(PRIMARY_EDGE, GOLD);
        assert_eq!(EDGE_CONTROL, Color32::from_rgb(0x7a, 0x6a, 0x52));
        assert_eq!(DISABLED_INK, Color32::from_rgb(0x6a, 0x5e, 0x4e));
        assert_eq!(UNSAVED_FILL, Color32::from_rgb(0x3a, 0x2e, 0x12));
        assert_eq!(SMALL_SIZE, 13.0, "meta text at least 13 pt");
        assert!(contrast(HEADING, PRIMARY_FILL) >= 4.5, "primary label");
        assert!(contrast(HEADING, PRIMARY_HOVER) >= 4.5, "hovered primary label");
        let lum = |c: Color32| c.r() as u32 + c.g() as u32 + c.b() as u32;
        assert!(lum(PRIMARY_HOVER) > lum(PRIMARY_FILL), "hover is never darker than rest");
        assert!(contrast(WARNING, UNSAVED_FILL) >= 4.5, "unsaved pill");
        for fill in [BG, PANEL] {
            assert!(contrast(EDGE_CONTROL, fill) >= 3.0, "control edges are 3:1 on {fill:?}");
        }
    }

    #[test]
    fn crisp_sizes_are_whole_em_multiples_in_pixels() {
        for ppp in [1.0, 1.25, 1.5, 2.0, 2.625, 3.0] {
            for target in [OVERLAY_SIZE, SMALL_SIZE, BODY_SIZE, LABEL_SIZE, TITLE_SIZE] {
                let px = crisp_size(target, ppp) * ppp;
                assert!((px / RS_EM_UNITS - (px / RS_EM_UNITS).round()).abs() < 1e-4, "{target}pt at {ppp}: {px}px");
                assert!(px >= RS_EM_UNITS);
            }
        }
        assert_eq!(crisp_size(BODY_SIZE, 1.0), 16.0);
        assert_eq!(crisp_size(TITLE_SIZE, 1.0), 16.0, "32 is too far over 22");
        assert_eq!(crisp_size(BODY_SIZE, 2.0), 16.0);
        assert_eq!(crisp_size(TITLE_SIZE, 2.0), 24.0);
        assert_eq!(crisp_size(BODY_SIZE, 3.0), 16.0);
        // The phone: never below the sans body (48 px, not 32), meta text not 41 % over.
        let phone = |t: f32| (crisp_size(t, 2.625) * 2.625).round();
        assert_eq!([phone(BODY_SIZE), phone(LABEL_SIZE), phone(TITLE_SIZE), phone(SMALL_SIZE), phone(OVERLAY_SIZE)], [48.0, 48.0, 64.0, 32.0, 32.0]);
    }

    #[test]
    fn rs_faces_get_crisp_sizes_and_noto_keeps_its_own() {
        let st = text_styles(&built(), FontChoice::RuneScape, 2.0);
        assert_eq!(st[&game_style()].size, crisp_size(BODY_SIZE, 2.0));
        assert_eq!(st[&TextStyle::Body].size, crisp_size(BODY_SIZE, 2.0), "body in Plain 12 is crisp too");
        assert_eq!(st[&TextStyle::Small].size, crisp_size(SMALL_SIZE, 2.0));
        assert_eq!(st[&TextStyle::Heading].size, crisp_size(TITLE_SIZE, 2.0));
        let st = text_styles(&built(), FontChoice::NotoSans, 2.0);
        assert_eq!(st[&TextStyle::Body].size, BODY_SIZE, "Noto Sans keeps its size");
        assert_eq!(st[&TextStyle::Heading].size, TITLE_SIZE);
        assert_eq!(st[&label_style()].size, LABEL_SIZE);
    }
}
