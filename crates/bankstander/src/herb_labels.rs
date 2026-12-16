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

use std::io;
use std::path::Path;

use eframe::egui::{self, pos2, Color32, Painter, Rect};

use crate::ui::theme;
use crate::ui::widgets::DragHold;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelLength {
    Short,
    Medium,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelSettings {
    pub seeds: bool,
    pub herbs: bool,
    pub grimy: bool,
    pub plants: bool,
    pub length: LabelLength,
    /// "Bank: hold before dragging" (bank items and tags), and "Swaps: …" (the swap
    /// chips). Kept with the display settings; a file without them: Short.
    pub bank_drag_hold: DragHold,
    pub swaps_drag_hold: DragHold,
    /// "Interface size" in percent (one of `layout::UI_SCALES`; desktop), `None` until
    /// the user picks one (until then the default decided at start from the monitor, see
    /// `layout::auto_scale`).
    pub ui_scale: Option<u16>,
    /// "Font": the RuneScape faces (the default) or Noto Sans.
    pub font: theme::FontChoice,
}

impl Default for LabelSettings {
    fn default() -> Self {
        LabelSettings { seeds: true, herbs: true, grimy: true, plants: true, length: LabelLength::Short, bank_drag_hold: DragHold::default(), swaps_drag_hold: DragHold::default(), ui_scale: None, font: theme::FontChoice::RuneScape }
    }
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
pub fn label(item_name: &str, s: &LabelSettings) -> Option<(&'static str, HerbKind)> {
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

// ---- Settings on disk and in the UI context --------------------------------------

const FILE: &str = "display.txt";

/// The saved settings; a missing or corrupt file means the defaults.
pub fn load(dir: &Path) -> LabelSettings {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| parse(&t)).unwrap_or_default()
}

/// Saves the settings, whole (see `osrs_sync::write_atomic`).
pub fn save(dir: &Path, s: &LabelSettings) -> io::Result<()> {
    osrs_sync::write_atomic(&dir.join(FILE), render(s).as_bytes())
}

fn render(s: &LabelSettings) -> String {
    let length = if s.length == LabelLength::Short { "short" } else { "medium" };
    let mut text = format!(
        "seeds={}\nherbs={}\ngrimy={}\nplants={}\nlength={length}\nbank_drag_hold={}\nswaps_drag_hold={}\n",
        s.seeds,
        s.herbs,
        s.grimy,
        s.plants,
        s.bank_drag_hold.ms(),
        s.swaps_drag_hold.ms()
    );
    if let Some(pct) = s.ui_scale {
        text.push_str(&format!("ui_scale={pct}\n"));
    }
    if s.font == theme::FontChoice::NotoSans {
        text.push_str("font=noto_sans\n");
    }
    text
}

fn parse(text: &str) -> Option<LabelSettings> {
    let mut s = LabelSettings::default();
    let mut seen = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (k, v) = line.split_once('=')?;
        let flag = || v.trim().parse::<bool>().ok();
        match k.trim() {
            "seeds" => s.seeds = flag()?,
            "herbs" => s.herbs = flag()?,
            "grimy" => s.grimy = flag()?,
            "plants" => s.plants = flag()?,
            "length" => {
                s.length = match v.trim() {
                    "short" => LabelLength::Short,
                    "medium" => LabelLength::Medium,
                    _ => return None,
                }
            }
            "bank_drag_hold" | "swaps_drag_hold" => {
                // Milliseconds (past the range: the most there is); the previous build
                // saved Off, Short or Long.
                let ms = match v.trim() {
                    "off" => 0,
                    "short" => 250,
                    "long" => 500,
                    n => n.parse::<u32>().ok()?.min(u32::from(DragHold::MAX_MS)) as u16,
                };
                let h = DragHold::from_ms(ms)?;
                if k.trim() == "bank_drag_hold" {
                    s.bank_drag_hold = h;
                } else {
                    s.swaps_drag_hold = h;
                }
            }
            "font" => {
                s.font = match v.trim() {
                    "runescape" => theme::FontChoice::RuneScape,
                    "noto_sans" => theme::FontChoice::NotoSans,
                    _ => return None,
                }
            }
            "ui_scale" => {
                let pct = v.trim().parse::<u16>().ok()?;
                s.ui_scale = Some(pct).filter(|p| crate::ui::layout::UI_SCALES.contains(p));
                s.ui_scale?;
            }
            _ => return None,
        }
        // Keys added later may be missing from an older file.
        if !matches!(k.trim(), "plants" | "bank_drag_hold" | "swaps_drag_hold" | "ui_scale" | "font") {
            seen += 1;
        }
    }
    (seen == 4).then_some(s)
}

fn key() -> egui::Id {
    egui::Id::new("herb-label-settings")
}

/// Makes `s` the settings every item slot of this context draws with.
pub fn install(ctx: &egui::Context, s: LabelSettings) {
    ctx.data_mut(|d| d.insert_temp(key(), s));
}

/// The settings in use (the defaults until [`install`]ed).
pub fn current(ctx: &egui::Context) -> LabelSettings {
    ctx.data(|d| d.get_temp(key())).unwrap_or_default()
}

/// Draws the herb label for `item_name` (if any) at the bottom-left of `rect` with a 1 pt
/// shadow, at a slot label's size ([`theme::slot_label_sizes`]): never past `rect`'s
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
    // else the smallest, shrunk until it fits.
    let sizes = theme::slot_label_sizes(theme::rs_installed(ctx), theme::native_ppp(ctx));
    let mut size = sizes[sizes.len() - 1];
    let mut g = layout(size);
    for &s in &sizes {
        let at = layout(s);
        if fits(&at) {
            (size, g) = (s, at);
            break;
        }
    }
    while !fits(&g) && room.x > 0.0 && room.y > 0.0 {
        size *= (room.x / g.size().x).min(room.y / g.size().y).min(1.0) * 0.98;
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
        let mut s = LabelSettings::default();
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
    fn settings_roundtrip_and_corrupt_is_default() {
        let dir = std::env::temp_dir().join(format!("bankstander-herb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), LabelSettings::default(), "missing");
        let holds = [0, 1, 250, 999, 1000].map(|ms| DragHold::from_ms(ms).unwrap());
        for (bank_drag_hold, swaps_drag_hold) in holds.iter().flat_map(|&b| holds.iter().map(move |&w| (b, w))) {
            let s = LabelSettings { seeds: false, herbs: true, grimy: false, plants: false, length: LabelLength::Medium, bank_drag_hold, swaps_drag_hold, ui_scale: None, font: theme::FontChoice::RuneScape };
            save(&dir, &s).unwrap();
            assert_eq!(load(&dir), s, "each kept on its own");
        }
        // A file from before the hold settings: its own values, and both Short.
        std::fs::write(dir.join("display.txt"), "seeds=false\nherbs=true\ngrimy=true\nplants=true\nlength=medium\n").unwrap();
        let old = load(&dir);
        assert_eq!((old.seeds, old.length, old.bank_drag_hold.ms(), old.swaps_drag_hold.ms()), (false, LabelLength::Medium, 250, 250));
        // Saved in milliseconds.
        save(&dir, &LabelSettings { bank_drag_hold: DragHold::from_ms(0).unwrap(), ..LabelSettings::default() }).unwrap();
        let text = std::fs::read_to_string(dir.join("display.txt")).unwrap();
        assert!(text.contains("bank_drag_hold=0\n") && text.contains("swaps_drag_hold=250\n"), "{text}");
        // The words the previous build saved: Off, Short and Long.
        for (word, ms) in [("off", 0), ("short", 250), ("long", 500)] {
            std::fs::write(dir.join("display.txt"), format!("seeds=true\nherbs=true\ngrimy=true\nplants=true\nlength=short\nbank_drag_hold={word}\nswaps_drag_hold={word}\n")).unwrap();
            let s = load(&dir);
            assert_eq!((s.bank_drag_hold.ms(), s.swaps_drag_hold.ms()), (ms, ms), "{word}");
        }
        // Past the range (edited by hand): the most there is.
        std::fs::write(dir.join("display.txt"), "seeds=true\nherbs=true\ngrimy=true\nplants=true\nlength=short\nbank_drag_hold=5000\n").unwrap();
        assert_eq!(load(&dir).bank_drag_hold.ms(), 1000);
        let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["display.txt"], "no temporary file is left");
        std::fs::write(dir.join("display.txt"), "seeds=maybe\n").unwrap();
        assert_eq!(load(&dir), LabelSettings::default(), "corrupt");
        std::fs::write(dir.join("display.txt"), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(load(&dir), LabelSettings::default(), "binary");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Interface size": saved only once picked, one of the four steps; another number
    /// (edited by hand) makes the file unreadable, as any bad value does.
    #[test]
    fn ui_scale_is_saved_once_picked() {
        let dir = std::env::temp_dir().join(format!("bankstander-ui-scale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        save(&dir, &LabelSettings::default()).unwrap();
        assert!(!std::fs::read_to_string(dir.join("display.txt")).unwrap().contains("ui_scale"), "never picked");
        for pct in crate::ui::layout::UI_SCALES {
            let s = LabelSettings { ui_scale: Some(pct), ..LabelSettings::default() };
            save(&dir, &s).unwrap();
            assert_eq!(load(&dir), s);
        }
        let text = render(&LabelSettings::default()).replace("length=short\n", "length=short\nui_scale=137\n");
        assert_eq!(parse(&text), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// "Font": RuneScape unless Noto Sans was picked (an older file has none).
    #[test]
    fn font_choice_is_saved() {
        let dir = std::env::temp_dir().join(format!("bankstander-font-choice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir).font, theme::FontChoice::RuneScape, "the default");
        let s = LabelSettings { font: theme::FontChoice::NotoSans, ..LabelSettings::default() };
        save(&dir, &s).unwrap();
        assert!(std::fs::read_to_string(dir.join("display.txt")).unwrap().contains("font=noto_sans\n"));
        assert_eq!(load(&dir), s);
        let text = render(&LabelSettings::default()) + "font=runescape\n";
        assert_eq!(parse(&text).unwrap().font, theme::FontChoice::RuneScape);
        assert_eq!(parse(&(render(&LabelSettings::default()) + "font=comic\n")), None);
        let _ = std::fs::remove_dir_all(&dir);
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
        let mut s = LabelSettings::default();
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
    fn rs_fonts() -> theme::RsFonts {
        let built = std::env::var_os("BANKSTANDER_FONTS").map(|d| crate::fonts::load(Path::new(&d)));
        built.filter(theme::RsFonts::usable).unwrap_or_else(|| {
            let f = || Some(osrs_fonts::testutil::sample_ttf());
            theme::RsFonts { plain11: f(), plain12: f(), bold12: f(), quill8: None }
        })
    }

    /// Every label of the tables (herbs, their seeds and grimy herbs, potted trees), both
    /// lengths.
    fn every_label() -> Vec<&'static str> {
        HERBS.iter().flat_map(|h| [h.medium, h.short]).chain(TREES.iter().flat_map(|t| [t.medium, t.short])).collect()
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

    #[test]
    fn old_display_file_keeps_choices() {
        let s = parse("seeds=false\nherbs=true\ngrimy=false\nlength=medium\n").unwrap();
        assert!(!s.seeds && s.herbs && !s.grimy && s.plants);
        assert_eq!(s.length, LabelLength::Medium);
        assert!(!parse(&render(&LabelSettings { plants: false, ..s })).unwrap().plants);
    }
}
