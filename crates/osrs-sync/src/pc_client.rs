//! Where the PC game client keeps its folder, `Jagex/Old School Runescape` (holding one
//! `users/<id>/` folder per account), on each desktop OS, and the check of a folder the
//! user picked instead ("Game folder" in Settings).
//!
//! - Windows: `%LOCALAPPDATA%`.
//! - Linux: the client runs under Wine, so the folder is in a Wine prefix's
//!   `drive_c/users/<user>/AppData/Local`: Steam's Proton prefix of app 1343370 (native,
//!   Flatpak and Snap Steam, and the Steam libraries `libraryfolders.vdf` names),
//!   `$WINEPREFIX`, `~/.wine` (and the prefixes in it), Lutris's `~/Games`, and Bolt's
//!   data folders (Flatpak and native), each searched a few folders deep.
//! - macOS: unconfirmed; the likely folders under `~/Library` and the home folder.
//!
//! Only a folder that is there and holds a `users/` folder counts. Every path is built
//! from an injected OS name, environment and [`Fs`], so the logic for every OS is tested
//! on any machine. Names are matched without regard to case (under Wine on a
//! case-sensitive disk the client's spelling is not known for sure).

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::layout::is_account_id;
use crate::{FileKind, Fs};

/// The Steam app id of Old School RuneScape: Proton keeps its Wine prefix under it.
pub const STEAM_APP: &str = "1343370";

/// How many folders one search for Wine prefixes looks into, at most.
const SEARCH_BUDGET: usize = 300;

/// The largest `libraryfolders.vdf` read (a real one is a few KB).
const VDF_MAX: u64 = 64 * 1024;

/// The mount points of network file systems in `mounts` (`/proc/self/mounts`).
pub fn network_mounts(mounts: &str) -> Vec<PathBuf> {
    // autofs: an automount point, which touching mounts (often over the network).
    const NET: [&str; 13] = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "afs", "ceph", "glusterfs", "davfs", "ncpfs", "lustre", "autofs"];
    const FUSE_NET: [&str; 5] = ["sshfs", "rclone", "s3fs", "davfs2", "gcsfuse"];
    // `/proc/self/mounts` writes a space in a path as `\040` (tab, newline, `\` likewise).
    let unescape = |p: &str| p.replace("\\040", " ").replace("\\011", "\t").replace("\\012", "\n").replace("\\134", "\\");
    mounts
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (_dev, at, kind) = (f.next()?, f.next()?, f.next()?);
            let net = NET.contains(&kind) || kind.strip_prefix("fuse.").is_some_and(|k| FUSE_NET.contains(&k));
            net.then(|| PathBuf::from(unescape(at)))
        })
        .collect()
}

/// Whether `p` lies in one of the network mounts `net`, its symlinks followed by
/// `read_link` (the target of a link, `None` for anything else), never by touching what
/// they point at. A path that takes more than 40 links is taken as inside (can't tell).
pub fn reaches_into(p: &Path, net: &[PathBuf], read_link: &dyn Fn(&Path) -> Option<PathBuf>) -> bool {
    use std::collections::VecDeque;
    use std::path::Component;
    let under = |c: &Path| net.iter().any(|m| c.starts_with(m));
    let parts = |q: &Path| q.components().map(|c| PathBuf::from(c.as_os_str())).collect::<Vec<_>>();
    let mut todo: VecDeque<PathBuf> = parts(p).into();
    let mut cur = PathBuf::new();
    let mut hops = 0;
    while let Some(part) = todo.pop_front() {
        match part.components().next() {
            Some(Component::ParentDir) => {
                cur.pop();
                continue;
            }
            Some(Component::CurDir) | None => continue,
            _ => cur.push(&part),
        }
        if under(&cur) {
            return true;
        }
        if let Some(target) = read_link(&cur) {
            hops += 1;
            if hops > 40 {
                return true;
            }
            cur.pop();
            if target.has_root() {
                cur = PathBuf::new();
            }
            for t in parts(&target).into_iter().rev() {
                todo.push_front(t);
            }
        }
    }
    under(&cur)
}

/// Reads an environment variable.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

/// The PC client's folder (`…/Jagex/Old School Runescape`) and its `users/` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientFolder {
    pub dir: PathBuf,
    pub users: PathBuf,
}

/// Why a picked folder is not the game's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameFolderProblem {
    /// No `users/` folder in it, nor is it inside one.
    NoUsers(PathBuf),
    /// A `users/` folder without an account folder holding a game file.
    NoAccounts(PathBuf),
}

impl fmt::Display for GameFolderProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GameFolderProblem::NoUsers(p) => write!(
                f,
                "{} is not the game's folder: choose the \"Old School Runescape\" folder that holds users/.",
                p.display()
            ),
            GameFolderProblem::NoAccounts(p) => write!(
                f,
                "No account in {}: log in once with the game client, then choose the folder again.",
                p.display()
            ),
        }
    }
}

/// The PC client's folders found on this computer, the most likely first (see the module
/// doc); none when there is none.
///
/// `skip` names folders never to look into (network mounts: a gone server can block a
/// check for minutes).
pub fn find_clients(os: &str, env: Env, fs: &dyn Fs, skip: &dyn Fn(&Path) -> bool) -> Vec<ClientFolder> {
    let mut out: Vec<ClientFolder> = Vec::new();
    for local in local_folders(os, env, fs, skip) {
        if skip(&local) {
            continue;
        }
        if let Some(c) = client_in(fs, &local) {
            if !out.iter().any(|o| crate::layout::same_dir(&o.dir, &c.dir)) {
                out.push(c);
            }
        }
    }
    out
}

/// The folders that may hold `Jagex/Old School Runescape` on `os`, the most likely first
/// (a Wine prefix's `AppData/Local` only when the prefix is there).
fn local_folders(os: &str, env: Env, fs: &dyn Fs, skip: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    match os {
        "windows" => {
            let profile = var("USERPROFILE").map(|h| h.join("AppData").join("Local"));
            var("LOCALAPPDATA").into_iter().chain(profile).collect()
        }
        "macos" => {
            let Some(home) = var("HOME") else { return Vec::new() };
            let lib = home.join("Library");
            vec![lib.join("Application Support"), home.clone(), lib.join("Caches"), lib.join("Preferences")]
        }
        _ => wine_prefixes(env, fs, skip).iter().flat_map(|p| prefix_locals(fs, p)).collect(),
    }
}

/// The Wine prefixes the client may be in on Linux (see the module doc), in order; each
/// one is there (holds `drive_c/`).
fn wine_prefixes(env: Env, fs: &dyn Fs, skip: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if !skip(&p) && is_prefix(fs, &p) && !out.iter().any(|o| crate::layout::same_dir(o, &p)) {
            out.push(p);
        }
    };
    if let Some(p) = var("WINEPREFIX") {
        add(p);
    }
    let Some(home) = var("HOME") else { return out };
    // Steam's Proton prefix, in every Steam library.
    let flatpak = home.join(".var").join("app").join("com.valvesoftware.Steam");
    let steam_roots = [
        var("XDG_DATA_HOME").filter(|d| d.has_root()).map(|d| d.join("Steam")),
        Some(home.join(".local").join("share").join("Steam")),
        Some(home.join(".steam").join("steam")),
        Some(home.join(".steam").join("root")),
        Some(flatpak.join("data").join("Steam")),
        Some(flatpak.join(".local").join("share").join("Steam")),
        Some(home.join("snap").join("steam").join("common").join(".local").join("share").join("Steam")),
    ];
    for root in steam_roots.into_iter().flatten().filter(|r| !skip(r)) {
        for library in steam_libraries(fs, &root) {
            add(library.join("steamapps").join("compatdata").join(STEAM_APP).join("pfx"));
        }
    }
    // Plain Wine, Lutris, Bolt: searched a few folders deep.
    let searched = [
        (home.join(".wine"), 1),
        (home.join("Games"), 2),
        (home.join(".var").join("app").join("com.adamcake.Bolt"), 4),
        (home.join(".local").join("share").join("bolt-launcher"), 3),
    ];
    for (root, depth) in searched {
        for p in prefixes_under(fs, &root, depth, skip) {
            add(p);
        }
    }
    out
}

/// A Steam folder and the other libraries its `steamapps/libraryfolders.vdf` names.
fn steam_libraries(fs: &dyn Fs, root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    let path = root.join("steamapps").join("libraryfolders.vdf");
    // Read only when its size is known and small.
    if !matches!(fs.info(&path), Ok(Some(i)) if i.size <= VDF_MAX) {
        return out;
    }
    let Ok(vdf) = fs.read(&path) else { return out };
    for line in String::from_utf8_lossy(&vdf).lines() {
        // `"path"		"/mnt/games/SteamLibrary"`
        let quoted: Vec<&str> = line.split('"').skip(1).step_by(2).collect();
        if let ["path", p] = quoted.as_slice() {
            out.push(PathBuf::from(p.replace("\\\\", "\\")));
        }
    }
    out
}

/// Whether `p` is a Wine prefix: it holds `drive_c/`.
fn is_prefix(fs: &dyn Fs, p: &Path) -> bool {
    matches!(fs.is_dir(&p.join("drive_c")), Ok(true))
}

/// The Wine prefixes in `root`, down to `depth` folders below it (`root` itself
/// included), never more than [`SEARCH_BUDGET`] folders looked into nor as many names
/// checked; a folder that can't be listed, or that `skip` names, is
/// passed over.
fn prefixes_under(fs: &dyn Fs, root: &Path, depth: usize, skip: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut level = vec![root.to_path_buf()];
    let (mut budget, mut names_left) = (SEARCH_BUDGET, SEARCH_BUDGET);
    for d in 0..=depth {
        let mut next = Vec::new();
        for dir in level {
            if budget == 0 {
                return out;
            }
            budget -= 1;
            if skip(&dir) {
                continue;
            }
            if is_prefix(fs, &dir) {
                out.push(dir);
            } else if d < depth {
                let mut names = fs.list_dir(&dir).unwrap_or_default();
                names.sort();
                names.truncate(names_left);
                names_left -= names.len();
                next.extend(names.into_iter().map(|n| dir.join(n)).filter(|p| !skip(p) && matches!(fs.is_dir(p), Ok(true))));
            }
        }
        level = next;
    }
    out
}

/// The `AppData/Local` folders of a Wine prefix's users.
fn prefix_locals(fs: &dyn Fs, prefix: &Path) -> Vec<PathBuf> {
    let Some(users) = child_ci(fs, &prefix.join("drive_c"), "users") else { return Vec::new() };
    let mut names = fs.list_dir(&users).unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .filter_map(|u| child_ci(fs, &users.join(u), "AppData"))
        .filter_map(|a| child_ci(fs, &a, "Local"))
        .collect()
}

/// The client's folder in `local` (an `AppData/Local`-like folder), if it is there with
/// its `users/` folder.
fn client_in(fs: &dyn Fs, local: &Path) -> Option<ClientFolder> {
    let jagex = child_ci(fs, local, "Jagex")?;
    client_at(fs, &child_ci(fs, &jagex, "Old School Runescape")?)
}

/// `dir` as the client's folder, if it holds a `users/` folder.
fn client_at(fs: &dyn Fs, dir: &Path) -> Option<ClientFolder> {
    let users = child_ci(fs, dir, "users")?;
    Some(ClientFolder { dir: dir.to_path_buf(), users })
}

/// The folder `name` in `dir`, its name matched without regard to case (the exact
/// spelling first).
fn child_ci(fs: &dyn Fs, dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if matches!(fs.is_dir(&exact), Ok(true)) {
        return Some(exact);
    }
    let mut names = fs.list_dir(dir).ok()?;
    names.sort();
    names.into_iter().filter(|n| n.eq_ignore_ascii_case(name)).map(|n| dir.join(n)).find(|p| matches!(fs.is_dir(p), Ok(true)))
}

/// Whether `name` is the name of `p`, without regard to case.
fn named(p: &Path, name: &str) -> bool {
    p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
}

/// [`find_clients`] on this computer.
pub fn find_clients_here() -> Vec<ClientFolder> {
    // Linux: network mounts are never looked into (see `find_clients`).
    let net = std::fs::File::open("/proc/self/mounts")
        .and_then(|f| {
            use std::io::Read;
            let mut text = String::new();
            f.take(1 << 20).read_to_string(&mut text)?;
            Ok(network_mounts(&text))
        })
        .unwrap_or_default();
    // Symlinks are read, never followed: what they point at may be the mount that blocks.
    let link = |q: &Path| {
        let is_link = std::fs::symlink_metadata(q).is_ok_and(|m| m.file_type().is_symlink());
        is_link.then(|| std::fs::read_link(q).ok()).flatten()
    };
    let skip = |p: &Path| !net.is_empty() && reaches_into(p, &net, &link);
    find_clients(std::env::consts::OS, &|k| std::env::var_os(k), &crate::LocalFs, &skip)
}

/// The game's folder for a folder the user picked: the client's folder itself, its
/// `users/` folder, an account folder in it, or the folder holding `Jagex/` (or `Jagex/`
/// itself). It must hold an account folder (`users/<id>/`) with a game file in it.
pub fn check_game_folder(fs: &dyn Fs, picked: &Path) -> Result<ClientFolder, GameFolderProblem> {
    // No trailing separator: `…/users/` is named `users` too.
    let picked: PathBuf = picked.components().collect();
    let picked = picked.as_path();
    let parent = picked.parent().filter(|p| !p.as_os_str().is_empty());
    let account = picked.file_name().is_some_and(|n| is_account_id(&n.to_string_lossy()));
    // Every reading of the pick, in order; the first holding an account is the game's.
    let mut found: Vec<ClientFolder> = Vec::new();
    found.extend(client_at(fs, picked));
    found.extend(parent.filter(|_| named(picked, "users")).and_then(|p| client_at(fs, p)));
    found.extend(parent.filter(|p| account && named(p, "users")).and_then(|p| p.parent()).and_then(|g| client_at(fs, g)));
    found.extend(client_in(fs, picked));
    found.extend(child_ci(fs, picked, "Old School Runescape").and_then(|c| client_at(fs, &c)));
    // A Wine prefix, its drive_c, drive_c/users or one Windows user's folder (Linux).
    let user_locals = |u: &Path| child_ci(fs, u, "AppData").and_then(|a| child_ci(fs, &a, "Local"));
    let mut locals = prefix_locals(fs, picked);
    if named(picked, "drive_c") {
        locals.extend(parent.map(|pfx| prefix_locals(fs, pfx)).unwrap_or_default());
    }
    if named(picked, "users") && parent.is_some_and(|p| named(p, "drive_c")) {
        locals.extend(parent.and_then(Path::parent).map(|pfx| prefix_locals(fs, pfx)).unwrap_or_default());
    }
    locals.extend(user_locals(picked));
    found.extend(locals.iter().filter_map(|l| client_in(fs, l)));
    let has_files = |c: &ClientFolder| {
        let mut ids = fs.list_dir(&c.users).unwrap_or_default();
        ids.retain(|id| is_account_id(id));
        ids.iter().any(|id| FileKind::ALL.iter().any(|k| matches!(fs.info(&c.users.join(id).join(k.file_name())), Ok(Some(_)))))
    };
    match found.iter().position(has_files) {
        Some(i) => Ok(found.swap_remove(i)),
        // Named after the client's own folder if one was found, else the first reading.
        None => match found.iter().position(|c| named(&c.dir, "Old School Runescape")).map(|i| found.swap_remove(i)).or(found.into_iter().next()) {
            Some(c) => Err(GameFolderProblem::NoAccounts(c.users)),
            None => Err(GameFolderProblem::NoUsers(picked.to_path_buf())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemFs;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    /// The client folders found, as `/`-separated text.
    fn found(os: &str, vars: &[(&str, &str)], fs: &MemFs) -> Vec<String> {
        find_clients(os, &env(vars), fs, &|_| false).iter().map(|c| norm(&c.dir)).collect()
    }

    /// A client folder with `users/` (and one account with a file) at `dir`.
    fn client(fs: &MemFs, dir: &str) {
        fs.put(&format!("{dir}/users/123456789/entryswaps.dat"), b"x");
    }

    const CLIENT: &str = "Jagex/Old School Runescape";

    #[test]
    fn windows_finds_localappdata() {
        let fs = MemFs::new();
        client(&fs, &format!("C:/Users/me/AppData/Local/{CLIENT}"));
        let vars = [("LOCALAPPDATA", "C:/Users/me/AppData/Local"), ("USERPROFILE", "C:/Users/me")];
        assert_eq!(found("windows", &vars, &fs), [format!("C:/Users/me/AppData/Local/{CLIENT}")]);
        let c = &find_clients("windows", &env(&vars), &fs, &|_| false)[0];
        assert_eq!(norm(&c.users), format!("C:/Users/me/AppData/Local/{CLIENT}/users"));
        // Without LOCALAPPDATA: the profile's AppData\Local.
        assert_eq!(found("windows", &[("USERPROFILE", "C:/Users/me")], &fs), [format!("C:/Users/me/AppData/Local/{CLIENT}")]);
    }

    #[test]
    fn only_a_folder_with_users_counts() {
        let fs = MemFs::new();
        fs.mkdir(&format!("C:/L/{CLIENT}"));
        assert!(found("windows", &[("LOCALAPPDATA", "C:/L")], &fs).is_empty(), "no users/");
        fs.mkdir(&format!("C:/L/{CLIENT}/users"));
        assert_eq!(found("windows", &[("LOCALAPPDATA", "C:/L")], &fs).len(), 1, "an empty users/ still counts");
        assert!(found("windows", &[], &fs).is_empty(), "no variables");
        assert!(found("windows", &[("LOCALAPPDATA", "")], &fs).is_empty(), "an empty variable");
    }

    #[test]
    fn linux_finds_the_steam_proton_prefix() {
        let pfx = "steamapps/compatdata/1343370/pfx/drive_c/users/steamuser/AppData/Local";
        for steam in [
            "/home/me/.local/share/Steam",
            "/home/me/.steam/steam",
            "/home/me/.var/app/com.valvesoftware.Steam/data/Steam",
            "/home/me/.var/app/com.valvesoftware.Steam/.local/share/Steam",
            "/home/me/snap/steam/common/.local/share/Steam",
        ] {
            let fs = MemFs::new();
            client(&fs, &format!("{steam}/{pfx}/{CLIENT}"));
            assert_eq!(found("linux", &[("HOME", "/home/me")], &fs), [format!("{steam}/{pfx}/{CLIENT}")], "{steam}");
        }
        // $XDG_DATA_HOME/Steam.
        let fs = MemFs::new();
        client(&fs, &format!("/data/Steam/{pfx}/{CLIENT}"));
        assert_eq!(found("linux", &[("HOME", "/home/me"), ("XDG_DATA_HOME", "/data")], &fs).len(), 1);
    }

    #[test]
    fn linux_finds_a_steam_library_on_another_disk() {
        let fs = MemFs::new();
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games/SteamLibrary\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"1343370\"\t\t\"123\"\n\t\t}\n\t}\n}\n";
        fs.put("/home/me/.local/share/Steam/steamapps/libraryfolders.vdf", vdf.as_bytes());
        let dir = format!("/mnt/games/SteamLibrary/steamapps/compatdata/1343370/pfx/drive_c/users/steamuser/AppData/Local/{CLIENT}");
        client(&fs, &dir);
        assert_eq!(found("linux", &[("HOME", "/home/me")], &fs), [dir]);
    }

    #[test]
    fn linux_finds_wine_prefixes() {
        // $WINEPREFIX, under any user name.
        let fs = MemFs::new();
        client(&fs, &format!("/opt/osrs/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert_eq!(found("linux", &[("HOME", "/home/me"), ("WINEPREFIX", "/opt/osrs")], &fs).len(), 1);
        assert!(found("linux", &[("HOME", "/home/me")], &fs).is_empty(), "not looked for without WINEPREFIX");
        // ~/.wine, and a prefix inside it (one guide uses ~/.wine/Old School RuneScape).
        for prefix in ["/home/me/.wine", "/home/me/.wine/Old School RuneScape"] {
            let fs = MemFs::new();
            client(&fs, &format!("{prefix}/drive_c/users/me/AppData/Local/{CLIENT}"));
            assert_eq!(found("linux", &[("HOME", "/home/me")], &fs).len(), 1, "{prefix}");
        }
    }

    #[test]
    fn linux_finds_lutris_and_bolt_prefixes() {
        for prefix in [
            "/home/me/Games/old-school-runescape",
            "/home/me/Games/jagex-launcher/prefix",
            "/home/me/.var/app/com.adamcake.Bolt/data/bolt-launcher/wine/prefix",
            "/home/me/.local/share/bolt-launcher/prefix",
        ] {
            let fs = MemFs::new();
            client(&fs, &format!("{prefix}/drive_c/users/me/AppData/Local/{CLIENT}"));
            assert_eq!(found("linux", &[("HOME", "/home/me")], &fs).len(), 1, "{prefix}");
        }
    }

    #[test]
    fn a_search_is_bounded() {
        // Deeper than the search goes: not found.
        let fs = MemFs::new();
        client(&fs, &format!("/home/me/Games/a/b/c/d/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert!(found("linux", &[("HOME", "/home/me")], &fs).is_empty());
        // A folder of many folders: the search stops after its budget (a prefix past it
        // is not reached), without failing.
        let fs = MemFs::new();
        for i in 0..2 * SEARCH_BUDGET {
            fs.mkdir(&format!("/home/me/Games/g{i:04}/x"));
        }
        client(&fs, &format!("/home/me/Games/g9999/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert!(found("linux", &[("HOME", "/home/me")], &fs).is_empty());
        client(&fs, &format!("/home/me/Games/a/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert_eq!(found("linux", &[("HOME", "/home/me")], &fs).len(), 1, "one within the budget");
    }

    /// Entries count toward the budget too, not only folders: a folder of many files
    /// stops the search as well.
    #[test]
    fn a_search_counts_entries() {
        let fs = MemFs::new();
        for i in 0..2 * SEARCH_BUDGET {
            fs.put(&format!("/home/me/Games/f{i:04}.txt"), b"x");
        }
        client(&fs, &format!("/home/me/Games/zz/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert!(found("linux", &[("HOME", "/home/me")], &fs).is_empty(), "past the budget");
        client(&fs, &format!("/home/me/Games/a/drive_c/users/me/AppData/Local/{CLIENT}"));
        assert_eq!(found("linux", &[("HOME", "/home/me")], &fs).len(), 1, "within it");
    }

    /// A `libraryfolders.vdf` past [`VDF_MAX`] is not read (only its Steam folder is
    /// searched).
    #[test]
    fn a_huge_vdf_is_not_read() {
        let fs = MemFs::new();
        let mut vdf = "\t\t\"path\"\t\t\"/mnt/lib\"\n".to_string();
        vdf.push_str(&" ".repeat(VDF_MAX as usize));
        fs.put("/home/me/.local/share/Steam/steamapps/libraryfolders.vdf", vdf.as_bytes());
        client(&fs, &format!("/mnt/lib/steamapps/compatdata/1343370/pfx/drive_c/users/steamuser/AppData/Local/{CLIENT}"));
        assert!(found("linux", &[("HOME", "/home/me")], &fs).is_empty());
    }

    /// Network mounts (which can block a check for minutes when the server is gone) are
    /// never looked into: a Steam library or a prefix there is not found.
    #[test]
    fn network_mounts_are_skipped() {
        let mounts = "sysfs /sys sysfs rw 0 0\n/dev/sda2 / ext4 rw 0 0\nnas:/games /mnt/nas nfs4 rw 0 0\n//srv/share /mnt/my\\040share cifs rw 0 0\nme@h: /home/me/remote fuse.sshfs rw 0 0\n/dev/sdb1 /mnt/disk ext4 rw 0 0\n";
        let net = network_mounts(mounts);
        assert_eq!(net, [PathBuf::from("/mnt/nas"), PathBuf::from("/mnt/my share"), PathBuf::from("/home/me/remote")]);
        let fs = MemFs::new();
        let vdf = "\t\t\"path\"\t\t\"/mnt/nas/SteamLibrary\"\n\t\t\"path\"\t\t\"/mnt/disk/SteamLibrary\"\n";
        fs.put("/home/me/.local/share/Steam/steamapps/libraryfolders.vdf", vdf.as_bytes());
        let pfx = format!("steamapps/compatdata/1343370/pfx/drive_c/users/steamuser/AppData/Local/{CLIENT}");
        client(&fs, &format!("/mnt/nas/SteamLibrary/{pfx}"));
        client(&fs, &format!("/mnt/disk/SteamLibrary/{pfx}"));
        client(&fs, &format!("/home/me/remote/drive_c/users/me/AppData/Local/{CLIENT}"));
        let skip = |p: &Path| net.iter().any(|m| p.starts_with(m));
        let got: Vec<String> = find_clients("linux", &env(&[("HOME", "/home/me"), ("WINEPREFIX", "/home/me/remote")]), &fs, &skip).iter().map(|c| norm(&c.dir)).collect();
        assert_eq!(got, [format!("/mnt/disk/SteamLibrary/{pfx}")]);
    }

    /// Re-review New 3: autofs mount points count as network mounts (touching one mounts
    /// it), and a path whose symlinks lead into a network mount is skipped too: the links
    /// are followed by reading them, never by touching what they point at.
    #[test]
    fn links_into_a_network_mount_are_skipped() {
        let net = network_mounts("/etc/auto.misc /misc autofs rw 0 0\nnas:/x /mnt/nas nfs rw 0 0\n");
        assert_eq!(net, [PathBuf::from("/misc"), PathBuf::from("/mnt/nas")]);
        let links = |p: &Path| -> Option<PathBuf> {
            match p.to_string_lossy().replace('\\', "/").as_str() {
                "/home/me/Games/nas" => Some(PathBuf::from("/mnt/nas/games")),
                "/home/me/Games/rel" => Some(PathBuf::from("../../../mnt/nas")),
                "/home/me/Games/local" => Some(PathBuf::from("/data/games")),
                "/home/me/Games/loop" => Some(PathBuf::from("/home/me/Games/loop")),
                _ => None,
            }
        };
        let into = |p: &str| reaches_into(Path::new(p), &net, &links);
        assert!(into("/mnt/nas/lib"), "under it");
        assert!(into("/misc/x"), "under an autofs point");
        assert!(into("/home/me/Games/nas/prefix"), "an absolute link into it");
        assert!(into("/home/me/Games/rel/prefix"), "a relative link into it");
        assert!(!into("/home/me/Games/local/prefix"), "a link elsewhere");
        assert!(!into("/home/me/Games/plain"), "no link");
        assert!(into("/home/me/Games/loop/x"), "a link loop: can't tell, skipped");
    }

    #[test]
    fn names_match_without_case() {
        let fs = MemFs::new();
        client(&fs, "/home/me/.wine/drive_c/users/me/AppData/Local/jagex/Old School RuneScape");
        assert_eq!(found("linux", &[("HOME", "/home/me")], &fs), ["/home/me/.wine/drive_c/users/me/AppData/Local/jagex/Old School RuneScape"]);
    }

    #[test]
    fn several_found_in_order_once_each() {
        let fs = MemFs::new();
        let steam = format!("/home/me/.local/share/Steam/steamapps/compatdata/1343370/pfx/drive_c/users/steamuser/AppData/Local/{CLIENT}");
        let wine = format!("/home/me/.wine/drive_c/users/me/AppData/Local/{CLIENT}");
        client(&fs, &steam);
        client(&fs, &wine);
        // WINEPREFIX names ~/.wine as well: listed once.
        let got = found("linux", &[("HOME", "/home/me"), ("WINEPREFIX", "/home/me/.wine/")], &fs);
        assert_eq!(got, [wine.clone(), steam.clone()], "WINEPREFIX first, then Steam");
        assert_eq!(found("linux", &[("HOME", "/home/me")], &fs), [steam, wine]);
    }

    #[test]
    fn macos_looks_in_library_and_home() {
        for dir in ["/Users/me/Library/Application Support", "/Users/me", "/Users/me/Library/Caches"] {
            let fs = MemFs::new();
            client(&fs, &format!("{dir}/{CLIENT}"));
            assert_eq!(found("macos", &[("HOME", "/Users/me")], &fs), [format!("{dir}/{CLIENT}")], "{dir}");
        }
        assert!(found("macos", &[], &MemFs::new()).is_empty());
    }

    #[test]
    fn a_picked_folder_is_checked_and_resolved() {
        let fs = MemFs::new();
        let dir = format!("/g/AppData/Local/{CLIENT}");
        client(&fs, &dir);
        fs.mkdir(&format!("{dir}/users/987654321/empty"));
        let want = ClientFolder { dir: PathBuf::from(&dir), users: PathBuf::from(&dir).join("users") };
        for picked in [dir.clone(), format!("{dir}/users"), format!("{dir}/users/123456789"), format!("{dir}/"), "/g/AppData/Local".into(), "/g/AppData/Local/Jagex".into()] {
            let got = check_game_folder(&fs, Path::new(&picked)).unwrap_or_else(|e| panic!("{picked}: {e}"));
            assert_eq!((norm(&got.dir), norm(&got.users)), (norm(&want.dir), norm(&want.users)), "{picked}");
        }
    }

    /// Linux: the user picks the Wine prefix, or its `drive_c` (whose `users/` holds the
    /// Windows user names, not accounts): the client inside is found.
    #[test]
    fn a_picked_wine_prefix_finds_the_client_inside() {
        let fs = MemFs::new();
        let dir = format!("/p/drive_c/users/steamuser/AppData/Local/{CLIENT}");
        client(&fs, &dir);
        fs.mkdir("/p/drive_c/users/Public");
        for picked in ["/p", "/p/drive_c", "/p/drive_c/users", "/p/drive_c/users/steamuser"] {
            let got = check_game_folder(&fs, Path::new(picked)).unwrap_or_else(|e| panic!("{picked}: {e}"));
            assert_eq!(norm(&got.dir), dir, "{picked}");
        }
        // A prefix without the client: refused as before.
        let fs = MemFs::new();
        fs.mkdir("/q/drive_c/users/me/AppData/Local");
        assert!(check_game_folder(&fs, Path::new("/q/drive_c")).is_err());
    }

    #[test]
    fn a_picked_folder_without_accounts_is_refused() {
        let fs = MemFs::new();
        fs.mkdir("/x/somewhere");
        assert_eq!(check_game_folder(&fs, Path::new("/x/somewhere")), Err(GameFolderProblem::NoUsers(PathBuf::from("/x/somewhere"))));
        assert!(check_game_folder(&fs, Path::new("/x/missing")).is_err());
        // users/ with no account folder, or account folders without a game file.
        fs.mkdir("/c/users/notes");
        fs.mkdir("/c/users/123/sub");
        fs.put("/c/users/123/other.txt", b"x");
        let e = check_game_folder(&fs, Path::new("/c")).unwrap_err();
        assert!(matches!(&e, GameFolderProblem::NoAccounts(p) if norm(p) == "/c/users"), "{e:?}");
        assert!(e.to_string().contains("log in once"), "{e}");
        // Re-review nit: it names the client's folder found, not the first reading (a
        // user folder with a stray `users/` and the client, not logged in, under it).
        fs.mkdir("/h/me/users/old");
        fs.mkdir("/h/me/AppData/Local/Jagex/Old School Runescape/users");
        let e = check_game_folder(&fs, Path::new("/h/me")).unwrap_err();
        assert!(matches!(&e, GameFolderProblem::NoAccounts(p) if norm(p) == "/h/me/AppData/Local/Jagex/Old School Runescape/users"), "{e:?}");
        // Each game file counts.
        for kind in FileKind::ALL {
            let fs = MemFs::new();
            fs.put(&format!("/c/users/42/{}", kind.file_name()), b"x");
            assert!(check_game_folder(&fs, Path::new("/c")).is_ok(), "{kind:?}");
        }
    }
}
