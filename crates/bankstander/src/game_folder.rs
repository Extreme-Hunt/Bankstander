//! Settings > "Game folder" (desktop): where the PC client keeps its accounts. Auto (the
//! default) uses the first folder `osrs_sync::pc_client` finds on this computer; a folder
//! the user chose is used instead, once checked (it must hold an account folder with a
//! game file). The choice is kept in the settings file under this OS's own key
//! (`pc.game_folder.<os>`): a sync folder shared by a Windows and a Linux PC keeps each
//! one's folder. A chosen folder that is no longer right is not swapped for another:
//! the PC accounts are not listed and the note says why, until a folder is chosen again
//! or Auto is.
//!
//! Plain data and the checks; the controller holds it, Settings draws it.
// Built on Android too, where only the type is used (an account read's `game`, always
// `None` there: the phone has no PC client).
#![cfg_attr(target_os = "android", allow(dead_code))]

use std::path::{Path, PathBuf};

use osrs_sync::pc_client::{check_game_folder, ClientFolder};
use osrs_sync::settings::Doc;
use osrs_sync::LocalFs;

/// Finds the PC client's folders on this computer, the most likely first (tests swap in
/// their own).
pub(crate) type Find = std::sync::Arc<dyn Fn() -> Vec<ClientFolder> + Send + Sync>;

/// The search the app uses: this computer's (none in tests, which give their own).
pub(crate) fn find_here() -> Find {
    if cfg!(test) {
        std::sync::Arc::new(Vec::new)
    } else {
        std::sync::Arc::new(osrs_sync::pc_client::find_clients_here)
    }
}

/// The settings key of the chosen folder (this OS's own).
pub(crate) fn key() -> String {
    format!("{}game_folder.{}", crate::settings::DEVICE, std::env::consts::OS)
}

/// The folder chosen in `d`, if one is (`None`: Auto).
pub(crate) fn chosen_in(d: &Doc) -> Option<PathBuf> {
    d.get(&key()).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The change that keeps `dir` as the chosen folder (`None`: Auto); `None` when the
/// folder's name can't be kept in the settings file (not text, or not one line).
pub(crate) fn edit(dir: Option<&Path>) -> Option<crate::settings::Edits> {
    let value = match dir {
        None => Vec::new(),
        Some(d) => {
            let s = d.to_str()?;
            if s.trim() != s || s.contains(['\n', '\r']) || s.is_empty() {
                return None;
            }
            vec![s.to_string()]
        }
    };
    Some(vec![(key(), value)])
}

/// The game folder as the app uses it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GameFolder {
    /// The folder chosen in Settings; `None`: Auto.
    pub chosen: Option<PathBuf>,
    /// The chosen folder as last checked: the client's folder, or why it isn't.
    pub checked: Option<Result<ClientFolder, String>>,
    /// What Auto found, the most likely first (only looked for under Auto).
    pub found: Vec<ClientFolder>,
    /// Why the last folder chosen was refused (nothing was changed).
    pub refused: Option<String>,
    /// Whether it was looked for (checked or searched) yet: the account read does it, off
    /// the UI thread.
    pub looked: bool,
}

impl GameFolder {
    /// The game folder for the choice in `d`, not looked for yet.
    pub(crate) fn unlooked(d: &Doc) -> GameFolder {
        GameFolder { chosen: chosen_in(d), ..GameFolder::default() }
    }

    /// The game folder for the choice in `d`: the chosen folder checked, or Auto's search.
    #[cfg(test)]
    pub(crate) fn of(d: &Doc, find: &Find) -> GameFolder {
        GameFolder::looked_for(chosen_in(d), find)
    }

    /// The game folder for `chosen` (`None`: Auto), checked or searched: in a job.
    pub(crate) fn looked_for(chosen: Option<PathBuf>, find: &Find) -> GameFolder {
        let mut g = GameFolder { chosen, ..GameFolder::default() };
        g.look(find);
        g
    }

    /// Checks the chosen folder again, or looks again under Auto (the Refresh button:
    /// the client may have been installed or moved meanwhile).
    pub(crate) fn look(&mut self, find: &Find) {
        match &self.chosen {
            Some(dir) => {
                self.checked = Some(check_game_folder(&LocalFs, dir).map_err(|e| e.to_string()));
                self.found = Vec::new();
            }
            None => {
                self.checked = None;
                self.found = find();
            }
        }
        self.looked = true;
    }

    /// The folder in use, if any: the chosen one when it checked out, else (Auto) the
    /// first found.
    pub(crate) fn in_use(&self) -> Option<&ClientFolder> {
        match &self.chosen {
            Some(_) => self.checked.as_ref().and_then(|c| c.as_ref().ok()),
            None => self.found.first(),
        }
    }

    /// The `users/` folder in use (see [`GameFolder::in_use`]).
    pub(crate) fn users(&self) -> Option<PathBuf> {
        self.in_use().map(|c| c.users.clone())
    }

    /// Why the chosen folder is not used, if it isn't.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.checked.as_ref().and_then(|c| c.as_ref().err()).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none() -> Find {
        std::sync::Arc::new(Vec::new)
    }

    fn two() -> Find {
        std::sync::Arc::new(|| ["/a", "/b"].map(|d| ClientFolder { dir: PathBuf::from(d), users: Path::new(d).join("users") }).to_vec())
    }

    #[test]
    fn auto_uses_the_first_found() {
        let g = GameFolder::of(&Doc::default(), &two());
        assert_eq!(g.users(), Some(Path::new("/a").join("users")));
        assert_eq!((g.chosen.as_ref(), g.problem()), (None, None));
        assert_eq!(GameFolder::of(&Doc::default(), &none()).users(), None);
    }

    #[test]
    fn a_chosen_folder_is_checked_and_never_swapped_for_another() {
        let root = std::env::temp_dir().join(format!("bankstander-game-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let client = root.join("Jagex").join("Old School Runescape");
        std::fs::create_dir_all(client.join("users").join("123")).unwrap();
        std::fs::write(client.join("users").join("123").join("preferences2.dat"), b"x").unwrap();
        let mut d = Doc::default();
        let [(k, v)] = <[_; 1]>::try_from(edit(Some(&client)).unwrap()).unwrap();
        d.set(&k, &v);
        assert_eq!(chosen_in(&d).as_deref(), Some(client.as_path()));
        let g = GameFolder::of(&d, &two());
        assert_eq!(g.users(), Some(client.join("users")), "the chosen one, not Auto's");
        assert!(g.found.is_empty(), "Auto doesn't look");
        // Gone: no folder in use, and why.
        std::fs::remove_dir_all(&root).unwrap();
        let g = GameFolder::of(&d, &two());
        assert_eq!(g.users(), None, "never Auto's folder instead");
        assert!(g.problem().is_some_and(|p| p.contains("is not the game's folder")), "{:?}", g.problem());
    }

    #[test]
    fn the_key_is_this_oss_own() {
        let want = if cfg!(windows) {
            "pc.game_folder.windows"
        } else if cfg!(target_os = "macos") {
            "pc.game_folder.macos"
        } else {
            "pc.game_folder.linux"
        };
        assert_eq!(key(), want);
        assert_eq!(edit(None), Some(vec![(key(), Vec::new())]), "Auto takes the key out");
        assert_eq!(edit(Some(Path::new("/x\ny"))), None, "not one line");
        assert_eq!(edit(Some(Path::new(" /x"))), None, "the file trims values");
    }
}
