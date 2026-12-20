//! App update check against GitHub Releases.
//!
//! Only the latest release metadata is fetched (tag name and page link).
//! Nothing is downloaded or installed automatically; a newer version shows a
//! small banner whose Download button opens the release page in the system
//! browser.

use std::time::Duration;

use serde::Deserialize;

/// Metadata for one release, reduced to what the app check needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRelease {
    /// Raw tag, for example `v0.2.0`.
    pub tag: String,
    /// Page opened by the download link.
    pub html_url: String,
}

impl AppRelease {
    /// Display form without a leading `v`.
    pub fn version(&self) -> String {
        strip_tag_prefix(&self.tag).to_string()
    }
}

fn strip_tag_prefix(tag: &str) -> &str {
    tag.trim()
        .strip_prefix('v')
        .or_else(|| tag.trim().strip_prefix('V'))
        .unwrap_or_else(|| tag.trim())
}

/// Parse the GitHub `releases/latest` JSON. `html_url` is optional in the
/// parser but the banner only offers a link when it is present.
pub fn parse_latest_release(json: &str) -> Result<AppRelease, String> {
    #[derive(Deserialize)]
    struct Raw {
        tag_name: String,
        #[serde(default)]
        html_url: Option<String>,
    }
    let raw: Raw =
        serde_json::from_str(json).map_err(|e| format!("Could not parse the release feed: {e}"))?;
    let tag = raw.tag_name.trim().to_string();
    if tag.is_empty() {
        return Err("The latest release has no tag name.".into());
    }
    Ok(AppRelease {
        tag,
        html_url: raw.html_url.unwrap_or_default().trim().to_string(),
    })
}

/// Numeric semver-style comparison. Leading `v`, build metadata after `+` and
/// non-numeric suffixes are ignored, so `v0.2.0` is newer than `0.1.0+abc`.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let latest = version_parts(latest);
    let current = version_parts(current);
    if latest.is_empty() || current.is_empty() {
        return false;
    }
    let len = latest.len().max(current.len());
    for i in 0..len {
        let a = latest.get(i).copied().unwrap_or(0);
        let b = current.get(i).copied().unwrap_or(0);
        if a != b {
            return a > b;
        }
    }
    false
}

fn version_parts(text: &str) -> Vec<u64> {
    let base = text.trim();
    let base = strip_tag_prefix(base);
    let base = base.split('+').next().unwrap_or(base);
    base.split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u64>().ok())
        .collect()
}

/// Fetch the latest release JSON. Runs on an I/O worker, never on the UI
/// thread.
pub fn fetch_latest_release(url: &str) -> Result<AppRelease, String> {
    crate::ui_thread_guard!("app update check (network GET)");
    let user_agent = format!(
        "Chesstle/{} (local desktop app; update check)",
        crate::version::STAMP
    );
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent(user_agent)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| format!("Could not reach the release feed: {e}"))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Could not read the release feed: {e}"))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "The release feed answered HTTP {status} instead of 200."
        ));
    }
    parse_latest_release(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_latest_release() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "name": "Chesstle 0.2.0",
            "html_url": "https://github.com/example/chesstle/releases/tag/v0.2.0"
        }"#;
        let release = parse_latest_release(json).unwrap();
        assert_eq!(release.tag, "v0.2.0");
        assert_eq!(release.version(), "0.2.0");
        assert_eq!(
            release.html_url,
            "https://github.com/example/chesstle/releases/tag/v0.2.0"
        );
    }

    #[test]
    fn missing_tag_is_an_error() {
        assert!(parse_latest_release(r#"{"html_url":"x"}"#).is_err());
        assert!(parse_latest_release(r#"{"tag_name":"  "}"#).is_err());
    }

    #[test]
    fn compares_versions_numerically() {
        assert!(is_newer("v0.2.0", "0.1.0+abc1234"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(!is_newer("v0.1.0", "0.1.0+abc1234"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("garbage", "0.1.0"));
    }
}
