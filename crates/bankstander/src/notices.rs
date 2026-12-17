//! The third-party notices (`THIRD-PARTY-NOTICES.txt`, made by `cargo about`),
//! built into the app so every copy carries them; "Licences" in Settings shows
//! them.

use std::sync::OnceLock;

/// The whole notices file.
pub const TEXT: &str = include_str!("../../../THIRD-PARTY-NOTICES.txt");

/// [`TEXT`] in paragraphs for a narrow screen: a paragraph's hard-wrapped lines are
/// joined so the text wraps to the width, while lists ("- ...") and indented lines keep
/// their lines. There are over a thousand: the Licences dialog
/// (`widgets::paragraphs_dialog`) measures them once per width and lays out only those in
/// view.
pub fn paragraphs() -> &'static [String] {
    static PARAS: OnceLock<Vec<String>> = OnceLock::new();
    PARAS.get_or_init(|| split(TEXT))
}

fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split("\n\n") {
        let lines: Vec<&str> = para.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let keep = |l: &&str| l.starts_with("- ") || l.starts_with(' ') || l.starts_with('\t') || l.starts_with("==") || l.starts_with("--");
        out.push(if lines.iter().any(keep) { lines.join("\n") } else { lines.join(" ") });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_name_runelite_and_the_crates() {
        assert!(TEXT.contains("Copyright (c) 2016-2017, Adam <Adam@sigterm.info>"), "RuneLite's notice");
        assert!(TEXT.contains("Copyright (c) 2019, Hydrox6"), "the herb names' notice");
        assert!(TEXT.contains("SIL OPEN FONT LICENSE Version 1.1"), "Noto Sans' licence");
        assert!(TEXT.contains("Copyright 2022 The Noto Project Authors (https://github.com/notofonts/latin-greek-cyrillic)"));
        assert!(TEXT.contains("Copyright (c) 2014 John Slegers"), "emoji-icon-font's licence");
        for gone in ["Pixelify", "Ubuntu", "- epaint_default_fonts"] {
            assert!(!TEXT.contains(gone), "{gone} is not shipped");
        }
        assert!(TEXT.contains("- eframe 0.35.0"), "the crates are listed");
        assert!(!TEXT.contains("- osrs-"), "the app's own crates are not third-party");
        assert!(!TEXT.contains('\r'));
    }

    #[test]
    fn paragraphs_join_wrapped_lines_and_keep_lists() {
        let text = "A licence\nwrapped here.\n\nUsed by:\n- a 1.0\n- b 2.0\n\n\n====\nTitle\n====\n";
        assert_eq!(split(text), ["A licence wrapped here.", "Used by:\n- a 1.0\n- b 2.0", "====\nTitle\n===="]);
        assert!(paragraphs().len() > 100);
    }
}
