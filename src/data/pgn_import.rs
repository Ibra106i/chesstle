//! Importing local PGN files into the game archive.
//!
//! This is deliberately small: a PGN file is split into games with the same
//! reader the Lichess importer uses, each game is validated with the same
//! parser and replay check as the catalog, and the row is inserted with a
//! stable `pgn://<sha256>` identity so importing the same file twice adds
//! nothing. Platform sync, filters and the review queue are untouched.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::Result;
use rusqlite::params;
use sha2::{Digest, Sha256};

use super::catalog;
use super::{Db, days_from_civil, now};
use crate::import::lichess::PgnSplitter;
use crate::import::{pgn_result, pgn_tag};

/// What one PGN file import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PgnImportReport {
    pub added: u32,
    pub duplicates: u32,
    pub invalid: u32,
}

impl PgnImportReport {
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("{} added", self.added)];
        if self.duplicates > 0 {
            parts.push(format!("{} already stored", self.duplicates));
        }
        if self.invalid > 0 {
            parts.push(format!("{} unreadable", self.invalid));
        }
        parts.join(" · ")
    }
}

/// The columns a parsed PGN contributes to the `games` table.
struct PgnFields {
    external_id: String,
    url: String,
    white: String,
    black: String,
    white_elo: Option<i64>,
    black_elo: Option<i64>,
    result: String,
    time_control: Option<String>,
    time_class: Option<crate::import::TimeClass>,
    eco: Option<String>,
    opening: Option<String>,
    played_at: Option<i64>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for &byte in digest.iter() {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn tag(pgn: &str, name: &str) -> Option<String> {
    pgn_tag(pgn, name).filter(|value| {
        let value = value.trim();
        !value.is_empty() && value != "?" && value != "-"
    })
}

fn parse_elo(pgn: &str, name: &str) -> Option<i64> {
    tag(pgn, name).and_then(|value| value.trim().parse::<i64>().ok())
}

/// `YYYY.MM.DD` (the PGN Date tag) to Unix seconds at midnight UTC.
fn parse_pgn_date(text: &str) -> Option<i64> {
    let mut parts = text.trim().split('.');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some()
        || !(1500..=3000).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400)
}

/// Validate one PGN game and pull the archive columns out of it.
fn parse_pgn_fields(pgn: &str) -> std::result::Result<PgnFields, String> {
    let trimmed = pgn.trim();
    if trimmed.is_empty() {
        return Err("empty PGN".into());
    }
    let games = crate::chess_core::parse_pgn(trimmed)
        .map_err(|e| format!("could not parse PGN: {e}"))?;
    let first = games
        .first()
        .ok_or_else(|| "PGN contains no game".to_string())?;
    if first.tags.is_empty() || first.sans.is_empty() {
        return Err("PGN has no game to read".into());
    }
    let (_game, skipped) = crate::chess_core::game_from_parsed(first)
        .map_err(|e| format!("could not replay PGN: {e}"))?;
    if !skipped.is_empty() {
        return Err("PGN contains unplayable moves".into());
    }

    let sha = sha256_hex(trimmed.as_bytes());
    let time_control = tag(trimmed, "TimeControl");
    let time_class = time_control
        .as_deref()
        .and_then(catalog::estimate_time_class);
    Ok(PgnFields {
        external_id: format!("pgn-{}", &sha[..16.min(sha.len())]),
        url: format!("pgn://{sha}"),
        white: tag(trimmed, "White").unwrap_or_else(|| "Unknown".into()),
        black: tag(trimmed, "Black").unwrap_or_else(|| "Unknown".into()),
        white_elo: parse_elo(trimmed, "WhiteElo"),
        black_elo: parse_elo(trimmed, "BlackElo"),
        result: pgn_result(trimmed).unwrap_or_else(|| "*".into()),
        time_control,
        time_class,
        eco: tag(trimmed, "ECO"),
        opening: tag(trimmed, "Opening"),
        played_at: tag(trimmed, "Date")
            .as_deref()
            .and_then(parse_pgn_date),
    })
}

impl Db {
    /// Validate and store one PGN game for `profile_id`.
    ///
    /// Returns `Ok(true)` when the row was added and `Ok(false)` when the same
    /// PGN (by its stable hash) is already stored for the profile. An invalid
    /// PGN is an error rather than a silent skip.
    pub fn insert_pgn_import(&self, profile_id: i64, pgn: &str) -> Result<bool> {
        let fields = parse_pgn_fields(pgn).map_err(anyhow::Error::msg)?;
        self.insert_pgn_fields(profile_id, pgn.trim(), &fields)
    }

    fn insert_pgn_fields(
        &self,
        profile_id: i64,
        pgn: &str,
        fields: &PgnFields,
    ) -> Result<bool> {
        self.conn.execute(
            "INSERT OR IGNORE INTO games
                (profile_id, account_id, platform, external_id, url,
                 white, black, white_elo, black_elo, result, time_control,
                 eco, opening, played_at, pgn, imported_at, time_class,
                 player_colour, rated)
             VALUES (?1, NULL, 'pgn', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13,
                     ?14, ?15, NULL, 0)",
            params![
                profile_id,
                fields.external_id,
                fields.url,
                fields.white,
                fields.black,
                fields.white_elo,
                fields.black_elo,
                fields.result,
                fields.time_control,
                fields.eco,
                fields.opening,
                fields.played_at,
                pgn,
                now(),
                fields.time_class.map(|class| class.key()),
            ],
        )?;
        Ok(self.conn.changes() > 0)
    }
}

/// Import every game in a PGN file (one game or a multi-game archive).
pub fn import_pgn_file(
    db: &Db,
    profile_id: i64,
    path: &Path,
) -> std::result::Result<PgnImportReport, String> {
    let file = File::open(path)
        .map_err(|e| format!("Could not open {}: {e}", path.display()))?;
    let mut splitter = PgnSplitter::new(BufReader::new(file));
    let mut report = PgnImportReport::default();
    while let Some(game) = splitter.next_game()? {
        if game.trim().is_empty() {
            continue;
        }
        let fields = match parse_pgn_fields(&game) {
            Ok(fields) => fields,
            Err(_) => {
                report.invalid += 1;
                continue;
            }
        };
        match db.insert_pgn_fields(profile_id, game.trim(), &fields) {
            Ok(true) => report.added += 1,
            Ok(false) => report.duplicates += 1,
            Err(e) => return Err(format!("Could not store the imported game: {e}")),
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[Event "Local"]
[Site "?"]
[Date "2024.03.02"]
[Round "1"]
[White "Alice"]
[Black "Bob"]
[Result "1-0"]
[WhiteElo "1500"]
[BlackElo "1520"]
[TimeControl "600+5"]
[ECO "C50"]
[Opening "Italian Game"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 1-0"#;

    #[test]
    fn inserts_a_valid_pgn_once_and_deduplicates_by_hash() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Tester", "Knight").unwrap();
        assert!(db.insert_pgn_import(profile, SAMPLE).unwrap());
        assert!(!db.insert_pgn_import(profile, SAMPLE).unwrap());

        let rows = db.catalog_rows(profile).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert!(row.url.starts_with("pgn://"));
        assert_eq!(row.white, "Alice");
        assert_eq!(row.black, "Bob");
        assert_eq!(row.white_elo, Some(1500));
        assert_eq!(row.black_elo, Some(1520));
        assert_eq!(row.result, "1-0");
        assert_eq!(row.time_control.as_deref(), Some("600+5"));
        assert_eq!(row.eco.as_deref(), Some("C50"));
        assert_eq!(row.opening, "Italian Game");
        assert_eq!(row.time_class, Some(crate::import::TimeClass::Rapid));
        assert!(row.played_at.is_some());
        assert!(!row.rated);
        assert_eq!(row.player_colour, None);
    }

    #[test]
    fn rejects_garbage_and_games_without_moves() {
        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Tester", "Knight").unwrap();
        assert!(db.insert_pgn_import(profile, "not a pgn").is_err());
        let headers_only = "[White \"A\"]\n[Black \"B\"]\n[Result \"*\"]\n";
        assert!(db.insert_pgn_import(profile, headers_only).is_err());
        assert!(db.catalog_rows(profile).unwrap().is_empty());
    }

    #[test]
    fn imports_a_file_and_reports_added_duplicates_and_invalid() {
        let dir = std::env::temp_dir().join(format!(
            "ct-pgn-import-{}-{}",
            std::process::id(),
            crate::data::now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("games.pgn");
        let contents = format!(
            "{SAMPLE}\n\n{SAMPLE}\n\n[Event \"Broken\"]\n[White \"X\"]\n\nthis is not chess\n"
        );
        std::fs::write(&path, contents).unwrap();

        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Tester", "Knight").unwrap();
        let report = import_pgn_file(&db, profile, &path).unwrap();
        assert_eq!(report.added, 1);
        assert_eq!(report.duplicates, 1);
        assert!(report.invalid >= 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
