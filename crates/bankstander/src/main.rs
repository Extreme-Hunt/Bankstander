// Hide the console window in release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result<()> {
    bankstander_app::run_desktop()
}

// The Android app starts from `android_main` in the library, which the Android library
// crate (crates/bankstander-android) links into the APK's `.so`.
#[cfg(target_os = "android")]
fn main() {}
