//! Repertoire builder (F41).
//!
//! The builder is pure: it takes a named opening family, a rating band and a
//! statistics lookup, and returns a deterministic tree plus the drillable
//! lines. Nothing here touches the database or the engine; the screen feeds it
//! real pack statistics and caches the coach's evaluations around it.
//!
//! Rules from the specification, applied identically at every position:
//! - the player's own side gets the most popular move whose win percentage is
//!   within 8 points of the best move;
//! - opponent replies are taken most popular first until at least 90% of the
//!   position's games are covered, capped at four replies;
//! - the tree stops at 14 plies by default;
//! - positions that have no pack games, no qualifying own move, or too little
//!   opponent coverage are flagged as gaps rather than filled with guesses.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{Chess, EnPassantMode, Position};

use crate::data::openings::{OpeningStatMove, OpeningStats};

/// Default depth of a built repertoire, in plies from the start position.
pub const DEFAULT_DEPTH: usize = 14;
/// A move is playable for the player's side when it is within this share of
/// the best win percentage (8 percentage points).
pub const OWN_SIDE_MARGIN: f64 = 0.08;
/// Opponent replies cover at least this share of the position's games.
pub const OPPONENT_COVER: f64 = 0.90;
/// Never more than four opponent replies at one position.
pub const MAX_OPPONENT_REPLIES: usize = 4;
/// Reviewed moves losing more than this share of expected score are suggested
/// as repertoire changes.
pub const SUGGEST_WIN_LOSS: f64 = 0.10;

/// Which side the player drills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerColour {
    White,
    Black,
}

impl PlayerColour {
    pub fn key(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Black => "black",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::White => "White",
            Self::Black => "Black",
        }
    }

    #[allow(dead_code)] // key parser paired with key(); exercised by tests.
    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "white" => Some(Self::White),
            "black" => Some(Self::Black),
            _ => None,
        }
    }
}

/// Everything the builder needs to produce a tree.
#[derive(Clone, Debug)]
pub struct BuildRequest<'a> {
    pub colour: PlayerColour,
    pub family: &'a str,
    pub eco: Option<&'a str>,
    /// The defining line of the opening family, in UCI.
    pub family_moves: &'a [String],
    pub band: u8,
    pub max_depth: usize,
    pub own_margin: f64,
    pub opponent_cover: f64,
    pub max_opponent_replies: usize,
}

impl<'a> BuildRequest<'a> {
    pub fn new(colour: PlayerColour, family: &'a str, family_moves: &'a [String]) -> Self {
        Self {
            colour,
            family,
            eco: None,
            family_moves,
            band: crate::learn::opening_pack::BAND_MID,
            max_depth: DEFAULT_DEPTH,
            own_margin: OWN_SIDE_MARGIN,
            opponent_cover: OPPONENT_COVER,
            max_opponent_replies: MAX_OPPONENT_REPLIES,
        }
    }
}

/// One edge in the built tree.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireEdge {
    pub uci: String,
    pub san: String,
    pub games: u64,
    /// Win percentage for the player's colour, 0.0–1.0.
    pub win_pct: f64,
    pub own_move: bool,
}

/// One position in the built tree.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireNode {
    pub ply: usize,
    pub hash: u64,
    /// FEN of the position, used to request background coach evaluations.
    pub fen: String,
    pub moves: Vec<RepertoireEdge>,
    pub gap: bool,
    pub gap_reason: Option<String>,
}

/// A drillable line from the start position to a leaf.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltLine {
    pub moves: Vec<String>,
    pub name: String,
    pub eco: Option<String>,
}

/// A gap flagged during the build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub ply: usize,
    pub hash: u64,
    pub reason: String,
}

/// Result of a build.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltRepertoire {
    pub colour: PlayerColour,
    pub family: String,
    pub eco: Option<String>,
    pub band: u8,
    pub max_depth: usize,
    pub nodes: Vec<RepertoireNode>,
    pub lines: Vec<BuiltLine>,
    pub gaps: Vec<Gap>,
}

impl BuiltRepertoire {
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
}

fn start_position() -> Chess {
    Chess::default()
}

fn position_hash(pos: &Chess) -> u64 {
    pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
}

fn apply_uci(pos: &Chess, uci: &str) -> Option<Chess> {
    let mv = UciMove::from_ascii(uci.trim().as_bytes())
        .ok()?
        .to_move(pos)
        .ok()?;
    let mut next = pos.clone();
    next.play_unchecked(mv);
    Some(next)
}

/// The player's win percentage for a move's White-relative result.
pub fn player_win_pct(mv: &OpeningStatMove, colour: PlayerColour) -> f64 {
    let white = mv.white_score();
    match colour {
        PlayerColour::White => white,
        PlayerColour::Black => 1.0 - white,
    }
}

/// The player's best move: the most popular move within `margin` of the best
/// win percentage. Ties break by UCI text so the result is deterministic.
pub fn choose_own_move(
    stats: &OpeningStats,
    colour: PlayerColour,
    margin: f64,
) -> Option<&OpeningStatMove> {
    if stats.moves.is_empty() {
        return None;
    }
    let best_win = stats
        .moves
        .iter()
        .map(|m| player_win_pct(m, colour))
        .fold(f64::NEG_INFINITY, f64::max);
    let mut best: Option<(&OpeningStatMove, f64)> = None;
    for mv in &stats.moves {
        let win = player_win_pct(mv, colour);
        if win + 1e-9 < best_win - margin {
            continue;
        }
        let take = match best {
            None => true,
            Some((old, _)) => {
                (mv.games, std::cmp::Reverse(mv.uci.as_str()))
                    > (old.games, std::cmp::Reverse(old.uci.as_str()))
            }
        };
        if take {
            best = Some((mv, win));
        }
    }
    best.map(|(mv, _)| mv)
}

/// Opponent replies: most popular first until the requested coverage of the
/// position's total games is reached, capped at `max_replies`.
pub fn opponent_replies(
    stats: &OpeningStats,
    max_replies: usize,
    cover: f64,
) -> (Vec<OpeningStatMove>, bool) {
    let mut sorted: Vec<&OpeningStatMove> = stats.moves.iter().collect();
    sorted.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.uci.cmp(&b.uci)));
    let total = stats.games.max(1) as f64;
    let cap = max_replies.max(1).min(sorted.len());
    let mut picked: Vec<OpeningStatMove> = Vec::new();
    let mut games = 0u64;
    for mv in sorted.into_iter().take(cap) {
        picked.push(mv.clone());
        games += mv.games;
        if games as f64 / total >= cover - 1e-9 {
            break;
        }
    }
    let short = (games as f64 / total + 1e-9 < cover) && picked.len() < stats.moves.len();
    (picked, short)
}

#[allow(clippy::too_many_arguments)] // recursion carries the tree context.
fn expand(
    pos: &Chess,
    history: &mut Vec<String>,
    band: u8,
    req: &BuildRequest<'_>,
    stats: &dyn Fn(u64) -> OpeningStats,
    nodes: &mut Vec<RepertoireNode>,
    lines: &mut Vec<BuiltLine>,
    gaps: &mut Vec<Gap>,
    path: &mut Vec<u64>,
) {
    let ply = history.len();
    let hash = position_hash(pos);
    let side = req.colour;
    let to_move = pos.turn();
    let own_turn = (to_move == shakmaty::Color::White) == (side == PlayerColour::White);

    if ply >= req.max_depth {
        lines.push(BuiltLine {
            moves: history.clone(),
            name: req.family.to_string(),
            eco: req.eco.map(str::to_string),
        });
        return;
    }

    // A repeated position along one line would loop forever if the pack had a
    // cycle; stop that branch and treat it as a leaf.
    if path.contains(&hash) {
        lines.push(BuiltLine {
            moves: history.clone(),
            name: req.family.to_string(),
            eco: req.eco.map(str::to_string),
        });
        return;
    }

    let st = stats(hash);
    let node_index = nodes.len();
    nodes.push(RepertoireNode {
        ply,
        hash,
        fen: Fen::from_position(pos, EnPassantMode::Legal).to_string(),
        moves: Vec::new(),
        gap: false,
        gap_reason: None,
    });

    if st.games == 0 || st.moves.is_empty() {
        let reason = format!(
            "No games in the {} band for this position.",
            crate::learn::opening_pack::band_label(band)
        );
        nodes[node_index].gap = true;
        nodes[node_index].gap_reason = Some(reason.clone());
        gaps.push(Gap { ply, hash, reason });
        lines.push(BuiltLine {
            moves: history.clone(),
            name: req.family.to_string(),
            eco: req.eco.map(str::to_string),
        });
        return;
    }

    if own_turn {
        let Some(mv) = choose_own_move(&st, side, req.own_margin) else {
            let reason = "No own move within 8 win% of the best move.".to_string();
            nodes[node_index].gap = true;
            nodes[node_index].gap_reason = Some(reason.clone());
            gaps.push(Gap { ply, hash, reason });
            lines.push(BuiltLine {
                moves: history.clone(),
                name: req.family.to_string(),
                eco: req.eco.map(str::to_string),
            });
            return;
        };
        let win = player_win_pct(mv, side);
        let edge = RepertoireEdge {
            uci: mv.uci.clone(),
            san: mv.san.clone(),
            games: mv.games,
            win_pct: win,
            own_move: true,
        };
        nodes[node_index].moves.push(edge);
        let Some(next) = apply_uci(pos, &mv.uci) else {
            let reason = format!("Book move {} is not legal here.", mv.uci);
            nodes[node_index].gap = true;
            nodes[node_index].gap_reason = Some(reason.clone());
            gaps.push(Gap { ply, hash, reason });
            lines.push(BuiltLine {
                moves: history.clone(),
                name: req.family.to_string(),
                eco: req.eco.map(str::to_string),
            });
            return;
        };
        history.push(mv.uci.clone());
        path.push(hash);
        expand(&next, history, band, req, stats, nodes, lines, gaps, path);
        path.pop();
        history.pop();
        return;
    }

    let base_ply = ply;
    let (replies, short) = opponent_replies(&st, req.max_opponent_replies, req.opponent_cover);
    if short {
        let reason = format!(
            "Opponent replies cover less than {:.0}% within {} moves.",
            req.opponent_cover * 100.0,
            req.max_opponent_replies
        );
        nodes[node_index].gap = true;
        nodes[node_index].gap_reason = Some(reason.clone());
        gaps.push(Gap {
            ply: base_ply,
            hash,
            reason,
        });
    }
    let mut edges = Vec::with_capacity(replies.len());
    for mv in &replies {
        edges.push(RepertoireEdge {
            uci: mv.uci.clone(),
            san: mv.san.clone(),
            games: mv.games,
            win_pct: player_win_pct(mv, side),
            own_move: false,
        });
    }
    nodes[node_index].moves = edges;
    let mut any = false;
    for mv in &replies {
        if let Some(next) = apply_uci(pos, &mv.uci) {
            any = true;
            history.push(mv.uci.clone());
            path.push(hash);
            expand(&next, history, band, req, stats, nodes, lines, gaps, path);
            path.pop();
            history.pop();
        }
    }
    if !any {
        lines.push(BuiltLine {
            moves: history.clone(),
            name: req.family.to_string(),
            eco: req.eco.map(str::to_string),
        });
    }
}

/// Build a repertoire tree for one family and colour from a statistics lookup.
///
/// The family's defining line is the root prefix of every produced line. The
/// expansion starts at the position after that prefix; if any prefix move is
/// illegal the result is empty with a gap at the root.
pub fn build_repertoire(
    req: &BuildRequest<'_>,
    stats: &dyn Fn(u64) -> OpeningStats,
) -> BuiltRepertoire {
    let mut empty = BuiltRepertoire {
        colour: req.colour,
        family: req.family.to_string(),
        eco: req.eco.map(str::to_string),
        band: req.band,
        max_depth: req.max_depth,
        nodes: Vec::new(),
        lines: Vec::new(),
        gaps: Vec::new(),
    };
    let mut pos = start_position();
    for uci in req.family_moves {
        match apply_uci(&pos, uci) {
            Some(next) => pos = next,
            None => {
                empty.gaps.push(Gap {
                    ply: 0,
                    hash: position_hash(&pos),
                    reason: format!("Family move {uci} is not legal."),
                });
                return empty;
            }
        }
    }
    let mut history = req.family_moves.to_vec();
    let mut nodes = Vec::new();
    let mut lines = Vec::new();
    let mut gaps = Vec::new();
    let mut path = Vec::new();
    expand(
        &pos,
        &mut history,
        req.band,
        req,
        stats,
        &mut nodes,
        &mut lines,
        &mut gaps,
        &mut path,
    );
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut deduped = Vec::new();
    for line in lines {
        let key = line.moves.join(" ");
        if seen.insert(key, 0).is_none() {
            deduped.push(line);
        }
    }
    deduped.sort_by(|a, b| {
        a.moves
            .len()
            .cmp(&b.moves.len())
            .then_with(|| a.moves.cmp(&b.moves))
    });
    empty.nodes = nodes;
    empty.lines = deduped;
    empty.gaps = gaps;
    empty
}

/// The nearest rating band for a player's own rating. Missing ratings default
/// to the middle band so the builder never invents a low or high band.
pub fn nearest_band(rating: Option<u32>) -> u8 {
    use crate::learn::opening_pack::{BAND_HIGH, BAND_LOW, BAND_MID};
    match rating {
        None => BAND_MID,
        Some(r) if r < 1400 => BAND_LOW,
        Some(r) if r <= 1900 => BAND_MID,
        Some(_) => BAND_HIGH,
    }
}

/// A reviewed move that left the player's repertoire book and lost ground.
#[derive(Clone, Debug, PartialEq)]
pub struct ReviewedMove {
    pub game_id: i64,
    pub game_label: String,
    pub ply: usize,
    pub san: String,
    pub uci: String,
    pub win_loss: f64,
    /// UCI moves before this move in the game.
    pub prefix: Vec<String>,
}

/// A suggested repertoire change from a reviewed game.
#[derive(Clone, Debug, PartialEq)]
pub struct RepertoireSuggestion {
    pub game_id: i64,
    pub game_label: String,
    pub ply: usize,
    pub played_san: String,
    pub win_loss: f64,
    pub line_id: i64,
    pub line_name: String,
    pub book_uci: String,
    pub book_san: String,
}

/// A drillable line from the database, trimmed to what suggestions need.
#[derive(Clone, Debug, PartialEq)]
pub struct BookLineRef {
    pub id: i64,
    pub name: String,
    /// UCI moves from move 0.
    pub moves: Vec<String>,
    /// SAN for each UCI move, replayed the same way the trainer shows it.
    pub sans: Vec<String>,
}

impl BookLineRef {
    pub fn from_ucis(id: i64, name: String, moves: Vec<String>) -> Self {
        let mut game = crate::chess_core::Game::new();
        let mut sans = Vec::with_capacity(moves.len());
        for uci in &moves {
            match game.play_uci(uci) {
                Ok(entry) => sans.push(entry.san.clone()),
                Err(_) => {
                    sans.clear();
                    break;
                }
            }
        }
        Self {
            id,
            name,
            moves,
            sans,
        }
    }
}

/// Turn reviewed mistakes into repertoire suggestions.
///
/// A suggestion is produced only when the move's position prefix matches a
/// repertoire line, the played move differs from the book move at that ply
/// (leaving the book) and the move lost more than `threshold` expected score.
/// Results are ordered most costly first, then by game and ply.
pub fn suggest_changes(
    reviewed: &[ReviewedMove],
    lines: &[BookLineRef],
    threshold: f64,
) -> Vec<RepertoireSuggestion> {
    let mut out = Vec::new();
    for mv in reviewed {
        if mv.win_loss <= threshold {
            continue;
        }
        for line in lines {
            if line.moves.len() <= mv.ply || line.sans.len() <= mv.ply {
                continue;
            }
            if line.moves[..mv.ply] != mv.prefix[..] {
                continue;
            }
            let book_uci = &line.moves[mv.ply];
            if book_uci == &mv.uci {
                continue;
            }
            out.push(RepertoireSuggestion {
                game_id: mv.game_id,
                game_label: mv.game_label.clone(),
                ply: mv.ply,
                played_san: mv.san.clone(),
                win_loss: mv.win_loss,
                line_id: line.id,
                line_name: line.name.clone(),
                book_uci: book_uci.clone(),
                book_san: line.sans[mv.ply].clone(),
            });
            break;
        }
    }
    out.sort_by(|a, b| {
        b.win_loss
            .partial_cmp(&a.win_loss)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.game_id.cmp(&b.game_id))
            .then_with(|| a.ply.cmp(&b.ply))
            .then_with(|| a.book_uci.cmp(&b.book_uci))
    });
    out
}

/// Export the built repertoire as a PGN with one game per line.
pub fn export_pgn(repertoire: &BuiltRepertoire) -> String {
    let mut out = String::new();
    for (index, line) in repertoire.lines.iter().enumerate() {
        let mut game = crate::chess_core::Game::new();
        let mut valid = true;
        for uci in &line.moves {
            if game.play_uci(uci).is_err() {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }
        out.push_str(&format!(
            "[Event \"{} repertoire\"]\n[Site \"Chesstle\"]\n[Game \"{}\"]\n[White \"{}\"]\n[Black \"{}\"]\n[Result \"*\"]\n\n",
            repertoire.family,
            index + 1,
            if repertoire.colour == PlayerColour::White { "Player" } else { "Opponent" },
            if repertoire.colour == PlayerColour::White { "Opponent" } else { "Player" },
        ));
        let sans: Vec<&str> = game.entries().iter().map(|e| e.san.as_str()).collect();
        for (i, chunk) in sans.chunks(2).enumerate() {
            out.push_str(&format!("{}.", i + 1));
            for san in chunk {
                out.push(' ');
                out.push_str(san);
            }
            out.push(' ');
        }
        out.push_str("*\n\n");
    }
    out
}

/// Export a small `.course` manifest stub describing the repertoire lines.
pub fn export_course_manifest(repertoire: &BuiltRepertoire) -> String {
    let lessons: Vec<serde_json::Value> = repertoire
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            serde_json::json!({
                "ordinal": i + 1,
                "kind": "find",
                "title": format!("{} line {}", repertoire.family, i + 1),
                "plies": line.moves.len(),
                "moves": line.moves,
            })
        })
        .collect();
    let manifest = serde_json::json!({
        "format": "chesstle.course",
        "version": 1,
        "title": format!("{} repertoire", repertoire.family),
        "colour": repertoire.colour.key(),
        "family": repertoire.family,
        "eco": repertoire.eco,
        "band": repertoire.band,
        "stub": true,
        "lessons": lessons,
    });
    serde_json::to_string_pretty(&manifest).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::opening_pack::{BAND_HIGH, BAND_LOW, BAND_MID};

    fn mv(uci: &str, san: &str, games: u64, white_wins: u64, draws: u64) -> OpeningStatMove {
        OpeningStatMove {
            uci: uci.into(),
            san: san.into(),
            games,
            white_wins,
            draws,
            black_wins: games - white_wins - draws,
        }
    }

    fn stats(moves: Vec<OpeningStatMove>) -> OpeningStats {
        let mut s = OpeningStats {
            moves,
            ..OpeningStats::default()
        };
        for m in &s.moves {
            s.games += m.games;
            s.white_wins += m.white_wins;
            s.draws += m.draws;
            s.black_wins += m.black_wins;
        }
        s
    }

    fn hash_after(ucis: &[&str]) -> u64 {
        let mut pos = Chess::default();
        for uci in ucis {
            pos = apply_uci(&pos, uci).expect("legal fixture move");
        }
        position_hash(&pos)
    }

    #[test]
    fn own_side_takes_the_most_popular_move_within_eight_points() {
        let st = stats(vec![
            mv("e2e4", "e4", 1000, 550, 100),  // 60% white score
            mv("d2d4", "d4", 5000, 2600, 100), // 53% white score, within 8 points
            mv("c2c4", "c4", 400, 200, 40),    // 55% but fewer games than e4
        ]);
        let chosen = choose_own_move(&st, PlayerColour::White, OWN_SIDE_MARGIN).unwrap();
        assert_eq!(chosen.uci, "d2d4");
        // A move far below the best is excluded even if it is more popular.
        let st = stats(vec![
            mv("e2e4", "e4", 100, 80, 0),   // 80%
            mv("a2a3", "a3", 9000, 300, 0), // 33%
        ]);
        let chosen = choose_own_move(&st, PlayerColour::White, OWN_SIDE_MARGIN).unwrap();
        assert_eq!(chosen.uci, "e2e4");
        // From Black's point of view the win percentage is inverted.
        let st = stats(vec![
            mv("e7e5", "e5", 100, 20, 0), // White 20%, Black 80%
            mv("c7c5", "c5", 90, 10, 0),  // White 11.1%, Black 88.9%
        ]);
        let chosen = choose_own_move(&st, PlayerColour::Black, OWN_SIDE_MARGIN).unwrap();
        assert_eq!(chosen.uci, "c7c5");
    }

    #[test]
    fn opponent_replies_cover_ninety_percent_and_cap_at_four() {
        let st = stats(vec![
            mv("a7a6", "a6", 50, 20, 10),
            mv("b7b6", "b6", 10, 5, 0),
            mv("c7c6", "c6", 10, 5, 0),
            mv("d7d6", "d6", 10, 5, 0),
            mv("e7e6", "e6", 10, 5, 0),
            mv("g7g6", "g6", 10, 5, 0),
        ]);
        let (replies, short) = opponent_replies(&st, MAX_OPPONENT_REPLIES, OPPONENT_COVER);
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0].uci, "a7a6");
        assert!(short, "only 80 of 100 games are covered by four replies");
        // Enough replies to reach 90% stops early.
        let st = stats(vec![
            mv("e7e5", "e5", 60, 25, 10),
            mv("c7c5", "c5", 30, 15, 5),
            mv("e7e6", "e6", 10, 5, 0),
        ]);
        let (replies, short) = opponent_replies(&st, MAX_OPPONENT_REPLIES, OPPONENT_COVER);
        assert_eq!(replies.len(), 2);
        assert!(!short);
    }

    #[test]
    fn builder_is_deterministic_and_respects_the_depth_limit() {
        let root = hash_after(&[]);
        let after_e4 = hash_after(&["e2e4"]);
        let mut map = HashMap::new();
        map.insert(
            root,
            stats(vec![
                mv("e2e4", "e4", 900, 400, 200),
                mv("d2d4", "d4", 800, 350, 200),
            ]),
        );
        map.insert(
            after_e4,
            stats(vec![
                mv("e7e5", "e5", 700, 300, 180),
                mv("c7c5", "c5", 200, 100, 50),
            ]),
        );
        let lookup = |h: u64| map.get(&h).cloned().unwrap_or_default();
        let mut req = BuildRequest::new(PlayerColour::White, "King's Pawn", &[]);
        req.band = BAND_MID;
        req.max_depth = 2;
        let first = build_repertoire(&req, &lookup);
        let second = build_repertoire(&req, &lookup);
        assert_eq!(first, second);
        assert!(!first.lines.is_empty());
        assert!(first.lines.iter().all(|l| l.moves.len() <= 2));
        // White's first move is the most popular within margin (e4).
        assert_eq!(first.nodes[0].moves[0].uci, "e2e4");
        assert!(first.nodes[0].moves[0].own_move);
    }

    #[test]
    fn builder_starts_from_the_family_line_and_flags_empty_positions() {
        let after_italian = hash_after(&["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]);
        let empty = |_h: u64| OpeningStats::default();
        let family: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let mut req = BuildRequest::new(PlayerColour::White, "Italian Game", &family);
        req.eco = Some("C50");
        let built = build_repertoire(&req, &empty);
        assert_eq!(built.lines.len(), 1);
        assert_eq!(built.lines[0].moves, family);
        assert_eq!(built.lines[0].eco.as_deref(), Some("C50"));
        assert_eq!(built.gaps.len(), 1);
        assert_eq!(built.gaps[0].ply, 5);
        assert_eq!(built.gaps[0].hash, after_italian);
        assert!(built.nodes[0].gap);
    }

    #[test]
    fn nearest_band_picks_low_mid_or_high_without_inventing_stats() {
        assert_eq!(nearest_band(Some(900)), BAND_LOW);
        assert_eq!(nearest_band(Some(1700)), BAND_MID);
        assert_eq!(nearest_band(Some(2400)), BAND_HIGH);
        assert_eq!(nearest_band(None), BAND_MID);
    }

    #[test]
    fn suggestions_only_fire_when_leaving_the_book_with_a_big_loss() {
        let line = BookLineRef::from_ucis(
            7,
            "Italian".into(),
            vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
        );
        let reviewed = vec![
            ReviewedMove {
                game_id: 1,
                game_label: "Game one".into(),
                ply: 2,
                san: "Bc4".into(),
                uci: "f1c4".into(),
                win_loss: 0.21,
                prefix: vec!["e2e4".into(), "e7e5".into()],
            },
            ReviewedMove {
                game_id: 2,
                game_label: "Game two".into(),
                ply: 2,
                san: "Bc4".into(),
                uci: "f1c4".into(),
                win_loss: 0.05,
                prefix: vec!["e2e4".into(), "e7e5".into()],
            },
            ReviewedMove {
                game_id: 3,
                game_label: "Game three".into(),
                ply: 2,
                san: "Nf3".into(),
                uci: "g1f3".into(),
                win_loss: 0.30,
                prefix: vec!["e2e4".into(), "e7e5".into()],
            },
            ReviewedMove {
                game_id: 4,
                game_label: "Game four".into(),
                ply: 2,
                san: "Nc3".into(),
                uci: "b1c3".into(),
                win_loss: 0.25,
                prefix: vec!["d2d4".into(), "d7d5".into()],
            },
        ];
        let suggestions = suggest_changes(&reviewed, &[line], SUGGEST_WIN_LOSS);
        assert_eq!(suggestions.len(), 1);
        assert_eq!(suggestions[0].game_id, 1);
        assert_eq!(suggestions[0].book_uci, "g1f3");
        assert_eq!(suggestions[0].book_san, "Nf3");
        assert!((suggestions[0].win_loss - 0.21).abs() < 1e-9);
    }

    #[test]
    fn exports_pgn_lines_and_a_course_manifest_stub() {
        let root = hash_after(&[]);
        let mut map = HashMap::new();
        map.insert(
            root,
            stats(vec![
                mv("e2e4", "e4", 500, 250, 100),
                mv("d2d4", "d4", 100, 50, 20),
            ]),
        );
        let lookup = |h: u64| map.get(&h).cloned().unwrap_or_default();
        let mut req = BuildRequest::new(PlayerColour::White, "Open games", &[]);
        req.max_depth = 1;
        let built = build_repertoire(&req, &lookup);
        let pgn = export_pgn(&built);
        assert!(pgn.contains("[Event \"Open games repertoire\"]"));
        assert!(pgn.contains("1. e4 *"));
        let manifest = export_course_manifest(&built);
        let parsed: serde_json::Value = serde_json::from_str(&manifest).unwrap();
        assert_eq!(parsed["format"], "chesstle.course");
        assert_eq!(parsed["stub"], true);
        assert!(!parsed["lessons"].as_array().unwrap().is_empty());
    }
}
