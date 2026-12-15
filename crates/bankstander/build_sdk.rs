//! Which Android SDK platform and build-tools build.rs uses. Pure functions over folder
//! names, shared by build.rs (`#[path]` include) and a test module in the library, so the
//! tests run on the host.

/// The `target_sdk_version` in the `[package.metadata.android.sdk]` table of `manifest`
/// (the Cargo.toml of crates/bankstander-android, which cargo-apk builds).
pub fn parse_target_sdk(manifest: &str) -> Result<u32, String> {
    manifest
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == "target_sdk_version")
        .and_then(|(_, v)| v.trim().parse().ok())
        .ok_or_else(|| "bankstander-android's Cargo.toml has no numeric target_sdk_version".to_owned())
}

/// The SDK platform folder for `target_sdk`: exactly `android-<target_sdk>`, never a newer
/// or preview platform (`android-Baklava`) that merely sorts later.
pub fn platform_dir(names: &[String], target_sdk: u32) -> Result<String, String> {
    let want = format!("android-{target_sdk}");
    if names.contains(&want) {
        Ok(want)
    } else {
        Err(format!(
            "the Android SDK has no platform {want} (target_sdk_version in bankstander-android's Cargo.toml); install it with `sdkmanager \"platforms;{want}\"`"
        ))
    }
}

/// The build-tools folder with the highest version, comparing the dotted numbers
/// numerically (`34.0.0` beats `9.0.0`). Names that aren't plain numeric versions
/// (`34.0.0-rc1`, `latest`) are ignored.
pub fn newest_build_tools(names: &[String]) -> Result<String, String> {
    let version = |n: &str| -> Option<Vec<u32>> { n.split('.').map(|p| p.parse().ok()).collect() };
    names
        .iter()
        .filter_map(|n| version(n).map(|v| (v, n)))
        .max()
        .map(|(_, n)| n.clone())
        .ok_or_else(|| "the Android SDK has no numerically named build-tools folder".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn platform_is_exactly_the_target_sdk() {
        // A preview platform sorts after android-34 but is not what the manifest targets.
        let dirs = names(&["android-33", "android-34", "android-Baklava", "android-35"]);
        assert_eq!(platform_dir(&dirs, 34).unwrap(), "android-34");
    }

    #[test]
    fn missing_platform_is_a_clear_error() {
        let e = platform_dir(&names(&["android-33", "android-Baklava"]), 34).unwrap_err();
        assert!(e.contains("android-34"), "{e}");
        assert!(platform_dir(&[], 34).is_err());
    }

    #[test]
    fn build_tools_are_picked_by_number() {
        // Lexically "9.0.0" > "34.0.0"; numerically it is not.
        let dirs = names(&["9.0.0", "34.0.0", "30.0.3", "34.0.0-rc1", "latest", "35.0.0-preview"]);
        assert_eq!(newest_build_tools(&dirs).unwrap(), "34.0.0");
        assert_eq!(newest_build_tools(&names(&["34.0.0", "34.0.1", "34.10.0", "34.9.0"])).unwrap(), "34.10.0");
    }

    #[test]
    fn no_numeric_build_tools_is_an_error() {
        assert!(newest_build_tools(&names(&["latest", "35.0.0-rc1"])).is_err());
        assert!(newest_build_tools(&[]).is_err());
    }

    #[test]
    fn target_sdk_comes_from_the_manifest() {
        let m = "[package.metadata.android.sdk]\nmin_sdk_version = 26\ntarget_sdk_version = 34\n";
        assert_eq!(parse_target_sdk(m).unwrap(), 34);
        assert!(parse_target_sdk("min_sdk_version = 26\n").is_err());
    }
}
