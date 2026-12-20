//! Browser authorization flows for Clerk (OIDC) and Lichess, token refresh and
//! revocation. All network calls are HTTPS-only with certificate validation.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use super::pkce::{self, encode_component};
use super::{
    AuthError, AuthOutcome, CLERK_SCOPES, ClerkConfig, LICHESS_CLIENT_ID, Provider, StoredTokens,
    USER_AGENT, loopback,
};

const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(HTTP_TIMEOUT))
        .user_agent(USER_AGENT)
        .build();
    ureq::Agent::new_with_config(config)
}

fn map_transport(err: ureq::Error) -> AuthError {
    match err {
        ureq::Error::StatusCode(_) => AuthError::Network,
        ureq::Error::Timeout(_) => AuthError::TimedOut,
        _ => AuthError::Network,
    }
}

fn check(status: u16, body: &str) -> Result<(), AuthError> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    // Never include response bodies or tokens in errors.
    let _ = body;
    Err(AuthError::Network)
}

#[derive(Clone, Debug, Deserialize)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
}

fn require_https(url: &str) -> Result<(), AuthError> {
    if url.trim().to_ascii_lowercase().starts_with("https://") {
        Ok(())
    } else {
        Err(AuthError::Config)
    }
}

impl Discovery {
    fn validate(&self) -> Result<(), AuthError> {
        require_https(&self.issuer)?;
        require_https(&self.authorization_endpoint)?;
        require_https(&self.token_endpoint)?;
        require_https(&self.jwks_uri)?;
        if let Some(url) = &self.userinfo_endpoint {
            require_https(url)?;
        }
        if let Some(url) = &self.revocation_endpoint {
            require_https(url)?;
        }
        Ok(())
    }
}

pub fn fetch_discovery(config: &ClerkConfig) -> Result<Discovery, AuthError> {
    let url = format!("{}/.well-known/openid-configuration", config.base_url());
    let mut res = agent().get(&url).call().map_err(map_transport)?;
    let status = res.status().as_u16();
    let body = res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    check(status, &body)?;
    let discovery: Discovery = serde_json::from_str(&body).map_err(|_| AuthError::InvalidToken)?;
    discovery.validate()?;
    Ok(discovery)
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct UserInfo {
    #[serde(default)]
    sub: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    preferred_username: Option<String>,
}

fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

fn authorize_url(
    endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    scope: Option<&str>,
    state: &str,
    nonce: Option<&str>,
    challenge: &str,
) -> String {
    let mut url = format!(
        "{endpoint}?response_type=code&client_id={}&redirect_uri={}&state={}&code_challenge={}&code_challenge_method=S256",
        encode_component(client_id),
        encode_component(redirect_uri),
        encode_component(state),
        encode_component(challenge),
    );
    if let Some(scope) = scope {
        url.push_str("&scope=");
        url.push_str(&encode_component(scope));
    }
    if let Some(nonce) = nonce {
        url.push_str("&nonce=");
        url.push_str(&encode_component(nonce));
    }
    url
}

/// Run the complete Clerk sign-in: discovery, PKCE authorization in the system
/// browser on a loopback listener, code exchange, ID token verification and
/// userinfo lookup.
pub fn run_clerk(config: &ClerkConfig, cancel: &Arc<AtomicBool>) -> Result<AuthOutcome, AuthError> {
    let discovery = fetch_discovery(config)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(AuthError::Cancelled);
    }
    let (verifier, challenge) = pkce::pkce_pair()?;
    let state = pkce::random_token(32)?;
    let nonce = pkce::random_token(32)?;
    let (listener, port) = loopback::bind_loopback()?;
    let redirect = redirect_uri(port);
    let url = authorize_url(
        &discovery.authorization_endpoint,
        &config.client_id,
        &redirect,
        Some(CLERK_SCOPES),
        &state,
        Some(&nonce),
        &challenge,
    );
    super::open_browser(&url)?;
    let code = loopback::wait_for_callback(&listener, &state, cancel);
    // Close the listener immediately after the single callback.
    drop(listener);
    let code = code?;

    let http = agent();
    let mut res = http
        .post(&discovery.token_endpoint)
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("client_id", config.client_id.as_str()),
            ("code_verifier", verifier.as_str()),
        ])
        .map_err(map_transport)?;
    let status = res.status().as_u16();
    let body = res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    if !(200..300).contains(&status) {
        let _ = body;
        return Err(if status == 400 || status == 401 {
            AuthError::InvalidToken
        } else {
            AuthError::Network
        });
    }
    let tokens: TokenResponse = serde_json::from_str(&body).map_err(|_| AuthError::InvalidToken)?;
    let id_token = tokens.id_token.ok_or(AuthError::InvalidToken)?;

    let mut jwks_res = http
        .get(&discovery.jwks_uri)
        .call()
        .map_err(map_transport)?;
    let jwks_status = jwks_res.status().as_u16();
    let jwks_body = jwks_res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    check(jwks_status, &jwks_body)?;
    let jwks: serde_json::Value =
        serde_json::from_str(&jwks_body).map_err(|_| AuthError::InvalidToken)?;
    let claims = super::jwt::verify_id_token(
        &id_token,
        &jwks,
        &discovery.issuer,
        &config.client_id,
        &nonce,
        now_epoch(),
    )?;

    // Userinfo enriches the profile display name/email; failure is non-fatal.
    let mut info = UserInfo::default();
    if let Some(endpoint) = &discovery.userinfo_endpoint {
        let auth = format!("Bearer {}", tokens.access_token);
        if let Ok(mut res) = http.get(endpoint).header("Authorization", &auth).call() {
            let status = res.status().as_u16();
            if (200..300).contains(&status)
                && let Ok(text) = res.body_mut().read_to_string()
                && let Ok(parsed) = serde_json::from_str::<UserInfo>(&text)
                && parsed.sub.as_deref().is_none_or(|sub| sub == claims.sub)
            {
                info = parsed;
            }
        }
    }

    let email = claims.email.clone().or(info.email.clone());
    let display_name = claims
        .name
        .clone()
        .or(info.name.clone())
        .or_else(|| claims.preferred_username.clone())
        .or_else(|| info.preferred_username.clone())
        .or_else(|| {
            email
                .as_deref()
                .map(|e| e.split('@').next().unwrap_or("Player").to_string())
        })
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| "Player".to_string());

    Ok(AuthOutcome {
        provider: Provider::Clerk,
        subject: claims.sub,
        email,
        display_name,
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        id_token: Some(id_token),
        expires_at: now_epoch() + tokens.expires_in.unwrap_or(3600),
    })
}

#[derive(Debug, Deserialize)]
struct LichessTokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct LichessAccount {
    username: String,
}

fn lichess_account(http: &ureq::Agent, access_token: &str) -> Result<LichessAccount, AuthError> {
    let auth = format!("Bearer {access_token}");
    let mut res = http
        .get("https://lichess.org/api/account")
        .header("Authorization", &auth)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(map_transport)?;
    let status = res.status().as_u16();
    let body = res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    if !(200..300).contains(&status) {
        return Err(AuthError::InvalidToken);
    }
    serde_json::from_str(&body).map_err(|_| AuthError::InvalidToken)
}

/// Run the Lichess OAuth PKCE flow. The account endpoint needs no scope.
pub fn run_lichess(cancel: &Arc<AtomicBool>) -> Result<AuthOutcome, AuthError> {
    let (verifier, challenge) = pkce::pkce_pair()?;
    let state = pkce::random_token(32)?;
    let (listener, port) = loopback::bind_loopback()?;
    let redirect = redirect_uri(port);
    let url = authorize_url(
        "https://lichess.org/oauth",
        LICHESS_CLIENT_ID,
        &redirect,
        None,
        &state,
        None,
        &challenge,
    );
    super::open_browser(&url)?;
    let code = loopback::wait_for_callback(&listener, &state, cancel);
    drop(listener);
    let code = code?;

    let http = agent();
    let mut res = http
        .post("https://lichess.org/api/token")
        .header("User-Agent", USER_AGENT)
        .send_form([
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("client_id", LICHESS_CLIENT_ID),
            ("code_verifier", verifier.as_str()),
        ])
        .map_err(map_transport)?;
    let status = res.status().as_u16();
    let body = res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    if !(200..300).contains(&status) {
        let _ = body;
        return Err(if status == 400 || status == 401 {
            AuthError::InvalidToken
        } else {
            AuthError::Network
        });
    }
    let tokens: LichessTokenResponse =
        serde_json::from_str(&body).map_err(|_| AuthError::InvalidToken)?;
    let account = lichess_account(&http, &tokens.access_token)?;
    let username = account.username.trim().to_string();
    if username.is_empty() {
        return Err(AuthError::InvalidToken);
    }
    Ok(AuthOutcome {
        provider: Provider::Lichess,
        subject: username.clone(),
        email: None,
        display_name: username,
        access_token: tokens.access_token,
        refresh_token: None,
        id_token: None,
        // Lichess tokens last about one year and have no refresh token.
        expires_at: now_epoch() + tokens.expires_in.unwrap_or(365 * 24 * 3600),
    })
}

/// Refresh a Clerk access token using the stored refresh token.
pub fn refresh_clerk(
    config: &ClerkConfig,
    stored: &StoredTokens,
) -> Result<StoredTokens, AuthError> {
    let refresh_token = stored
        .refresh_token
        .as_deref()
        .ok_or(AuthError::InvalidToken)?;
    let discovery = fetch_discovery(config)?;
    let http = agent();
    let mut res = http
        .post(&discovery.token_endpoint)
        .send_form([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", config.client_id.as_str()),
        ])
        .map_err(map_transport)?;
    let status = res.status().as_u16();
    let body = res
        .body_mut()
        .read_to_string()
        .map_err(|_| AuthError::Network)?;
    if !(200..300).contains(&status) {
        let _ = body;
        return Err(if status == 400 || status == 401 {
            AuthError::InvalidToken
        } else {
            AuthError::Network
        });
    }
    let tokens: TokenResponse = serde_json::from_str(&body).map_err(|_| AuthError::InvalidToken)?;
    let mut next = stored.clone();
    next.access_token = tokens.access_token;
    if let Some(refresh) = tokens.refresh_token {
        next.refresh_token = Some(refresh);
    }
    if let Some(id_token) = tokens.id_token {
        next.id_token = Some(id_token);
    }
    next.expires_at = now_epoch() + tokens.expires_in.unwrap_or(3600);
    Ok(next)
}

/// Best-effort token revocation at the provider's revocation endpoint. The
/// local credential is deleted regardless of the outcome.
pub fn revoke_clerk_token(config: &ClerkConfig, token: &str, refresh: bool) {
    let Ok(discovery) = fetch_discovery(config) else {
        return;
    };
    let Some(endpoint) = discovery.revocation_endpoint.as_deref() else {
        return;
    };
    let hint = if refresh {
        "refresh_token"
    } else {
        "access_token"
    };
    let _ = agent().post(endpoint).send_form([
        ("token", token),
        ("token_type_hint", hint),
        ("client_id", config.client_id.as_str()),
    ]);
}

/// Revoke a Lichess token. Uses `DELETE /api/token` with the bearer token and
/// the required User-Agent.
pub fn revoke_lichess_token(access_token: &str) -> Result<(), AuthError> {
    let auth = format!("Bearer {access_token}");
    let mut res = agent()
        .delete("https://lichess.org/api/token")
        .header("Authorization", &auth)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(map_transport)?;
    let status = res.status().as_u16();
    let _ = res.body_mut().read_to_string();
    if (200..300).contains(&status) || status == 404 {
        Ok(())
    } else {
        Err(AuthError::Network)
    }
}

/// Sign-in waiting state owned by the interface.
pub struct AuthJob {
    pub kind: AuthJobKind,
    pub cancel: Arc<AtomicBool>,
    pub job: crate::jobs::Job<Result<AuthOutcome, AuthError>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthJobKind {
    Clerk,
    Lichess,
}

impl AuthJob {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn poll(&mut self) -> Option<Result<AuthOutcome, AuthError>> {
        self.job.poll()
    }
}

pub fn start_clerk(config: ClerkConfig, ctx: egui::Context) -> AuthJob {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = Arc::clone(&cancel);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("ct-auth-clerk".into())
        .spawn(move || {
            let result = run_clerk(&config, &cancel_thread);
            let _ = tx.send(result);
            ctx.request_repaint();
        })
        .ok();
    AuthJob {
        kind: AuthJobKind::Clerk,
        cancel,
        job: crate::jobs::Job::pending(rx),
    }
}

pub fn start_lichess(ctx: egui::Context) -> AuthJob {
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = Arc::clone(&cancel);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("ct-auth-lichess".into())
        .spawn(move || {
            let result = run_lichess(&cancel_thread);
            let _ = tx.send(result);
            ctx.request_repaint();
        })
        .ok();
    AuthJob {
        kind: AuthJobKind::Lichess,
        cancel,
        job: crate::jobs::Job::pending(rx),
    }
}
