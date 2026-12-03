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
//! Matching is by item name (from the item list), never by item id. Grimy herbs get a
//! green tint, which RuneLite does not do.

use std::io;
use std::path::Path;

use eframe::egui::{self, pos2, Color32, Painter, Rect};

use crate::ui::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HerbKind {
    Seed,
    Clean,
    Grimy,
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
    pub length: LabelLength,
}

impl Default for LabelSettings {
    fn default() -> Self {
        LabelSettings { seeds: true, herbs: true, grimy: true, length: LabelLength::Short }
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

/// What `item_name` is, and its index in the herb table. Case-insensitive.
pub fn classify(item_name: &str) -> Option<(HerbKind, usize)> {
    let name = item_name.trim().to_lowercase();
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
    };
    let h = &HERBS[i];
    on.then_some((if s.length == LabelLength::Short { h.short } else { h.medium }, kind))
}

pub fn ink(kind: HerbKind) -> Color32 {
    if kind == HerbKind::Grimy {
        theme::GRIMY
    } else {
        Color32::WHITE
    }
}

// ---- Settings on disk and in the UI context --------------------------------------

const FILE: &str = "display.txt";

/// The saved settings; a missing or corrupt file means the defaults.
pub fn load(dir: &Path) -> LabelSettings {
    std::fs::read_to_string(dir.join(FILE)).ok().and_then(|t| parse(&t)).unwrap_or_default()
}

/// Saves the settings (written to a temp file, then renamed over the old one).
pub fn save(dir: &Path, s: &LabelSettings) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, render(s))?;
    std::fs::rename(&tmp, dir.join(FILE)).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn render(s: &LabelSettings) -> String {
    let length = if s.length == LabelLength::Short { "short" } else { "medium" };
    format!("seeds={}\nherbs={}\ngrimy={}\nlength={length}\n", s.seeds, s.herbs, s.grimy)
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
            "length" => {
                s.length = match v.trim() {
                    "short" => LabelLength::Short,
                    "medium" => LabelLength::Medium,
                    _ => return None,
                }
            }
            _ => return None,
        }
        seen += 1;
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

/// Draws the herb label for `item_name` (if any) at the bottom-left of `rect`, in the
/// small font with a 1 px shadow.
pub fn paint(ctx: &egui::Context, painter: &Painter, rect: Rect, item_name: &str) {
    let Some((text, kind)) = label(item_name, &current(ctx)) else { return };
    let font = egui::TextStyle::Small.resolve(&ctx.global_style());
    // Two layouts: a galley's own colour wins over the colour given to `galley`.
    let shadow = painter.layout_no_wrap(text.to_owned(), font.clone(), theme::SHADOW);
    let g = painter.layout_no_wrap(text.to_owned(), font, ink(kind));
    let pos = pos2(rect.left(), rect.bottom() - g.size().y);
    painter.galley(pos + egui::vec2(1.0, 1.0), shadow, theme::SHADOW);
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
        let s = LabelSettings { seeds: false, herbs: true, grimy: false, length: LabelLength::Medium };
        save(&dir, &s).unwrap();
        assert_eq!(load(&dir), s);
        assert!(!dir.join("display.txt.tmp").exists());
        std::fs::write(dir.join("display.txt"), "seeds=maybe\n").unwrap();
        assert_eq!(load(&dir), LabelSettings::default(), "corrupt");
        std::fs::write(dir.join("display.txt"), [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(load(&dir), LabelSettings::default(), "binary");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
