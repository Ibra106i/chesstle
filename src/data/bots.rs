//! Custom bots: creation, editing, deletion and portable JSON files.
//!
//! A custom bot lives in the `bots` table with its owner's `profile_id`; the
//! shipped ladder uses `NULL` and is shared. The personality is stored in
//! `config_json` and mirrored into the flat columns the ladder screen reads,
//! so the builder and the game cannot disagree about how a bot plays.
//!
//! An exported file carries the same personality, so a bot keeps its style on
//! another machine or in another profile.

use anyhow::{Result, bail};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::ladder::Bot;
use super::{Db, now};
use crate::engine::Personality;

/// Marker written into every exported bot file.
pub const BOT_FILE_FORMAT: &str = "chess-trainer.bot";
/// Current file version. Imports accept this version only.
pub const BOT_FILE_VERSION: u32 = 1;
/// Largest avatar accepted from a file or the file picker.
pub const MAX_AVATAR_BYTES: usize = 512 * 1024;

/// A custom bot as the builder holds it, before it reaches the database.
#[derive(Clone, Debug, PartialEq)]
pub struct BotDraft {
    /// `None` for a bot that has never been saved.
    pub id: Option<i64>,
    pub name: String,
    pub tagline: String,
    pub reference_elo: u32,
    pub personality: Personality,
}

impl BotDraft {
    pub fn new() -> Self {
        Self {
            id: None,
            name: "New Bot".to_string(),
            tagline: "A style of your own.".to_string(),
            reference_elo: 1200,
            personality: Personality {
                opening_style: crate::engine::OpeningStyle::E4Attacker,
                ..Personality::default()
            },
        }
    }

    /// Copy for "Duplicate".
    pub fn duplicate(&self) -> Self {
        let mut copy = self.clone();
        copy.id = None;
        copy.name = format!("{} copy", self.name);
        copy
    }

    pub fn from_bot(bot: &Bot) -> Self {
        Self {
            id: Some(bot.id),
            name: bot.name.clone(),
            tagline: bot.tagline.clone(),
            reference_elo: bot.reference_elo,
            personality: bot.personality.clone(),
        }
    }

    /// Everything a saved bot must satisfy. The builder runs this before
    /// writing and the importer runs it before accepting a file.
    pub fn validate(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the bot a name.".into());
        }
        if name.chars().count() > 40 {
            return Err("Names are limited to 40 characters.".into());
        }
        if self.tagline.chars().count() > 120 {
            return Err("Taglines are limited to 120 characters.".into());
        }
        if !(400..=3200).contains(&self.reference_elo) {
            return Err("Stockfish Elo must be between 400 and 3200.".into());
        }
        self.personality.validate()
    }
}

impl Default for BotDraft {
    fn default() -> Self {
        Self::new()
    }
}

/// The on-disk form of a bot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BotFile {
    pub format: String,
    pub version: u32,
    pub name: String,
    #[serde(default)]
    pub tagline: String,
    pub reference_elo: u32,
    pub personality: Personality,
    /// Cropped avatar PNG, hex encoded so the file stays human-readable JSON
    /// without a binary/base64 dependency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_png_hex: Option<String>,
}

impl BotFile {
    pub fn from_draft(draft: &BotDraft, avatar: Option<&[u8]>) -> Self {
        Self {
            format: BOT_FILE_FORMAT.to_string(),
            version: BOT_FILE_VERSION,
            name: draft.name.trim().to_string(),
            tagline: draft.tagline.trim().to_string(),
            reference_elo: draft.reference_elo,
            personality: draft.personality.clone(),
            avatar_png_hex: avatar.map(hex_encode),
        }
    }

    pub fn to_draft(&self) -> BotDraft {
        BotDraft {
            id: None,
            name: self.name.trim().to_string(),
            tagline: self.tagline.trim().to_string(),
            reference_elo: self.reference_elo,
            personality: self.personality.clone(),
        }
    }

    pub fn avatar_bytes(&self) -> Result<Option<Vec<u8>>, String> {
        match &self.avatar_png_hex {
            None => Ok(None),
            Some(hex) => {
                let bytes = hex_decode(hex).ok_or("The avatar field is not valid hex.")?;
                if bytes.len() > MAX_AVATAR_BYTES {
                    return Err("The avatar is larger than 512 KB.".into());
                }
                if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
                    return Err("The avatar is not a PNG image.".into());
                }
                Ok(Some(bytes))
            }
        }
    }

    /// Parse and validate an imported file. Nothing is written until the
    /// caller has a valid draft.
    pub fn parse(json: &str) -> Result<BotFile, String> {
        crate::ui_thread_guard!("bot file JSON parse");
        let file: BotFile =
            serde_json::from_str(json).map_err(|e| format!("Not a bot file: {e}"))?;
        if file.format != BOT_FILE_FORMAT {
            return Err("This file is not a Chess Trainer bot.".into());
        }
        if file.version > BOT_FILE_VERSION {
            return Err(format!(
                "This bot was exported by a newer version (file v{}).",
                file.version
            ));
        }
        file.to_draft().validate()?;
        file.avatar_bytes()?;
        Ok(file)
    }
}

impl Db {
    /// Every custom bot owned by a profile, weakest first.
    pub fn custom_bots(&self, profile_id: i64) -> Result<Vec<Bot>> {
        self.cached(("custom_bots", profile_id, 0), |conn| {
            let ids: Vec<i64> = {
                let mut stmt = conn.prepare(
                    "SELECT id FROM bots WHERE profile_id = ?1 ORDER BY stockfish_elo, id",
                )?;
                let rows = stmt.query_map(params![profile_id], |r| r.get::<_, i64>(0))?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let curve = self.rating_curve()?;
            let mut bots = Vec::new();
            for id in ids {
                if let Some(bot) = Db::load_bot(conn, &curve, id, profile_id)? {
                    bots.push(bot);
                }
            }
            Ok(bots)
        })
    }

    /// The full ladder for one profile: the shared built-ins plus that
    /// profile's custom bots, ordered by strength.
    pub fn ladder_for(&self, profile_id: i64) -> Result<Vec<Bot>> {
        self.cached(("ladder_for", profile_id, 0), |_conn| {
            let mut bots = self.ladder()?;
            bots.extend(self.custom_bots(profile_id)?);
            bots.sort_by_key(|b| (b.reference_elo, b.id));
            Ok(bots)
        })
    }

    /// Insert or update a custom bot. Returns its row id.
    ///
    /// An update is scoped to the owner, so passing another profile's bot id
    /// cannot modify it.
    pub fn save_bot(&self, profile_id: i64, draft: &BotDraft) -> Result<i64> {
        draft.validate().map_err(anyhow::Error::msg)?;
        let personality = &draft.personality;
        let config = serde_json::to_string(personality)?;
        let initials: String = draft
            .name
            .split_whitespace()
            .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
            .take(2)
            .collect::<String>()
            .to_uppercase();
        match draft.id {
            Some(id) => {
                let changed = self.conn.execute(
                    "UPDATE bots SET name = ?1, avatar = ?2, tagline = ?3, stockfish_elo = ?4,
                            aggression = ?5, blunder_rate = ?6, style = ?7, signature = ?8,
                            config_json = ?9
                     WHERE id = ?10 AND profile_id = ?11",
                    params![
                        draft.name.trim(),
                        initials,
                        draft.tagline.trim(),
                        draft.reference_elo,
                        personality.aggression as f64,
                        personality.blunder_rate as f64,
                        personality.opening_style.key(),
                        personality.signature.key(),
                        config,
                        id,
                        profile_id
                    ],
                )?;
                if changed == 0 {
                    bail!("That bot does not belong to this profile.");
                }
                Ok(id)
            }
            None => {
                self.conn.execute(
                    "INSERT INTO bots
                        (profile_id, name, avatar, tagline, stockfish_elo, aggression,
                         blunder_rate, style, signature, config_json, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        profile_id,
                        draft.name.trim(),
                        initials,
                        draft.tagline.trim(),
                        draft.reference_elo,
                        personality.aggression as f64,
                        personality.blunder_rate as f64,
                        personality.opening_style.key(),
                        personality.signature.key(),
                        config,
                        now()
                    ],
                )?;
                Ok(self.conn.last_insert_rowid())
            }
        }
    }

    /// Delete a custom bot and its avatar. Built-ins cannot be deleted.
    pub fn delete_bot(&self, profile_id: i64, id: i64) -> Result<bool> {
        let removed = self.conn.execute(
            "DELETE FROM bots WHERE id = ?1 AND profile_id = ?2",
            params![id, profile_id],
        )?;
        if removed == 0 {
            return Ok(false);
        }
        self.conn.execute(
            "DELETE FROM blob_settings WHERE profile_id = ?1 AND key = ?2",
            params![profile_id, avatar_key(id)],
        )?;
        Ok(true)
    }

    pub fn set_bot_avatar(&self, profile_id: i64, bot_id: i64, png: Option<&[u8]>) -> Result<()> {
        match png {
            Some(bytes) => {
                if bytes.len() > MAX_AVATAR_BYTES {
                    bail!("Avatar is larger than 512 KB.");
                }
                if !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
                    bail!("Avatar is not a PNG image.");
                }
                self.set_bytes(profile_id, &avatar_key(bot_id), bytes)
            }
            None => {
                self.conn.execute(
                    "DELETE FROM blob_settings WHERE profile_id = ?1 AND key = ?2",
                    params![profile_id, avatar_key(bot_id)],
                )?;
                Ok(())
            }
        }
    }

    pub fn bot_avatar(&self, profile_id: i64, bot_id: i64) -> Result<Option<Vec<u8>>> {
        self.cached(("bot_avatar", profile_id, bot_id), |_| {
            self.get_bytes(profile_id, &avatar_key(bot_id))
        })
    }

    /// Import a bot file into a profile. Returns the new bot and its avatar.
    /// The caller saves the draft so name clashes can be resolved in the UI.
    pub fn read_bot_file(json: &str) -> Result<(BotDraft, Option<Vec<u8>>), String> {
        let file = BotFile::parse(json)?;
        let avatar = file.avatar_bytes()?;
        Ok((file.to_draft(), avatar))
    }
}

fn avatar_key(bot_id: i64) -> String {
    format!("bot.avatar.{bot_id}")
}

pub fn hex_encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    let bytes = text.as_bytes();
    for pair in bytes.chunks(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{BookChoice, OpeningStyle, SignatureTrait};

    fn db() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.seed_rating_map().unwrap();
        db.seed_builtin_bots().unwrap();
        let profile = db.create_profile("Tester", "Knight").unwrap();
        db.set_setting(profile, "noop", "1").unwrap();
        db
    }

    fn profile(db: &Db) -> i64 {
        db.profiles().unwrap()[0].id
    }

    fn styled_draft() -> BotDraft {
        let mut draft = BotDraft::new();
        draft.name = "Sable Knight".into();
        draft.tagline = "Attacks first.".into();
        draft.reference_elo = 1750;
        draft.personality.opening_style = OpeningStyle::GambitLover;
        draft.personality.signature = SignatureTrait::KingHunter;
        draft.personality.aggression = 0.9;
        draft.personality.trade_preference = 0.2;
        draft.personality.blunder_rate = 0.15;
        draft.personality.thinking_speed = 1.4;
        draft.personality.book = BookChoice::Wide;
        draft
    }

    #[test]
    fn a_saved_bot_reads_back_with_its_personality() {
        let db = db();
        let owner = profile(&db);
        let draft = styled_draft();
        let id = db.save_bot(owner, &draft).unwrap();
        let bot = db.bot(id, owner).unwrap().unwrap();
        assert_eq!(bot.name, "Sable Knight");
        assert_eq!(bot.reference_elo, 1750);
        assert_eq!(bot.personality, draft.personality);
        assert!(!bot.builtin);
        // Ratings come from the curve, not from the personality.
        assert!(bot.chesscom > 0 && bot.fide > 0);
    }

    #[test]
    fn custom_bots_join_the_profile_ladder_only() {
        let db = db();
        let owner = profile(&db);
        let other = db.create_profile("Other", "Pawn").unwrap();
        let id = db.save_bot(owner, &styled_draft()).unwrap();
        let mine = db.ladder_for(owner).unwrap();
        assert!(mine.iter().any(|b| b.id == id));
        let theirs = db.ladder_for(other).unwrap();
        assert!(!theirs.iter().any(|b| b.id == id));
        assert!(db.bot(id, other).unwrap().is_none());
    }

    #[test]
    fn edits_are_owned_and_deletes_remove_the_avatar() {
        let db = db();
        let owner = profile(&db);
        let other = db.create_profile("Other", "Pawn").unwrap();
        let id = db.save_bot(owner, &styled_draft()).unwrap();
        let mut edited = db.bot(id, owner).unwrap().unwrap();
        edited.name = "Renamed".into();
        let mut draft = BotDraft::from_bot(&edited);
        draft.tagline = "Changed.".into();
        db.save_bot(owner, &draft).unwrap();
        let bot = db.bot(id, owner).unwrap().unwrap();
        assert_eq!(bot.name, "Renamed");
        assert_eq!(bot.tagline, "Changed.");

        // Another profile cannot edit it through the same id.
        draft.name = "Hijacked".into();
        assert!(db.save_bot(other, &draft).is_err());
        assert!(!db.delete_bot(other, id).unwrap());

        db.set_bot_avatar(owner, id, Some(b"\x89PNG\r\n\x1a\nrest"))
            .unwrap();
        assert!(db.bot_avatar(owner, id).unwrap().is_some());
        assert!(db.delete_bot(owner, id).unwrap());
        assert!(db.bot_avatar(owner, id).unwrap().is_none());
        assert!(db.bot(id, owner).unwrap().is_none());
    }

    #[test]
    fn export_import_round_trips_every_setting() {
        let db = db();
        let owner = profile(&db);
        let draft = styled_draft();
        let id = db.save_bot(owner, &draft).unwrap();
        // The builder exports the screen state, so a stored bot must survive
        // the same file format it round-trips through.
        let stored = db.bot(id, owner).unwrap().unwrap();
        let file = BotFile::from_draft(&BotDraft::from_bot(&stored), None);
        let json = serde_json::to_string_pretty(&file).unwrap();
        let (imported, avatar) = Db::read_bot_file(&json).unwrap();
        assert!(avatar.is_none());
        assert_eq!(imported.name, draft.name);
        assert_eq!(imported.tagline, draft.tagline);
        assert_eq!(imported.reference_elo, draft.reference_elo);
        assert_eq!(imported.personality, draft.personality);
        assert_eq!(imported.id, None, "an import is always a new bot");
    }

    #[test]
    fn import_validation_rejects_bad_files() {
        assert!(Db::read_bot_file("{").is_err());
        let mut file = BotFile::from_draft(&styled_draft(), None);
        file.format = "other.tool".into();
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file = BotFile::from_draft(&styled_draft(), None);
        file.version = BOT_FILE_VERSION + 1;
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file = BotFile::from_draft(&styled_draft(), None);
        file.name = "   ".into();
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file = BotFile::from_draft(&styled_draft(), None);
        file.reference_elo = 5000;
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file = BotFile::from_draft(&styled_draft(), None);
        file.personality.aggression = 2.0;
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file = BotFile::from_draft(&styled_draft(), None);
        file.avatar_png_hex = Some("zz".into());
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
        file.avatar_png_hex = Some(hex_encode(b"not a png"));
        assert!(Db::read_bot_file(&serde_json::to_string(&file).unwrap()).is_err());
    }

    #[test]
    fn hex_round_trips() {
        let bytes: Vec<u8> = (0u8..=255).collect();
        let text = hex_encode(&bytes);
        assert_eq!(text.len(), 512);
        assert_eq!(hex_decode(&text).unwrap(), bytes);
        assert!(hex_decode("abc").is_none());
        assert!(hex_decode("gg").is_none());
    }
}
