//! The built-in bot ladder.
//!
//! A bot is a *specification*, not a fake card: its `reference_elo` is the
//! single internal Stockfish key used to configure the engine, and its
//! Chess.com and FIDE columns are looked up from the rating curve. Nothing on
//! the ladder invents a strength value that the engine cannot produce.

use anyhow::Result;
use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::{Db, RatingCurve, now};
use crate::engine::Personality;

/// The five visible bands, plus the unrated maximum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Band {
    Beginner,
    Intermediate,
    Advanced,
    Master,
    Superhuman,
}

impl Band {
    pub const ALL: [Band; 5] = [
        Band::Beginner,
        Band::Intermediate,
        Band::Advanced,
        Band::Master,
        Band::Superhuman,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Band::Beginner => "Beginner",
            Band::Intermediate => "Intermediate",
            Band::Advanced => "Advanced",
            Band::Master => "Master",
            Band::Superhuman => "Superhuman",
        }
    }

    pub fn range(self) -> (u32, u32) {
        match self {
            Band::Beginner => (400, 1299),
            Band::Intermediate => (1300, 1699),
            Band::Advanced => (1700, 2299),
            Band::Master => (2300, 2899),
            Band::Superhuman => (2900, 3200),
        }
    }

    pub fn of(reference_elo: u32) -> Self {
        match reference_elo {
            0..=1299 => Band::Beginner,
            1300..=1699 => Band::Intermediate,
            1700..=2299 => Band::Advanced,
            2300..=2899 => Band::Master,
            _ => Band::Superhuman,
        }
    }

    /// One line of context for the ladder header.
    pub fn blurb(self) -> &'static str {
        match self {
            Band::Beginner => "Below the engine's own minimum. A weakening layer picks the moves.",
            Band::Intermediate => "Inside the engine's range, with strength limiting switched on.",
            Band::Advanced => "Solid club strength. Punishes loose pieces.",
            Band::Master => "Deep calculation. Small errors become lost endgames.",
            Band::Superhuman => "Full strength or beyond it. Nothing is held back.",
        }
    }
}

/// One entry in the shipped catalog.
#[derive(Clone, Copy, Debug)]
pub struct BotSpec {
    pub name: &'static str,
    pub tagline: &'static str,
    pub style: &'static str,
    pub reference_elo: u32,
}

/// The shipped ladder: five bands, four bots each, plus the maximum.
pub const LADDER: [BotSpec; 21] = [
    BotSpec {
        name: "Pawn Sprout",
        tagline: "Knows how the pieces move, and little else.",
        style: "learning",
        reference_elo: 400,
    },
    BotSpec {
        name: "Coffee House",
        tagline: "Plays fast, grabs material, forgets its king.",
        style: "loose",
        reference_elo: 600,
    },
    BotSpec {
        name: "Club Novice",
        tagline: "Developing moves, the odd hanging pawn.",
        style: "developing",
        reference_elo: 800,
    },
    BotSpec {
        name: "Weekend Knight",
        tagline: "Sees one move ahead, sometimes two.",
        style: "tactical",
        reference_elo: 1000,
    },
    BotSpec {
        name: "Rising Rook",
        tagline: "Punishes obvious mistakes and nothing subtler.",
        style: "steady",
        reference_elo: 1200,
    },
    BotSpec {
        name: "Quiet Bishop",
        tagline: "Simple plans, tidy pieces, no fireworks.",
        style: "positional",
        reference_elo: 1350,
    },
    BotSpec {
        name: "Steady Hand",
        tagline: "Takes the safe capture, keeps the structure.",
        style: "solid",
        reference_elo: 1450,
    },
    BotSpec {
        name: "Salon Regular",
        tagline: "Club stalwart with a reliable repertoire.",
        style: "balanced",
        reference_elo: 1500,
    },
    BotSpec {
        name: "Tactics Student",
        tagline: "Hunts forks and pins, neglects structure.",
        style: "tactical",
        reference_elo: 1650,
    },
    BotSpec {
        name: "Board Hunter",
        tagline: "Active pieces first, questions later.",
        style: "aggressive",
        reference_elo: 1800,
    },
    BotSpec {
        name: "Endgame Clerk",
        tagline: "Trades into endings it knows by heart.",
        style: "endgame",
        reference_elo: 1950,
    },
    BotSpec {
        name: "Sharp Gambiteer",
        tagline: "Offers a pawn to open lines.",
        style: "gambit",
        reference_elo: 2100,
    },
    BotSpec {
        name: "Positional Surgeon",
        tagline: "Improves the worst piece, every move.",
        style: "positional",
        reference_elo: 2250,
    },
    BotSpec {
        name: "Iron Defence",
        tagline: "Hard to break, patient with the counter.",
        style: "defensive",
        reference_elo: 2400,
    },
    BotSpec {
        name: "Attacking Virtuoso",
        tagline: "King hunts with real calculation behind them.",
        style: "attacking",
        reference_elo: 2550,
    },
    BotSpec {
        name: "Grand Salon",
        tagline: "Converts an edge without drama.",
        style: "universal",
        reference_elo: 2700,
    },
    BotSpec {
        name: "Master of Lines",
        tagline: "Long forcing lines, few mistakes.",
        style: "calculation",
        reference_elo: 2850,
    },
    BotSpec {
        name: "Silicon Oracle",
        tagline: "Engine-level accuracy from the opening.",
        style: "engine",
        reference_elo: 2950,
    },
    BotSpec {
        name: "Calculation Engine",
        tagline: "Finds the defence that looks impossible.",
        style: "engine",
        reference_elo: 3050,
    },
    BotSpec {
        name: "Tablebase Phantom",
        tagline: "Every ending is already decided.",
        style: "endgame",
        reference_elo: 3150,
    },
    BotSpec {
        name: "Maximum",
        tagline: "Full strength. No concessions, no weakening.",
        style: "engine",
        reference_elo: 3200,
    },
];

/// The top reference in the shipped catalog. Callers that must weaken against
/// an engine advertising no `UCI_Elo` use this as their own scale top.
pub fn top_reference() -> u32 {
    LADDER
        .iter()
        .map(|spec| spec.reference_elo)
        .max()
        .unwrap_or(3200)
}

/// A ladder bot resolved against the rating curve: everything the UI needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Bot {
    pub id: i64,
    pub name: String,
    pub tagline: String,
    pub style: String,
    pub reference_elo: u32,
    pub chesscom: u32,
    pub fide: u32,
    pub calibrated: bool,
    pub builtin: bool,
    /// The bot's configured leak, passed to the strength planner inside the
    /// engine's calibrated range. Zero for every shipped bot.
    pub blunder_rate: f32,
    /// What a gauntlet observed. Kept apart from `reference_elo`, which is the
    /// engine setting: the ladder shows both when they differ.
    pub measured_elo: Option<u32>,
    pub measured_games: u32,
    /// Saved style, or neutral for a shipped bot. Only a custom bot carries a
    /// personality, so a measured ladder rating keeps its meaning.
    pub personality: Personality,
}

impl Bot {
    pub fn band(&self) -> Band {
        Band::of(self.reference_elo)
    }

    /// True for the bots that play above the engine's own maximum.
    pub fn is_max(&self) -> bool {
        self.reference_elo > 3190
    }

    /// The rating used for the Chess.com and FIDE columns: the measured value
    /// once a gauntlet has produced one, otherwise the reference setting.
    pub fn display_elo(&self) -> u32 {
        self.measured_elo.unwrap_or(self.reference_elo)
    }

    /// True when the displayed rating came from a real gauntlet.
    pub fn measured(&self) -> bool {
        self.measured_elo.is_some()
    }

    /// The Stockfish column, as displayed. The maximum is never faked into a
    /// precise rating the engine does not support.
    pub fn stockfish_label(&self) -> String {
        if self.is_max() {
            "Max".to_string()
        } else {
            self.display_elo().to_string()
        }
    }
}

impl Db {
    /// Insert the shipped bots once. Built-ins have no `profile_id`, so every
    /// profile sees the same ladder and a deleted profile cannot remove them.
    pub fn seed_builtin_bots(&self) -> Result<usize> {
        let mut inserted = 0;
        for spec in LADDER {
            let exists: i64 = self.conn.query_row(
                "SELECT COUNT(*) FROM bots WHERE profile_id IS NULL AND name = ?1",
                params![spec.name],
                |r| r.get(0),
            )?;
            if exists > 0 {
                continue;
            }
            self.conn.execute(
                "INSERT INTO bots
                    (profile_id, name, avatar, tagline, stockfish_elo,
                     aggression, blunder_rate, style, signature, config_json, created_at)
                 VALUES (NULL, ?1, ?2, ?3, ?4, 0.5, 0.0, ?5, NULL, NULL, ?6)",
                params![
                    spec.name,
                    initials(spec.name),
                    spec.tagline,
                    spec.reference_elo,
                    spec.style,
                    now()
                ],
            )?;
            inserted += 1;
        }
        Ok(inserted)
    }

    /// The built-in ladder, ordered weakest first and resolved against the
    /// stored rating curve.
    pub fn ladder(&self) -> Result<Vec<Bot>> {
        self.cached(("ladder", 0, 0), |conn| {
            let curve = self.rating_curve()?;
            let mut stmt = conn.prepare(
                "SELECT id, name, tagline, style, stockfish_elo, blunder_rate,
                        measured_elo, measured_games, config_json
                 FROM bots WHERE profile_id IS NULL
                 ORDER BY stockfish_elo, id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    r.get::<_, i64>(4)?,
                    r.get::<_, f64>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, Option<String>>(8)?,
                ))
            })?;
            let mut bots = Vec::new();
            for row in rows {
                let (id, name, tagline, style, elo, blunder, measured, games, config) = row?;
                bots.push(resolve(
                    id,
                    name,
                    tagline,
                    style,
                    elo as u32,
                    blunder as f32,
                    measured.map(|m| m as u32),
                    games as u32,
                    config.as_deref(),
                    &curve,
                    true,
                ));
            }
            Ok(bots)
        })
    }

    /// One bot by id, for the live game. `None` when the id belongs to a
    /// profile that is not the active one.
    pub fn bot(&self, id: i64, profile_id: i64) -> Result<Option<Bot>> {
        self.cached(("bot", id, profile_id), |conn| {
            let curve = self.rating_curve()?;
            Self::load_bot(conn, &curve, id, profile_id)
        })
    }

    pub(crate) fn load_bot(
        conn: &rusqlite::Connection,
        curve: &RatingCurve,
        id: i64,
        profile_id: i64,
    ) -> Result<Option<Bot>> {
        let row = conn
            .query_row(
                "SELECT id, name, tagline, style, stockfish_elo, profile_id,
                        blunder_rate, measured_elo, measured_games, config_json
                 FROM bots WHERE id = ?1",
                params![id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        r.get::<_, i64>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, f64>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, Option<String>>(9)?,
                    ))
                },
            )
            .ok();
        Ok(row.and_then(
            |(id, name, tagline, style, elo, owner, blunder, measured, games, config)| {
                // Built-ins are shared; custom bots stay inside their profile.
                if owner.is_some() && owner != Some(profile_id) {
                    return None;
                }
                Some(resolve(
                    id,
                    name,
                    tagline,
                    style,
                    elo as u32,
                    blunder as f32,
                    measured.map(|m| m as u32),
                    games as u32,
                    config.as_deref(),
                    curve,
                    owner.is_none(),
                ))
            },
        ))
    }
}

#[allow(clippy::too_many_arguments)] // maps one database row into a Bot; fields are independent.
fn resolve(
    id: i64,
    name: String,
    tagline: String,
    style: String,
    reference_elo: u32,
    blunder_rate: f32,
    measured_elo: Option<u32>,
    measured_games: u32,
    config_json: Option<&str>,
    curve: &RatingCurve,
    builtin: bool,
) -> Bot {
    // The curve always answers because it is seeded with anchors; the fallback
    // keeps the type total for a database edited by hand.
    let display = measured_elo.unwrap_or(reference_elo);
    let (chesscom, fide) = curve
        .triple(display)
        .map(|(_, cc, fide)| (cc, fide))
        .unwrap_or((reference_elo, reference_elo));
    Bot {
        id,
        name,
        tagline,
        style,
        reference_elo,
        chesscom,
        fide,
        calibrated: measured_elo.is_some() || curve.is_calibrated_at(display),
        builtin,
        blunder_rate,
        measured_elo,
        measured_games,
        personality: personality_from(config_json, blunder_rate),
    }
}

/// Parse a bot's saved personality.
///
/// Shipped bots have no `config_json` and get a neutral personality, so their
/// measured ratings stay comparable. A corrupt row falls back to neutral
/// rather than stopping the ladder from opening.
fn personality_from(config_json: Option<&str>, blunder_rate: f32) -> Personality {
    let mut personality = config_json
        .and_then(|json| serde_json::from_str::<Personality>(json).ok())
        .filter(|p| p.validate().is_ok())
        .unwrap_or_else(Personality::neutral);
    // The column is the authoritative leak for bots saved before personality
    // existed, and stays in sync with the JSON for new ones.
    if personality.blunder_rate == 0.0 && blunder_rate > 0.0 {
        personality.blunder_rate = blunder_rate;
    }
    personality
}

fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphabetic()))
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::super::ratings::RatingPoint;
    use super::*;

    fn db() -> Db {
        let db = Db::open_in_memory().unwrap();
        db.seed_rating_map().unwrap();
        db.seed_builtin_bots().unwrap();
        db
    }

    #[test]
    fn every_bot_has_all_three_ratings() {
        let db = db();
        let bots = db.ladder().unwrap();
        assert_eq!(bots.len(), LADDER.len());
        for bot in &bots {
            assert!(!bot.name.is_empty());
            assert!(bot.chesscom >= 100, "{} has no Chess.com rating", bot.name);
            assert!(bot.fide >= 100, "{} has no FIDE rating", bot.name);
            assert_eq!(bot.band(), Band::of(bot.reference_elo));
            assert!(bot.builtin);
        }
    }

    #[test]
    fn the_ladder_covers_every_band_and_the_maximum() {
        let db = db();
        let bots = db.ladder().unwrap();
        for band in Band::ALL {
            let count = bots.iter().filter(|b| b.band() == band).count();
            assert!(count >= 4, "{:?} has only {count} bots", band);
        }
        let max = bots.last().expect("ladder is not empty");
        assert!(max.is_max());
        assert_eq!(max.stockfish_label(), "Max");
        // The maximum is labelled, not turned into an invented exact rating.
        assert_ne!(bots[bots.len() - 2].stockfish_label(), "Max");
    }

    #[test]
    fn ladder_ratings_never_decrease_and_seeding_is_idempotent() {
        let db = db();
        assert_eq!(db.seed_builtin_bots().unwrap(), 0);
        let bots = db.ladder().unwrap();
        for pair in bots.windows(2) {
            assert!(pair[0].reference_elo <= pair[1].reference_elo);
        }
    }

    #[test]
    fn a_calibrated_point_shows_up_on_the_matching_bot() {
        let db = db();
        db.set_rating_point(RatingPoint {
            stockfish: 2400,
            chesscom: 2380,
            fide: 2250,
            calibrated: true,
        })
        .unwrap();
        let bots = db.ladder().unwrap();
        let iron = bots
            .iter()
            .find(|b| b.reference_elo == 2400)
            .expect("the 2400 bot exists");
        assert_eq!(iron.chesscom, 2380);
        assert_eq!(iron.fide, 2250);
        assert!(iron.calibrated);
        assert!(!bots[0].calibrated);
    }

    #[test]
    fn a_bot_can_be_fetched_by_id_for_its_owner_only() {
        let db = db();
        let bots = db.ladder().unwrap();
        let id = bots[0].id;
        let profile = db.profiles().unwrap()[0].id;
        let other = db.create_profile("Second", "Rook").unwrap();

        let found = db.bot(id, profile).unwrap().expect("built-in is shared");
        assert_eq!(found.name, bots[0].name);
        assert!(db.bot(id, other).unwrap().is_some());
        assert!(db.bot(999_999, profile).unwrap().is_none());
    }
}
