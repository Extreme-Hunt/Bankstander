//! Type roles and text shadows (UX step 4, fonts as the desktop follow-ups chose): with
//! "Font: RuneScape" and the faces built every role is in a RuneScape face (Bold 12 for
//! chrome, Plain 12 for game words and body, Plain 11 for meta text and overlays), else
//! every role is in Noto Sans; a text shadow only on imagery. Each check runs with the
//! RuneScape fonts not built, built, and built with Noto Sans chosen.

use eframe::egui::epaint::TextShape;
use eframe::egui::{self, vec2, Color32, FontFamily, Shape};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use crate::fonts::RsFonts;
use crate::ui::theme::{self, FontChoice};
use crate::ui::widgets::{self, ChipKind, MenuEntry};

/// The RuneScape faces built (if any) and the font chosen.
#[derive(Clone)]
pub(super) struct Fonts {
    rs: RsFonts,
    choice: FontChoice,
}

impl Fonts {
    /// None built (so Noto Sans, though RuneScape is chosen).
    pub(super) fn none() -> Fonts {
        Fonts { rs: RsFonts::default(), choice: FontChoice::RuneScape }
    }

    /// Is the text in the RuneScape faces?
    fn on(&self) -> bool {
        theme::rs_in_use(&self.rs, self.choice)
    }
}

/// Every RuneScape face "built" (the test face stands in for each).
fn built() -> RsFonts {
    let f = || Some(osrs_fonts::testutil::sample_ttf());
    RsFonts { plain11: f(), plain12: f(), bold12: f() }
}

/// The font set-ups: none built, all built, all built but Noto Sans chosen.
fn both() -> [(&'static str, Fonts); 3] {
    [
        ("no RS fonts", Fonts::none()),
        ("RS fonts", Fonts { rs: built(), choice: FontChoice::RuneScape }),
        ("Noto Sans chosen", Fonts { rs: built(), choice: FontChoice::NotoSans }),
    ]
}

/// A harness drawing `add` with the theme and `rs` installed, run until settled.
pub(super) fn themed<'a>(rs: &Fonts, mut add: impl FnMut(&mut egui::Ui) + 'a) -> Harness<'a> {
    // The harness runs a first frame before the fonts are in: draw nothing until they are.
    let draw = move |ui: &mut egui::Ui| {
        if ui.style().text_styles.contains_key(&theme::game_style()) {
            add(ui);
        }
    };
    let mut h = Harness::builder().with_size(vec2(412.0, 915.0)).build_ui(draw);
    theme::apply(&h.ctx);
    theme::install_fonts(&h.ctx, &rs.rs, rs.choice);
    h.run_steps(3);
    h
}

/// The last frame's painted texts whose text satisfies `want`.
pub(super) fn texts<S>(h: &Harness<'_, S>, want: impl Fn(&str) -> bool) -> Vec<TextShape> {
    fn walk(s: &Shape, want: &dyn Fn(&str) -> bool, out: &mut Vec<TextShape>) {
        match s {
            Shape::Text(t) if want(t.galley.text()) => out.push(t.clone()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, want, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &want, &mut out);
    }
    out
}

/// The font families `text` is painted in (one per section).
fn families_of<S>(h: &Harness<'_, S>, text: &str) -> Vec<FontFamily> {
    let shapes = texts(h, |t| t == text);
    assert!(!shapes.is_empty(), "{text:?} is painted");
    shapes.iter().flat_map(|t| t.galley.job.sections.iter().map(|s| s.format.font_id.family.clone())).collect()
}

/// The first font of `family`'s chain.
fn lead<S>(h: &Harness<'_, S>, family: &FontFamily) -> String {
    h.ctx.fonts(|f| f.definitions().families[family][0].clone())
}

/// `text` (data or prose) is painted only in a body family: led by RuneScape Plain 12 or
/// Plain 11 when those are in use, else by Noto Sans.
fn assert_body<S>(h: &Harness<'_, S>, text: &str, rs: &Fonts, case: &str) {
    for fam in families_of(h, text) {
        let lead = lead(h, &fam);
        if rs.on() {
            assert!(lead == "rs_plain12" || lead == "rs_plain11", "{case}: {text:?} in {fam:?} led by {lead}");
        } else {
            assert_eq!(lead, "noto_sans", "{case}: {text:?} in {fam:?}");
        }
    }
}

/// `text` is painted only in `family`, led by `rs_face` when the RuneScape faces are in
/// use and by Noto Sans when not.
fn assert_pixel<S>(h: &Harness<'_, S>, text: &str, family: &str, rs_face: &str, rs: &Fonts, case: &str) {
    let want = if rs.on() { rs_face } else { "noto_sans" };
    for fam in families_of(h, text) {
        assert_eq!(fam, FontFamily::Name(family.into()), "{case}: {text:?}");
        assert_eq!(lead(h, &fam), want, "{case}: {text:?}");
    }
}

/// `text` is painted once, with no dark copy offset under it.
fn assert_no_shadow(h: &Harness, text: &str, case: &str) {
    let shapes = texts(h, |t| t == text);
    assert_eq!(shapes.len(), 1, "{case}: {text:?} painted once, no shadow copy");
    assert_ne!(shapes[0].override_text_color, Some(theme::SHADOW), "{case}: {text:?}");
}

#[test]
fn section_titles_are_sentence_case() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::collapsible(ui, "keep", "Keep backups", false, |_| {});
            widgets::panel(ui, Some("Backups folder"), |ui| {
                ui.label("x");
            });
        });
        for title in ["Keep backups", "Backups folder"] {
            assert!(!texts(&h, |t| t == title).is_empty(), "{case}: {title:?} as written");
            assert!(texts(&h, |t| t == title.to_uppercase()).is_empty(), "{case}: not {:?}", title.to_uppercase());
            let spacing: Vec<f32> = texts(&h, |t| t == title).iter().map(|t| t.galley.job.sections[0].format.extra_letter_spacing).collect();
            assert!(spacing.iter().all(|s| *s == 0.0), "{case}: {title:?} letter spacing {spacing:?}");
            assert_pixel(&h, title, "label", "rs_bold12", &rs, case);
        }
    }
}

#[test]
fn chips_use_the_game_face() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::chip(ui, "Talk-to", ChipKind::Normal, false);
            widgets::option_row(ui, egui::Id::new("row"), "Pickpocket", ChipKind::Normal, false, false);
        });
        assert_pixel(&h, "Talk-to", "game", "rs_plain12", &rs, case);
        assert_pixel(&h, "Pickpocket", "game", "rs_plain12", &rs, case);
        assert_eq!(theme::game_style(), egui::TextStyle::Name("game".into()));
    }
}

#[test]
fn choose_option_rows_use_the_game_face() {
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            let r = widgets::button(ui, "Rune pouch");
            widgets::choose_option(&r, || vec![MenuEntry::new("Examine", Some("Rune pouch"))]);
        });
        h.get_by_label("Rune pouch").click_secondary();
        h.run_steps(3);
        let rows = texts(&h, |t| t.starts_with("Examine"));
        assert_eq!(rows.len(), 1, "{case}: one row, no shadow copy");
        for s in &rows[0].galley.job.sections {
            assert_eq!(s.format.font_id.family, FontFamily::Name("game".into()), "{case}");
        }
        assert_pixel(&h, "Choose Option", "label", "rs_bold12", &rs, case);
        assert_no_shadow(&h, "Choose Option", case);
    }
}

#[test]
fn dialog_body_uses_sans() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::confirm_choice(ui.ctx(), "Delete backup?", &["Taken at 21:40, 3 files.".into()], &["Delete"]);
        });
        assert_body(&h, "Taken at 21:40, 3 files.", &rs, case);
        assert_pixel(&h, "Delete backup?", "label", "rs_bold12", &rs, case);
        assert_no_shadow(&h, "Delete backup?", case);
    }
}

#[test]
fn checkbox_label_uses_sans() {
    for (case, rs) in both() {
        let mut on = false;
        let h = themed(&rs, move |ui| {
            widgets::checkbox(ui, &mut on, "Herb seeds");
            widgets::muted(ui, "150 of 150 lines");
        });
        assert_body(&h, "Herb seeds", &rs, case);
        assert_no_shadow(&h, "Herb seeds", case);
        assert_body(&h, "150 of 150 lines", &rs, case);
        let small = h.ctx.global_style().text_styles[&egui::TextStyle::Small].size;
        assert!(small >= 13.0, "{case}: meta text is at least 13 pt, not {small}");
    }
}

#[test]
fn herb_label_stays_pixel() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), egui::Sense::hover());
            crate::herb_labels::paint(ui.ctx(), ui.painter(), rect, "Ranarr seed");
        });
        assert_pixel(&h, "R", "overlay", "rs_plain11", &rs, case);
        let shadows = texts(&h, |t| t == "R").iter().filter(|t| t.galley.job.sections[0].format.color == Color32::BLACK).count();
        assert_eq!(shadows, 1, "{case}: herb labels keep their 1 px shadow");
    }
}

/// A herb label sits at its cell's bottom-left, its 1 px shadow down and right of it.
#[test]
fn herb_label_bottom_left_with_shadow() {
    let cell = std::rc::Rc::new(std::cell::Cell::new(egui::Rect::NOTHING));
    let seen = cell.clone();
    let h = themed(&Fonts::none(), move |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), egui::Sense::hover());
        seen.set(rect);
        crate::herb_labels::paint(ui.ctx(), ui.painter(), rect, "Ranarr seed");
    });
    let rect = cell.get();
    let shapes = texts(&h, |t| t == "R");
    let colour = |t: &TextShape| t.galley.job.sections[0].format.color;
    let ink = shapes.iter().find(|t| colour(t) == Color32::WHITE).expect("ink");
    let shadow = shapes.iter().find(|t| colour(t) == Color32::BLACK).expect("shadow");
    assert_eq!(ink.pos.x, rect.left(), "left edge");
    assert_eq!(ink.pos.y + ink.galley.size().y, rect.bottom(), "bottom edge");
    assert_eq!(shadow.pos, ink.pos + vec2(1.0, 1.0), "1 px shadow");
}

#[test]
fn no_shadow_on_buttons() {
    for (case, rs) in both() {
        let mut tab = 0;
        let h = themed(&rs, move |ui| {
            widgets::button(ui, "Refresh");
            widgets::primary_button(ui, "Save");
            widgets::danger_button(ui, "Delete");
            ui.add_enabled_ui(false, |ui| widgets::button(ui, "Undo"));
            widgets::underline_tabs_named(ui, &mut tab, &[(0, "Entry swaps"), (1, "Alt swaps")], |l| l.to_string());
            widgets::collapsible(ui, "display", "Display", true, |_| {});
        });
        for text in ["Refresh", "Save", "Delete", "Undo", "Entry swaps", "Alt swaps", "Display"] {
            assert_no_shadow(&h, text, case);
            assert_pixel(&h, text, "label", "rs_bold12", &rs, case);
        }
    }
}

/// The app's fonts set to `rs` (as a font refresh would).
fn app_fonts(h: &mut super::AppHarness, rs: &Fonts) {
    theme::install_fonts(&h.ctx, &rs.rs, rs.choice);
    let ppp = h.ctx.pixels_per_point();
    let a = h.state_mut().as_mut().unwrap();
    a.display.fonts = rs.rs.clone();
    a.display.settings.font = rs.choice;
    a.display.fonts_ppp = ppp;
    h.run_steps(2);
}

/// An account's name on its card is data: the readable sans.
#[test]
fn account_name_on_card_uses_sans() {
    for (case, rs) in both() {
        let (fs, l) = super::accounts_tests::accounts_fs();
        let mut h = super::accounts_tests::phone_on("visual-card-name", fs, l);
        app_fonts(&mut h, &rs);
        assert_body(&h, "Test Main", &rs, case);
    }
}

/// The name picked for a new swap is data: the readable sans.
#[test]
fn new_swap_name_uses_sans() {
    for (case, rs) in both() {
        let mut h = super::swaps_tests::swaps_harness("visual-new-swap", vec2(412.0, 915.0), Some(super::sample_menus(2778)));
        app_fonts(&mut h, &rs);
        super::swaps_tests::guided_add(&mut h, "Zzz");
        h.run_steps(2);
        assert_body(&h, "Zzz", &rs, case);
    }
}

/// An item's tooltip names it in the sans (data); a tag's tooltip in the game face.
#[test]
fn item_tooltip_title_uses_sans() {
    for (case, rs) in both() {
        let mut h = super::bank_tests::bank_harness("visual-item-tooltip", vec2(1000.0, 720.0));
        super::bank_tests::wait_sync_idle(&mut h);
        super::bank_tests::to_bank(&mut h);
        let id = super::bank_tests::tags(&h)[0].items[0].id;
        let item = osrs_items::Item { id, name: "Ranarr seed".into(), variant: false };
        h.state_mut().as_mut().unwrap().items.db = osrs_items::ItemDb::from_items(vec![item]);
        app_fonts(&mut h, &rs);
        h.hover_at(super::bank_tests::centre_of(&h, "Ranarr seed"));
        h.run_steps(8);
        assert_body(&h, "Ranarr seed", &rs, case);
        assert_body(&h, &format!("Item {id}"), &rs, case);
    }
}

// ---- One primary, one disabled and one unsaved look (UX step 4, task 2) ----

use eframe::egui::epaint::RectShape;

/// The last frame's painted rects.
pub(super) fn rects<S>(h: &Harness<'_, S>) -> Vec<RectShape> {
    fn walk(s: &Shape, out: &mut Vec<RectShape>) {
        match s {
            Shape::Rect(r) => out.push(r.clone()),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in &h.output().shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

/// The edge colour of the rect painted with `fill`.
fn stroke_of_fill<S>(h: &Harness<'_, S>, fill: Color32) -> Vec<Color32> {
    rects(h).iter().filter(|r| r.fill == fill).map(|r| r.stroke.color).collect()
}

/// Text painted as `text`, with its ink and the opacity it is faded by.
fn ink_of<S>(h: &Harness<'_, S>, text: &str) -> (Color32, f32) {
    let t = texts(h, |t| t == text);
    assert_eq!(t.len(), 1, "{text:?} painted once");
    // Rich text carries its colour in the section; painted galleys take the shape's.
    let own = t[0].galley.job.sections[0].format.color;
    (if own == Color32::PLACEHOLDER { t[0].fallback_color } else { own }, t[0].opacity_factor)
}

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

#[test]
fn primary_button_colours() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::primary_button(ui, "Save");
        });
        assert_eq!(stroke_of_fill(&h, theme::PRIMARY_FILL), vec![theme::GOLD], "{case}: filled, gold edge");
        assert_eq!(ink_of(&h, "Save").0, theme::HEADING, "{case}");
        assert!(contrast(theme::HEADING, theme::PRIMARY_FILL) >= 4.5);
    }
}

#[test]
fn disabled_button_is_transparent_with_disabled_ink() {
    type Add = fn(&mut egui::Ui, &str);
    let looks: [(&str, Add, Color32); 3] = [
        ("Plain", |ui, t| { widgets::button(ui, t); }, theme::EDGE_CONTROL),
        // Gold is for selection and focus: a disabled primary has the plain control edge.
        ("Primary", |ui, t| { widgets::primary_button(ui, t); }, theme::EDGE_CONTROL),
        ("Danger", |ui, t| { widgets::danger_button(ui, t); }, theme::DANGER),
    ];
    for (case, rs) in both() {
        for (text, add, normal) in looks {
            // One button alone: its own rect is the only one painted.
            let h = themed(&rs, move |ui| {
                ui.add_enabled_ui(false, |ui| add(ui, text));
            });
            assert_eq!(ink_of(&h, text), (theme::DISABLED_INK, 1.0), "{case}: {text} ink, unfaded");
            let own: Vec<(Color32, Color32)> = rects(&h).iter().filter(|r| r.stroke.width > 0.0).map(|r| (r.fill, r.stroke.color)).collect();
            assert_eq!(own, vec![(Color32::TRANSPARENT, normal.gamma_multiply(0.5))], "{case}: {text}: no fill, half-strength edge");
            let shapes: Vec<_> = h.output().shapes.iter().map(|s| format!("{:?}", s.shape)).collect();
            assert!(shapes.iter().all(|s| !s.contains(&format!("{:?}", theme::PRIMARY_TOP))), "{case}: {text}: no top highlight");
        }
    }
}

/// A fading toast fades its buttons with it: only a disabled ui's fade is undone.
#[test]
fn buttons_fade_with_a_faded_ui() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            ui.scope(|ui| {
                ui.multiply_opacity(0.5);
                widgets::button(ui, "Undo");
            });
        });
        assert_eq!(ink_of(&h, "Undo").0, theme::LABEL.gamma_multiply(0.5), "{case}: an enabled button fades with its ui");
        let edges: Vec<_> = rects(&h).iter().filter(|r| r.stroke.width > 0.0).map(|r| r.stroke.color).collect();
        assert_eq!(edges, vec![theme::EDGE_CONTROL.gamma_multiply(0.5)], "{case}: its box fades too");
    }
}

#[test]
fn hovered_control_edges_are_brighter_than_idle() {
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            widgets::button(ui, "Refresh");
            widgets::chip(ui, "Talk-to", ChipKind::Normal, false);
        });
        for label in ["Refresh", "Talk-to"] {
            h.get_by_label(label).hover();
            h.run_steps(3);
            let stroked: Vec<Color32> = rects(&h).iter().filter(|r| r.stroke.width > 0.0 && r.rect.width() < 300.0).map(|r| r.stroke.color).collect();
            assert!(stroked.len() == 2 && stroked.contains(&theme::LABEL) && stroked.contains(&theme::EDGE_CONTROL), "{stroked:?} {case}: hovered {label} brighter than its idle neighbour");
            assert!(rects(&h).iter().any(|r| r.fill == theme::HOVER_FILL), "{case}: {label} is hovered");
        }
        let v = h.ctx.global_style().visuals.clone();
        assert_eq!(v.widgets.hovered.bg_stroke.color, theme::LABEL, "{case}: hovered text field");
        assert!(contrast(theme::LABEL, theme::BG) > contrast(theme::EDGE_CONTROL, theme::BG));
        let h = themed(&rs, |ui| {
            widgets::chip(ui, "Pickpocket", ChipKind::Hidden, false);
            widgets::option_row(ui, egui::Id::new("row"), "Pickpocket", ChipKind::Hidden, false, false);
        });
        let edges: Vec<Color32> = rects(&h).iter().filter(|r| r.fill == theme::INSET).map(|r| r.stroke.color).collect();
        assert!(edges.contains(&theme::EDGE_CONTROL), "{case}: hidden row edge {edges:?}");
        assert!(!edges.contains(&theme::HOVER_EDGE), "{case}");
    }
}

#[test]
fn controls_use_edge_control() {
    type Add = fn(&mut egui::Ui);
    let controls: [(&str, Add); 6] = [
        ("button", |ui| { widgets::button(ui, "Refresh"); }),
        ("chip", |ui| { widgets::chip(ui, "Talk-to", ChipKind::Normal, false); }),
        ("option row", |ui| { widgets::option_row(ui, egui::Id::new("row"), "Pickpocket", ChipKind::Normal, false, false); }),
        ("segmented", |ui| { widgets::segmented(ui, &mut 0, &[(0, "One"), (1, "Two")]); }),
        ("desktop field", |ui| { crate::text_input::field_in(ui, false, "f", &mut String::new(), "Name", 200.0); }),
        ("phone field", |ui| { crate::text_input::field_in(ui, true, "g", &mut String::new(), "Name", 200.0); }),
    ];
    for (case, rs) in both() {
        for (name, add) in controls {
            let h = themed(&rs, add);
            let edges: Vec<Color32> = rects(&h).iter().filter(|r| r.stroke.width > 0.0).map(|r| r.stroke.color).collect();
            assert!(edges.contains(&theme::EDGE_CONTROL), "{case}: {name} has an EDGE_CONTROL edge: {edges:?}");
            assert!(!edges.contains(&theme::BORDER), "{case}: {name} keeps BORDER: {edges:?}");
        }
    }
}

/// A one-line account chip reading `name`.
fn chip(name: &str) -> crate::ui::session_bar::ChipLabel {
    crate::ui::session_bar::ChipLabel::one_line(name.into())
}

/// The session bar's pill and its Save, with `changes` edits.
fn bar_harness<'a>(rs: &Fonts, changes: usize, enabled: bool) -> Harness<'a> {
    themed(rs, move |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            crate::ui::session_bar::bar(ui, &crate::ui::session_bar::Bar { account: &chip("Test Main"), open: true, others: &[], changes, blocker: None, undo: false, busy: false, back: true });
        });
    })
}

#[test]
fn unsaved_pill_colours() {
    for (case, rs) in both() {
        let h = bar_harness(&rs, 2, true);
        assert_eq!(stroke_of_fill(&h, theme::UNSAVED_FILL), vec![theme::WARNING], "{case}: amber edge on UNSAVED_FILL");
        assert_eq!(ink_of(&h, "• 2 changes").0, theme::WARNING, "{case}");
        assert!(contrast(theme::WARNING, theme::UNSAVED_FILL) >= 4.5);
    }
}

#[test]
fn disabled_session_bar_chip_matches_disabled_buttons() {
    for (case, rs) in both() {
        let h = bar_harness(&rs, 0, false);
        let chip = "Test Main ⏷";
        assert_eq!(ink_of(&h, chip), (theme::DISABLED_INK, 1.0), "{case}");
        let transparent: Vec<Color32> = rects(&h).iter().filter(|r| r.fill == Color32::TRANSPARENT).map(|r| r.stroke.color).collect();
        assert!(transparent.contains(&theme::EDGE_CONTROL.gamma_multiply(0.5)), "{case}: {transparent:?}");
    }
}

/// An open account with `n` edits, on the Accounts screen.
fn card_harness(tag: &str, n: usize) -> super::AppHarness {
    let (fs, l) = super::accounts_tests::accounts_fs();
    let mut h = super::accounts_tests::phone_on(tag, fs, l);
    super::accounts_tests::open_game(&mut h, "Test Main · Personal");
    for _ in 0..n {
        let s = &mut h.state_mut().as_mut().unwrap().ws.as_mut().unwrap().session;
        crate::test_support::edit_swaps(s, false, |f| {
            f.lines.remove(0);
        });
    }
    h.state_mut().as_mut().unwrap().screen = super::Screen::Accounts;
    h.run_steps(3);
    h
}

#[test]
fn card_shows_unsaved_pill() {
    let h = card_harness("visual-card-clean", 0);
    assert!(h.query_by_label_contains("• ").is_none(), "no pill without changes");
    let h = card_harness("visual-card-dirty", 2);
    // One pill on the open account's card, one in the session bar.
    let pills = texts(&h, |t| t == "• 2 changes");
    assert_eq!(pills.len(), 2, "bar and card");
    let edges = stroke_of_fill(&h, theme::UNSAVED_FILL);
    assert_eq!(edges, vec![theme::WARNING; 2]);
    assert!(stroke_of_fill(&h, theme::PANEL).contains(&theme::GOLD), "the card keeps its gold selection edge");
}

/// A muted hint row is as tall as its text on the phone, not padded to touch height.
#[test]
fn static_text_rows_are_not_touch_height() {
    let _phone = widgets::phone_touch_for_test();
    for (case, rs) in both() {
        let row = std::rc::Rc::new(std::cell::Cell::new(egui::Rect::NOTHING));
        let seen = row.clone();
        let h = themed(&rs, move |ui| {
            seen.set(ui.horizontal(|ui| ui.label(egui::RichText::new("Tap an item for its bank swaps.").color(theme::MUTED))).response.rect);
        });
        assert!(row.get().height() < widgets::min_touch() / 2.0, "{case}: a hint row is {} high", row.get().height());
        drop(h);
    }
}

/// The tab level that is not a filter: screens are boxed segments in the pixel chrome face.
#[test]
fn screen_tabs_use_pixel_face() {
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::segmented(ui, &mut 0, &[(0, "Accounts"), (1, "Swaps")]);
        });
        for text in ["Accounts", "Swaps"] {
            assert_pixel(&h, text, "label", "rs_bold12", &rs, case);
        }
    }
}

const PILLS: [(u8, &str); 3] = [(0, "All"), (1, "Entry"), (2, "Alt")];

/// Filters: separate small pills in the sans, the selected one filled, no gold anywhere.
#[test]
fn filters_are_pills_without_gold() {
    let _phone = widgets::phone_touch_for_test();
    for (case, rs) in both() {
        let h = themed(&rs, |ui| {
            widgets::filter_pills(ui, &mut 1, &PILLS, |l| format!("Show {l}"));
        });
        let pills: Vec<_> = rects(&h).into_iter().filter(|r| r.stroke.width > 0.0).collect();
        assert_eq!(pills.len(), 3, "{case}: one edged pill each");
        assert!(pills.iter().all(|r| r.stroke.color == theme::EDGE_CONTROL), "{case}: control edges, no gold");
        let fills: Vec<Color32> = pills.iter().map(|r| r.fill).collect();
        assert_eq!(fills, [Color32::TRANSPARENT, theme::SELECTED_FILL, Color32::TRANSPARENT], "{case}");
        for t in PILLS.map(|(_, l)| l) {
            assert_body(&h, t, &rs, case);
        }
        assert_eq!(ink_of(&h, "Entry").0, theme::HEADING, "{case}: selected ink");
        assert_eq!(ink_of(&h, "All").0, theme::LABEL, "{case}: idle ink");
        assert!(contrast(theme::HEADING, theme::SELECTED_FILL) >= 4.5);
        let rs: Vec<_> = pills.iter().map(|r| r.rect).collect();
        for w in rs.windows(2) {
            assert_eq!(w[1].left() - w[0].right(), theme::SPACE_S, "{case}: a gap between pills");
        }
        assert!(rs.iter().all(|r| r.height() == theme::CONTROL_S), "{case}: painted compact on the phone");
        for (_, l) in PILLS {
            // A wrapped row's band (UX step 6 ruling): 40 on the phone, at least 48 wide.
            let node = h.get_by_label(&format!("Show {l}")).rect();
            assert!(node.height() == widgets::row_touch() && node.width() >= widgets::min_touch(), "{case}: {l} is hit {node:?}");
        }
    }
}

#[test]
fn filter_pills_keep_their_names_and_change_the_value() {
    let mut value = 0;
    let mut h = themed(&Fonts::none(), move |ui| {
        widgets::filter_pills(ui, &mut value, &PILLS, |l| format!("Show {l}"));
        ui.label(format!("value {value}"));
    });
    for l in ["Show All", "Show Entry", "Show Alt"] {
        assert!(h.query_by_label(l).is_some(), "{l}");
    }
    h.get_by_label("Show Alt").click();
    h.run_steps(2);
    assert!(h.query_by_label("value 2").is_some());
}

#[test]
fn filter_pills_wrap_on_a_narrow_width() {
    let _phone = widgets::phone_touch_for_test();
    let mut h = Harness::builder().with_size(vec2(160.0, 400.0)).build_ui(|ui| {
        if ui.style().text_styles.contains_key(&theme::game_style()) {
            widgets::filter_pills(ui, &mut 0, &PILLS, |l| format!("Show {l}"));
        }
    });
    theme::apply(&h.ctx);
    theme::install_fonts(&h.ctx, &RsFonts::default(), FontChoice::RuneScape);
    h.run_steps(3);
    let tops: std::collections::BTreeSet<i32> = PILLS.iter().map(|(_, l)| h.get_by_label(&format!("Show {l}")).rect().top() as i32).collect();
    assert!(tops.len() > 1, "pills wrap onto more rows: {tops:?}");
    assert!(PILLS.iter().all(|(_, l)| h.get_by_label(&format!("Show {l}")).rect().right() <= 160.5));
}

/// A focused pill's ring follows the pill's round ends (its radius is half its height),
/// not the square-ish control corners; unfocused pills have none.
#[test]
fn filter_pill_focus_ring_is_round() {
    let _phone = widgets::phone_touch_for_test();
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            widgets::filter_pills(ui, &mut 0, &PILLS, |l| format!("Show {l}"));
        });
        let rings = |h: &Harness<'_>| -> Vec<RectShape> {
            rects(h).into_iter().filter(|r| r.stroke.width == 2.0 && r.stroke.color == theme::FOCUS && r.fill == Color32::TRANSPARENT).collect()
        };
        assert!(rings(&h).is_empty(), "{case}: no ring unfocused");
        h.get_by_label("Show Entry").focus();
        h.run_steps(2);
        let pill = widgets::painted_for_test(&h.ctx).into_iter().find(|(n, _)| n == "Show Entry").expect("the painted pill").1;
        let ring = rings(&h);
        assert_eq!(ring.len(), 1, "{case}: one ring when focused");
        assert_eq!(ring[0].corner_radius.nw as f32, (pill.height() / 2.0).floor() + 2.0, "{case}: the pill's own radius, 2 pt out");
    }
}

/// On the phone a focused chip's ring hugs the painted chip, not its larger hit slot;
/// Enter on a focused pill still picks it.
#[test]
fn focus_ring_hugs_the_visual() {
    let _phone = widgets::phone_touch_for_test();
    let mut h = themed(&Fonts::none(), |ui| {
        widgets::chip(ui, "Talk-to", ChipKind::Normal, false);
    });
    h.get_by_label("Talk-to").focus();
    h.run_steps(2);
    let ring: Vec<_> = rects(&h).into_iter().filter(|r| r.stroke.width == 2.0 && r.stroke.color == theme::FOCUS && r.fill == Color32::TRANSPARENT).collect();
    assert_eq!(ring.len(), 1, "one ring");
    let painted = widgets::painted_for_test(&h.ctx);
    let chip = painted.iter().find(|(n, _)| n == "Talk-to").expect("the chip's painted box").1;
    assert_eq!(chip.height(), theme::CONTROL_S, "painted compact");
    assert_eq!(ring[0].rect, chip.expand(2.0), "the ring is round the painted chip, a 2 pt gap out");
    assert!(h.get_by_label("Talk-to").rect().height() >= widgets::row_touch(), "hit a chip row tall");
    drop(h);
    let mut value = 0;
    let mut h = themed(&Fonts::none(), move |ui| {
        widgets::filter_pills(ui, &mut value, &PILLS, |l| format!("Show {l}"));
        ui.label(format!("value {value}"));
    });
    h.get_by_label("Show Alt").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.query_by_label("value 2").is_some(), "Enter picked Alt");
}

/// Enter on a focused pill picks it, as a tap does.
#[test]
fn filter_pill_enter_picks_it() {
    let mut value = 0;
    let mut h = themed(&Fonts::none(), move |ui| {
        widgets::filter_pills(ui, &mut value, &PILLS, |l| format!("Show {l}"));
        ui.label(format!("value {value}"));
    });
    h.get_by_label("Show Alt").focus();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(h.query_by_label("value 2").is_some(), "Enter picked Alt");
}

/// Every filter the swaps screen shows fits a 360 pt phone: the pills wrap, none passes
/// the right edge.
#[test]
fn swaps_filter_pills_fit_360() {
    let _phone = widgets::phone_touch_for_test();
    for (case, rs) in both() {
        let mut value = crate::ui::swaps::CATEGORIES[0].0;
        let mut h = Harness::builder().with_size(vec2(360.0, 640.0)).build_ui(move |ui| {
            if ui.style().text_styles.contains_key(&theme::game_style()) {
                widgets::filter_pills(ui, &mut value, &crate::ui::swaps::CATEGORIES, |l| format!("Show {l}"));
            }
        });
        theme::apply(&h.ctx);
        theme::install_fonts(&h.ctx, &rs.rs, rs.choice);
        h.run_steps(3);
        let room = h.ctx.content_rect().right();
        for (_, l) in crate::ui::swaps::CATEGORIES {
            let r = h.get_by_label(&format!("Show {l}")).rect();
            assert!(r.right() <= room, "{case}: {l} ends at {} of {room}", r.right());
        }
        let tops: std::collections::BTreeSet<i32> = crate::ui::swaps::CATEGORIES.iter().map(|(_, l)| h.get_by_label(&format!("Show {l}")).rect().top() as i32).collect();
        assert!(tops.len() > 1, "{case}: they wrap: {tops:?}");
    }
}

/// A focused sub-tab gets the same focus ring as every other control.
#[test]
fn underline_tab_has_focus_ring() {
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            widgets::underline_tabs_named(ui, &mut 0, &[(0, "Entry swaps"), (1, "Alt swaps")], |l| l.to_string());
        });
        let ring = |h: &Harness<'_>| rects(h).iter().filter(|r| r.stroke.width == 2.0 && r.stroke.color == theme::FOCUS && r.fill == Color32::TRANSPARENT).count();
        assert_eq!(ring(&h), 0, "{case}: no ring unfocused");
        h.get_by_label("Alt swaps").focus();
        h.run_steps(2);
        assert_eq!(ring(&h), 1, "{case}: ring when focused");
    }
}

/// The ring of a focused segment is painted after every cell, so no later cell covers it.
#[test]
fn segmented_ring_not_overpainted() {
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            widgets::segmented(ui, &mut 1, &[(0, "One"), (1, "Two"), (2, "Three")]);
        });
        h.get_by_label("One").focus();
        h.run_steps(2);
        let all = rects(&h);
        let ring = all.iter().rposition(|r| r.stroke.width == 2.0 && r.stroke.color == theme::FOCUS).expect("a ring");
        assert_eq!(ring, all.len() - 1, "{case}: the ring is painted last, over the cells");
    }
}

/// On a 360 pt phone a long account name is cut with "..." and the arrow stays, the chip
/// stopping short of Undo.
#[test]
fn long_account_keeps_its_arrow_at_360() {
    let _phone = widgets::phone_touch_for_test();
    for (case, rs) in both() {
        let mut h = themed(&rs, |ui| {
            ui.scope(|ui| {
                ui.set_max_width(360.0 - 16.0);
                crate::ui::session_bar::bar(ui, &crate::ui::session_bar::Bar { account: &chip("A very long account name, Personal copy two"), open: true, others: &[], changes: 3, blocker: None, undo: true, busy: false, back: true });
            });
        });
        h.run_steps(2);
        let t = texts(&h, |t| t.contains('\u{23f7}'));
        assert_eq!(t.len(), 1, "{case}: the chip's text");
        let (text, right) = (t[0].galley.text().to_owned(), t[0].pos.x + t[0].galley.size().x);
        assert!(text.ends_with(" \u{23f7}") && text.contains('\u{2026}'), "{case}: cut name, arrow kept: {text:?}");
        let undo = h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo").rect();
        assert!(right <= undo.left() + 0.5, "{case}: the chip stops short of Undo: {right} vs {}", undo.left());
    }
}
