// Hide the console window in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result<()> {
    bankstander_app::run_desktop()
}

// The Android app starts from `android_main` in the library.
#[cfg(target_os = "android")]
fn main() {}
