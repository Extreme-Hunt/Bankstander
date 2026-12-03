use crate::fs::Fs;
use std::io;
use std::path::{Path, PathBuf};

/// Copies `file` into `dest_dir` as `<stem>_<YYYYmmdd_HHMMSS>[_N].<ext>`.
/// Never overwrites an existing backup. Returns `None` if `file` is missing.
pub fn backup(
    fs: &dyn Fs,
    file: &Path,
    dest_dir: &Path,
    now: chrono::NaiveDateTime,
) -> io::Result<Option<PathBuf>> {
    if fs.info(file)?.is_none() {
        return Ok(None);
    }
    let data = fs.read(file)?;
    fs.create_dir_all(dest_dir)?;
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = file
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let ts = now.format("%Y%m%d_%H%M%S");
    let mut n = 1u32;
    let dest = loop {
        let name = if n == 1 {
            format!("{stem}_{ts}{ext}")
        } else {
            format!("{stem}_{ts}_{n}{ext}")
        };
        let candidate = dest_dir.join(name);
        if fs.info(&candidate)?.is_none() {
            break candidate;
        }
        n += 1;
    };
    fs.write(&dest, &data)?;
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fs::MemFs;
    use chrono::NaiveDate;

    fn norm(p: &Path) -> String {
        p.to_string_lossy().replace('\\', "/")
    }

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 2).unwrap().and_hms_opt(19, 54, 32).unwrap()
    }

    #[test]
    fn backup_name_and_suffix() {
        let fs = MemFs::new();
        fs.put("/c/entryswaps.dat", b"x");
        let a = backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now()).unwrap().unwrap();
        let b = backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now()).unwrap().unwrap();
        let c = backup(&fs, "/c/entryswaps.dat".as_ref(), "/b".as_ref(), now()).unwrap().unwrap();
        assert_eq!(norm(&a), "/b/entryswaps_20261202_195432.dat");
        assert_eq!(norm(&b), "/b/entryswaps_20261202_195432_2.dat");
        assert_eq!(norm(&c), "/b/entryswaps_20261202_195432_3.dat");
        assert_eq!(fs.get("/b/entryswaps_20261202_195432_2.dat").unwrap(), b"x");
    }

    #[test]
    fn backup_of_missing_file_is_none() {
        let fs = MemFs::new();
        assert!(backup(&fs, "/c/nope.dat".as_ref(), "/b".as_ref(), now()).unwrap().is_none());
        assert!(fs.paths().is_empty());
    }

    #[test]
    fn backup_creates_dest_dir_and_propagates_write_failure() {
        let fs = MemFs::new();
        fs.put("/c/a.dat", b"1");
        backup(&fs, "/c/a.dat".as_ref(), "/new/dir".as_ref(), now()).unwrap();
        assert!(fs.is_dir("/new/dir".as_ref()));
        fs.fail_writes_under("/ro");
        assert!(backup(&fs, "/c/a.dat".as_ref(), "/ro".as_ref(), now()).is_err());
    }
}
