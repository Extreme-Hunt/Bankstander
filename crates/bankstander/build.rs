//! For Android targets, compiles `java/**/AndroidUi.java` into `$OUT_DIR/dex/classes.dex`,
//! which the app loads at run time with `InMemoryDexClassLoader` (cargo-apk packages no
//! Java code). Needs `JAVA_HOME` pointing at a JDK and `ANDROID_HOME` at the SDK.
//! Desktop builds skip all of this; a Windows (GNU) build links the exe's icon in.

use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "build_sdk.rs"]
mod build_sdk;

/// The exe's icon.
const ICON: &str = "assets/icon/bankstander.ico";
const JAVA_SRC: &str = "java/dev/bankstander/app/AndroidUi.java";
/// The APK's manifest (the Android library crate), which holds `target_sdk_version`.
const APK_MANIFEST: &str = "../bankstander-android/Cargo.toml";

fn main() {
    println!("cargo:rerun-if-changed={JAVA_SRC}");
    println!("cargo:rerun-if-env-changed=JAVA_HOME");
    println!("cargo:rerun-if-env-changed=ANDROID_HOME");
    println!("cargo:rerun-if-changed={APK_MANIFEST}");
    println!("cargo:rerun-if-changed=build_sdk.rs");
    git_commit();
    windows_icon();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }
    let java_home = PathBuf::from(std::env::var_os("JAVA_HOME").expect("JAVA_HOME must point at a JDK"));
    let sdk = PathBuf::from(std::env::var_os("ANDROID_HOME").expect("ANDROID_HOME must point at the Android SDK"));
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let manifest = std::fs::read_to_string(APK_MANIFEST).unwrap_or_else(|e| panic!("reading {APK_MANIFEST}: {e}"));
    let target_sdk = build_sdk::parse_target_sdk(&manifest).unwrap_or_else(|e| panic!("{e}"));
    let platform = build_sdk::platform_dir(&dir_names(&sdk.join("platforms")), target_sdk).unwrap_or_else(|e| panic!("{e}"));
    let tools = build_sdk::newest_build_tools(&dir_names(&sdk.join("build-tools"))).unwrap_or_else(|e| panic!("{e}"));
    let android_jar = sdk.join("platforms").join(platform).join("android.jar");
    let d8_jar = sdk.join("build-tools").join(tools).join("lib").join("d8.jar");
    let exe = if cfg!(windows) { ".exe" } else { "" };

    let classes = out.join("classes");
    let dex = out.join("dex");
    for d in [&classes, &dex] {
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).unwrap();
    }

    run(Command::new(java_home.join("bin").join(format!("javac{exe}")))
        .args(["-source", "8", "-target", "8", "-Xlint:-options", "-encoding", "UTF-8"])
        .arg("-bootclasspath")
        .arg(&android_jar)
        .arg("-d")
        .arg(&classes)
        .arg(JAVA_SRC));

    let mut class_files = Vec::new();
    collect_classes(&classes, &mut class_files);
    run(Command::new(java_home.join("bin").join(format!("java{exe}")))
        .arg("-cp")
        .arg(&d8_jar)
        .arg("com.android.tools.r8.D8")
        .args(["--release", "--min-api", "26", "--lib"])
        .arg(&android_jar)
        .arg("--output")
        .arg(&dex)
        .args(&class_files));
    assert!(dex.join("classes.dex").is_file(), "d8 produced no classes.dex");
}

/// Links [`ICON`] into the Windows exe as its icon resource, with the `windres` that comes
/// with the GNU toolchain's GCC. Other targets have no such resource.
fn windows_icon() {
    let target = |k: &str| std::env::var(k).unwrap_or_default();
    if target("CARGO_CFG_TARGET_OS") != "windows" || target("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }
    println!("cargo:rerun-if-changed={ICON}");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let (rc, obj) = (out.join("icon.rc"), out.join("icon.o"));
    let ico = std::env::current_dir().unwrap().join(ICON).to_string_lossy().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{ico}\"\n")).unwrap();
    // windres runs GCC's preprocessor, which must load the DLLs beside windres. In a git hook
    // Git's own folder is first on the PATH, and its libwinpthread stops the preprocessor.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let own = dirs.iter().find(|d| d.join("windres.exe").is_file()).cloned();
    let path = std::env::join_paths(own.into_iter().chain(dirs)).unwrap();
    run(Command::new("windres").env("PATH", path).args(["-O", "coff", "-i"]).arg(&rc).arg("-o").arg(&obj));
    println!("cargo:rustc-link-arg-bins={}", obj.display());
}

/// Sets `BANKSTANDER_GIT` to the short commit the app is built from ("unknown" without
/// git or a repository), for the build label in Settings, with "-dirty" when the
/// files it watches (below) differ from that commit (uncommitted or untracked changes).
/// The status check takes no optional locks, so it never blocks a git command running
/// beside the build. Runs on the host for every target, Android included. Reruns when HEAD
/// moves: `HEAD` itself (a branch switch) and the branch's ref (a commit), loose or
/// packed; in a worktree these live in its own and the shared git dir, which
/// `git rev-parse --git-path` resolves. Also reruns when the editor's sources change,
/// so the dirty mark follows edits made after a clean build.
fn git_commit() {
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git").args(args).output().ok()?;
        let s = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        (out.status.success() && !s.is_empty()).then_some(s)
    };
    // The workspace (the repo root), relative to this crate: build scripts run in the crate's folder.
    const WORKSPACE: &str = "../..";
    // What the app is built from: a change to any of these reruns this script and marks
    // the build dirty (target/ and the like are not among them).
    let sources: Vec<String> =
        ["crates", "Cargo.toml", "Cargo.lock", "THIRD-PARTY-NOTICES.txt"].iter().map(|p| format!("{WORKSPACE}/{p}")).collect();
    let commit = match git(&["rev-parse", "--short", "HEAD"]) {
        Some(sha) => {
            // Empty output (a clean tree) and a failed git both leave the label clean.
            let mut status = vec!["--no-optional-locks", "status", "--porcelain", "--untracked-files=normal", "--"];
            status.extend(sources.iter().map(String::as_str));
            let dirty = git(&status).is_some();
            if dirty {
                format!("{sha}-dirty")
            } else {
                sha
            }
        }
        None => "unknown".into(),
    };
    println!("cargo:rustc-env=BANKSTANDER_GIT={commit}");
    for p in &sources {
        println!("cargo:rerun-if-changed={p}");
    }
    let mut watch = vec!["HEAD".to_owned(), "packed-refs".to_owned()];
    watch.extend(git(&["symbolic-ref", "-q", "HEAD"]));
    for name in watch {
        if let Some(p) = git(&["rev-parse", "--path-format=absolute", "--git-path", &name]) {
            // A path that doesn't exist would make cargo rerun this script every build.
            if Path::new(&p).exists() {
                println!("cargo:rerun-if-changed={p}");
            }
        }
    }
}

/// The names of the entries of `dir`.
fn dir_names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect()
}

fn collect_classes(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_classes(&p, out);
        } else if p.extension().is_some_and(|x| x == "class") {
            out.push(p);
        }
    }
}

fn run(cmd: &mut Command) {
    let status = cmd.status().unwrap_or_else(|e| panic!("running {cmd:?}: {e}"));
    assert!(status.success(), "{cmd:?} failed: {status}");
}
