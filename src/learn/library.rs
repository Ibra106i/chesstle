//! Shipped opening library (F39), parsed from the CC0 `chess-openings` TSVs.
//!
//! Import and parsing run off the interface thread. The resulting in-memory
//! index answers exact move-order lookups and transpositions by Zobrist hash;
//! the database copy is what survives between sessions.

use std::collections::HashMap;
use std::time::Instant;

use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::zobrist::Zobrist64;
use shakmaty::{CastlingMode, Chess, EnPassantMode, Position};

use crate::data::openings::OpeningLibraryRow;

/// The five CC0 TSV files shipped with the application.
pub const EMBEDDED_TSV: [(&str, &str); 5] = [
    ("a.tsv", include_str!("../../assets/openings/a.tsv")),
    ("b.tsv", include_str!("../../assets/openings/b.tsv")),
    ("c.tsv", include_str!("../../assets/openings/c.tsv")),
    ("d.tsv", include_str!("../../assets/openings/d.tsv")),
    ("e.tsv", include_str!("../../assets/openings/e.tsv")),
];

/// Parse one opened TSV file: `eco`, `name`, `pgn` separated by tabs.
pub fn parse_tsv(text: &str) -> (Vec<OpeningLibraryRow>, usize) {
    let mut rows = Vec::new();
    let mut skipped = 0usize;
    for (line_no, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let mut cols = line.split('\t');
        let Some(eco) = cols.next() else {
            skipped += 1;
            continue;
        };
        let Some(name) = cols.next() else {
            skipped += 1;
            continue;
        };
        let Some(pgn) = cols.next() else {
            skipped += 1;
            continue;
        };
        if line_no == 0 && eco.eq_ignore_ascii_case("eco") && name == "name" {
            continue;
        }
        match parse_san_line(eco, name, pgn) {
            Some(row) => rows.push(row),
            None => skipped += 1,
        }
    }
    (rows, skipped)
}

/// Replay a SAN movetext line into UCI moves and its final position hash.
pub fn parse_san_line(eco: &str, name: &str, pgn: &str) -> Option<OpeningLibraryRow> {
    let mut pos = Chess::default();
    let mut moves = Vec::new();
    for token in pgn.split_whitespace() {
        let token = token.trim();
        if token.is_empty()
            || token.contains('.')
            || matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*")
            || token.starts_with('{')
            || token.starts_with(';')
        {
            continue;
        }
        let clean = token.trim_end_matches(['!', '?']);
        let san = SanPlus::from_ascii(clean.as_bytes()).ok()?;
        let mv = san.san.to_move(&pos).ok()?;
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        moves.push(uci);
        pos.play_unchecked(mv);
    }
    if moves.is_empty() {
        return None;
    }
    let hash = pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0;
    let plies = moves.len();
    Some(OpeningLibraryRow {
        eco: eco.trim().to_string(),
        name: name.trim().to_string(),
        pgn: pgn.trim().to_string(),
        moves,
        hash,
        plies,
    })
}

/// Replay a PGN movetext into `(uci, san)` pairs for every legal move.
///
/// Bracketed tag lines, comments and result tokens are skipped. Returns the
/// moves replayed so far if a later token cannot be parsed, so a partially
/// corrupt score is still usable up to the corruption.
pub fn replay_movetext(pgn: &str) -> Vec<(String, String)> {
    let mut pos = Chess::default();
    let mut out = Vec::new();
    for raw in pgn.split_whitespace() {
        let token = raw.trim();
        if token.is_empty()
            || token.starts_with('[')
            || token.starts_with(']')
            || token.starts_with('{')
            || token.starts_with(';')
            || token.starts_with('$')
        {
            continue;
        }
        if matches!(token, "1-0" | "0-1" | "1/2-1/2" | "*") {
            continue;
        }
        let token = token.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
        if token.is_empty() {
            continue;
        }
        let clean = token.trim_end_matches(['!', '?']);
        let Ok(san) = SanPlus::from_ascii(clean.as_bytes()) else {
            break;
        };
        let Ok(mv) = san.san.to_move(&pos) else {
            break;
        };
        let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
        out.push((uci, san.san.to_string()));
        pos.play_unchecked(mv);
    }
    out
}

/// Parse all embedded TSV files. Returns the combined rows and the skipped
/// row count so an import can report failures rather than hiding them.
pub fn load_embedded() -> (Vec<OpeningLibraryRow>, usize) {
    let mut rows = Vec::new();
    let mut skipped = 0;
    for (_, text) in EMBEDDED_TSV {
        let (mut part, bad) = parse_tsv(text);
        rows.append(&mut part);
        skipped += bad;
    }
    (rows, skipped)
}

/// In-memory lookup index over the imported library.
#[derive(Clone, Debug, Default)]
pub struct OpeningLibrary {
    rows: Vec<OpeningLibraryRow>,
    by_moves: HashMap<String, usize>,
    by_hash: HashMap<u64, usize>,
}

impl OpeningLibrary {
    pub fn build(rows: Vec<OpeningLibraryRow>) -> Self {
        let mut by_moves = HashMap::with_capacity(rows.len());
        let mut by_hash: HashMap<u64, usize> = HashMap::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            by_moves.insert(row.moves.join(" "), index);
            let replace = match by_hash.get(&row.hash) {
                None => true,
                Some(&old) => {
                    let old_row = &rows[old];
                    (row.plies, &row.eco, &row.name) > (old_row.plies, &old_row.eco, &old_row.name)
                }
            };
            if replace {
                by_hash.insert(row.hash, index);
            }
        }
        Self {
            rows,
            by_moves,
            by_hash,
        }
    }

    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn rows(&self) -> &[OpeningLibraryRow] {
        &self.rows
    }

    /// Deepest named line whose complete move order is a prefix of `history`.
    pub fn identify(&self, history: &[String]) -> Option<&OpeningLibraryRow> {
        let typed: Vec<&str> = history.iter().map(String::as_str).collect();
        for len in (1..=typed.len().min(64)).rev() {
            let key = typed[..len].join(" ");
            if let Some(&index) = self.by_moves.get(&key) {
                return self.rows.get(index);
            }
        }
        None
    }

    /// Direct position lookup used for transpositions: a position reached by
    /// a different move order still resolves through its Zobrist hash.
    pub fn by_hash(&self, hash: u64) -> Option<&OpeningLibraryRow> {
        self.by_hash.get(&hash).and_then(|&i| self.rows.get(i))
    }

    /// Name the current position, preferring the exact move order when there
    /// is one and falling back to the same position reached by transposition.
    pub fn name_for_position(&self, history: &[String], hash: u64) -> Option<&OpeningLibraryRow> {
        self.identify(history).or_else(|| self.by_hash(hash))
    }

    /// Distinct named families for the repertoire builder. A family is an
    /// opening name; lines with the same name keep the shortest move order,
    /// which is the family's defining line.
    pub fn families(&self, prefix: &str) -> Vec<&OpeningLibraryRow> {
        let needle = prefix.trim().to_ascii_lowercase();
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for (i, row) in self.rows.iter().enumerate() {
            if !needle.is_empty() && !row.name.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            let replace = match seen.get(row.name.as_str()) {
                None => true,
                Some(&old) => self.rows[old].plies > row.plies,
            };
            if replace {
                seen.insert(&row.name, i);
            }
        }
        let mut out: Vec<&OpeningLibraryRow> = seen.values().map(|&i| &self.rows[i]).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.eco.cmp(&b.eco)));
        out
    }

    /// One family line by exact name, used by the F41 builder.
    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn family(&self, name: &str) -> Option<&OpeningLibraryRow> {
        let mut best: Option<&OpeningLibraryRow> = None;
        for row in &self.rows {
            if row.name == name && best.is_none_or(|b| row.plies < b.plies) {
                best = Some(row);
            }
        }
        best
    }

    /// Lookup timing helper for the perf record and the < 50 ms acceptance.
    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn timed_lookup(&self, history: &[String], hash: u64) -> (Option<String>, u128) {
        let started = Instant::now();
        let name = self
            .name_for_position(history, hash)
            .map(|r| r.name.clone());
        (name, started.elapsed().as_micros())
    }

    /// Generate the family list once; returns plain names sorted A to Z.
    #[allow(dead_code)] // library API surface exercised by unit tests.
    pub fn family_names(&self, prefix: &str) -> Vec<String> {
        self.families(prefix)
            .into_iter()
            .map(|r| r.name.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "eco\tname\tpgn\nC50\tItalian Game\t1. e4 e5 2. Nf3 Nc6 3. Bc4\nA40\tQueen's Pawn\t1. d4\nA40\tQueen's Pawn\t1. c4\n";

    #[test]
    fn parses_tsv_rows_and_replays_san_to_uci() {
        let (rows, skipped) = parse_tsv(SAMPLE);
        assert_eq!(skipped, 0);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].eco, "C50");
        assert_eq!(rows[0].moves, vec!["e2e4", "e7e5", "g1f3", "b8c6", "f1c4"]);
        assert_eq!(rows[0].plies, 5);
    }

    #[test]
    fn embedded_library_loads_cleanly() {
        let (rows, skipped) = load_embedded();
        assert!(rows.len() > 3000, "only {} rows", rows.len());
        assert_eq!(skipped, 0);
        let lib = OpeningLibrary::build(rows);
        assert!(lib.family("Italian Game").is_some());
    }

    #[test]
    fn lookup_by_prefix_and_transposition_hash() {
        let (rows, _) = parse_tsv(
            "eco\tname\tpgn\nD30\tQGD\t1. d4 d5 2. c4 e6\nA40\tTransposed QGD\t1. c4 e6 2. d4 d5\n",
        );
        let lib = OpeningLibrary::build(rows);
        let h1: Vec<String> = ["d2d4", "d7d5", "c2c4", "e7e6"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let h2: Vec<String> = ["c2c4", "e7e6", "d2d4", "d7d5"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(lib.identify(&h1).unwrap().name, "QGD");
        assert_eq!(lib.identify(&h2).unwrap().name, "Transposed QGD");
        // Reached by an unknown move order, the hash still names the position.
        let unknown = vec!["c2c4".to_string()];
        assert!(lib.identify(&unknown).is_none());
        assert!(lib.by_hash(0).is_none());
        let hash = {
            let mut pos = Chess::default();
            for uci in &h1 {
                let mv = shakmaty::uci::UciMove::from_ascii(uci.as_bytes())
                    .unwrap()
                    .to_move(&pos)
                    .unwrap();
                pos.play_unchecked(mv);
            }
            pos.zobrist_hash::<Zobrist64>(EnPassantMode::Legal).0
        };
        assert_eq!(
            lib.name_for_position(&["x".into()], hash).unwrap().eco,
            "D30"
        );
    }

    #[test]
    fn lookup_is_far_below_fifty_milliseconds() {
        let lib = OpeningLibrary::build(load_embedded().0);
        let history = vec!["e2e4".to_string(), "e7e5".into(), "g1f3".into()];
        let mut worst = 0u128;
        for _ in 0..100 {
            let (_, us) = lib.timed_lookup(&history, 0);
            worst = worst.max(us);
        }
        assert!(worst < 50_000, "worst lookup was {worst} us");
    }
}
