//! The hidden ground items as edits: the names the game hides on the ground, in the
//! tail of `preferences2.dat`. No UI; the Ground items view draws them.

use osrs_formats::Prefs;

use crate::session::{Area, Session};

/// Hides `name`. Refused if it is empty, already hidden (in any case: see [`hidden_as`]) or has a
/// character the game can't store (see `swaps_state::unencodable_note`); `p` is left as
/// it was then.
pub fn add_ground_item(p: &mut Prefs, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type a name first.".into());
    }
    if let Some(n) = hidden_as(p.hidden_ground_items(), name) {
        return Err(format!("{n} is already hidden."));
    }
    if let Some(note) = crate::swaps_state::unencodable_note(name) {
        return Err(note);
    }
    // A fresh account has no hidden-items section yet; the first name adds it.
    let tail = p.tail.clone();
    p.hidden_ground_items_mut().push(name.to_owned());
    // The file's own encoder decides what can be written.
    if let Err(e) = p.to_bytes() {
        p.tail = tail;
        return Err(format!("Not added: {e}"));
    }
    Ok(())
}

/// How `name` is spelled among the `hidden` names, if one of them is it in any case.
pub fn hidden_as<'a>(hidden: &'a [String], name: &str) -> Option<&'a str> {
    let key = name.to_lowercase();
    hidden.iter().find(|n| n.to_lowercase() == key).map(String::as_str)
}

/// Stops hiding the name at `idx` (a position past the end does nothing).
pub fn remove_ground_item(p: &mut Prefs, idx: usize) {
    if idx < p.hidden_ground_items().len() {
        p.hidden_ground_items_mut().remove(idx);
    }
}

/// One change to the hidden names.
pub(crate) enum Op {
    Add(String),
    Remove(usize),
}

/// Makes `op` through [`Session::commit`], on a copy of the prefs: only a change that
/// really changes the file is one. A remove's Undo toast names what went. Returns whether
/// the file changed, or why the change was refused.
pub(crate) fn commit(session: &mut Session, op: &Op) -> Result<bool, String> {
    session.commit(Area::GroundItems, |p: &Prefs, trial: &mut Prefs| match op {
        Op::Add(name) => add_ground_item(trial, name).map(|()| None),
        Op::Remove(i) => {
            remove_ground_item(trial, *i);
            Ok(p.hidden_ground_items().get(*i).map(|n| format!("Removed \"{n}\"")))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs() -> Prefs {
        Prefs::parse(include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat")).unwrap()
    }

    #[test]
    fn add_rejects_duplicate() {
        let mut p = prefs();
        let before = p.clone();
        let e = add_ground_item(&mut p, "Gold ring").unwrap_err();
        assert!(e.contains("already"), "{e}");
        assert_eq!(p, before, "refused: unchanged");
        assert!(add_ground_item(&mut p, "").is_err());
    }

    /// A name hidden in another case is a duplicate; the refusal names the spelling
    /// already hidden.
    #[test]
    fn duplicates_ignore_case() {
        let mut p = prefs();
        let before = p.clone();
        assert_eq!(p.hidden_ground_items()[0], "Gold ring");
        assert_eq!(add_ground_item(&mut p, "gold ring"), Err("Gold ring is already hidden.".to_owned()));
        assert_eq!(add_ground_item(&mut p, "GOLD RING"), Err("Gold ring is already hidden.".to_owned()));
        assert_eq!(p, before, "refused: unchanged");
        add_ground_item(&mut p, "*Ranarr*").unwrap();
        assert_eq!(add_ground_item(&mut p, "*ranarr*"), Err("*Ranarr* is already hidden.".to_owned()));
    }

    #[test]
    fn add_rejects_unencodable() {
        let mut p = prefs();
        let before = p.clone();
        let e = add_ground_item(&mut p, "Bone \u{1f356}").unwrap_err();
        assert_eq!(Some(e), crate::swaps_state::unencodable_note("Bone \u{1f356}"), "the same words as Swaps");
        assert!(add_ground_item(&mut p, "a\0b").is_err());
        assert_eq!(p, before, "refused: unchanged");
        assert!(add_ground_item(&mut p, "Caf\u{e9} *").is_ok(), "cp1252 letters and wildcards are fine");
        assert_eq!(Prefs::parse(&p.to_bytes().unwrap()).unwrap().hidden_ground_items().last().unwrap(), "Caf\u{e9} *");
    }

    /// A fresh account: one record and a tail with no sections.
    fn fresh() -> Prefs {
        let mut b = vec![5, 0, 1, 0x02, 0x34, 2];
        b.extend_from_slice(b"Alt\0\0\0");
        Prefs::parse(&b).unwrap()
    }

    #[test]
    fn first_item_on_fresh_file() {
        let mut p = fresh();
        let before = p.clone();
        remove_ground_item(&mut p, 0);
        assert!(add_ground_item(&mut p, "Bone \u{1f356}").is_err());
        assert_eq!(p, before, "nothing to remove, refused add: no section added");
        add_ground_item(&mut p, "Bones").unwrap();
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.hidden_ground_items(), ["Bones".to_string()]);
        assert_eq!(again.records, before.records);
    }

    #[test]
    fn remove_then_roundtrip_count() {
        let mut p = prefs();
        assert_eq!(p.hidden_ground_items().len(), 96);
        let gone = p.hidden_ground_items()[3].clone();
        remove_ground_item(&mut p, 3);
        remove_ground_item(&mut p, 999); // out of range: nothing
        let again = Prefs::parse(&p.to_bytes().unwrap()).unwrap();
        assert_eq!(again.hidden_ground_items().len(), 95);
        assert!(!again.hidden_ground_items().contains(&gone));
        let orig = prefs();
        assert_eq!((again.records, again.tail.len()), (orig.records, orig.tail.len()));
    }
}
