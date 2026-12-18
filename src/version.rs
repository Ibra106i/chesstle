//! F50 release identity: cargo version plus the build-time stamp.

/// The stamped version, for example `0.1.0+bb645a9`.
pub const STAMP: &str = env!("CHESSTLE_VERSION_STAMP");

/// The user-facing identity line.
pub fn display() -> String {
    format!("Chesstle {STAMP}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_stamp_starts_with_the_cargo_version() {
        let version = env!("CARGO_PKG_VERSION");
        assert!(
            STAMP.starts_with(version),
            "stamp {STAMP} version {version}"
        );
        assert!(display().starts_with("Chesstle "));
    }
}
