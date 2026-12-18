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

fn main() {
    println!("cargo:rerun-if-env-changed=CHESSTLE_VERSION_STAMP");
    println!("cargo:rerun-if-changed=.git/HEAD");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let stamp = match std::env::var("CHESSTLE_VERSION_STAMP") {
        Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
        _ => match git_short_sha() {
            Some(sha) => format!("{version}+{sha}"),
            None => version,
        },
    };
    println!("cargo:rustc-env=CHESSTLE_VERSION_STAMP={stamp}");
}
