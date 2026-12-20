//! Credential storage: OS keyring first, owner-only fallback file second.
//!
//! Tokens are never stored in the SQLite database and never logged.

use std::path::PathBuf;

use super::{AuthError, Provider};

const SERVICE: &str = "Chesstle";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    Keyring,
    FallbackFile,
}

pub fn clerk_key(profile_uuid: &str) -> String {
    format!("clerk:{profile_uuid}")
}

pub fn lichess_key(profile_uuid: &str) -> String {
    format!("lichess:{profile_uuid}")
}

pub fn key_for(provider: Provider, profile_uuid: &str) -> String {
    match provider {
        Provider::Clerk => clerk_key(profile_uuid),
        Provider::Lichess => lichess_key(profile_uuid),
    }
}

fn fallback_dir() -> PathBuf {
    crate::app::data_dir().join("credentials")
}

fn fallback_path(account_key: &str) -> PathBuf {
    let safe: String = account_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    fallback_dir().join(format!("{safe}.json"))
}

/// Save a secret. Returns whether the system keyring or the fallback file was
/// used, so the caller can show the one-time fallback notice.
pub fn save_secret(account_key: &str, value: &str) -> Result<StorageKind, AuthError> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, account_key)
        && entry.set_password(value).is_ok()
    {
        // Remove any stale fallback copy that might hold an older token.
        let _ = std::fs::remove_file(fallback_path(account_key));
        return Ok(StorageKind::Keyring);
    }
    let path = fallback_path(account_key);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|_| AuthError::Storage)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
        }
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, value).map_err(|_| AuthError::Storage)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))
            .map_err(|_| AuthError::Storage)?;
    }
    std::fs::rename(&tmp, &path).map_err(|_| AuthError::Storage)?;
    Ok(StorageKind::FallbackFile)
}

pub fn load_secret(account_key: &str) -> Result<Option<String>, AuthError> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, account_key)
        && let Ok(password) = entry.get_password()
        && !password.is_empty()
    {
        return Ok(Some(password));
    }
    match std::fs::read_to_string(fallback_path(account_key)) {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(AuthError::Storage),
    }
}

pub fn delete_secret(account_key: &str) -> Result<(), AuthError> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, account_key) {
        // Deleting a missing entry is not an error for sign-out.
        let _ = entry.delete_credential();
    }
    match std::fs::remove_file(fallback_path(account_key)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(AuthError::Storage),
    }
}

pub fn load_tokens(
    provider: Provider,
    profile_uuid: &str,
) -> Result<Option<super::StoredTokens>, AuthError> {
    let Some(raw) = load_secret(&key_for(provider, profile_uuid))? else {
        return Ok(None);
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|_| AuthError::Storage)
}

pub fn save_tokens(
    profile_uuid: &str,
    tokens: &super::StoredTokens,
) -> Result<StorageKind, AuthError> {
    let raw = serde_json::to_string(tokens).map_err(|_| AuthError::Storage)?;
    save_secret(&key_for(tokens.provider, profile_uuid), &raw)
}

pub fn delete_tokens(provider: Provider, profile_uuid: &str) -> Result<(), AuthError> {
    delete_secret(&key_for(provider, profile_uuid))
}
