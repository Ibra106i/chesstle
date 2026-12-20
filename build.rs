//! Build-time version stamp for Chesstle.
//!
//! The stamp is `<cargo version>+<git short sha>` when built from a git
//! checkout, or just the cargo version when no git metadata is available.
//! Release builds and packagers can pin it with `CHESSTLE_VERSION_STAMP` so
//! the binary, the VERSION file and the artefacts all agree.

use std::process::Command;

fn git_short_sha() -> Option<String> {
    let out = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if sha.is_empty() { None } else { Some(sha) }
}

/// Watch the branch ref as well as `.git/HEAD`: on a normal checkout HEAD only
/// contains `ref: refs/heads/<branch>`, so a new commit does not change HEAD's
/// bytes and Cargo would keep the previous stamp.
fn watch_git_head() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    if let Ok(head) = std::fs::read_to_string(".git/HEAD")
        && let Some(reference) = head.trim().strip_prefix("ref: ")
    {
        println!("cargo:rerun-if-changed=.git/{reference}");
    }
}

fn main() {
    println!("cargo:rerun-if-env-changed=CHESSTLE_VERSION_STAMP");
    watch_git_head();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let stamp = match std::env::var("CHESSTLE_VERSION_STAMP") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => match git_short_sha() {
            Some(sha) => format!("{version}+{sha}"),
            None => version.clone(),
        },
    };
    println!("cargo:rustc-env=CHESSTLE_VERSION_STAMP={stamp}");
    embed_windows_resources(&version);
}

/// Attach the app icon and version information to the Windows executable.
#[cfg(windows)]
fn embed_windows_resources(version: &str) {
    println!("cargo:rerun-if-changed=assets/icons/brand.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icons/brand.ico");
    res.set("ProductName", "Chesstle");
    res.set("FileDescription", "Chesstle chess trainer");
    res.set("CompanyName", "Chesstle");
    res.set("LegalCopyright", "Chesstle contributors");
    res.set("ProductVersion", &format!("{version} Beta"));
    res.set("FileVersion", version);
    if let Err(e) = res.compile() {
        println!("cargo:warning=failed to embed Windows resources: {e}");
    }
}

#[cfg(not(windows))]
fn embed_windows_resources(_version: &str) {}
