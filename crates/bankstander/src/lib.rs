//! Bankstander, the OSRS settings editor (egui), for Windows and Android.
// Clippy 1.100 flags the tests' `thread_local!`s although each initializer is already
// `const { … }` (a false positive, seen on a clean build of 1d47389 too).
#![cfg_attr(test, allow(clippy::missing_const_for_thread_local))]

#[cfg(target_os = "android")]
mod android;
pub(crate) mod add_dialog;
pub(crate) mod app;
pub(crate) mod background;
pub(crate) mod bank_state;
pub(crate) mod controller;
pub(crate) mod drafts;
pub(crate) mod file_log;
pub(crate) mod fonts;
pub(crate) mod ground_state;
pub(crate) mod herb_labels;
pub(crate) mod icons;
pub(crate) mod menus;
pub(crate) mod native_bus;
pub(crate) mod notices;
#[cfg(any(target_os = "android", test))]
mod restart;
pub(crate) mod session;
pub(crate) mod settings;
pub(crate) mod swaps_state;
pub(crate) mod text_input;
pub(crate) mod versions;
#[cfg(test)]
#[path = "../build_sdk.rs"]
mod build_sdk;
#[cfg(test)]
mod test_support;
pub(crate) mod ui;

pub use app::App;
pub use icons::Icons;

const TITLE: &str = "Bankstander";

/// The app version and the git commit it was built from (build.rs), e.g.
/// "v0.1.0 · 672e980" ("672e980-dirty" when built from uncommitted changes), shown on
/// Settings so builds can be told apart.
pub const BUILD_LABEL: &str = concat!("v", env!("CARGO_PKG_VERSION"), " · ", env!("BANKSTANDER_GIT"));

/// Logs every panic, with where it happened, before the usual report (which it keeps).
/// On Android stderr goes nowhere, so this line in logcat is the only trace of a crash.
/// The panic message may hold text the user typed, so release builds log the location
/// only; debug builds add the message.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("{}", panic_line(info));
        previous(info);
    }));
}

/// The log line for a panic: its location, and in debug builds its message too.
fn panic_line(info: &std::panic::PanicHookInfo<'_>) -> String {
    let at = info.location().map_or_else(|| "unknown location".to_string(), |l| l.to_string());
    panic_text(&at, panic_message(info.payload()), cfg!(debug_assertions))
}

/// A panic's message, from its payload alone (`PanicHookInfo`'s Display would repeat
/// "panicked at <location>:").
fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    let text = payload.downcast_ref::<&str>().copied();
    text.or_else(|| payload.downcast_ref::<String>().map(String::as_str)).unwrap_or("Box<dyn Any>")
}

/// `panic at <at>`, then the message only when `with_message`.
fn panic_text(at: &str, message: &str, with_message: bool) -> String {
    if with_message {
        format!("panic at {at}: {message}")
    } else {
        format!("panic at {at}")
    }
}

/// Desktop entry point. An optional first argument opens that folder.
#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> eframe::Result<()> {
    let start = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let cache = data_root(std::env::consts::OS, |k| std::env::var_os(k))
        .map(|d| d.join("bankstander").join("cache"))
        .unwrap_or_else(|| std::env::temp_dir().join("bankstander"));
    // The log goes beside the drafts folder: <data folder>/bankstander/log.txt.
    file_log::install(&file_log::dir_for(&cache), None);
    install_panic_hook();
    eframe::run_native(
        TITLE,
        native_options(),
        Box::new(move |cc| Ok(Box::new(App::new(cc, cache, start)))),
    )
}

/// The folder the app's own `bankstander` folder (cache, drafts, log) goes in, for the OS
/// named as in `std::env::consts::OS`; `env` reads an environment variable. Windows:
/// `%LOCALAPPDATA%`. macOS: `~/Library/Application Support`. Elsewhere: `$XDG_DATA_HOME`
/// (when rooted, as the XDG spec has it) or else `~/.local/share`. `None` when the
/// variables it needs are missing (the caller falls back to the temp folder).
#[cfg(not(target_os = "android"))]
fn data_root(os: &str, env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = || var("HOME");
    match os {
        "windows" => var("LOCALAPPDATA"),
        "macos" => home().map(|h| h.join("Library").join("Application Support")),
        _ => var("XDG_DATA_HOME").filter(|d| d.has_root()).or_else(|| home().map(|h| h.join(".local").join("share"))),
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod data_root_tests {
    use super::data_root;
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn with<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v))
    }

    #[test]
    fn linux_uses_xdg_data_home_else_the_local_share_folder() {
        assert_eq!(data_root("linux", with(&[("XDG_DATA_HOME", "/x/data"), ("HOME", "/home/me")])), Some(PathBuf::from("/x/data")));
        assert_eq!(data_root("linux", with(&[("HOME", "/home/me")])), Some(PathBuf::from("/home/me/.local/share")));
        // An empty or relative XDG_DATA_HOME is ignored, as the spec says.
        assert_eq!(data_root("linux", with(&[("XDG_DATA_HOME", ""), ("HOME", "/home/me")])), Some(PathBuf::from("/home/me/.local/share")));
        assert_eq!(data_root("linux", with(&[("XDG_DATA_HOME", "rel"), ("HOME", "/home/me")])), Some(PathBuf::from("/home/me/.local/share")));
        assert_eq!(data_root("linux", with(&[])), None);
    }

    #[test]
    fn macos_uses_application_support() {
        assert_eq!(data_root("macos", with(&[("HOME", "/Users/me")])), Some(PathBuf::from("/Users/me/Library/Application Support")));
        assert_eq!(data_root("macos", with(&[])), None);
    }

    #[test]
    fn windows_keeps_localappdata() {
        assert_eq!(data_root("windows", with(&[("LOCALAPPDATA", r"C:\L"), ("HOME", "/h")])), Some(PathBuf::from(r"C:\L")));
        assert_eq!(data_root("windows", with(&[("HOME", "/h")])), None);
    }
}

/// The desktop window: opens at 1000x720; never narrower than the smallest phone (360)
/// nor shorter than `short` starts (480), so it is never Compact and short at once.
#[cfg(not(target_os = "android"))]
fn native_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(window_icon())
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([360.0, 480.0]),
        ..Default::default()
    }
}

/// The icon of the window and its taskbar button. (The exe's own icon, which Explorer
/// shows, is `assets/icon/bankstander.ico`, linked in by build.rs.)
#[cfg(not(target_os = "android"))]
fn window_icon() -> eframe::egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon/window.png")).expect("the bundled icon is a PNG")
}

/// Android entry point (NativeActivity). Game files are read and written through `su`.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    // internal_data_path is <app data>/files; the cache dir is its sibling.
    let cache = app
        .internal_data_path()
        .and_then(|p| p.parent().map(|d| d.join("cache")))
        .unwrap_or_else(std::env::temp_dir);
    // Logcat, and log.txt beside the drafts (Settings' "Copy log" reads it).
    let logcat = android_logger::AndroidLogger::new(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("bankstander"),
    );
    file_log::install(&file_log::dir_for(&cache), Some(Box::new(logcat)));
    install_panic_hook();
    // Android may destroy the Activity yet keep the process ("Don't keep activities", or
    // an OEM's memory policy); coming back then creates a new Activity and calls this
    // again. winit can't make a second event loop, and the bridge holds the dead
    // Activity, so the screen would stay black: start afresh in a new process instead.
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        log::warn!("a new activity in a running process: restarting the app");
        // Unsaved edits are drafted, and a running file operation (a save, say) may end,
        // as may a settings write (EC-6: what is pending is written now, and waited for
        // within the same limit). The user leaving (Destroy) meanwhile means no restart:
        // the app just ends.
        settings::kick_installed();
        let busy = || controller::jobs_running() > 0 || settings::writing_installed();
        let restart_app = restart::before_restart_installed(busy, |d| {
            use winit::platform::android::activity::{InputStatus, MainEvent, PollEvent};
            // Answers Android's lifecycle calls; nothing is drawn, and nothing of the
            // half-started app is touched. Taps meanwhile are read and left unhandled,
            // so Android never waits on them (an "app not responding").
            let (mut input, mut gone) = (false, false);
            app.poll_events(Some(d), |event| match event {
                PollEvent::Main(MainEvent::InputAvailable) => input = true,
                PollEvent::Main(MainEvent::Destroy) => gone = true,
                _ => {}
            });
            if input {
                if let Ok(mut events) = app.input_events_iter() {
                    while events.next(|_| InputStatus::Unhandled) {}
                }
            }
            gone
        });
        if restart_app {
            android::restart(&app);
        }
        std::process::exit(0);
    }
    // A write to a pipe whose reader is gone (the stdin of an `su` that refused) must
    // fail with an error, not kill the app: a native activity doesn't get the Rust
    // runtime's SIGPIPE setting.
    // SAFETY: setting a signal's disposition to "ignore" once, at start-up, before any
    // other thread uses pipes.
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    android::init(&app);
    let options = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let result = eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, cache, None)))),
    );
    if let Err(e) = result {
        log::error!("eframe failed: {e}");
    }
}

/// A logger for tests that keeps every line, so a test can check what was logged.
#[cfg(test)]
pub(crate) mod test_log {
    use std::sync::{Mutex, Once};

    static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            LINES.lock().unwrap().push(record.args().to_string());
        }
        fn flush(&self) {}
    }

    /// Makes it the logger of this test run (once).
    pub fn init() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            log::set_logger(&Capture).expect("no other logger in tests");
            log::set_max_level(log::LevelFilter::Trace);
        });
    }

    /// Every line logged so far, by any test.
    pub fn lines() -> Vec<String> {
        LINES.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    /// A panic on any thread is logged with where it happened (on Android this goes to
    /// logcat), and the usual report still follows.
    #[test]
    fn panics_are_logged_with_their_place() {
        crate::test_log::init();
        super::install_panic_hook();
        let _ = std::thread::spawn(|| panic!("test panic 4711")).join();
        let lines = crate::test_log::lines();
        let line = lines.iter().find(|l| l.contains("test panic 4711")).expect("logged");
        assert!(line.starts_with("panic at ") && line.contains("lib.rs"), "{line}");
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn the_window_icon_decodes() {
        let icon = super::window_icon();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (256, 256, 256 * 256 * 4));
    }

    /// The message (which may hold the user's text) is left out unless asked for.
    #[test]
    fn panic_line_leaves_out_the_message_in_release() {
        assert_eq!(super::panic_text("src/x.rs:1:2", "secret", false), "panic at src/x.rs:1:2");
        assert_eq!(super::panic_text("src/x.rs:1:2", "secret", true), "panic at src/x.rs:1:2: secret");
        assert_eq!(super::panic_message(&"literal"), "literal");
        assert_eq!(super::panic_message(&format!("formatted {}", 1)), "formatted 1");
        assert_eq!(super::panic_message(&1u8), "Box<dyn Any>");
    }
}
