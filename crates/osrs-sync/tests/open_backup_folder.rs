//! Final re-review N1: the refusal of a backup folder (`SaveTarget::for_folder`) looks at
//! where a path really is, not only at its text: a relative `.` given from inside a set
//! folder (a command-line start folder), and a link into one, are refused too. In a test
//! binary of its own, as it changes the process's working folder.

use osrs_sync::{NotOpened, SaveTarget};
use std::path::Path;

#[test]
fn a_backup_folder_is_refused_however_it_is_named() {
    let root = std::env::temp_dir().join(format!("osrs-sync-open-backup-{}", std::process::id()));
    let set = root.join("sync").join("osrs_backups").join("u0-1").join("2026-10-01_10-00-00Z");
    std::fs::create_dir_all(&set).unwrap();
    std::fs::write(set.join("entryswaps.dat"), b"1\n").unwrap();
    let sync = root.join("sync");
    let before = std::env::current_dir().unwrap();
    std::env::set_current_dir(&set).unwrap();
    let dot = SaveTarget::for_folder(Path::new("."), Some(&sync), None).err();
    let up = SaveTarget::for_folder(Path::new("../2026-10-01_10-00-00Z"), Some(&sync), None).err();
    std::env::set_current_dir(&before).unwrap();
    assert_eq!(dot, Some(NotOpened::Backup), "`.` from inside a set folder");
    assert_eq!(up, Some(NotOpened::Backup), "a relative path into it");
    // A link into the backups, where the platform lets a test make one.
    let link = root.join("link");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&set, &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(&set, &link).is_ok();
    if made {
        assert_eq!(SaveTarget::for_folder(&link, Some(&sync), None).err(), Some(NotOpened::Backup), "a link to a set folder");
    }
    // A plain folder elsewhere still opens.
    let other = root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    assert!(SaveTarget::for_folder(&other, Some(&sync), None).is_ok());
    let _ = std::fs::remove_dir_all(&root);
}
