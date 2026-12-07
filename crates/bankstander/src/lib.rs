//! Bankstander, the OSRS settings editor (egui), for Windows and Android.

#[cfg(target_os = "android")]
mod android;
pub mod add_dialog;
pub mod app;
pub mod bank_state;
pub mod experimental;
pub mod fonts;
pub mod herb_labels;
pub mod icons;
pub mod menus;
pub mod session;
pub mod swaps_state;
pub mod text_input;
pub mod ui;

pub use app::App;
pub use icons::Icons;

const TITLE: &str = "Bankstander";

/// The app version and the git commit it was built from (build.rs), e.g.
/// "v0.1.0 · 672e980", shown on the Sync screen so builds can be told apart.
pub const BUILD_LABEL: &str = concat!("v", env!("CARGO_PKG_VERSION"), " · ", env!("BANKSTANDER_GIT"));

/// Desktop entry point. An optional first argument opens that folder.
#[cfg(not(target_os = "android"))]
pub fn run_desktop() -> eframe::Result<()> {
    let start = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let cache = std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join("bankstander").join("cache"))
        .unwrap_or_else(|| std::env::temp_dir().join("bankstander"));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_icon(window_icon())
            .with_inner_size([1000.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, cache, start)))),
    )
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
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("bankstander"),
    );
    android::init(&app);
    // internal_data_path is <app data>/files; the cache dir is its sibling.
    let cache = app
        .internal_data_path()
        .and_then(|p| p.parent().map(|d| d.join("cache")))
        .unwrap_or_else(std::env::temp_dir);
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
