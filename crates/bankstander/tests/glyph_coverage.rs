//! The bundled fonts are subsets (scripts/subset-fonts.sh): this pins that every symbol
//! the UI draws still has a glyph in them. A new symbol in the sources fails here until
//! the script is run again.

use skrifa::MetadataProvider;
use std::path::Path;

const NOTO_SANS: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");
const NOTO_EMOJI: &[u8] = include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf");
const EMOJI_ICONS: &[u8] = include_bytes!("../assets/fonts/emoji-icon-font.ttf");

/// Characters in the sources that are never drawn as text, which no bundled font had
/// before the subset either: the icons ui/widgets/ paints (back, undo, more, pencil, and
/// the arrows, tick, cross and menu bars named in comments and test messages), and test
/// input (an Arabic-Indic digit the digit filter must refuse). scripts/subset-fonts.sh
/// asks for them too; the fonts just have none.
const NOT_DRAWN: [char; 11] = ['←', '↑', '→', '↓', '↶', '≡', '⋯', '✎', '✓', '✕', '\u{0663}'];

/// egui's replacement for a character no font has (a "◻"); the script keeps it.
const REPLACEMENT: char = '\u{25fb}';

/// The characters above U+007F in a source file, written as themselves or as `\u{…}`.
fn symbols(text: &str, out: &mut Vec<char>) {
    out.extend(text.chars().filter(|&c| c > '\u{7f}'));
    let mut rest = text;
    while let Some(at) = rest.find("\\u{") {
        rest = &rest[at + 3..];
        let Some(end) = rest.find('}') else { break };
        if let Some(c) = u32::from_str_radix(&rest[..end], 16).ok().and_then(char::from_u32) {
            if c > '\u{7f}' {
                out.push(c);
            }
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<char>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            symbols(&std::fs::read_to_string(&path).unwrap(), out);
        }
    }
}

/// The printable characters of Windows-1252 (the game's text): 0x20–0x7E, 0xA0–0xFF and
/// the 27 assigned code points of 0x80–0x9F.
fn cp1252() -> Vec<char> {
    let high = "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ";
    let mut v: Vec<char> = (0x20u8..=0x7e).chain(0xa0..=0xff).map(char::from).collect();
    v.extend(high.chars());
    assert_eq!(v.len(), 95 + 96 + 27);
    v
}

#[test]
fn every_symbol_the_ui_uses_has_a_bundled_glyph() {
    let fonts = [NOTO_SANS, NOTO_EMOJI, EMOJI_ICONS].map(|b| skrifa::FontRef::new(b).unwrap());
    let mut want = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut want);
    want.retain(|c| !NOT_DRAWN.contains(c));
    want.extend(cp1252());
    want.push(REPLACEMENT);
    want.sort();
    want.dedup();
    let missing: Vec<String> = want
        .iter()
        .filter(|&&c| fonts.iter().all(|f| f.charmap().map(c).is_none()))
        .map(|c| format!("{c} U+{:04X}", *c as u32))
        .collect();
    assert!(missing.is_empty(), "no bundled glyph (run scripts/subset-fonts.sh): {missing:?}");
}
