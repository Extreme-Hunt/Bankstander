//! Every file the app writes for itself (settings, caches, notes) goes through the one
//! crash-safe atomic write (`osrs_sync::write_atomic`, or an `Fs`'s write): a plain
//! `fs::write` or `File::create` could leave half a file after a crash. The log, which
//! only ever appends, is the one exception. Test code is not checked.
//!
//! A cheap guard, not a proof: it matches only the text `fs::write(` and `File::create(`.
//! A truncating write spelled another way (`OpenOptions::new().write(true).truncate(true)`,
//! an aliased import) slips through; review such code by hand.

use std::path::Path;

/// The app code of `text` (a source file): before its test module, if any.
fn app_code(text: &str) -> &str {
    let at = ["#[cfg(test)]\nmod tests", "#[cfg(test)]\npub(crate) mod tests"].iter().filter_map(|m| text.find(m)).min();
    at.map_or(text, |at| &text[..at])
}

fn walk(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            walk(&path, found);
        } else if name.ends_with(".rs") && !name.ends_with("_tests.rs") && name != "test_support.rs" {
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            for (i, line) in app_code(&text).lines().enumerate() {
                if line.contains("fs::write(") || line.contains("File::create(") {
                    found.push(format!("{}:{}: {}", path.display(), i + 1, line.trim()));
                }
            }
        }
    }
}

#[test]
fn the_app_writes_its_files_atomically() {
    let mut found = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(found.is_empty(), "plain writes (use osrs_sync::write_atomic): {found:#?}");
}
