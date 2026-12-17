//! Herb labels on item slots, like RuneLite's "Item Identification" plugin: a short text
//! at the slot's bottom-left tells herb seeds, clean herbs and grimy herbs apart.
//!
//! The names are from RuneLite's `ItemIdentification` table (the HERB and SEED_HERB
//! entries): runelite-client/src/main/java/net/runelite/client/plugins/
//! itemidentification/ItemIdentification.java
//!
//! Copyright (c) 2019, Hydrox6 <ikada@protonmail.ch>
//! All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without modification,
//! are permitted provided that the following conditions are met:
//!
//! 1. Redistributions of source code must retain the above copyright notice, this
//!    list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright notice, this
//!    list of conditions and the following disclaimer in the documentation and/or
//!    other materials provided with the distribution.
//!
//! THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY
//! EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES
//! OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT
//! SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT,
//! INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED
//! TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR
//! BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
//! CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN
//! ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH
//! DAMAGE.
//!
//! The potted trees come from its SAPLING entries (medName, shortName) the same way.
//!
//! Matching is by item name (from the item list), never by item id: the plant names are
//! "{tree} seedling", "{tree} seedling (w)" and "{tree} sapling". Grimy herbs get a
//! green tint and watered seedlings a blue one; the tints are the app's own, RuneLite
//! has neither.

use eframe::egui::{self, pos2, Color32, Painter, Rect};

use crate::settings::{DisplaySettings, LabelLength};
use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HerbKind {
    Seed,
    Clean,
    Grimy,
    Plant(PlantStage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlantStage {
    Seedling,
    Watered,
    Sapling,
}

/// One herb: the clean item's name, its seed's name (if it has one), and RuneLite's
/// medium and short labels.
struct Herb {
    clean: &'static str,
    seed: Option<&'static str>,
    medium: &'static str,
    short: &'static str,
}

const fn herb(clean: &'static str, seed: Option<&'static str>, medium: &'static str, short: &'static str) -> Herb {
    Herb { clean, seed, medium, short }
}

/// RuneLite's HERB and SEED_HERB entries (medName, shortName), by item name.
const HERBS: &[Herb] = &[
    herb("guam leaf", Some("guam seed"), "Guam", "G"),
    herb("marrentill", Some("marrentill seed"), "Marren", "M"),
    herb("tarromin", Some("tarromin seed"), "Tarro", "TAR"),
    herb("harralander", Some("harralander seed"), "Harra", "HAR"),
    herb("ranarr weed", Some("ranarr seed"), "Ranarr", "R"),
    herb("toadflax", Some("toadflax seed"), "Toad", "TOA"),
    herb("irit leaf", Some("irit seed"), "Irit", "I"),
    herb("avantoe", Some("avantoe seed"), "Avan", "A"),
    herb("kwuarm", Some("kwuarm seed"), "Kwuarm", "K"),
    herb("snapdragon", Some("snapdragon seed"), "Snap", "S"),
    herb("cadantine", Some("cadantine seed"), "Cadan", "C"),
    herb("lantadyme", Some("lantadyme seed"), "Lanta", "L"),
    herb("dwarf weed", Some("dwarf weed seed"), "Dwarf", "D"),
    herb("torstol", Some("torstol seed"), "Torstol", "TOR"),
    herb("huasca", Some("huasca seed"), "Huasca", "HUA"),
    // Herbs without a seed in RuneLite's table.
    herb("ardrigal", None, "Ardrig", "ARD"),
    herb("rogue's purse", None, "Rogue", "ROG"),
    herb("sito foil", None, "Sito", "SF"),
    herb("snake weed", None, "Snake", "SW"),
    herb("volencia moss", None, "Volenc", "V"),
];

/// One potted tree: its lower-case name and RuneLite's medium and short labels.
struct Tree {
    name: &'static str,
    medium: &'static str,
    short: &'static str,
}

const fn tree(name: &'static str, medium: &'static str, short: &'static str) -> Tree {
    Tree { name, medium, short }
}

/// RuneLite's SAPLING entries (medName, shortName), by tree name.
const TREES: &[Tree] = &[
    tree("oak", "Oak", "OAK"),
    tree("willow", "Willow", "WIL"),
    tree("maple", "Maple", "MAP"),
    tree("yew", "Yew", "YEW"),
    tree("magic", "Magic", "MAG"),
    tree("redwood", "Red", "RED"),
    tree("teak", "Teak", "TEAK"),
    tree("mahogany", "Mahog", "MAHOG"),
    tree("camphor", "Camphor", "CAM"),
    tree("ironwood", "Iron", "IRON"),
    tree("rosewood", "Rose", "ROSE"),
    tree("apple", "Apple", "APP"),
    tree("banana", "Banana", "BAN"),
    tree("orange", "Orange", "ORA"),
    tree("curry", "Curry", "CUR"),
    tree("pineapple", "Pine", "PINE"),
    tree("papaya", "Papaya", "PAP"),
    tree("palm", "Palm", "PALM"),
    tree("dragonfruit", "Dragon", "DRAG"),
    tree("calquat", "Calquat", "CALQ"),
    tree("celastrus", "Celas", "CEL"),
    tree("spirit", "Spirit", "SPI"),
    tree("crystal", "Crystal", "CRY"),
];

/// What `item_name` is, and its index in the herb table (the tree table for a plant).
/// Case-insensitive.
pub fn classify(item_name: &str) -> Option<(HerbKind, usize)> {
    let name = item_name.trim().to_lowercase();
    let plant = |tree: &str, stage| {
        let rest = name.strip_prefix(tree)?.strip_prefix(' ')?;
        let hit = match stage {
            PlantStage::Seedling => rest == "seedling",
            PlantStage::Watered => rest == "seedling (w)",
            PlantStage::Sapling => rest == "sapling",
        };
        hit.then_some(HerbKind::Plant(stage))
    };
    if let Some(found) = TREES.iter().enumerate().find_map(|(i, t)| {
        [PlantStage::Seedling, PlantStage::Watered, PlantStage::Sapling].into_iter().find_map(|st| plant(t.name, st)).map(|k| (k, i))
    }) {
        return Some(found);
    }
    let grimy = name.strip_prefix("grimy ");
    HERBS.iter().enumerate().find_map(|(i, h)| {
        if name == h.clean {
            Some((HerbKind::Clean, i))
        } else if h.seed == Some(name.as_str()) {
            Some((HerbKind::Seed, i))
        } else if grimy == Some(h.clean) {
            Some((HerbKind::Grimy, i))
        } else {
            None
        }
    })
}

/// The label to draw on an item called `item_name`, if its kind is switched on.
pub fn label(item_name: &str, s: &DisplaySettings) -> Option<(&'static str, HerbKind)> {
    let (kind, i) = classify(item_name)?;
    let on = match kind {
        HerbKind::Seed => s.seeds,
        HerbKind::Clean => s.herbs,
        HerbKind::Grimy => s.grimy,
        HerbKind::Plant(_) => s.plants,
    };
    let (short, medium) = match kind {
        HerbKind::Plant(_) => (TREES[i].short, TREES[i].medium),
        _ => (HERBS[i].short, HERBS[i].medium),
    };
    on.then_some((if s.length == LabelLength::Short { short } else { medium }, kind))
}

pub fn ink(kind: HerbKind) -> Color32 {
    match kind {
        HerbKind::Grimy => theme::GRIMY,
        HerbKind::Plant(PlantStage::Watered) => theme::WATERED,
        _ => Color32::WHITE,
    }
}

// ---- The settings in the UI context ----------------------------------------------

fn key() -> egui::Id {
    egui::Id::new("display-settings")
}

/// Makes `s` the settings every item slot of this context draws with.
pub fn install(ctx: &egui::Context, s: DisplaySettings) {
    ctx.data_mut(|d| d.insert_temp(key(), s));
}

/// The settings in use (the defaults until [`install`]ed).
pub fn current(ctx: &egui::Context) -> DisplaySettings {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

/// Draws the herb label for `item_name` (if any) at the bottom-left of `rect` with a 1 pt
/// shadow, at a slot label's size ([`theme::slot_sizes`]): never past `rect`'s
/// right or top edge, shadow included, so a long one is drawn smaller, never cut.
pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, item_name: &str) {
    let Some((text, kind)) = label(item_name, &current(ctx)) else { return };
    paint_text(ctx, painter, rect, text, kind);
}

/// The 1 pt offset of a label's shadow.
const SHADOW_OFFSET: f32 = 1.0;

fn paint_text(ctx: &egui::Context, painter: &Painter, rect: Rect, text: &str, kind: HerbKind) {
    let family = theme::overlay_style().resolve(&ctx.global_style()).family;
    let room = egui::vec2(rect.width() - SHADOW_OFFSET, rect.height());
    let layout = |size: f32| painter.layout_no_wrap(text.to_owned(), egui::FontId::new(size, family.clone()), ink(kind));
    let fits = |g: &egui::Galley| g.size().x <= room.x && g.size().y <= room.y;
    // The largest size that fits (the RuneScape face steps down by whole pixel scales),
    // else the smallest, shrunk until it fits in steps of half a screen pixel, so a
    // window resized across many widths rasterises a few sizes, not one per width.
    let sizes = theme::slot_sizes(ctx);
    let mut size = sizes[sizes.len() - 1];
    let mut g = layout(size);
    for &s in sizes.iter() {
        let at = layout(s);
        if fits(&at) {
            (size, g) = (s, at);
            break;
        }
    }
    let half_px = ctx.pixels_per_point() * 2.0;
    while !fits(&g) && room.x > 0.0 && room.y > 0.0 {
        let shrunk = size * (room.x / g.size().x).min(room.y / g.size().y).min(1.0) * 0.98;
        let stepped = (shrunk * half_px).floor() / half_px;
        if stepped <= 0.0 {
            break;
        }
        size = stepped;
        g = layout(size);
    }
    // Two layouts: a galley's own colour wins over the colour given to `galley`.
    let shadow = painter.layout_no_wrap(text.to_owned(), egui::FontId::new(size, family), theme::SHADOW);
    let pos = pos2(rect.left(), rect.bottom() - g.size().y);
    painter.galley(pos + egui::vec2(SHADOW_OFFSET, SHADOW_OFFSET), shadow, theme::SHADOW);
    painter.galley(pos, g, ink(kind));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(name: &str) -> Option<HerbKind> {
        classify(name).map(|(k, _)| k)
    }

    #[test]
    fn classify_seed_clean_grimy() {
        assert_eq!(kind("Ranarr seed"), Some(HerbKind::Seed));
        assert_eq!(kind("Ranarr weed"), Some(HerbKind::Clean));
        assert_eq!(kind("Grimy ranarr weed"), Some(HerbKind::Grimy));
        assert_eq!(kind("Guam leaf"), Some(HerbKind::Clean));
        assert_eq!(kind("Dwarf weed seed"), Some(HerbKind::Seed));
        assert_eq!(kind("Torstol"), Some(HerbKind::Clean));
        assert_eq!(kind("Grimy torstol"), Some(HerbKind::Grimy));
        assert_eq!(kind("GRIMY GUAM LEAF"), Some(HerbKind::Grimy));
        assert_eq!(classify("Ranarr seed").map(|(_, i)| i), classify("Grimy ranarr weed").map(|(_, i)| i));
    }

    #[test]
    fn classify_ignores_others() {
        assert_eq!(classify("Ranarr potion (unf)"), None);
        assert_eq!(classify("Bird nest"), None);
        assert_eq!(classify("Seed box"), None);
        assert_eq!(classify("Grimy"), None);
    }

    #[test]
    fn label_respects_switches_and_length() {
        let mut s = DisplaySettings::default();
        assert_eq!(label("Ranarr weed", &s), Some(("R", HerbKind::Clean)));
        assert_eq!(label("Grimy torstol", &s), Some(("TOR", HerbKind::Grimy)));
        s.length = LabelLength::Medium;
        assert_eq!(label("Ranarr weed", &s), Some(("Ranarr", HerbKind::Clean)));
        s.herbs = false;
        assert_eq!(label("Ranarr weed", &s), None);
        assert_eq!(label("Ranarr seed", &s), Some(("Ranarr", HerbKind::Seed)));
        s.seeds = false;
        s.grimy = false;
        assert_eq!(label("Ranarr seed", &s), None);
        assert_eq!(label("Grimy ranarr weed", &s), None);
    }

    #[test]
    fn classify_potted_trees() {
        assert_eq!(kind("Oak seedling"), Some(HerbKind::Plant(PlantStage::Seedling)));
        assert_eq!(kind("Oak seedling (w)"), Some(HerbKind::Plant(PlantStage::Watered)));
        assert_eq!(kind("Oak sapling"), Some(HerbKind::Plant(PlantStage::Sapling)));
        assert_eq!(kind("MAHOGANY SAPLING"), Some(HerbKind::Plant(PlantStage::Sapling)));
        assert_eq!(kind("Dragonfruit seedling (w)"), Some(HerbKind::Plant(PlantStage::Watered)));
        assert_eq!(kind("Crystal sapling"), Some(HerbKind::Plant(PlantStage::Sapling)));
        let i = |n| classify(n).map(|(_, i)| i);
        assert!(i("Oak seedling").is_some());
        assert_eq!(i("Oak seedling"), i("Oak seedling (w)"));
        assert_eq!(i("Oak seedling"), i("Oak sapling"));
        assert_ne!(i("Oak sapling"), i("Yew sapling"));
    }

    #[test]
    fn classify_ignores_quest_saplings_and_seeds() {
        for n in ["Auguste's sapling", "White tree sapling", "Acorn", "Oak seed", "Seedling"] {
            assert_eq!(classify(n), None, "{n}");
        }
    }

    #[test]
    fn plant_labels_respect_the_switch_and_length() {
        let mut s = DisplaySettings::default();
        let stage = |st| HerbKind::Plant(st);
        assert_eq!(label("Oak sapling", &s), Some(("OAK", stage(PlantStage::Sapling))));
        s.length = LabelLength::Medium;
        assert_eq!(label("Oak seedling (w)", &s), Some(("Oak", stage(PlantStage::Watered))));
        s.plants = false;
        assert_eq!(label("Oak sapling", &s), None);
        assert_eq!(label("Ranarr weed", &s), Some(("Ranarr", HerbKind::Clean)));
        assert_eq!(ink(stage(PlantStage::Watered)), theme::WATERED);
        assert_eq!(ink(stage(PlantStage::Seedling)), Color32::WHITE);
        assert_eq!(ink(stage(PlantStage::Sapling)), Color32::WHITE);
    }

    /// The RuneScape faces: the built ones in `BANKSTANDER_FONTS` when it has them, else
    /// the test face for each.
    fn rs_fonts() -> crate::fonts::RsFonts {
        let built = std::env::var_os("BANKSTANDER_FONTS").map(|d| crate::fonts::load(std::path::Path::new(&d)));
        built.filter(crate::fonts::RsFonts::usable).unwrap_or_else(|| {
            let f = || Some(osrs_fonts::testutil::sample_ttf());
            crate::fonts::RsFonts { plain11: f(), plain12: f(), bold12: f() }
        })
    }

    /// Every label of the tables (herbs, their seeds and grimy herbs, potted trees), both
    /// lengths.
    fn every_label() -> Vec<&'static str> {
        HERBS.iter().flat_map(|h| [h.medium, h.short]).chain(TREES.iter().flat_map(|t| [t.medium, t.short])).collect()
    }

    /// A label too long for its slot even at the smallest size is shrunk to a size of
    /// whole half pixels at the screen's scale (E5): a window resized across many widths
    /// rasterises a few sizes, not one per width.
    #[test]
    fn shrunk_label_sizes_are_half_pixel_steps() {
        for ppp in [1.0, 1.25, 2.625] {
            let draw = |ui: &mut egui::Ui| {
                if !ui.style().text_styles.contains_key(&theme::overlay_style()) {
                    return;
                }
                for (i, w) in [9.0, 11.3, 13.7, 17.1].into_iter().enumerate() {
                    let rect = Rect::from_min_size(pos2(i as f32 * 40.0, 0.0), egui::vec2(w, 30.0));
                    paint_text(ui.ctx(), ui.painter(), rect, "Cadantine", HerbKind::Clean);
                }
            };
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 100.0)).with_pixels_per_point(ppp).build_ui(draw);
            theme::apply(&h.ctx);
            theme::install_fonts(&h.ctx, &crate::fonts::RsFonts::default(), theme::FontChoice::NotoSans);
            h.run_steps(3);
            let mut sizes = Vec::new();
            fn walk(s: &egui::Shape, out: &mut Vec<f32>) {
                match s {
                    egui::Shape::Text(t) => out.push(t.galley.job.sections[0].format.font_id.size),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            for cs in &h.output().shapes {
                walk(&cs.shape, &mut sizes);
            }
            assert_eq!(sizes.len(), 8, "four labels and their shadows");
            for s in sizes {
                let half_px = s * ppp * 2.0;
                assert!((half_px - half_px.round()).abs() < 1e-3, "{s} pt at {ppp}: {half_px} half pixels");
            }
        }
    }

    /// Bug: in Noto Sans the labels were at the overlay size and ran past their slot
    /// ("Torstol", "Cadantine"). Every label, in both fonts, on the phone and the
    /// desktop and at every cell size the bank grid makes (20 to 80 pt a step), stays
    /// inside the slot's painted area (`SLOT_INSET` and 1 pt in), across and down to its
    /// bottom edge, its 1 pt shadow included: smaller, never cut.
    #[test]
    fn labels_fit_their_slot_in_both_fonts() {
        let labels = every_label();
        for (ppp, choice) in [2.625, 1.0].into_iter().flat_map(|p| [theme::FontChoice::RuneScape, theme::FontChoice::NotoSans].map(move |c| (p, c))) {
            let cells: Vec<f32> = (20..=80).step_by(4).map(|step| step as f32 - 3.0).collect();
            let all = labels.clone();
            let cells_in = cells.clone();
            let draw = move |ui: &mut egui::Ui| {
                if !ui.style().text_styles.contains_key(&theme::overlay_style()) {
                    return;
                }
                for (row, cell) in cells_in.iter().enumerate() {
                    for (col, text) in all.iter().enumerate() {
                        let slot = Rect::from_min_size(pos2(col as f32 * 90.0, row as f32 * 90.0), egui::vec2(*cell, *cell));
                        let rect = slot.shrink(crate::ui::widgets::SLOT_INSET + 1.0);
                        paint_text(ui.ctx(), ui.painter(), rect, text, HerbKind::Clean);
                    }
                }
            };
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(4000.0, 2000.0)).with_pixels_per_point(ppp).build_ui(draw);
            theme::apply(&h.ctx);
            theme::install_fonts(&h.ctx, &rs_fonts(), choice);
            h.run_steps(3);
            let mut seen = 0;
            fn walk(s: &egui::Shape, out: &mut Vec<egui::epaint::TextShape>) {
                match s {
                    egui::Shape::Text(t) => out.push(t.clone()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            let mut shapes = Vec::new();
            for cs in &h.output().shapes {
                walk(&cs.shape, &mut shapes);
            }
            for t in shapes.iter().filter(|t| t.galley.job.sections[0].format.color != theme::SHADOW) {
                let (col, row) = ((t.pos.x / 90.0).floor() as usize, (t.pos.y / 90.0).floor() as usize);
                let slot = Rect::from_min_size(pos2(col as f32 * 90.0, row as f32 * 90.0), egui::vec2(cells[row], cells[row]));
                let room = slot.shrink(crate::ui::widgets::SLOT_INSET + 1.0);
                let text = t.galley.text();
                // The shadow is the same galley 1 pt right of it.
                let right = t.pos.x + t.galley.size().x + 1.0;
                assert!(right <= room.right() + 1e-3, "{choice:?} at {ppp}, cell {}: {text:?} ends at {right}, room to {}", cells[row], room.right());
                assert!(t.pos.y >= room.top() - 1e-3, "{choice:?} at {ppp}, cell {}: {text:?} rises to {}, room from {}", cells[row], t.pos.y, room.top());
                seen += 1;
            }
            assert_eq!(seen, labels.len() * cells.len(), "{choice:?} at {ppp}: every label drawn");
        }
    }
}
