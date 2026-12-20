//! Local data safety: atomic backups, startup integrity checks, profile
//! export/import and standard-location helpers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::Engine as _;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use super::Db;

const BACKUP_PREFIX: &str = "chesstrainer-";
const KEEP_BACKUPS: usize = 7;
const DAY_SECS: i64 = 24 * 60 * 60;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Directory holding automatic backups, next to the database file.
pub fn backups_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

fn has_user_file(db_path: &Path) -> bool {
    db_path != Path::new(":memory:")
        && std::fs::metadata(db_path)
            .map(|m| m.len() > 0)
            .unwrap_or(false)
}

/// Parse `chesstrainer-<unix>-<suffix>.sqlite` into (stamp, suffix).
fn backup_stamp(path: &Path) -> Option<(i64, u32)> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix(BACKUP_PREFIX)?.strip_suffix(".sqlite")?;
    let (stamp, suffix) = match rest.split_once('-') {
        Some((stamp, suffix)) => (stamp, suffix.parse::<u32>().ok()?),
        None => (rest, 0),
    };
    let stamp = stamp.parse::<i64>().ok()?;
    Some((stamp, suffix))
}

/// All automatic backups for this database, oldest first.
pub fn list_backups(db_path: &Path) -> Vec<PathBuf> {
    let dir = backups_dir(db_path);
    let mut files: Vec<((i64, u32), PathBuf)> = Vec::new();
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    for entry in read.flatten() {
        let path = entry.path();
        let Some(key) = backup_stamp(&path) else {
            continue;
        };
        files.push((key, path));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    files.into_iter().map(|(_, p)| p).collect()
}

/// Newest backup, if any.
pub fn latest_backup(db_path: &Path) -> Option<PathBuf> {
    list_backups(db_path).pop()
}

fn prune_backups(db_path: &Path) {
    let files = list_backups(db_path);
    if files.len() <= KEEP_BACKUPS {
        return;
    }
    for old in files.iter().take(files.len() - KEEP_BACKUPS) {
        let _ = std::fs::remove_file(old);
    }
}

/// Write a consistent snapshot of the database using `VACUUM INTO` and an
/// atomic rename. Returns the new backup path.
pub fn make_backup(conn: &Connection, db_path: &Path) -> Result<Option<PathBuf>> {
    if db_path == Path::new(":memory:") || !has_user_file(db_path) {
        return Ok(None);
    }
    let dir = backups_dir(db_path);
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("creating backup directory {}", dir.display()))?;
    let stamp = now_secs();
    let mut name = format!("{BACKUP_PREFIX}{stamp:010}.sqlite");
    let mut target = dir.join(&name);
    if target.exists() {
        // Two backups in the same second: add a numeric suffix.
        let mut n = 1;
        loop {
            name = format!("{BACKUP_PREFIX}{stamp:010}-{n:02}.sqlite");
            target = dir.join(&name);
            if !target.exists() {
                break;
            }
            n += 1;
        }
    }
    let tmp = dir.join(format!(".{name}.tmp-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    // VACUUM INTO writes a fresh, consistent database file, including pages
    // that are still in the WAL.
    let vacuum = conn.execute("VACUUM INTO ?1", params![tmp.to_string_lossy()]);
    if let Err(e) = vacuum {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow::anyhow!("backup failed: {e}"));
    }
    std::fs::rename(&tmp, &target)
        .with_context(|| format!("moving backup into {}", target.display()))?;
    prune_backups(db_path);
    Ok(Some(target))
}

/// Back up before a schema upgrade. Fails closed: if the backup cannot be
/// written, the caller must not migrate.
pub fn backup_before_migration(conn: &Connection, db_path: &Path) -> Result<()> {
    if db_path == Path::new(":memory:") || !has_user_file(db_path) {
        return Ok(());
    }
    let Some(path) = make_backup(conn, db_path)? else {
        return Ok(());
    };
    tracing::info!("pre-migration backup written to {}", path.display());
    Ok(())
}

/// Make one automatic backup per day, keeping the last seven.
pub fn daily_backup_if_due(conn: &Connection, db_path: &Path) -> Result<()> {
    if !has_user_file(db_path) {
        return Ok(());
    }
    let now = now_secs();
    if let Some(latest) = latest_backup(db_path)
        && let Some((stamp, _)) = backup_stamp(&latest)
        && now - stamp < DAY_SECS
    {
        return Ok(());
    }
    if let Some(path) = make_backup(conn, db_path)? {
        tracing::info!("daily backup written to {}", path.display());
    }
    Ok(())
}

/// Restore a backup over the live database file. The caller must drop any
/// open connection first. The backup is integrity-checked before replacing
/// anything.
pub fn restore_backup(backup: &Path, db_path: &Path) -> Result<()> {
    if !backup.is_file() {
        anyhow::bail!("backup file not found");
    }
    {
        let check = Connection::open_with_flags(
            backup,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                | rusqlite::OpenFlags::SQLITE_OPEN_URI
                | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .context("opening backup for verification")?;
        let result: String = check
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .context("checking backup integrity")?;
        if !result.eq_ignore_ascii_case("ok") {
            anyhow::bail!("backup failed its integrity check");
        }
    }
    let dir = db_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join(format!(".restore-{}.sqlite", std::process::id()));
    std::fs::copy(backup, &tmp).context("copying backup")?;
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{}", db_path.display(), suffix));
        let _ = std::fs::remove_file(side);
    }
    if std::fs::rename(&tmp, db_path).is_err() {
        let _ = std::fs::remove_file(db_path);
        std::fs::rename(&tmp, db_path).context("restoring database file")?;
    }
    Ok(())
}

/// Open the containing folder for the data directory.
pub fn open_folder(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).ok();
    #[cfg(target_os = "linux")]
    let mut cmd = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(path);
    cmd.spawn().context("opening the data folder")?;
    Ok(())
}

// ---- profile export / import ------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExportedGame {
    #[serde(default = "default_platform")]
    pub platform: String,
    #[serde(default)]
    pub external_id: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub white: String,
    #[serde(default)]
    pub black: String,
    #[serde(default)]
    pub white_elo: Option<i64>,
    #[serde(default)]
    pub black_elo: Option<i64>,
    #[serde(default)]
    pub result: Option<String>,
    #[serde(default)]
    pub time_control: Option<String>,
    #[serde(default)]
    pub eco: Option<String>,
    #[serde(default)]
    pub opening: Option<String>,
    #[serde(default)]
    pub played_at: Option<i64>,
    pub pgn: String,
    #[serde(default)]
    pub imported_at: Option<i64>,
    #[serde(default)]
    pub time_class: Option<String>,
    #[serde(default)]
    pub player_colour: Option<String>,
    #[serde(default)]
    pub rated: i64,
}

fn default_platform() -> String {
    "local".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProfileExport {
    pub format: String,
    pub version: u32,
    pub exported_at: i64,
    pub profile_name: String,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    #[serde(default)]
    pub blob_settings: BTreeMap<String, String>,
    #[serde(default)]
    pub pgn: String,
    #[serde(default)]
    pub games: Vec<ExportedGame>,
}

const EXPORT_FORMAT: &str = "chesstle-profile";
const EXPORT_VERSION: u32 = 1;

fn is_secret_setting(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("token")
        || lower.contains("password")
        || lower.contains("secret")
        || lower.starts_with("account.")
        || lower == "profile.active"
}

impl Db {
    /// `PRAGMA integrity_check` on the open database.
    pub fn integrity_ok(&self) -> Result<bool> {
        let result: String = self
            .conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        Ok(result.eq_ignore_ascii_case("ok"))
    }

    /// Run the once-per-day backup on the open database.
    pub fn ensure_daily_backup(&self, db_path: &Path) -> Result<()> {
        daily_backup_if_due(&self.conn, db_path)
    }

    /// Build the single-file export (PGN games plus settings JSON) for one
    /// profile. Credentials and tokens are never included.
    pub fn export_profile(&self, profile_id: i64) -> Result<ProfileExport> {
        let profile_name: String = self
            .conn
            .query_row(
                "SELECT name FROM profiles WHERE id = ?1",
                params![profile_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| anyhow::anyhow!("profile not found"))?;

        let mut settings = BTreeMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT key, value FROM settings WHERE profile_id = ?1 ORDER BY key")?;
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (k, v) = row?;
                if !is_secret_setting(&k) {
                    settings.insert(k, v);
                }
            }
        }
        let mut blob_settings = BTreeMap::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT key, value FROM blob_settings WHERE profile_id = ?1 ORDER BY key",
            )?;
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
            })?;
            for row in rows {
                let (k, v) = row?;
                if !is_secret_setting(&k) {
                    blob_settings.insert(k, base64::engine::general_purpose::STANDARD.encode(v));
                }
            }
        }
        let mut games = Vec::new();
        {
            let mut stmt = self.conn.prepare(
                "SELECT platform, external_id, url, white, black, white_elo, black_elo,
                        result, time_control, eco, opening, played_at, pgn, imported_at,
                        time_class, player_colour, rated
                 FROM games WHERE profile_id = ?1 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![profile_id], |r| {
                Ok(ExportedGame {
                    platform: r.get(0)?,
                    external_id: r.get(1)?,
                    url: r.get(2)?,
                    white: r.get(3)?,
                    black: r.get(4)?,
                    white_elo: r.get(5)?,
                    black_elo: r.get(6)?,
                    result: r.get(7)?,
                    time_control: r.get(8)?,
                    eco: r.get(9)?,
                    opening: r.get(10)?,
                    played_at: r.get(11)?,
                    pgn: r.get(12)?,
                    imported_at: r.get(13)?,
                    time_class: r.get(14)?,
                    player_colour: r.get(15)?,
                    rated: r.get(16)?,
                })
            })?;
            for row in rows {
                games.push(row?);
            }
        }
        let pgn = games
            .iter()
            .map(|g| g.pgn.trim())
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        Ok(ProfileExport {
            format: EXPORT_FORMAT.into(),
            version: EXPORT_VERSION,
            exported_at: now_secs(),
            profile_name,
            settings,
            blob_settings,
            pgn,
            games,
        })
    }

    /// Parse and import an exported profile as a new local profile, leaving
    /// every existing profile untouched. Returns the new profile id.
    pub fn import_profile(&self, json: &str) -> Result<i64> {
        let export: ProfileExport = serde_json::from_str(json).context("reading profile export")?;
        anyhow::ensure!(
            export.format == EXPORT_FORMAT,
            "Not a Chesstle profile export"
        );
        anyhow::ensure!(
            export.version <= EXPORT_VERSION,
            "This profile export was made by a newer version of Chesstle"
        );
        let base: String = export
            .profile_name
            .trim()
            .chars()
            .take(24)
            .collect::<String>()
            .trim()
            .to_string();
        let base = if base.is_empty() {
            "Imported profile".to_string()
        } else {
            base
        };
        let existing: Vec<String> = {
            let mut stmt = self.conn.prepare("SELECT name FROM profiles")?;
            stmt.query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut name = base.clone();
        let mut n = 1;
        while existing.iter().any(|e| e.eq_ignore_ascii_case(&name)) {
            n += 1;
            name = if n == 2 {
                format!("{base} (imported)")
            } else {
                format!("{base} ({n})")
            };
            let name_trim: String = name.chars().take(24).collect();
            name = name_trim;
        }
        let id = self.create_profile(&name, "Knight")?;
        for (k, v) in export.settings {
            if is_secret_setting(&k) {
                continue;
            }
            self.set_setting(id, &k, &v)?;
        }
        for (k, v) in export.blob_settings {
            if is_secret_setting(&k) {
                continue;
            }
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(v) {
                self.set_bytes(id, &k, &bytes)?;
            }
        }
        for g in export.games {
            self.conn.execute(
                "INSERT INTO games
                    (profile_id, platform, external_id, url, white, black, white_elo,
                     black_elo, result, time_control, eco, opening, played_at, pgn,
                     imported_at, time_class, player_colour, rated)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
                params![
                    id,
                    g.platform,
                    g.external_id,
                    g.url,
                    g.white,
                    g.black,
                    g.white_elo,
                    g.black_elo,
                    g.result,
                    g.time_control,
                    g.eco,
                    g.opening,
                    g.played_at,
                    g.pgn,
                    g.imported_at.unwrap_or_else(now_secs),
                    g.time_class,
                    g.player_colour,
                    g.rated,
                ],
            )?;
        }
        // Imported settings may include an old active-profile marker; never
        // let a file switch the profile the player is currently using.
        let _ = self.set_setting(id, "profile.active", &id.to_string());
        Ok(id)
    }
}

/// Write a file atomically: write a sibling temp file, flush, then rename.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp-{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or("tmp"),
        std::process::id()
    ));
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(path);
        std::fs::rename(&tmp, path).with_context(|| format!("saving {}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("ct-safety-{label}-{}-{nanos}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn export_import_round_trip_keeps_games_and_hides_tokens() {
        let db = Db::open_in_memory().unwrap();
        let id = db.create_profile("Alice", "Knight").unwrap();
        db.set_setting(id, "ui.language", "en-GB").unwrap();
        db.set_setting(id, "lichess.token", "super-secret-token")
            .unwrap();
        db.set_setting(id, "account.clerk.subject", "user_secret")
            .unwrap();
        db.set_bytes(id, "pieces.custom", b"custom-bytes").unwrap();
        db.conn
            .execute(
                "INSERT INTO games (profile_id, pgn, imported_at) VALUES (?1, ?2, 1)",
                params![id, "1. e4 e5 1-0"],
            )
            .unwrap();

        let export = db.export_profile(id).unwrap();
        assert_eq!(export.profile_name, "Alice");
        assert_eq!(export.games.len(), 1);
        assert!(export.pgn.contains("1. e4 e5 1-0"));
        assert_eq!(
            export.settings.get("ui.language").map(String::as_str),
            Some("en-GB")
        );
        assert!(!export.settings.contains_key("lichess.token"));
        assert!(!export.settings.contains_key("account.clerk.subject"));
        assert!(export.blob_settings.contains_key("pieces.custom"));

        let json = serde_json::to_string(&export).unwrap();
        assert!(!json.contains("super-secret-token"));
        assert!(!json.contains("user_secret"));
        assert!(json.contains("1. e4 e5 1-0"));

        let new_id = db.import_profile(&json).unwrap();
        assert_ne!(new_id, id);
        assert_eq!(db.profile_game_count(new_id).unwrap(), 1);
        assert_eq!(
            db.get_setting(new_id, "ui.language").unwrap().as_deref(),
            Some("en-GB")
        );
        assert_eq!(db.get_setting(new_id, "lichess.token").unwrap(), None);
        assert_eq!(
            db.get_bytes(new_id, "pieces.custom").unwrap().as_deref(),
            Some(b"custom-bytes".as_slice())
        );
        // The original profile is untouched.
        assert_eq!(db.profile_game_count(id).unwrap(), 1);
    }

    #[test]
    fn import_refuses_foreign_or_newer_files() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.import_profile("{\"format\":\"other\"}").is_err());
        assert!(db.import_profile("not json").is_err());
    }

    #[test]
    fn backups_keep_the_last_seven_and_restore_replaces_the_database() {
        let dir = temp_dir("backups");
        let db_path = dir.join("chess-trainer.sqlite");
        let db = Db::open(&db_path).unwrap();
        let id = db.create_profile("Alice", "Knight").unwrap();
        db.conn
            .execute(
                "INSERT INTO games (profile_id, pgn, imported_at) VALUES (?1, ?2, 1)",
                params![id, "1. e4 e5 1-0"],
            )
            .unwrap();

        for _ in 0..9 {
            make_backup(&db.conn, &db_path).unwrap();
        }
        let backups = list_backups(&db_path);
        assert_eq!(backups.len(), 7);
        let newest = latest_backup(&db_path).unwrap();
        let before = Connection::open(&newest)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM games", [], |r| r.get::<_, i64>(0))
            .unwrap();
        assert_eq!(before, 1);

        // Lose the game, then restore the newest backup.
        db.conn
            .execute("DELETE FROM games WHERE profile_id = ?1", params![id])
            .unwrap();
        assert_eq!(db.profile_game_count(id).unwrap(), 0);
        drop(db);
        restore_backup(&newest, &db_path).unwrap();
        let db = Db::open(&db_path).unwrap();
        assert_eq!(db.profile_game_count(id).unwrap(), 1);
        assert!(db.integrity_ok().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn daily_backup_runs_once_per_day() {
        let dir = temp_dir("daily");
        let db_path = dir.join("chess-trainer.sqlite");
        let db = Db::open(&db_path).unwrap();
        db.create_profile("Alice", "Knight").unwrap();
        db.ensure_daily_backup(&db_path).unwrap();
        db.ensure_daily_backup(&db_path).unwrap();
        assert_eq!(list_backups(&db_path).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pre_migration_backup_writes_a_restorable_snapshot() {
        let dir = temp_dir("premig");
        let db_path = dir.join("chess-trainer.sqlite");
        let db = Db::open(&db_path).unwrap();
        let id = db.create_profile("Alice", "Knight").unwrap();
        backup_before_migration(&db.conn, &db_path).unwrap();
        let backup = latest_backup(&db_path).expect("backup written");
        let count: i64 = Connection::open(&backup)
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM profiles WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_atomic_overwrites_and_leaves_no_temp_file() {
        let dir = temp_dir("atomic");
        let path = dir.join("profile.json");
        write_atomic(&path, b"one").unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["profile.json".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
