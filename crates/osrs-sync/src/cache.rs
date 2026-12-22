//! One job's memory of what it read: on the phone every file operation is a root
//! command (10–25 ms each), and one job checks the same files and folders many times
//! (a copy discovers the accounts for its pull and again for its push, backs up a game
//! file it has just read, lists one backup folder for every file it backs up).
//!
//! [`CachedFs`] answers a check or read it has already made from memory, and keeps that
//! memory in line with what the job itself writes, makes or removes. It lives as long as
//! one job (the app makes one per job, around that job's root shell), so it never holds
//! what another job, or the game before it was checked closed, may have changed: only the
//! game's own writes during the job are not seen, as before (a job that writes checks the
//! game is closed first). The game check (`game_running`) is never answered from memory,
//! and it empties the memory: nothing read before the check that decides a write can
//! feed that write's backup or its "unchanged" check (the game may write as it exits).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::fs::{Entry, EntryKind, FileInfo, Fs};

/// What one job has read, by path.
#[derive(Default)]
struct Memo {
    /// `None`: the file is missing.
    info: HashMap<PathBuf, Option<FileInfo>>,
    /// `None`: the file is missing.
    read: HashMap<PathBuf, Option<Vec<u8>>>,
    is_dir: HashMap<PathBuf, bool>,
    list: HashMap<PathBuf, Vec<String>>,
    entries: HashMap<PathBuf, Vec<Entry>>,
}

/// The name of `p` in its folder.
fn name_of(p: &Path) -> Option<String> {
    p.file_name().map(|n| n.to_string_lossy().into_owned())
}

impl Memo {
    /// Whether `p`'s folder is listed and `p` is not in it: it is surely missing. Names are
    /// compared exactly, also on a desktop whose filesystem ignores case: the game's file
    /// names are fixed and lowercase, so only a name that differs in case is misjudged.
    fn listed_missing(&self, p: &Path) -> bool {
        let (Some(dir), Some(name)) = (p.parent(), name_of(p)) else { return false };
        if let Some(e) = self.entries.get(dir) {
            return !e.iter().any(|e| e.name == name);
        }
        if let Some(l) = self.list.get(dir) {
            return !l.contains(&name);
        }
        false
    }

    /// Forgets everything about `p` and below it, and the listings of its folder.
    fn forget(&mut self, p: &Path) {
        let under = |k: &PathBuf| k.starts_with(p);
        self.info.retain(|k, _| !under(k));
        self.read.retain(|k, _| !under(k));
        self.is_dir.retain(|k, _| !under(k));
        self.list.retain(|k, _| !under(k));
        self.entries.retain(|k, _| !under(k));
        if let Some(dir) = p.parent() {
            self.list.remove(dir);
            self.entries.remove(dir);
        }
    }

    /// `p` is now a file holding `data`.
    fn wrote(&mut self, p: &Path, data: &[u8]) {
        self.forget_below(p);
        self.info.remove(p);
        self.read.insert(p.to_path_buf(), Some(data.to_vec()));
        self.is_dir.insert(p.to_path_buf(), false);
        let (Some(dir), Some(name)) = (p.parent(), name_of(p)) else { return };
        self.is_dir.insert(dir.to_path_buf(), true);
        self.info.remove(dir);
        if let Some(l) = self.list.get_mut(dir) {
            if !l.contains(&name) {
                l.push(name.clone());
            }
        }
        if let Some(e) = self.entries.get_mut(dir) {
            e.retain(|e| e.name != name);
            e.push(Entry { name, kind: EntryKind::File, size: data.len() as u64 });
        }
    }

    /// `p` is now missing.
    fn removed(&mut self, p: &Path) {
        self.forget_below(p);
        self.info.insert(p.to_path_buf(), None);
        self.read.insert(p.to_path_buf(), None);
        self.is_dir.insert(p.to_path_buf(), false);
        let (Some(dir), Some(name)) = (p.parent(), name_of(p)) else { return };
        self.info.remove(dir);
        if let Some(l) = self.list.get_mut(dir) {
            l.retain(|n| *n != name);
        }
        if let Some(e) = self.entries.get_mut(dir) {
            e.retain(|e| e.name != name);
        }
    }

    /// Folder `from` is now `to` (in the same folder), with everything in it, its
    /// completion mark and its origin marker (`origin`'s, if any).
    fn renamed(&mut self, from: &Path, to: &Path, origin: Option<&str>) {
        fn moved<V>(map: &mut HashMap<PathBuf, V>, from: &Path, to: &Path) {
            let keys: Vec<PathBuf> = map.keys().filter(|k| k.starts_with(from)).cloned().collect();
            for k in keys {
                if let (Some(v), Ok(rest)) = (map.remove(&k), k.strip_prefix(from)) {
                    map.insert(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) }, v);
                }
            }
        }
        // The rename marked `from` complete first, and its origin (see `Fs::rename_dir`).
        self.wrote(&from.join(crate::fs::SET_COMPLETE), b"");
        if let Some(o) = origin {
            self.wrote(&from.join(format!("{}{o}", crate::fs::ORIGIN_PREFIX)), b"");
        }
        self.forget_below(to);
        self.info.remove(to);
        self.read.remove(to);
        moved(&mut self.info, from, to);
        moved(&mut self.read, from, to);
        moved(&mut self.is_dir, from, to);
        moved(&mut self.list, from, to);
        moved(&mut self.entries, from, to);
        self.info.insert(from.to_path_buf(), None);
        self.is_dir.insert(from.to_path_buf(), false);
        let (Some(dir), Some(old), Some(new)) = (from.parent(), name_of(from), name_of(to)) else { return };
        if to.parent() != Some(dir) {
            self.list.remove(dir);
            self.entries.remove(dir);
            return;
        }
        if let Some(l) = self.list.get_mut(dir) {
            l.retain(|n| *n != old && *n != new);
            l.push(new.clone());
        }
        if let Some(e) = self.entries.get_mut(dir) {
            e.retain(|e| e.name != old && e.name != new);
            e.push(Entry { name: new, kind: EntryKind::Dir, size: 0 });
        }
    }

    /// Folder `p` was made (`create_dir_all`), its folder listed: a name not in that
    /// listing is a new, empty folder.
    fn made_in_listed(&mut self, p: &Path) -> bool {
        let (Some(dir), Some(name)) = (p.parent(), name_of(p)) else { return false };
        let Some(e) = self.entries.get_mut(dir) else { return false };
        if !e.iter().any(|e| e.name == name) {
            e.push(Entry { name: name.clone(), kind: EntryKind::Dir, size: 0 });
            if let Some(l) = self.list.get_mut(dir) {
                l.push(name);
            }
            self.entries.insert(p.to_path_buf(), Vec::new());
            self.list.insert(p.to_path_buf(), Vec::new());
        }
        self.info.remove(p);
        self.read.remove(p);
        self.is_dir.insert(p.to_path_buf(), true);
        true
    }

    /// Forgets everything strictly below `p`.
    fn forget_below(&mut self, p: &Path) {
        let below = |k: &PathBuf| k != p && k.starts_with(p);
        self.info.retain(|k, _| !below(k));
        self.read.retain(|k, _| !below(k));
        self.is_dir.retain(|k, _| !below(k));
        self.list.retain(|k, _| !below(k));
        self.entries.retain(|k, _| !below(k));
        self.list.remove(p);
        self.entries.remove(p);
    }

    /// Whether `p` is known to be a folder.
    fn known_dir(&self, p: &Path) -> Option<bool> {
        if let Some(d) = self.is_dir.get(p) {
            return Some(*d);
        }
        if self.list.contains_key(p) || self.entries.contains_key(p) {
            return Some(true);
        }
        let (dir, name) = (p.parent()?, name_of(p)?);
        if let Some(e) = self.entries.get(dir) {
            return Some(e.iter().any(|e| e.name == name && e.kind == EntryKind::Dir));
        }
        if self.listed_missing(p) {
            return Some(false);
        }
        None
    }
}

/// An `Fs` that remembers, for one job, what it read through `inner` (see the module
/// notes). Errors are never remembered (but a missing file is): the next call asks again.
pub struct CachedFs<F> {
    inner: F,
    memo: Mutex<Memo>,
}

impl<F: Fs> CachedFs<F> {
    pub fn new(inner: F) -> CachedFs<F> {
        CachedFs { inner, memo: Mutex::new(Memo::default()) }
    }

    fn memo(&self) -> MutexGuard<'_, Memo> {
        self.memo.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn not_found(p: &Path) -> io::Error {
        io::Error::new(io::ErrorKind::NotFound, format!("no such file {}", p.display()))
    }
}

impl<F: Fs> Fs for CachedFs<F> {
    fn read(&self, p: &Path) -> io::Result<Vec<u8>> {
        {
            let m = self.memo();
            match m.read.get(p) {
                Some(Some(d)) => return Ok(d.clone()),
                Some(None) => return Err(Self::not_found(p)),
                None if matches!(m.info.get(p), Some(None)) || m.listed_missing(p) => return Err(Self::not_found(p)),
                None => {}
            }
        }
        match self.inner.read(p) {
            Ok(d) => {
                self.memo().read.insert(p.to_path_buf(), Some(d.clone()));
                Ok(d)
            }
            Err(e) => {
                if e.kind() == io::ErrorKind::NotFound {
                    self.memo().read.insert(p.to_path_buf(), None);
                }
                Err(e)
            }
        }
    }

    fn write(&self, p: &Path, data: &[u8]) -> io::Result<()> {
        let r = self.inner.write(p, data);
        let mut m = self.memo();
        match &r {
            Ok(()) => m.wrote(p, data),
            // A failed write may leave a temporary file beside it.
            Err(_) => m.forget(p),
        }
        r
    }

    fn info(&self, p: &Path) -> io::Result<Option<FileInfo>> {
        {
            let m = self.memo();
            if let Some(i) = m.info.get(p) {
                return Ok(i.clone());
            }
            if matches!(m.read.get(p), Some(None)) || m.listed_missing(p) {
                return Ok(None);
            }
        }
        let i = self.inner.info(p)?;
        self.memo().info.insert(p.to_path_buf(), i.clone());
        Ok(i)
    }

    /// Only what this job hasn't checked yet is asked, in one batch.
    fn stat_many(&self, paths: &[PathBuf]) -> Vec<io::Result<Option<FileInfo>>> {
        let mut out: Vec<Option<io::Result<Option<FileInfo>>>> = Vec::with_capacity(paths.len());
        let mut ask = Vec::new();
        {
            let m = self.memo();
            for p in paths {
                let known = match m.info.get(p) {
                    Some(i) => Some(i.clone()),
                    None if matches!(m.read.get(p), Some(None)) || m.listed_missing(p) => Some(None),
                    None => None,
                };
                if known.is_none() {
                    ask.push(p.clone());
                }
                out.push(known.map(Ok));
            }
        }
        let mut asked = if ask.is_empty() { Vec::new() } else { self.inner.stat_many(&ask) }.into_iter();
        let mut m = self.memo();
        paths
            .iter()
            .zip(out)
            .map(|(p, known)| match known {
                Some(r) => r,
                None => {
                    let r = asked.next().unwrap_or_else(|| Err(io::Error::other("no answer")));
                    if let Ok(i) = &r {
                        m.info.insert(p.clone(), i.clone());
                    }
                    r
                }
            })
            .collect()
    }

    fn is_dir(&self, p: &Path) -> io::Result<bool> {
        if let Some(d) = self.memo().known_dir(p) {
            return Ok(d);
        }
        let d = self.inner.is_dir(p)?;
        self.memo().is_dir.insert(p.to_path_buf(), d);
        Ok(d)
    }

    /// Nothing to do for a folder this job already knows is there.
    /// Always asked (a claim is never answered from memory); a new folder in a folder
    /// this job listed is added to that listing, and a name taken that the listing has
    /// changes nothing; anything else is forgotten.
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        let r = self.inner.create_dir(p);
        let mut m = self.memo();
        let listed = || {
            let (Some(dir), Some(name)) = (p.parent(), name_of(p)) else { return false };
            m.entries.get(dir).is_some_and(|e| e.iter().any(|e| e.name == name))
        };
        let known = match &r {
            Ok(()) => false,
            Err(e) => e.kind() == io::ErrorKind::AlreadyExists && listed(),
        };
        if !known && !(r.is_ok() && m.made_in_listed(p)) {
            m.forget(p);
        }
        r
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        if self.memo().known_dir(p) == Some(true) {
            return Ok(());
        }
        let r = self.inner.create_dir_all(p);
        let mut m = self.memo();
        // In a folder this job listed, only `p` itself can be new.
        if r.is_ok() && m.made_in_listed(p) {
            return r;
        }
        let mut at = Some(p);
        while let Some(dir) = at {
            m.info.remove(dir);
            m.read.remove(dir);
            if dir != p {
                m.list.remove(dir);
                m.entries.remove(dir);
            }
            if r.is_ok() {
                m.is_dir.insert(dir.to_path_buf(), true);
            } else {
                m.is_dir.remove(dir);
            }
            at = dir.parent();
        }
        if let Some(dir) = p.parent() {
            m.list.remove(dir);
            m.entries.remove(dir);
        }
        r
    }

    fn fix_app_perms(&self, p: &Path) -> io::Result<Option<String>> {
        let r = self.inner.fix_app_perms(p);
        self.memo().info.remove(p);
        r
    }

    /// Always asked afresh, and everything read before it is forgotten: its answer decides
    /// a write, and the game may have written its files (as it exits) before answering
    /// "closed". A backup or an "unchanged" check after it reads what is there now.
    fn game_running(&self) -> io::Result<bool> {
        let r = self.inner.game_running();
        *self.memo() = Memo::default();
        r
    }

    /// The game may write its files as it stops: everything is read afresh after.
    fn stop_game(&self) -> io::Result<()> {
        let r = self.inner.stop_game();
        *self.memo() = Memo::default();
        r
    }

    fn list_dir(&self, p: &Path) -> io::Result<Vec<String>> {
        {
            let m = self.memo();
            if let Some(l) = m.list.get(p) {
                return Ok(l.clone());
            }
            if let Some(e) = m.entries.get(p) {
                return Ok(e.iter().map(|e| e.name.clone()).collect());
            }
        }
        let l = self.inner.list_dir(p)?;
        self.memo().list.insert(p.to_path_buf(), l.clone());
        Ok(l)
    }

    fn list_entries(&self, p: &Path) -> io::Result<Vec<Entry>> {
        if let Some(e) = self.memo().entries.get(p) {
            return Ok(e.clone());
        }
        let e = self.inner.list_entries(p)?;
        self.memo().entries.insert(p.to_path_buf(), e.clone());
        Ok(e)
    }

    fn remove_dir_all(&self, p: &Path) -> io::Result<()> {
        let r = self.inner.remove_dir_all(p);
        // Forgotten, not taken as gone, either way: "is it gone?" after a removal asks the
        // inner `Fs` (something may have made the folder again at once).
        self.memo().forget(p);
        r
    }

    fn forget(&self, p: &Path) {
        self.memo().forget(p);
        self.inner.forget(p);
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        let r = self.inner.remove_file(p);
        let mut m = self.memo();
        match &r {
            Ok(()) => m.removed(p),
            Err(_) => m.forget(p),
        }
        r
    }

    /// Answered from memory when the folder and each folder in it were listed; else asked
    /// in one call, and remembered as the listings of each.
    fn list_entries_deep(&self, dir: &Path) -> io::Result<Vec<(Entry, Vec<Entry>)>> {
        {
            let m = self.memo();
            if let Some(top) = m.entries.get(dir) {
                let kids = |e: &Entry| if e.kind == EntryKind::Dir { m.entries.get(&dir.join(&e.name)).cloned() } else { Some(Vec::new()) };
                let known: Option<Vec<(Entry, Vec<Entry>)>> = top.iter().map(|e| kids(e).map(|k| (e.clone(), k))).collect();
                if let Some(known) = known {
                    return Ok(known);
                }
            }
        }
        let deep = self.inner.list_entries_deep(dir)?;
        let mut m = self.memo();
        m.entries.insert(dir.to_path_buf(), deep.iter().map(|(e, _)| e.clone()).collect());
        for (e, kids) in &deep {
            if e.kind == EntryKind::Dir {
                m.entries.insert(dir.join(&e.name), kids.clone());
            }
        }
        Ok(deep)
    }

    /// What was known of `from` is now `to`'s; a rename that fails forgets both.
    fn rename_dir(&self, from: &Path, to: &Path, origin: Option<&str>) -> io::Result<()> {
        let r = self.inner.rename_dir(from, to, origin);
        let mut m = self.memo();
        match &r {
            Ok(()) => m.renamed(from, to, origin),
            Err(_) => {
                m.forget(from);
                m.forget(to);
            }
        }
        r
    }

    fn remove_empty_dirs(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> {
        let rs = self.inner.remove_empty_dirs(paths);
        let mut m = self.memo();
        for (p, r) in paths.iter().zip(&rs) {
            match r {
                Ok(()) => m.removed(p),
                Err(_) => m.forget(p),
            }
        }
        rs
    }

    fn remove_files(&self, paths: &[PathBuf]) -> Vec<io::Result<()>> {
        let rs = self.inner.remove_files(paths);
        let mut m = self.memo();
        for (p, r) in paths.iter().zip(&rs) {
            match r {
                Ok(()) => m.removed(p),
                Err(_) => m.forget(p),
            }
        }
        rs
    }

    fn root_ok(&self) -> bool {
        self.inner.root_ok()
    }

    /// "Check again": nothing is taken from memory after it.
    fn recheck_root(&self) {
        self.inner.recheck_root();
        *self.memo() = Memo::default();
    }

    fn root_note(&self) -> Option<String> {
        self.inner.root_note()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::counting::Counting;
    use crate::fs::MemFs;
    use std::sync::Arc;

    fn setup() -> (Arc<Counting<MemFs>>, CachedFs<Arc<Counting<MemFs>>>) {
        let mem = MemFs::new();
        mem.put("/d/a.dat", b"one");
        mem.put("/d/sub/b.dat", b"two");
        let counted = Arc::new(Counting::new(mem));
        (counted.clone(), CachedFs::new(counted))
    }

    /// A file, a check or a listing is asked for once per job, however often it is used;
    /// a missing file is remembered too, an error never.
    #[test]
    fn reads_and_checks_are_asked_once() {
        let (c, fs) = setup();
        for _ in 0..3 {
            assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"one");
            assert_eq!(fs.info(Path::new("/d/a.dat")).unwrap().unwrap().size, 3);
            assert!(fs.is_dir(Path::new("/d/sub")).unwrap());
            assert_eq!(fs.list_entries(Path::new("/d/sub")).unwrap().len(), 1);
            assert_eq!(fs.read(Path::new("/x/gone")).unwrap_err().kind(), io::ErrorKind::NotFound);
            assert!(fs.list_dir(Path::new("/nope")).is_err());
        }
        assert_eq!(c.of("read"), 2);
        assert_eq!((c.of("info"), c.of("is_dir"), c.of("list_entries")), (1, 1, 1));
        assert_eq!(c.of("list_dir"), 3, "an error is asked again");
        // A listing answers for what isn't in it, and for the folders in it.
        let before = c.total();
        assert!(fs.info(Path::new("/d/sub/none.dat")).unwrap().is_none());
        assert_eq!(fs.read(Path::new("/d/sub/none.dat")).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!fs.is_dir(Path::new("/d/sub/b.dat")).unwrap());
        assert_eq!(fs.list_dir(Path::new("/d/sub")).unwrap(), vec!["b.dat"]);
        assert_eq!(c.total(), before);
    }

    /// Both levels of a folder are asked once, and answer for the listings of its
    /// folders; a folder the job makes, fills, renames or removes is kept in line, so a
    /// backup set written through a temporary folder costs no listing after it.
    #[test]
    fn a_deep_listing_is_asked_once_and_kept_in_line() {
        let (c, fs) = setup();
        for _ in 0..2 {
            let deep = fs.list_entries_deep(Path::new("/d")).unwrap();
            assert_eq!(deep.len(), 2);
            assert_eq!(fs.list_entries(Path::new("/d/sub")).unwrap().len(), 1);
            assert_eq!(fs.list_dir(Path::new("/d")).unwrap().len(), 2);
        }
        assert_eq!(c.total(), 1, "{:?}", c.calls());
        fs.create_dir(Path::new("/d/.t")).unwrap();
        assert_eq!(fs.create_dir(Path::new("/d/.t")).unwrap_err().kind(), io::ErrorKind::AlreadyExists, "asked, not answered from memory");
        fs.write(Path::new("/d/.t/c.dat"), b"3").unwrap();
        fs.rename_dir(Path::new("/d/.t"), Path::new("/d/set"), Some("save")).unwrap();
        c.reset();
        assert_eq!(fs.read(Path::new("/d/set/c.dat")).unwrap(), b"3");
        assert!(!fs.is_dir(Path::new("/d/.t")).unwrap());
        let names = |fs: &CachedFs<_>| {
            let mut n: Vec<(String, Vec<String>)> =
                fs.list_entries_deep(Path::new("/d")).unwrap().into_iter().map(|(e, k)| (e.name, k.into_iter().map(|k| k.name).collect())).collect();
            n.sort();
            n
        };
        let want = |set: bool| {
            let mut w = vec![("a.dat".to_string(), vec![]), ("sub".to_string(), vec!["b.dat".to_string()])];
            if set {
                w.push(("set".to_string(), vec!["c.dat".to_string(), crate::fs::SET_COMPLETE.to_string(), ".origin-save".to_string()]));
            }
            w.sort();
            w
        };
        assert_eq!(names(&fs), want(true));
        assert_eq!(fs.list_dir(Path::new("/d")).unwrap().len(), 3);
        assert_eq!(c.total(), 0, "all from memory: {:?}", c.calls());
        fs.remove_files(&[PathBuf::from("/d/set/c.dat"), PathBuf::from(format!("/d/set/{}", crate::fs::SET_COMPLETE)), PathBuf::from("/d/set/.origin-save")]);
        assert_eq!(fs.remove_empty_dirs(&[PathBuf::from("/d/set")]).into_iter().filter(Result::is_ok).count(), 1);
        c.reset();
        assert!(!fs.is_dir(Path::new("/d/set")).unwrap());
        assert_eq!(names(&fs), want(false));
        assert_eq!(c.total(), 0, "{:?}", c.calls());
        // What the job's memory says is what is there.
        assert_eq!(names(&CachedFs::new(c.clone())), want(false));
        // A rename or a removal that fails is asked afresh.
        assert!(fs.rename_dir(Path::new("/d/nope"), Path::new("/d/x"), None).is_err());
        assert!(fs.remove_empty_dirs(&[PathBuf::from("/d/sub")])[0].is_err());
        c.reset();
        assert_eq!(names(&fs), want(false));
        assert_eq!(c.of("list_entries_deep"), 1, "{:?}", c.calls());
    }

    /// What the job writes, makes or removes is what it reads after, without asking.
    #[test]
    fn the_jobs_own_changes_are_kept_in_line() {
        let (c, fs) = setup();
        let sub = Path::new("/d/sub");
        assert_eq!(fs.list_entries(sub).unwrap().len(), 1);
        assert_eq!(fs.list_dir(Path::new("/d")).unwrap().len(), 2);
        fs.write(Path::new("/d/sub/new.dat"), b"fresh").unwrap();
        fs.write(Path::new("/d/sub/b.dat"), b"changed").unwrap();
        let before = c.total();
        assert_eq!(fs.read(Path::new("/d/sub/new.dat")).unwrap(), b"fresh");
        assert_eq!(fs.read(Path::new("/d/sub/b.dat")).unwrap(), b"changed");
        let mut e = fs.list_entries(sub).unwrap();
        e.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(e, vec![Entry { name: "b.dat".into(), kind: EntryKind::File, size: 7 }, Entry { name: "new.dat".into(), kind: EntryKind::File, size: 5 }]);
        // A folder the job knows is there is not made again.
        fs.create_dir_all(sub).unwrap();
        assert_eq!(c.total(), before);
        // Its time changed: asked again.
        assert_eq!(fs.info(Path::new("/d/sub/b.dat")).unwrap().unwrap().size, 7);
        assert_eq!(c.total(), before + 1);
        fs.remove_file(Path::new("/d/sub/new.dat")).unwrap();
        let before = c.total();
        assert!(fs.info(Path::new("/d/sub/new.dat")).unwrap().is_none());
        assert_eq!(fs.list_entries(sub).unwrap().len(), 1);
        assert_eq!(c.total(), before);
        // A new folder: its parent's listing is asked again.
        fs.create_dir_all(Path::new("/d/made/deep")).unwrap();
        assert!(fs.is_dir(Path::new("/d/made")).unwrap());
        let before = c.total();
        assert_eq!(fs.list_dir(Path::new("/d")).unwrap().len(), 3);
        assert_eq!(c.total(), before + 1);
        fs.remove_dir_all(sub).unwrap();
        assert!(!fs.is_dir(sub).unwrap());
        assert!(fs.info(Path::new("/d/sub/b.dat")).is_ok_and(|i| i.is_none()));
        assert_eq!(fs.read(Path::new("/d/sub/b.dat")).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    /// Nothing read before a game check is answered from memory after it: the game may
    /// have written its files before the check said "closed", and a write decided on that
    /// answer must back up and compare what is there now.
    #[test]
    fn a_game_check_forgets_what_was_read_before_it() {
        let (c, fs) = setup();
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"one");
        assert_eq!(fs.list_dir(Path::new("/d")).unwrap().len(), 2);
        c.inner.put("/d/a.dat", b"written on exit");
        c.inner.put("/d/new.dat", b"new");
        assert!(!fs.game_running().unwrap());
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"written on exit");
        assert_eq!(fs.read(Path::new("/d/new.dat")).unwrap(), b"new");
        assert_eq!(c.of("read"), 3, "both asked after the check");
    }

    /// The game check is always asked; after stopping the game, or "Check again",
    /// everything is.
    #[test]
    fn the_game_check_is_never_remembered() {
        let (c, fs) = setup();
        for _ in 0..3 {
            assert!(!fs.game_running().unwrap());
        }
        assert_eq!(c.of("game_running"), 3);
        fs.read(Path::new("/d/a.dat")).unwrap();
        fs.stop_game().unwrap();
        c.inner.put("/d/a.dat", b"written as it stopped");
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"written as it stopped");
        fs.recheck_root();
        c.inner.put("/d/a.dat", b"again");
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"again");
    }

    /// A write that fails leaves nothing remembered about the file or its folder.
    #[test]
    fn a_failed_write_forgets() {
        let (c, fs) = setup();
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"one");
        fs.list_dir(Path::new("/d")).unwrap();
        c.inner.fail_writes_under("/d");
        assert!(fs.write(Path::new("/d/a.dat"), b"lost").is_err());
        let before = c.total();
        assert_eq!(fs.read(Path::new("/d/a.dat")).unwrap(), b"one");
        fs.list_dir(Path::new("/d")).unwrap();
        assert_eq!(c.total(), before + 2);
    }
}
