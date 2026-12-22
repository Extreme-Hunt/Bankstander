//! The look: Scim.GG's warm-brown tokens (see
//! `docs/superpowers/specs/references/scim-design-tokens.md`), 1px borders, 2px corners,
//! and the fonts. Original colours only; no Jagex interface art.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Shadow, Stroke, TextStyle,
};

use crate::fonts::RsFonts;
/// Settings > Display > "Font" (see `settings::FontChoice`).
pub use crate::settings::FontChoice;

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
/// The keyboard's focus ring: never GOLD, which is selection and the primary edge, so a
/// focused gold control still shows its ring (3:1 on every fill a control sits on).
pub const FOCUS: Color32 = HEADING;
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
/// A disabled control's ink: about 2.9:1 on DISABLED_FILL, on purpose (it reads as
/// unavailable; disabled controls are exempt from WCAG's contrast rules). On BAR it
/// would read lower, so a disabled button always paints DISABLED_FILL under it (Save on
/// the top bar included): `widgets::button`.
pub const DISABLED_INK: Color32 = Color32::from_rgb(0x6a, 0x5e, 0x4e);
/// A disabled button's fill: the screen's own, wherever the button sits.
pub const DISABLED_FILL: Color32 = BG;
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

// Spacing: a 4-point scale.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_S: f32 = 8.0;
pub const SPACE_M: f32 = 12.0;
pub const SPACE_L: f32 = 16.0;
pub const SPACE_XL: f32 = 24.0;
pub const SPACE_XXL: f32 = 32.0;
/// The space between the window's edges and a screen's content on the phone (Compact):
/// Accounts, Swaps, Ground items and Settings all start this far in. The bank keeps its
/// own margins: its tag rail is flush with the edge.
pub const SCREEN_GUTTER: f32 = SPACE_M;

// Compact controls (painted heights on the phone; a control's hit slot stays at least
// `TOUCH`; see `widgets::painted_h`).
/// Chips, filter pills, the unsaved pill.
pub const CONTROL_S: f32 = 28.0;
/// The boxed icon buttons (back, undo, more), painted square.
pub const CONTROL_M: f32 = 32.0;
/// Text buttons and option rows.
pub const CONTROL_L: f32 = 36.0;

// Text sizes (points). Noto Sans uses these as they are; the RuneScape faces take the
// crisp size whose capitals match Noto Sans's at these (see `rs_sizes`).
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
/// Symbols neither face has: the ⚙ and ⏷ of the chrome (emoji-icon-font, MIT) and the
/// emoji the UI draws (Noto Emoji, OFL 1.1). Both are subsets holding only the symbols
/// the sources use (scripts/subset-fonts.sh), and egui's "◻" for any other character.
const EMOJI_ICONS: &[u8] = include_bytes!("../../assets/fonts/emoji-icon-font.ttf");
const NOTO_EMOJI: &[u8] = include_bytes!("../../assets/fonts/NotoEmoji-Regular.ttf");

/// The plain chain: Noto Sans, then the symbol fonts.
const PLAIN: [&str; 3] = ["noto_sans", "noto_emoji", "emoji_icons"];

/// Font units per em of the RuneScape faces (`osrs_fonts`): one unit is one pixel.
pub const RS_EM_UNITS: f32 = 16.0;

/// Whether the text is in the RuneScape faces: chosen, and all usable (else Noto Sans,
/// whatever the choice).
pub fn rs_in_use(rs: &RsFonts, choice: FontChoice) -> bool {
    choice == FontChoice::RuneScape && rs.usable()
}

/// Cap height of Noto Sans in ems (its capitals are 714 of its 1000 units).
pub const NOTO_CAP_EM: f32 = 0.714;
/// Cap heights of the RuneScape faces in their pixels (font units): Plain 11's capitals
/// are 8 pixels tall, Plain 12's and Bold 12's 10.
pub const RS_CAP_PLAIN11: f32 = 8.0;
pub const RS_CAP_12: f32 = 10.0;
/// How far a RuneScape face's capitals may stand from its role's Noto Sans capitals,
/// either way (a share of Noto's).
pub const RS_CAP_TOLERANCE: f32 = 0.15;

/// The capital height (physical px) a RuneScape face whose capitals are `cap` font
/// pixels tall takes for a role whose Noto Sans capitals are `noto` px, kept within
/// `lo..=hi` (the roles around it): the whole pixel scale (crisp: every edge on a
/// pixel) whose capitals are nearest Noto's, among those within [`RS_CAP_TOLERANCE`] of
/// them and within `lo..=hi`; when there is none (a pixel scale is too coarse at some
/// screen scales, like 1.25 px per point), exactly Noto's capitals (kept within
/// `lo..=hi`), a little soft. A pixel face at Noto's point size looks far smaller
/// (Plain 11's capitals are half its em, Noto's 0.71 of its), so the faces are sized by
/// their capitals, not their em.
fn rs_cap_px(noto: f32, cap: f32, lo: f32, hi: f32) -> f32 {
    let (min, max) = ((noto * (1.0 - RS_CAP_TOLERANCE)).max(lo), (noto * (1.0 + RS_CAP_TOLERANCE)).min(hi));
    let k_max = (max / cap + 1e-4).floor() as u32;
    let crisp = (1..=k_max).map(|k| k as f32 * cap).filter(|&c| c >= min - 1e-4 && c <= max + 1e-4);
    crisp.min_by(|a, b| (a / noto).ln().abs().total_cmp(&(b / noto).ln().abs())).unwrap_or_else(|| noto.clamp(lo, hi))
}

/// The RuneScape faces' point size for each role, on a screen of `native_ppp` physical
/// pixels per point before Interface size: each role's capitals within 15 % of its Noto
/// Sans capitals, crisp where a whole pixel scale is within that ([`rs_cap_px`]), and in
/// the roles' order: labels at least body, titles above labels (their 15 % bands never
/// meet), meta text, monospace and overlays never above body, overlays never above meta
/// text.
///
/// On the desktop (1 px per point) every role is 16 pt but titles, 25.1 pt (no crisp size
/// is within 15 % of Noto's 22 pt capitals there); on the phone (x2.625) titles 24.4 pt,
/// monospace 14.8 pt (not crisp) and every other role 18.3 pt.
///
/// Interface size is not in `native_ppp`: it scales these sizes by exactly its factor
/// (egui's zoom), so they are crisp at the steps [`crisp_steps`] returns, which may be
/// none, and a little soft at the others. The sizes change with `native_ppp`, so they are recomputed when
/// it changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RsSizes {
    pub title: f32,
    pub label: f32,
    pub body: f32,
    pub mono: f32,
    pub small: f32,
    pub overlay: f32,
}

pub fn rs_sizes(native_ppp: f32) -> RsSizes {
    let noto = |pt: f32| pt * native_ppp * NOTO_CAP_EM;
    let inf = f32::INFINITY;
    let body = rs_cap_px(noto(BODY_SIZE), RS_CAP_12, 0.0, inf);
    let label = rs_cap_px(noto(LABEL_SIZE), RS_CAP_12, body, inf);
    let title = rs_cap_px(noto(TITLE_SIZE), RS_CAP_12, label, inf);
    let mono = rs_cap_px(noto(SMALL_SIZE), RS_CAP_12, 0.0, body);
    let small = rs_cap_px(noto(SMALL_SIZE), RS_CAP_PLAIN11, 0.0, body);
    let overlay = rs_cap_px(noto(OVERLAY_SIZE), RS_CAP_PLAIN11, 0.0, small);
    // Capitals of `cap_px` physical px in a face whose capitals are `cap` of its 16 units.
    let pt = |cap_px: f32, cap: f32| cap_px * RS_EM_UNITS / (cap * native_ppp);
    RsSizes {
        title: pt(title, RS_CAP_12),
        label: pt(label, RS_CAP_12),
        body: pt(body, RS_CAP_12),
        mono: pt(mono, RS_CAP_12),
        small: pt(small, RS_CAP_PLAIN11),
        overlay: pt(overlay, RS_CAP_PLAIN11),
    }
}

/// The point size of a RuneScape face at pixel scale `k`: its 16-unit em (one unit = one
/// bitmap pixel) is `16 * k` physical pixels, so every edge lands on a pixel.
fn rs_em_pt(k: f32, native_ppp: f32) -> f32 {
    RS_EM_UNITS * k / native_ppp
}

/// Item-slot labels (herb labels), as RuneLite's Item Identification draws them: the
/// game's small font at a small pixel size whatever the text roles are. With the
/// RuneScape faces in use, Plain 11 at the whole pixel scale nearest a 12 pt em, then
/// each smaller scale down to 1, largest first (the sizes a label steps down through
/// to fit its slot); in Noto Sans, one size whose capitals match that Plain 11's.
pub fn slot_label_sizes(rs_on: bool, native_ppp: f32) -> Vec<f32> {
    let k = (OVERLAY_SIZE * native_ppp / RS_EM_UNITS).round().max(1.0);
    if rs_on {
        (1..=k as u32).rev().map(|k| rs_em_pt(k as f32, native_ppp)).collect()
    } else {
        vec![RS_CAP_PLAIN11 * k / (native_ppp * NOTO_CAP_EM)]
    }
}

/// Whether the RuneScape faces draw crisp at the scale in use (see [`rs_crisp_at`]).
pub fn rs_crisp(ctx: &egui::Context) -> bool {
    rs_crisp_at(native_ppp(ctx), ctx.zoom_factor())
}

/// Whether the RuneScape faces draw crisp on a screen of `native_ppp` pixels per point at
/// Interface size `zoom`: one font pixel of the body text is a whole number of screen
/// pixels. Where the screen's scale has no crisp size within reach ([`rs_sizes`]; 1.25 or
/// 1.5 px per point) they are crisp at no offered step.
pub fn rs_crisp_at(native_ppp: f32, zoom: f32) -> bool {
    let px = rs_sizes(native_ppp).body * native_ppp * zoom / RS_EM_UNITS;
    // Float error only: 1.25 px per point at 150 % is 2.008 px per font pixel, not crisp.
    (px - px.round()).abs() < 1e-3
}

/// The Interface size steps of `offered` (percent) at which [`rs_crisp_at`] holds.
pub(crate) fn crisp_steps(native_ppp: f32, offered: &[u16]) -> Vec<u16> {
    offered.iter().copied().filter(|&p| rs_crisp_at(native_ppp, f32::from(p) / 100.0)).collect()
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
/// current scale. egui switches to them at the start of the next pass, and so does
/// [`fonts_revision`]: what this pass measures is still in the old face.
pub fn install_fonts(ctx: &egui::Context, rs: &RsFonts, choice: FontChoice) {
    ctx.set_fonts(definitions(rs, choice));
    size_text(ctx, rs, choice);
    // A fresh number per install in the process, so a key can't match one from before
    // even if `ctx`'s memory was cleared.
    static REVISIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let revision = REVISIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let state = Installed { revision, rs_on: rs_in_use(rs, choice) };
    let hooked = ctx.data_mut(|d| {
        d.insert_temp(pending_id(), Some(state));
        std::mem::replace(d.get_temp_mut_or_default::<bool>(pending_id().with("hooked")), true)
    });
    if !hooked {
        ctx.on_begin_pass("theme-fonts", Arc::new(|ui: &mut egui::Ui| take_pending(ui.ctx())));
    }
}

/// At the start of a pass, where egui applies fonts set since the last: the install
/// waiting for it takes effect.
fn take_pending(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        if let Some(state) = d.get_temp_mut_or_default::<Option<Installed>>(pending_id()).take() {
            d.insert_temp(installed_id(), state);
        }
    });
}

/// What the last [`install_fonts`] put in that is in effect: its number, and whether
/// the text leads with the RuneScape faces.
#[derive(Debug, Clone, Copy, Default)]
struct Installed {
    revision: u64,
    rs_on: bool,
}

fn installed_id() -> egui::Id {
    egui::Id::new("theme-fonts-installed")
}

/// An install waiting for the next pass.
fn pending_id() -> egui::Id {
    egui::Id::new("theme-fonts-pending")
}

/// Which install of fonts ([`install_fonts`], `App`'s `install_rs` included) this pass
/// draws in (0 before any): what is measured in the text (a card's height, a label's
/// size) is kept only as long as this stays the same. Fonts set past `install_fonts`
/// (`ctx.set_fonts`) aren't counted.
pub fn fonts_revision(ctx: &egui::Context) -> u64 {
    ctx.data(|d| d.get_temp::<Installed>(installed_id())).unwrap_or_default().revision
}

/// [`slot_label_sizes`] for the fonts installed and the screen's scale, worked out once
/// per scale and install (kept in `ctx`'s memory, not per cell and frame). Keyed by
/// [`fonts_revision`]: fonts set past [`install_fonts`] aren't seen, and the app sets
/// none that way.
pub fn slot_sizes(ctx: &egui::Context) -> Arc<Vec<f32>> {
    let installed = ctx.data(|d| d.get_temp::<Installed>(installed_id()));
    let ppp = native_ppp(ctx);
    let key = (ppp.to_bits(), installed.map(|i| i.revision));
    let id = egui::Id::new("theme-slot-sizes");
    if let Some((k, sizes)) = ctx.data(|d| d.get_temp::<((u32, Option<u64>), Arc<Vec<f32>>)>(id)) {
        if k == key {
            return sizes;
        }
    }
    let rs_on = installed.map_or_else(|| rs_installed(ctx), |i| i.rs_on);
    let sizes = Arc::new(slot_label_sizes(rs_on, ppp));
    ctx.data_mut(|d| d.insert_temp(id, (key, sizes.clone())));
    sizes
}

/// Text style sizes, in points (Interface size scales them all alike): with the RuneScape
/// faces in use each role's crisp size at `native_ppp` ([`rs_sizes`]); in Noto Sans the
/// sizes as they are.
pub fn text_styles(rs: &RsFonts, choice: FontChoice, native_ppp: f32) -> std::collections::BTreeMap<TextStyle, FontId> {
    let px = rs_sizes(native_ppp);
    let on = rs_in_use(rs, choice);
    let id = |noto: f32, rs: f32, fam: &str| FontId::new(if on { rs } else { noto }, family(fam));
    [
        (TextStyle::Heading, id(TITLE_SIZE, px.title, "title")),
        (label_style(), id(LABEL_SIZE, px.label, "label")),
        (game_style(), id(BODY_SIZE, px.body, "game")),
        (overlay_style(), id(OVERLAY_SIZE, px.overlay, "overlay")),
        (TextStyle::Body, id(BODY_SIZE, px.body, "body")),
        (TextStyle::Button, id(BODY_SIZE, px.body, "body")),
        (TextStyle::Small, id(SMALL_SIZE, px.small, "small")),
        (TextStyle::Monospace, id(SMALL_SIZE, px.mono, "body")),
    ]
    .into()
}

/// Whether the installed fonts lead with the RuneScape faces (see [`rs_in_use`]).
pub fn rs_installed(ctx: &egui::Context) -> bool {
    ctx.fonts(|f| f.definitions().families.get(&family("overlay")).and_then(|c| c.first()).is_some_and(|face| face.starts_with("rs_")))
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

    /// The slot label sizes are worked out once per scale and font install, and follow a
    /// font switch (E5).
    #[test]
    fn label_sizes_follow_a_font_switch() {
        let ctx = egui::Context::default();
        let f = || Some(osrs_fonts::testutil::sample_ttf());
        let rs = RsFonts { plain11: f(), plain12: f(), bold12: f() };
        let pass = || {
            let _ = ctx.run_ui(Default::default(), |_| {});
        };
        install_fonts(&ctx, &rs, FontChoice::NotoSans);
        pass();
        let noto = slot_sizes(&ctx);
        assert_eq!(*noto, slot_label_sizes(false, 1.0));
        assert!(std::sync::Arc::ptr_eq(&noto, &slot_sizes(&ctx)), "kept, not worked out again");
        let rev = fonts_revision(&ctx);
        install_fonts(&ctx, &rs, FontChoice::RuneScape);
        assert_eq!(fonts_revision(&ctx), rev, "the old fonts until the next pass");
        pass();
        assert!(fonts_revision(&ctx) != rev, "an install changes the revision when it takes effect");
        let pixel = slot_sizes(&ctx);
        assert_eq!(*pixel, slot_label_sizes(true, 1.0));
        assert_ne!(*noto, *pixel, "recomputed for the RuneScape face");
    }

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

    /// A hidden ground name just added is drawn on the selected fill.
    #[test]
    fn text_reads_at_aa_on_the_selected_fill() {
        assert!(contrast(TEXT, SELECTED_FILL) >= 4.5, "{}", contrast(TEXT, SELECTED_FILL));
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
        RsFonts { plain11: f(), plain12: f(), bold12: f() }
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

    /// The keyboard's focus ring has a colour of its own, never the gold of selection and
    /// the primary edge, and reads at 3:1 (non-text) on every surface a focusable control
    /// sits on, the primary button and a selected control included.
    #[test]
    fn focus_ring_is_not_gold_and_reads() {
        assert_ne!(FOCUS, GOLD);
        assert_ne!(FOCUS, GOLD_INK);
        for fill in [BG, PANEL, BAR, PRIMARY_FILL, SELECTED_FILL] {
            assert!(contrast(FOCUS, fill) >= 3.0, "{fill:?}: {}", contrast(FOCUS, fill));
        }
    }

    /// T23 (L10): a disabled button paints its own fill, so on the bar (Save) its ink
    /// reads as on the screen, not darker. Disabled controls are exempt from WCAG's
    /// contrast rules (1.4.3, 1.4.11) and their ink is dimmed on purpose (see
    /// DISABLED_INK): 2.9:1 is the floor kept here, not AA. The approved ink reads
    /// 2.8995:1 on BG, 2.9 to one decimal, which is how the floor is compared.
    #[test]
    fn disabled_save_reads_on_its_fill() {
        let to_tenths = |r: f32| (r * 10.0).round() / 10.0;
        assert!(to_tenths(contrast(DISABLED_INK, DISABLED_FILL)) >= 2.9, "{}", contrast(DISABLED_INK, DISABLED_FILL));
        assert!(contrast(DISABLED_INK, BAR) < 2.9, "on the bar it would not: hence the fill");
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
        // The bank's full-tag refusal, over the grid and in the inspector.
        assert!(contrast(WARNING, BG) >= 4.5 && contrast(WARNING, PANEL) >= 4.5);
        assert!(contrast(WARNING, UNSAVED_FILL) >= 4.5, "unsaved pill");
        // A copy's or a folder's chip: line 2 on the bar, and on the chip's hover fill;
        // an add dialog row's unknown-name line on PANEL (above) and on HOVER_FILL.
        for fill in [BAR, HOVER_FILL] {
            assert!(contrast(WARNING, fill) >= 4.5, "not the live game on {fill:?}");
        }
        for fill in [BG, PANEL] {
            assert!(contrast(EDGE_CONTROL, fill) >= 3.0, "control edges are 3:1 on {fill:?}");
        }
        // A bank cell's "+" (an empty cell tapped to add there), at rest and hovered, and
        // the inspector's line naming that cell.
        for fill in [SLOT_FILL, HOVER_FILL, PANEL] {
            assert!(contrast(GOLD_INK, fill) >= 4.5, "gold + on {fill:?}");
        }
        // A Swaps read row on the phone, at rest (on BG) and held or hovered: its name, its
        // context and other options, its left-click.
        for (fill, hot) in [(BG, false), (HOVER_FILL, true)] {
            for ink in [HEADING, muted_on(hot), GOLD_INK] {
                assert!(contrast(ink, fill) >= 4.5, "{ink:?} on {fill:?}");
            }
        }
    }

    /// The cap heights the sizes are picked by are the fonts' own: Noto Sans's always
    /// (bundled), the RuneScape faces' when `BANKSTANDER_FONTS` has them built (the test
    /// face stands in elsewhere, sized by these numbers).
    #[test]
    fn cap_heights_are_the_fonts_own() {
        use skrifa::instance::{LocationRef, Size};
        use skrifa::MetadataProvider;
        let cap = |bytes: &[u8]| {
            let f = skrifa::FontRef::new(bytes).unwrap();
            let upem = f.metrics(Size::unscaled(), LocationRef::default()).units_per_em as f32;
            let gm = f.glyph_metrics(Size::unscaled(), LocationRef::default());
            let b = gm.bounds(f.charmap().map('H').unwrap()).unwrap();
            (b.y_max - b.y_min, upem)
        };
        let (h, upem) = cap(NOTO_SANS);
        assert_eq!(h / upem, NOTO_CAP_EM);
        let Some(dir) = std::env::var_os("BANKSTANDER_FONTS") else { return };
        let rs = crate::fonts::load(std::path::Path::new(&dir));
        for (face, want) in [(&rs.plain11, RS_CAP_PLAIN11), (&rs.plain12, RS_CAP_12), (&rs.bold12, RS_CAP_12)] {
            let (h, upem) = cap(face.as_deref().expect("built"));
            assert_eq!((h, upem), (want, RS_EM_UNITS));
        }
    }

    /// The text styles by role, the Noto Sans size each stands for and the cap height
    /// (in font pixels) of the RuneScape face it leads with.
    fn roles() -> [(TextStyle, f32, f32); 8] {
        [
            (TextStyle::Heading, TITLE_SIZE, RS_CAP_12),
            (label_style(), LABEL_SIZE, RS_CAP_12),
            (game_style(), BODY_SIZE, RS_CAP_12),
            (TextStyle::Body, BODY_SIZE, RS_CAP_12),
            (TextStyle::Button, BODY_SIZE, RS_CAP_12),
            (TextStyle::Monospace, SMALL_SIZE, RS_CAP_12),
            (TextStyle::Small, SMALL_SIZE, RS_CAP_PLAIN11),
            (overlay_style(), OVERLAY_SIZE, RS_CAP_PLAIN11),
        ]
    }

    /// Bug: on the phone the meta text, the navigation and the overlays were Plain 11
    /// at 12.2 pt, capitals 16 px tall against Noto Sans's 24: far smaller in RuneScape
    /// than in Noto Sans. Every role's capitals in its RuneScape face now stand within
    /// 15 % of its Noto Sans capitals, either way, at every scale (whole and fractional
    /// pixels per point); crisp (a whole pixel scale) wherever a crisp size is within
    /// that, else exactly Noto's capitals; and the roles keep their order (title > label
    /// >= body >= small >= overlay).
    #[test]
    fn rs_capitals_match_noto_sans_per_role() {
        let named = [1.0, 1.04, 1.1, 1.25, 1.5, 2.0, 2.625, 2.75, 3.0, 3.5];
        let sweep = (100..=350).map(|p| p as f32 / 100.0);
        for ppp in named.into_iter().chain(sweep) {
            let rs = text_styles(&built(), FontChoice::RuneScape, ppp);
            let noto = text_styles(&built(), FontChoice::NotoSans, ppp);
            let cap = |style: &TextStyle| {
                let (_, _, face_cap) = roles().into_iter().find(|(s, _, _)| s == style).unwrap();
                rs[style].size * ppp * face_cap / RS_EM_UNITS
            };
            for (style, pt, face_cap) in roles() {
                assert_eq!(noto[&style].size, pt, "{style:?}: Noto Sans as it is");
                let noto_cap = pt * ppp * NOTO_CAP_EM;
                let ratio = cap(&style) / noto_cap;
                assert!((0.85 - 1e-4..=1.15 + 1e-4).contains(&ratio), "{style:?} at {ppp}: RuneScape capitals {} px, Noto Sans {noto_cap} px", cap(&style));
                // The roles' order bounds it by its neighbours' capitals.
                let (lo, hi) = match &style {
                    TextStyle::Heading => (cap(&label_style()), f32::INFINITY),
                    TextStyle::Small | TextStyle::Monospace => (0.0, cap(&TextStyle::Body)),
                    s if *s == label_style() => (cap(&TextStyle::Body), f32::INFINITY),
                    s if *s == overlay_style() => (0.0, cap(&TextStyle::Small)),
                    _ => (0.0, f32::INFINITY),
                };
                let crisp_fits = (1..=8).map(|k| k as f32 * face_cap).any(|c| (0.85..=1.15).contains(&(c / noto_cap)) && c >= lo - 1e-3 && c <= hi + 1e-3);
                let em_px = rs[&style].size * ppp / RS_EM_UNITS;
                let crisp = (em_px - em_px.round()).abs() < 1e-3;
                if crisp_fits {
                    assert!(crisp, "{style:?} at {ppp}: a crisp size is within 15 %, {em_px} px per font pixel");
                }
            }
            let (title, label, body, button, small, overlay) =
                (cap(&TextStyle::Heading), cap(&label_style()), cap(&TextStyle::Body), cap(&TextStyle::Button), cap(&TextStyle::Small), cap(&overlay_style()));
            // At or above, to float rounding (an equal cap round-trips through points).
            let ge = |a: f32, b: f32| a >= b - 1e-3;
            assert!(title > label && ge(label, body) && ge(label, button) && ge(body, small) && ge(small, overlay), "{ppp}: {title} {label} {body} {small} {overlay}");
            assert!(ge(body, cap(&TextStyle::Monospace)), "{ppp}: monospace never above body");
        }
        // The phone and the desktop: every role crisp but monospace (phone) and the
        // title (desktop), which have no crisp size within 15 %.
        let em = |ppp: f32| {
            let s = rs_sizes(ppp);
            [s.title, s.label, s.body, s.mono, s.small, s.overlay].map(|pt| (pt * ppp * 100.0).round() / 100.0)
        };
        assert_eq!(em(2.625), [64.0, 48.0, 48.0, 38.98, 48.0, 48.0]);
        assert_eq!(em(1.0), [25.13, 16.0, 16.0, 16.0, 16.0, 16.0]);
        assert_eq!(em(2.0), [48.0, 32.0, 32.0, 32.0, 32.0, 32.0]);
    }

    /// The "Interface size" steps at which RuneScape body text sits on whole pixels: at
    /// Windows 125 % and 150 % scaling none does (1.34 px per font pixel at 125 %, so
    /// 2.008 at 150 % Interface size is near a whole number but not on it).
    #[test]
    fn crisp_steps_at_common_scales() {
        use crate::settings::UI_SCALES;
        let at = |ppp| crisp_steps(ppp, &UI_SCALES);
        assert!(at(1.0).contains(&100) && at(1.0).contains(&200), "{:?}", at(1.0));
        assert_eq!(at(1.25), [0u16; 0]);
        assert_eq!(at(1.5), [0u16; 0]);
        assert!(at(2.625).contains(&100), "{:?}", at(2.625));
        assert_eq!(crisp_steps(1.0, &[100, 125]), [100], "of those offered only");
    }

    #[test]
    fn rs_faces_get_crisp_sizes_and_noto_keeps_its_own() {
        let st = text_styles(&built(), FontChoice::RuneScape, 2.0);
        let rs = rs_sizes(2.0);
        assert_eq!(st[&game_style()].size, rs.body);
        assert_eq!(st[&TextStyle::Body].size, rs.body, "body in Plain 12 is crisp too");
        assert_eq!(st[&TextStyle::Small].size, rs.small);
        assert_eq!(st[&TextStyle::Heading].size, rs.title);
        let st = text_styles(&built(), FontChoice::NotoSans, 2.0);
        assert_eq!(st[&TextStyle::Body].size, BODY_SIZE, "Noto Sans keeps its size");
        assert_eq!(st[&TextStyle::Heading].size, TITLE_SIZE);
        assert_eq!(st[&label_style()].size, LABEL_SIZE);
    }
}
