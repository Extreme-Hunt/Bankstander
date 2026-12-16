//! Type roles and text shadows (UX step 4): pixel faces for chrome and game words, a
//! readable sans for data and prose, a text shadow only on imagery. Each check runs with
//! the RuneScape fonts built and without them (the pixel families then lead with
//! Pixelify Sans).

use eframe::egui::epaint::TextShape;
use eframe::egui::{self, vec2, Color32, FontFamily, Shape};
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

use crate::ui::theme::{self, RsFonts};
use crate::ui::widgets::{self, ChipKind, MenuEntry};

const PIXELIFY: &[u8] = include_bytes!("../assets/fonts/PixelifySans-Regular.ttf");

/// Every RuneScape face "built" (Pixelify's bytes stand in for them).
fn built() -> RsFonts {
    let f = || Some(PIXELIFY.to_vec());
    RsFonts { plain11: f(), plain12: f(), bold12: f(), quill8: f() }
}

/// Both font set-ups: none built, all built.
fn both() -> [(&'static str, RsFonts); 2] {
    [("no RS fonts", RsFonts::default()), ("RS fonts", built())]
}

/// A harness drawing `add` with the theme and `rs` installed, run until settled.
fn themed<'a>(rs: &RsFonts, mut add: impl FnMut(&mut egui::Ui) + 'a) -> Harness<'a> {
    // The harness runs a first frame before the fonts are in: draw nothing until they are.
    let draw = move |ui: &mut egui::Ui| {
        if ui.style().text_styles.contains_key(&theme::game_style()) {
            add(ui);
        }
    };
    let mut h = Harness::builder().with_size(vec2(412.0, 915.0)).build_ui(draw);
    theme::apply(&h.ctx);
    theme::install_fonts(&h.ctx, rs);
    h.run_steps(3);
    h
}

/// The last frame's painted texts whose text satisfies `want`.
fn texts(h: &Harness, want: impl Fn(&str) -> bool) -> Vec<TextShape> {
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
fn families_of(h: &Harness, text: &str) -> Vec<FontFamily> {
    let shapes = texts(h, |t| t == text);
    assert!(!shapes.is_empty(), "{text:?} is painted");
    shapes.iter().flat_map(|t| t.galley.job.sections.iter().map(|s| s.format.font_id.family.clone())).collect()
}

/// The first font of `family`'s chain.
fn lead(h: &Harness, family: &FontFamily) -> String {
    h.ctx.fonts(|f| f.definitions().families[family][0].clone())
}

/// `text` is painted only in a family led by the default sans (egui's Ubuntu).
fn assert_sans(h: &Harness, text: &str, case: &str) {
    let sans = lead(h, &FontFamily::Proportional);
    for fam in families_of(h, text) {
        assert_eq!(lead(h, &fam), sans, "{case}: {text:?} in {fam:?}");
    }
}

/// `text` is painted only in `family`, led by `rs_face` when the RS fonts are built and
/// by Pixelify when not.
fn assert_pixel(h: &Harness, text: &str, family: &str, rs_face: &str, rs: &RsFonts, case: &str) {
    let want = if rs.count() > 0 { rs_face } else { "pixelify" };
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
        assert_sans(&h, "Taken at 21:40, 3 files.", case);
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
        assert_sans(&h, "Herb seeds", case);
        assert_no_shadow(&h, "Herb seeds", case);
        assert_sans(&h, "150 of 150 lines", case);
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
