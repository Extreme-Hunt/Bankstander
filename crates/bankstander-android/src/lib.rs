//! The Android native library of Bankstander (see Cargo.toml). All of the app is in
//! bankstander; linking it brings in its `#[no_mangle] android_main` and
//! android-activity's `ANativeActivity_onCreate`, the library's two exports.

#[cfg(target_os = "android")]
use bankstander_app as _;
