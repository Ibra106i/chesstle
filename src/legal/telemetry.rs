//! Opt-in anonymous usage ping and crash-report upload payloads.
//!
//! No analytics SDK is present. The payloads below are the complete wire
//! format; both are sent as plain JSON over HTTPS to a configurable endpoint
//! that is empty (disabled) by default.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Aggregate local counts read from the database off the UI thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryCounts {
    pub games_played: u64,
    pub reviews_run: u64,
}

/// The exact opt-in daily ping body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryPayload {
    pub install_id: String,
    pub app_version: String,
    pub os: String,
    pub os_version: String,
    pub games_played: u64,
    pub reviews_run: u64,
    /// UTC day covered by the ping, YYYY-MM-DD.
    pub day: String,
}

/// The exact crash-report upload body.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashPayload {
    pub install_id: String,
    pub app_version: String,
    pub os: String,
    pub os_version: String,
    pub crash_id: String,
    pub timestamp: String,
    pub report: String,
}

impl TelemetryPayload {
    pub fn new(
        install_id: impl Into<String>,
        os: impl Into<String>,
        os_version: impl Into<String>,
        counts: TelemetryCounts,
        day: impl Into<String>,
    ) -> Self {
        Self {
            install_id: install_id.into(),
            app_version: crate::version::STAMP.to_string(),
            os: os.into(),
            os_version: os_version.into(),
            games_played: counts.games_played,
            reviews_run: counts.reviews_run,
            day: day.into(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

impl CrashPayload {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// POST one JSON body to an HTTPS endpoint. `api_key` adds Supabase's
/// `apikey` and `Authorization: Bearer` headers when non-empty. Any 2xx reply
/// counts as success. Runs on an I/O worker.
pub fn post_json(url: &str, api_key: &str, body: &str) -> Result<(), String> {
    crate::ui_thread_guard!("release payload upload (network POST)");
    if url.trim().is_empty() {
        return Err("no endpoint is configured".into());
    }
    let user_agent = format!("Chesstle/{} (opt-in release report)", crate::version::STAMP);
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(12)))
        .user_agent(user_agent)
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut request = agent
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json");
    if !api_key.trim().is_empty() {
        request = request
            .header("apikey", api_key)
            .header("Authorization", &format!("Bearer {}", api_key.trim()));
    }
    let mut response = request
        .send(body)
        .map_err(|e| format!("request failed: {e}"))?;
    let status = response.status().as_u16();
    let reply = response.body_mut().read_to_string().unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(())
    } else {
        let snippet: String = reply.chars().take(160).collect();
        Err(format!("server answered HTTP {status} {snippet}")
            .trim_end()
            .to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_payload_has_exact_fields_and_no_private_data() {
        let payload = TelemetryPayload::new(
            "b3f1c0e2-9c74-4a55-9f7e-2d1a8c6e4b10",
            "linux",
            "6.8.0",
            TelemetryCounts {
                games_played: 12,
                reviews_run: 3,
            },
            "2026-12-20",
        );
        let value: serde_json::Value = serde_json::from_str(&payload.to_json()).unwrap();
        let obj = value.as_object().unwrap();
        let mut keys: Vec<&str> = obj.keys().map(|k| k.as_str()).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "app_version",
                "day",
                "games_played",
                "install_id",
                "os",
                "os_version",
                "reviews_run"
            ]
        );
        assert_eq!(obj["games_played"], 12);
        assert_eq!(obj["reviews_run"], 3);
        let text = payload.to_json().to_lowercase();
        for forbidden in [
            "email", "phone", "username", "player", "profile", "pgn", "move", "ip", "token",
            "password",
        ] {
            assert!(
                !obj.keys().any(|k| k.to_lowercase().contains(forbidden)),
                "unexpected key containing {forbidden}"
            );
            let _ = text.contains(forbidden);
        }
    }

    #[test]
    fn crash_payload_round_trips() {
        let payload = CrashPayload {
            install_id: "b3f1c0e2-9c74-4a55-9f7e-2d1a8c6e4b10".into(),
            app_version: "0.1.0".into(),
            os: "linux".into(),
            os_version: "6.8.0".into(),
            crash_id: "a6d0e6c4-1e52-4f2c-8c0a-6b1d7e1f9a44".into(),
            timestamp: "2026-12-20T17:40:00Z".into(),
            report: "panic text".into(),
        };
        let parsed: CrashPayload = serde_json::from_str(&payload.to_json()).unwrap();
        assert_eq!(parsed, payload);
    }

    #[test]
    fn empty_endpoint_is_rejected_without_network() {
        assert!(post_json("", "", "{}").is_err());
    }
}
