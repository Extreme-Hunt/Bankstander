//! Fixtures shared by the unit tests: the osrs-formats u0 files and a session that
//! holds some of them.

use crate::session::Session;
use osrs_sync::{AccountId, FileKind, Layout, MemFs, Place, SaveTarget};

pub const PREFS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/prefs_u0.dat");
pub const SWAPS: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swaps_u0.dat");
pub const SWAPS_ALT: &[u8] = include_bytes!("../../osrs-formats/tests/fixtures/swapsalt_u0.dat");

/// The phone's u0 fixture account, opened with only `files` in its game folder.
pub fn session_with(files: &[(FileKind, &[u8])]) -> Session {
    let fs = MemFs::new();
    let l = Layout::android_default();
    let a = AccountId::fixture(Place::U0);
    let base = a.base(&l).unwrap();
    for (k, bytes) in files {
        fs.put(&base.join(k.file_name()).to_string_lossy().replace('\\', "/"), bytes);
    }
    Session::load(&fs, &l, SaveTarget::Game(a))
}
