//! Optional account sign-in (Clerk OIDC) and Lichess OAuth.
//!
//! Both flows use Authorization Code + PKCE S256 in the system browser with a
//! loopback listener bound to `127.0.0.1` only. No client secret is ever
//! shipped, no token or email is ever logged, and local game data never leaves
//! this computer as part of sign-in.

pub mod flow;
pub mod jwt;
pub mod loopback;
pub mod pkce;
pub mod store;

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const LOOPBACK_PORTS: [u16; 3] = [47821, 47822, 47823];
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(180);
pub const USER_AGENT: &str = concat!(
    "Chesstle/",
    env!("CARGO_PKG_VERSION"),
    " (local desktop app; +https://github.com/chess-trainer)"
);
pub const CLERK_SCOPES: &str = "openid profile email offline_access";
pub const LICHESS_CLIENT_ID: &str = "chesstle-desktop";

/// A sign-in failure with a clear, non-sensitive message for the interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthError {
    Cancelled,
    TimedOut,
    Network,
    InvalidToken,
    Config,
    Ports,
    Browser,
    Storage,
    Denied,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Cancelled => "Sign-in was cancelled.",
            Self::TimedOut => "Sign-in timed out. Please try again.",
            Self::Network => {
                "Cannot reach the sign-in service. Check your internet connection and try again."
            }
            Self::InvalidToken => "Sign-in could not be verified. Please try again.",
            Self::Config => "Account sign-in is not configured in this build.",
            Self::Ports => {
                "Could not start the local sign-in listener. Close anything using ports 47821–47823 and try again."
            }
            Self::Browser => "Could not open your browser.",
            Self::Storage => "Could not store the sign-in securely on this computer.",
            Self::Denied => "Sign-in was declined.",
        })
    }
}

impl std::error::Error for AuthError {}

impl From<AuthError> for String {
    fn from(value: AuthError) -> Self {
        value.to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Clerk,
    Lichess,
}

/// Result of a completed browser sign-in, before it is linked or stored.
#[derive(Clone, Debug)]
pub struct AuthOutcome {
    pub provider: Provider,
    /// Clerk `sub`, or the Lichess username.
    pub subject: String,
    pub email: Option<String>,
    pub display_name: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub id_token: Option<String>,
    pub expires_at: i64,
}

impl AuthOutcome {
    pub fn to_stored(&self) -> StoredTokens {
        StoredTokens {
            provider: self.provider,
            subject: self.subject.clone(),
            email: self.email.clone(),
            display_name: self.display_name.clone(),
            access_token: self.access_token.clone(),
            refresh_token: self.refresh_token.clone(),
            id_token: self.id_token.clone(),
            expires_at: self.expires_at,
        }
    }
}

/// Tokens kept only in the OS credential store (or the owner-only fallback
/// file), never in the SQLite database or a log line.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StoredTokens {
    pub provider: Provider,
    pub subject: String,
    #[serde(default)]
    pub email: Option<String>,
    pub display_name: String,
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
    pub expires_at: i64,
}

impl StoredTokens {
    pub fn expires_soon(&self, now: i64) -> bool {
        self.expires_at <= now + 300
    }
}

/// Compile-time/env Clerk frontend configuration. Neither value is a secret;
/// the client id is a public OAuth client identifier.
#[derive(Clone, Debug)]
pub struct ClerkConfig {
    pub frontend_api: String,
    pub client_id: String,
}

fn env_or_build(runtime: &str, build: Option<&'static str>) -> Option<String> {
    std::env::var(runtime)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            build
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
}

impl ClerkConfig {
    pub fn from_env() -> Option<Self> {
        let api = env_or_build("CLERK_FRONTEND_API", option_env!("CLERK_FRONTEND_API"))?;
        let client = env_or_build(
            "CLERK_OAUTH_CLIENT_ID",
            option_env!("CLERK_OAUTH_CLIENT_ID"),
        )?;
        // Reject plaintext transport: Clerk is HTTPS-only.
        if api.to_ascii_lowercase().starts_with("http://") {
            return None;
        }
        // A publishable/client id is not a secret key; refuse an obvious
        // secret-key value so it can never be used as a client id here.
        if client.starts_with("sk_") {
            return None;
        }
        Some(Self {
            frontend_api: api,
            client_id: client,
        })
    }

    pub fn base_url(&self) -> String {
        let trimmed = self.frontend_api.trim().trim_end_matches('/');
        if trimmed.to_ascii_lowercase().starts_with("https://") {
            trimmed.to_string()
        } else {
            format!("https://{trimmed}")
        }
    }

    /// Hosted Clerk Account Portal page used for "Manage or delete account".
    pub fn account_portal_url(&self) -> String {
        if let Some(url) = env_or_build("CLERK_ACCOUNT_URL", option_env!("CLERK_ACCOUNT_URL")) {
            return url;
        }
        let host = self.base_url().trim_start_matches("https://").to_string();
        if let Some(slug) = host.strip_suffix(".clerk.accounts.dev") {
            format!("https://{slug}.accounts.dev/user")
        } else if let Some(rest) = host.strip_prefix("clerk.") {
            format!("https://accounts.{rest}/user")
        } else {
            format!("{}/user", self.base_url())
        }
    }
}

pub fn clerk_configured() -> bool {
    ClerkConfig::from_env().is_some()
}

/// Result of checking/refreshing the Clerk session in the background.
pub enum RefreshOutcome {
    Unchanged,
    Refreshed(StoredTokens),
    Failed,
}

/// Running flow state owned by the app.
#[derive(Default)]
pub struct AuthState {
    pub job: Option<flow::AuthJob>,
    pub error: Option<String>,
    pub waiting: bool,
    /// Label of the flow currently waiting on the browser.
    pub waiting_label: Option<String>,
    /// From Settings: link the current profile or create a new local one.
    pub create_new_on_sign_in: bool,
    /// A refresh attempt already failed for the active profile; prompt again.
    pub expired_prompt: bool,
    /// A completed sign-in waiting for the keep-or-create choice.
    pub pending: Option<AuthOutcome>,
    /// Where the pending outcome came from (welcome or settings).
    pub pending_from_welcome: bool,
    /// The one-time fallback credentials notice has been shown.
    pub fallback_noticed: bool,
    /// Remembered so refresh failures can prompt without spamming.
    pub refresh_in_flight: bool,
    /// In-flight Clerk token refresh.
    pub refresh_job: Option<crate::jobs::Job<RefreshOutcome>>,
    /// Profile id whose Clerk session was refreshed.
    pub refresh_profile: i64,
    /// Throttles credential-store reads for refresh checks.
    pub last_refresh_check: Option<std::time::Instant>,
}

/// Start the OS browser for an authorization URL. No shell interpolation is
/// used; the URL is passed as a single argument.
pub fn open_browser(url: &str) -> Result<(), AuthError> {
    use std::process::Command;
    #[cfg(target_os = "linux")]
    let mut cmd = Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url);
    cmd.spawn().map(|_| ()).map_err(|_| AuthError::Browser)
}
