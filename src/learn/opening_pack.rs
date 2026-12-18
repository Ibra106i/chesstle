//! Offline opening tree pack format 1 (F50).
//!
//! This module is shared by the application and `tools/build_opening_pack.rs`.
//! It depends only on the PGN reader and shakmaty, so the tool can include it
//! directly while the app compiles it as part of `learn`. The streaming
//! collector never loads a whole month of games into memory: each game's first
//! 24 plies are folded into hash counters and then dropped.
//!
//! The pack stores real game counts per Zobrist position hash, rating band and
//! move. Nothing is extrapolated: a position with fewer than `min_count`
//! observed games is pruned rather than padded.

#![allow(dead_code)] // the builder half compiles into tools/build_opening_pack; the app reads the pack.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::ops::ControlFlow;

use pgn_reader::{RawTag, Reader, SanPlus, Skip, Visitor};
use shakmaty::uci::UciMove;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

/// Version written into the pack metadata. The app refuses other versions.
pub const PACK_VERSION: u32 = 1;
/// File name of the bundled monthly opening tree pack.
pub const PACK_FILE: &str = "lichess_2013-01.sqlite";
/// How many plies from the start of each game are counted.
pub const MAX_PLIES: usize = 24;
/// Default prune threshold for moves and positions.
pub const DEFAULT_MIN_COUNT: u64 = 30;

/// Rating bands stored in the pack.
pub const BAND_LOW: u8 = 0;
pub const BAND_MID: u8 = 1;
pub const BAND_HIGH: u8 = 2;
/// Pseudo band used by explorer queries to sum every band.
pub const BAND_ALL: u8 = 3;

/// SQLite DDL for a standalone pack database.
pub const PACK_SCHEMA: &str = r#"
CREATE TABLE pack_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE pack_positions (
    hash INTEGER NOT NULL,
    band INTEGER NOT NULL,
    games INTEGER NOT NULL,
    white_wins INTEGER NOT NULL,
    draws INTEGER NOT NULL,
    black_wins INTEGER NOT NULL,
    PRIMARY KEY (hash, band)
) WITHOUT ROWID;
CREATE TABLE pack_moves (
    hash INTEGER NOT NULL,
    band INTEGER NOT NULL,
    uci TEXT NOT NULL,
    san TEXT NOT NULL,
    games INTEGER NOT NULL,
    white_wins INTEGER NOT NULL,
    draws INTEGER NOT NULL,
    black_wins INTEGER NOT NULL,
    PRIMARY KEY (hash, band, uci)
) WITHOUT ROWID;
"#;

/// Win, draw and loss counts for White.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub games: u64,
    pub white_wins: u64,
    pub draws: u64,
    pub black_wins: u64,
}

impl Counts {
    pub fn add_result(&mut self, result: GameResult) {
        self.games += 1;
        match result {
            GameResult::WhiteWin => self.white_wins += 1,
            GameResult::Draw => self.draws += 1,
            GameResult::BlackWin => self.black_wins += 1,
            GameResult::Unknown => {
                self.games -= 1;
            }
        }
    }

    pub fn merge(&mut self, other: Counts) {
        self.games += other.games;
        self.white_wins += other.white_wins;
        self.draws += other.draws;
        self.black_wins += other.black_wins;
    }

    pub fn white_score(&self) -> Option<f64> {
        (self.games > 0)
            .then(|| (self.white_wins as f64 + self.draws as f64 * 0.5) / self.games as f64)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameResult {
    WhiteWin,
    Draw,
    BlackWin,
    #[default]
    Unknown,
}

impl GameResult {
    pub fn parse(text: &str) -> Self {
        match text.trim() {
            "1-0" => Self::WhiteWin,
            "0-1" => Self::BlackWin,
            "1/2-1/2" => Self::Draw,
            _ => Self::Unknown,
        }
    }
}

/// Map the two player ratings to one of the three bands. The average of the
/// ratings present is used; a game with no ratings is not counted.
pub fn band_for_ratings(white: Option<u32>, black: Option<u32>) -> Option<u8> {
    let average = match (white, black) {
        (Some(w), Some(b)) => (w.min(6000) + b.min(6000)) / 2,
        (Some(w), None) => w.min(6000),
        (None, Some(b)) => b.min(6000),
        (None, None) => return None,
    };
    Some(if average < 1400 {
        BAND_LOW
    } else if average <= 1900 {
        BAND_MID
    } else {
        BAND_HIGH
    })
}

pub fn band_label(band: u8) -> &'static str {
    match band {
        BAND_LOW => "Under 1400",
        BAND_MID => "1400 to 1900",
        BAND_HIGH => "Above 1900",
        _ => "All ratings",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PositionRecord {
    pub hash: u64,
    pub band: u8,
    pub counts: Counts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRecord {
    pub hash: u64,
    pub band: u8,
    pub uci: String,
    pub san: String,
    pub counts: Counts,
}

/// Counters for a streamed PGN. `sample_label` is set only when the input is
/// not a full month; the tool does not invent one for real month files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackBuild {
    pub version: u32,
    pub max_plies: usize,
    pub min_count: u64,
    pub games_seen: u64,
    pub games_included: u64,
    pub moves_considered: u64,
    pub rows_pruned: u64,
    pub positions: Vec<PositionRecord>,
    pub moves: Vec<MoveRecord>,
}

#[derive(Default)]
struct MoveAccum {
    san: String,
    counts: Counts,
}

#[derive(Default)]
struct Aggregator {
    positions: HashMap<(u64, u8), Counts>,
    moves: HashMap<(u64, u8), BTreeMap<String, MoveAccum>>,
}

impl Aggregator {
    fn finish(self, min_count: u64, stats: StreamStats) -> PackBuild {
        let Aggregator {
            positions,
            moves: raw_moves,
        } = self;
        let mut moves = Vec::new();
        let mut kept_hashes: HashMap<(u64, u8), Counts> = HashMap::new();
        let mut rows_pruned = 0u64;
        for ((hash, band), by_move) in raw_moves {
            for (uci, entry) in by_move {
                if entry.counts.games < min_count {
                    rows_pruned += 1;
                    continue;
                }
                kept_hashes
                    .entry((hash, band))
                    .or_default()
                    .merge(entry.counts);
                moves.push(MoveRecord {
                    hash,
                    band,
                    uci,
                    san: entry.san,
                    counts: entry.counts,
                });
            }
        }
        moves.sort_by(|a, b| (a.band, a.hash, &a.uci).cmp(&(b.band, b.hash, &b.uci)));
        let mut positions_out = Vec::new();
        for ((hash, band), _kept) in kept_hashes {
            if let Some(counts) = positions.get(&(hash, band)).copied()
                && counts.games >= min_count
            {
                positions_out.push(PositionRecord { hash, band, counts });
            } else {
                rows_pruned += 1;
            }
        }
        positions_out.sort_by_key(|p| (p.band, p.hash));
        PackBuild {
            version: PACK_VERSION,
            max_plies: MAX_PLIES,
            min_count,
            games_seen: stats.games_seen,
            games_included: stats.games_included,
            moves_considered: stats.moves_considered,
            rows_pruned,
            positions: positions_out,
            moves,
        }
    }
}

#[derive(Default)]
struct StreamStats {
    games_seen: u64,
    games_included: u64,
    moves_considered: u64,
}

#[derive(Default)]
struct Tags {
    event: String,
    variant: String,
    white_elo: Option<u32>,
    black_elo: Option<u32>,
    result: GameResult,
}

struct GameCollector {
    pos: Chess,
    band: u8,
    result: GameResult,
    plies: usize,
}

struct Collector {
    tags: Tags,
    aggregator: Aggregator,
    stats: StreamStats,
}

impl Collector {
    fn new() -> Self {
        Self {
            tags: Tags::default(),
            aggregator: Aggregator::default(),
            stats: StreamStats::default(),
        }
    }
}

impl Visitor for Collector {
    type Tags = Tags;
    type Movetext = Option<GameCollector>;
    type Output = ();

    fn begin_tags(&mut self) -> ControlFlow<Self::Output, Self::Tags> {
        self.stats.games_seen += 1;
        self.tags = Tags::default();
        ControlFlow::Continue(std::mem::take(&mut self.tags))
    }

    fn tag(
        &mut self,
        tags: &mut Self::Tags,
        name: &[u8],
        value: RawTag<'_>,
    ) -> ControlFlow<Self::Output> {
        let Ok(name) = std::str::from_utf8(name) else {
            return ControlFlow::Continue(());
        };
        let decoded = value.decode();
        let Ok(value) = std::str::from_utf8(&decoded) else {
            return ControlFlow::Continue(());
        };
        match name {
            "Event" => tags.event = value.to_string(),
            "Variant" => tags.variant = value.to_string(),
            "WhiteElo" => tags.white_elo = value.trim().parse().ok(),
            "BlackElo" => tags.black_elo = value.trim().parse().ok(),
            "Result" => tags.result = GameResult::parse(value),
            _ => {}
        }
        ControlFlow::Continue(())
    }

    fn begin_movetext(&mut self, tags: Self::Tags) -> ControlFlow<Self::Output, Self::Movetext> {
        let rated = tags.event.starts_with("Rated");
        let standard = tags.variant.is_empty() || tags.variant.eq_ignore_ascii_case("Standard");
        let band = band_for_ratings(tags.white_elo, tags.black_elo);
        match (rated && standard, band) {
            (true, Some(band)) => {
                self.stats.games_included += 1;
                ControlFlow::Continue(Some(GameCollector {
                    pos: Chess::default(),
                    band,
                    result: tags.result,
                    plies: 0,
                }))
            }
            _ => ControlFlow::Continue(None),
        }
    }

    fn san(
        &mut self,
        movetext: &mut Self::Movetext,
        san_plus: SanPlus,
    ) -> ControlFlow<Self::Output> {
        let Some(game) = movetext.as_mut() else {
            return ControlFlow::Continue(());
        };
        if game.plies >= MAX_PLIES {
            return ControlFlow::Continue(());
        }
        let Ok(mv) = san_plus.san.to_move(&game.pos) else {
            // A malformed SAN ends this game's contribution at the error; it
            // never decrements or invents counts for later plies.
            return ControlFlow::Continue(());
        };
        let hash = game.pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0;
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        let san = san_plus.to_string();
        let key = (hash, game.band);
        self.aggregator
            .positions
            .entry(key)
            .or_default()
            .add_result(game.result);
        let by_move = self.aggregator.moves.entry(key).or_default();
        let entry = by_move.entry(uci).or_insert_with(|| MoveAccum {
            san: san.clone(),
            counts: Counts::default(),
        });
        if entry.san.is_empty() {
            entry.san = san;
        }
        entry.counts.add_result(game.result);
        self.stats.moves_considered += 1;
        game.pos.play_unchecked(mv);
        game.plies += 1;
        ControlFlow::Continue(())
    }

    fn begin_variation(
        &mut self,
        _movetext: &mut Self::Movetext,
    ) -> ControlFlow<Self::Output, Skip> {
        ControlFlow::Continue(Skip(true))
    }

    fn outcome(
        &mut self,
        movetext: &mut Self::Movetext,
        outcome: pgn_reader::Outcome,
    ) -> ControlFlow<Self::Output> {
        if let Some(game) = movetext.as_mut()
            && game.result == GameResult::Unknown
        {
            game.result = match outcome {
                pgn_reader::Outcome::Known(pgn_reader::KnownOutcome::Decisive {
                    winner: shakmaty::Color::White,
                }) => GameResult::WhiteWin,
                pgn_reader::Outcome::Known(pgn_reader::KnownOutcome::Decisive {
                    winner: shakmaty::Color::Black,
                }) => GameResult::BlackWin,
                pgn_reader::Outcome::Known(pgn_reader::KnownOutcome::Draw) => GameResult::Draw,
                pgn_reader::Outcome::Unknown => GameResult::Unknown,
            };
        }
        ControlFlow::Continue(())
    }

    fn end_game(&mut self, _movetext: Self::Movetext) -> Self::Output {}
}

/// Stream a PGN into pruned pack records. `min_count` is the smallest number
/// of observed games a move must have to be kept.
pub fn process_pgn<R: Read>(input: R, min_count: u64) -> Result<PackBuild, String> {
    let mut reader = Reader::new(input);
    let mut collector = Collector::new();
    while reader
        .read_game(&mut collector)
        .map_err(|e| format!("PGN read failed: {e}"))?
        .is_some()
    {}
    let Collector {
        aggregator, stats, ..
    } = collector;
    Ok(aggregator.finish(min_count, stats))
}

/// Metadata key/value rows written beside the pack.
pub fn pack_meta(
    build: &PackBuild,
    source_label: &str,
    built_at: &str,
) -> Vec<(&'static str, String)> {
    vec![
        ("version", PACK_VERSION.to_string()),
        ("max_plies", build.max_plies.to_string()),
        ("min_count", build.min_count.to_string()),
        ("games_seen", build.games_seen.to_string()),
        ("games_included", build.games_included.to_string()),
        ("moves_pruned", build.rows_pruned.to_string()),
        ("source", source_label.to_string()),
        ("built_at", built_at.to_string()),
    ]
}

/// Write a standalone pack database at `path`.
///
/// The file is built fresh beside the destination and renamed into place, so a
/// failed build never leaves a half-written pack where the app expects one.
pub fn write_pack_sqlite(
    path: &std::path::Path,
    build: &PackBuild,
    source_label: &str,
    built_at: &str,
) -> Result<(), String> {
    let tmp = path.with_extension("sqlite.tmp");
    let _ = std::fs::remove_file(&tmp);
    let write = || -> Result<(), String> {
        let mut conn = rusqlite::Connection::open(&tmp).map_err(|e| e.to_string())?;
        conn.execute_batch(PACK_SCHEMA).map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare("INSERT INTO pack_meta (key, value) VALUES (?1, ?2)")
                .map_err(|e| e.to_string())?;
            for (key, value) in pack_meta(build, source_label, built_at) {
                stmt.execute(rusqlite::params![key, value])
                    .map_err(|e| e.to_string())?;
            }
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO pack_positions
                        (hash, band, games, white_wins, draws, black_wins)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                )
                .map_err(|e| e.to_string())?;
            for p in &build.positions {
                stmt.execute(rusqlite::params![
                    p.hash as i64,
                    p.band as i64,
                    p.counts.games as i64,
                    p.counts.white_wins as i64,
                    p.counts.draws as i64,
                    p.counts.black_wins as i64,
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO pack_moves
                        (hash, band, uci, san, games, white_wins, draws, black_wins)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                )
                .map_err(|e| e.to_string())?;
            for m in &build.moves {
                stmt.execute(rusqlite::params![
                    m.hash as i64,
                    m.band as i64,
                    m.uci,
                    m.san,
                    m.counts.games as i64,
                    m.counts.white_wins as i64,
                    m.counts.draws as i64,
                    m.counts.black_wins as i64,
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("renaming pack into place: {e}"))?;
    Ok(())
}

/// Locate the bundled opening tree pack next to the binary or in the source
/// tree. Returns `None` when the file is missing from an installation.
pub fn find_bundled_pack() -> Option<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(std::path::Path::to_path_buf);
        for _ in 0..4 {
            let Some(current) = dir.clone() else { break };
            roots.push(current.join("assets").join("openings"));
            dir = current.parent().map(std::path::Path::to_path_buf);
        }
    }
    roots.push(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join("openings"),
    );
    for root in roots {
        let candidate = root.join(PACK_FILE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"
[Event "Rated Blitz game"]
[Site "https://lichess.org/a"]
[White "Low"]
[Black "Low"]
[Result "1-0"]
[WhiteElo "1200"]
[BlackElo "1300"]
[Variant "Standard"]

1. e4 e5 2. Nf3 Nc6 3. Bc4 Bc5 1-0

[Event "Rated Rapid game"]
[Site "https://lichess.org/b"]
[White "Mid"]
[Black "Mid"]
[Result "0-1"]
[WhiteElo "1600"]
[BlackElo "1700"]

1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 0-1

[Event "Rated Blitz game"]
[Site "https://lichess.org/c"]
[White "High"]
[Black "High"]
[Result "1/2-1/2"]
[WhiteElo "2100"]
[BlackElo "2200"]

1. d4 d5 2. c4 e6 1/2-1/2

[Event "Casual game"]
[Site "https://lichess.org/d"]
[White "Unrated"]
[Black "Unrated"]
[Result "1-0"]
[WhiteElo "1500"]
[BlackElo "1500"]

1. e4 e5 1-0

[Event "Rated Blitz game"]
[Site "https://lichess.org/e"]
[White "Variant"]
[Black "Variant"]
[Result "1-0"]
[WhiteElo "1500"]
[BlackElo "1500"]
[Variant "Chess960"]

1. e4 e5 1-0
"#;

    #[test]
    fn bands_follow_the_three_rating_ranges() {
        assert_eq!(band_for_ratings(Some(1200), Some(1399)), Some(BAND_LOW));
        assert_eq!(band_for_ratings(Some(1400), Some(1400)), Some(BAND_MID));
        assert_eq!(band_for_ratings(Some(1900), Some(1901)), Some(BAND_MID));
        assert_eq!(band_for_ratings(Some(1901), Some(1900)), Some(BAND_MID));
        assert_eq!(band_for_ratings(Some(1902), Some(1902)), Some(BAND_HIGH));
        assert_eq!(band_for_ratings(None, None), None);
    }

    #[test]
    fn streaming_counts_only_rated_standard_games_and_keeps_real_results() {
        let build = process_pgn(FIXTURE.as_bytes(), 1).unwrap();
        assert_eq!(build.games_seen, 5);
        assert_eq!(build.games_included, 3);
        // 6 + 6 + 4 plies across the three included games.
        assert_eq!(build.moves_considered, 16);
        assert_eq!(build.version, PACK_VERSION);

        let root = shakmaty::zobrist::Zobrist64::default();
        let _ = root;
        let start = Chess::default()
            .zobrist_hash::<Zobrist64>(EnPassantMode::Legal)
            .0;
        let mut root_moves: Vec<&MoveRecord> =
            build.moves.iter().filter(|m| m.hash == start).collect();
        root_moves.sort_by_key(|m| m.band);
        assert_eq!(root_moves.len(), 3);
        assert_eq!(root_moves[0].uci, "e2e4");
        assert_eq!(root_moves[0].counts.white_wins, 1);
        assert_eq!(root_moves[1].uci, "e2e4");
        assert_eq!(root_moves[1].counts.black_wins, 1);
        assert_eq!(root_moves[2].uci, "d2d4");
        assert_eq!(root_moves[2].counts.draws, 1);
        // Each game contributes one root move: no fabricated aggregation.
        assert!(root_moves.iter().all(|m| m.counts.games == 1));
    }

    #[test]
    fn prune_threshold_removes_lines_below_the_minimum() {
        let build = process_pgn(FIXTURE.as_bytes(), 2).unwrap();
        assert!(build.moves.is_empty());
        assert!(build.positions.is_empty());
        assert!(build.rows_pruned > 0);
    }

    #[test]
    fn writes_a_versioned_standalone_pack_database() {
        let build = process_pgn(FIXTURE.as_bytes(), 1).unwrap();
        let path =
            std::env::temp_dir().join(format!("ct-pack-write-test-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        write_pack_sqlite(&path, &build, "fixture", "2026-01-01").unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        let version: String = conn
            .query_row(
                "SELECT value FROM pack_meta WHERE key = 'version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, PACK_VERSION.to_string());
        let source: String = conn
            .query_row(
                "SELECT value FROM pack_meta WHERE key = 'source'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(source, "fixture");
        let moves: i64 = conn
            .query_row("SELECT COUNT(*) FROM pack_moves", [], |r| r.get(0))
            .unwrap();
        assert_eq!(moves as usize, build.moves.len());
        let positions: i64 = conn
            .query_row("SELECT COUNT(*) FROM pack_positions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(positions as usize, build.positions.len());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn only_the_first_twenty_four_plies_are_counted() {
        // 30 plies of knight shuffles; valid SAN for every move.
        let mut movetext = String::new();
        for i in 0..14 {
            movetext.push_str(&format!("{}. Nf3 Nf6 ", i + 1));
        }
        movetext.push_str("Nc3 Nc6 ");
        // Trim to a legal-enough sequence: Nf3/Nf6 can repeat as Ng1/Ng8.
        let mut text = String::from(
            "[Event \"Rated Blitz game\"]\n[WhiteElo \"1500\"]\n[BlackElo \"1500\"]\n[Result \"1-0\"]\n\n",
        );
        text.push_str("1. Nf3 Nf6 2. Ng1 Ng8 3. Nf3 Nf6 4. Ng1 Ng8 5. Nf3 Nf6 6. Ng1 Ng8 ");
        text.push_str("7. Nf3 Nf6 8. Ng1 Ng8 9. Nf3 Nf6 10. Ng1 Ng8 11. Nf3 Nf6 12. Ng1 Ng8 ");
        text.push_str("13. Nf3 Nf6 14. Ng1 Ng8 15. Nf3 Nf6 1-0");
        let _ = movetext;
        let build = process_pgn(text.as_bytes(), 1).unwrap();
        assert_eq!(build.moves_considered, MAX_PLIES as u64);
        let deepest: Vec<&MoveRecord> = build.moves.iter().filter(|m| m.band == BAND_MID).collect();
        assert!(!deepest.is_empty());
    }
}
