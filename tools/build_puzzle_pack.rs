//! F32 offline Lichess puzzle pack builder.
//!
//! Streams the published CC0 Lichess puzzle CSV (optionally zstd-compressed),
//! validates every row by replaying its UCI line from its FEN, applies the
//! quality filters (popularity, plays, rating deviation), balances the result
//! across primary theme and rating band, and writes a standalone SQLite pack
//! with the same `puzzles` table and indexes the app uses.
//!
//! Usage:
//!   build_puzzle_pack <input.csv[.zst]> <output.sqlite>
//!       [--limit N | --full] [--label TEXT]
//!       [--min-popularity N] [--min-plays N] [--max-deviation N]
//!
//! `--limit` defaults to 300,000 for the starter pack. `--full` keeps every
//! row that passes the filters. A non-full export is labelled
//! `SAMPLE <filename>` by default so a partial pack can never be mistaken for
//! the complete published export.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Position};

const DEFAULT_LIMIT: usize = 300_000;
const DEFAULT_MIN_POPULARITY: u32 = 80;
const DEFAULT_MIN_PLAYS: u32 = 100;
const DEFAULT_MAX_DEVIATION: u32 = 90;
const MIN_RATING: u32 = 400;
const MAX_RATING: u32 = 4000;
const BAND_WIDTH: u32 = 400;

#[derive(Clone, Debug)]
struct Args {
    input: PathBuf,
    output: PathBuf,
    limit: Option<usize>,
    label: Option<String>,
    min_popularity: u32,
    min_plays: u32,
    max_deviation: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PackRow {
    id: String,
    fen: String,
    moves: Vec<String>,
    rating: u32,
    rating_deviation: u32,
    popularity: u32,
    themes: Vec<String>,
    opening_tags: Vec<String>,
    game_url: Option<String>,
}

type Bucket = (String, u32);

struct Header {
    id: Option<usize>,
    fen: Option<usize>,
    moves: Option<usize>,
    rating: Option<usize>,
    deviation: Option<usize>,
    popularity: Option<usize>,
    plays: Option<usize>,
    themes: Option<usize>,
    url: Option<usize>,
    opening: Option<usize>,
}

impl Header {
    fn parse(line: &str) -> Option<Self> {
        let line = line.trim_start_matches('\u{feff}');
        let columns: Vec<String> = split_csv_line(line)
            .into_iter()
            .map(|c| c.trim().to_string())
            .collect();
        let find = |name: &str| columns.iter().position(|c| c == name);
        let plays = find("NbPlays")
            .or_else(|| find("NumberOfPlays"))
            .or_else(|| find("Plays"));
        let header = Self {
            id: find("PuzzleId"),
            fen: find("FEN"),
            moves: find("Moves"),
            rating: find("Rating"),
            deviation: find("RatingDeviation"),
            popularity: find("Popularity"),
            plays,
            themes: find("Themes"),
            url: find("GameUrl"),
            opening: find("OpeningTags"),
        };
        let required = [
            header.id,
            header.fen,
            header.moves,
            header.rating,
            header.deviation,
            header.popularity,
            header.plays,
            header.themes,
        ];
        required.iter().all(Option::is_some).then_some(header)
    }
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                out.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    out.push(current);
    out
}

fn parse_row(line: &str, header: &Header) -> Option<PackRow> {
    let fields = split_csv_line(line);
    let get = |index: Option<usize>| index.and_then(|i| fields.get(i)).map(|s| s.trim());
    let id = get(header.id).filter(|s| !s.is_empty() && !s.contains(' '))?;
    let fen = get(header.fen).filter(|s| !s.is_empty())?;
    let moves_text = get(header.moves).filter(|s| !s.is_empty())?;
    let rating = get(header.rating)?.parse::<u32>().ok()?;
    if !(MIN_RATING..=MAX_RATING).contains(&rating) {
        return None;
    }
    let rating_deviation = get(header.deviation)?.parse::<u32>().ok()?;
    let popularity = get(header.popularity)?.parse::<u32>().ok()?;
    let plays = get(header.plays)?.parse::<u32>().ok()?;
    let moves: Vec<String> = moves_text
        .split_whitespace()
        .map(|m| m.to_ascii_lowercase())
        .collect();
    if moves.len() < 2 {
        return None;
    }
    let parsed: Fen = fen.parse().ok()?;
    let mut pos: Chess = parsed.into_position(CastlingMode::Standard).ok()?;
    for uci in &moves {
        let parsed_uci = UciMove::from_ascii(uci.as_bytes()).ok()?;
        let mv = parsed_uci.to_move(&pos).ok()?;
        pos = pos.play(mv).ok()?;
    }
    let mut themes: Vec<String> = get(header.themes)
        .unwrap_or("")
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    themes.sort();
    themes.dedup();
    let opening_tags = get(header.opening)
        .unwrap_or("")
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .collect();
    let _ = plays;
    Some(PackRow {
        id: id.to_string(),
        fen: fen.to_string(),
        moves,
        rating,
        rating_deviation,
        popularity,
        themes,
        opening_tags,
        game_url: get(header.url)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    })
}

fn parse_filtered(line: &str, header: &Header, args: &Args) -> Option<PackRow> {
    let fields = split_csv_line(line);
    let get = |index: Option<usize>| index.and_then(|i| fields.get(i)).map(|s| s.trim());
    let popularity = get(header.popularity)?.parse::<u32>().ok()?;
    let plays = get(header.plays)?.parse::<u32>().ok()?;
    let deviation = get(header.deviation)?.parse::<u32>().ok()?;
    if popularity < args.min_popularity || plays < args.min_plays || deviation > args.max_deviation
    {
        return None;
    }
    parse_row(line, header)
}

fn bucket_for(row: &PackRow) -> Bucket {
    let theme = row
        .themes
        .first()
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    (theme, row.rating / BAND_WIDTH)
}

fn priority(id: &str) -> u64 {
    // FNV-1a: deterministic across platforms and Rust versions.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[derive(Clone, Debug)]
struct Candidate {
    priority: u64,
    row: PackRow,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.priority == other.priority && self.row.id == other.row.id
    }
}
impl Eq for Candidate {}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.priority
            .cmp(&other.priority)
            .then_with(|| self.row.id.cmp(&other.row.id))
    }
}
impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn quotas(counts: &BTreeMap<Bucket, usize>, limit: usize) -> BTreeMap<Bucket, usize> {
    let total: usize = counts.values().sum();
    if limit >= total {
        return counts.iter().map(|(k, v)| (k.clone(), *v)).collect();
    }
    let mut quota: BTreeMap<Bucket, usize> = counts.keys().map(|k| (k.clone(), 0)).collect();
    let mut remaining = limit;
    while remaining > 0 {
        let active: Vec<Bucket> = counts
            .iter()
            .filter(|(bucket, count)| quota.get(*bucket).copied().unwrap_or(0) < **count)
            .map(|(bucket, _)| bucket.clone())
            .collect();
        if active.is_empty() {
            break;
        }
        let share = remaining / active.len();
        if share == 0 {
            for bucket in active.into_iter().take(remaining) {
                *quota.get_mut(&bucket).unwrap() += 1;
            }
            break;
        }
        for bucket in active {
            let have = quota.get(&bucket).copied().unwrap_or(0);
            let room = counts[&bucket] - have;
            let give = share.min(room);
            *quota.get_mut(&bucket).unwrap() += give;
            remaining -= give;
        }
    }
    quota
}

fn open_reader(path: &Path) -> Result<Box<dyn BufRead>, String> {
    let file = File::open(path).map_err(|e| format!("opening {}: {e}", path.display()))?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zst"))
    {
        let decoder =
            zstd::stream::read::Decoder::new(reader).map_err(|e| format!("zstd decoder: {e}"))?;
        Ok(Box::new(BufReader::with_capacity(256 * 1024, decoder)))
    } else {
        Ok(Box::new(reader))
    }
}

fn read_header(reader: &mut dyn BufRead) -> Result<Header, String> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("reading header: {e}"))?;
    Header::parse(&line).ok_or_else(|| "CSV header does not name the puzzle columns".to_string())
}

fn count_buckets(path: &Path, args: &Args) -> Result<(BTreeMap<Bucket, usize>, usize), String> {
    let mut reader = open_reader(path)?;
    let header = read_header(&mut *reader)?;
    let mut counts: BTreeMap<Bucket, usize> = BTreeMap::new();
    let mut total = 0usize;
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("reading puzzle CSV: {e}"))?;
        if read == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        if let Some(row) = parse_filtered(&line, &header, args) {
            *counts.entry(bucket_for(&row)).or_insert(0) += 1;
            total += 1;
        }
    }
    Ok((counts, total))
}

fn select_rows(path: &Path, args: &Args) -> Result<(Vec<PackRow>, usize), String> {
    let (counts, total) = count_buckets(path, args)?;
    let quotas = match args.limit {
        Some(limit) => quotas(&counts, limit),
        None => counts.iter().map(|(k, v)| (k.clone(), *v)).collect(),
    };
    let mut heaps: HashMap<Bucket, BinaryHeap<Candidate>> = HashMap::new();
    let mut reader = open_reader(path)?;
    let header = read_header(&mut *reader)?;
    let mut line = String::new();
    let mut seen = 0usize;
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("reading puzzle CSV: {e}"))?;
        if read == 0 {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some(row) = parse_filtered(&line, &header, args) else {
            continue;
        };
        let bucket = bucket_for(&row);
        let quota = quotas.get(&bucket).copied().unwrap_or(0);
        if quota == 0 {
            continue;
        }
        let candidate = Candidate {
            priority: priority(&row.id),
            row,
        };
        let heap = heaps.entry(bucket).or_default();
        if heap.len() < quota {
            heap.push(candidate);
        } else if let Some(worst) = heap.peek()
            && candidate.priority < worst.priority
        {
            heap.pop();
            heap.push(candidate);
        }
        seen += 1;
    }
    let mut rows: Vec<PackRow> = heaps
        .into_values()
        .flat_map(|heap| heap.into_iter().map(|c| c.row))
        .collect();
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let _ = seen;
    Ok((rows, total))
}

fn today_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn looks_like_full_export(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name.strip_suffix(".zst").unwrap_or(name);
    stem == "lichess_db_puzzle.csv"
}

fn default_label(path: &Path, full: bool) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("lichess_db_puzzle.csv");
    if full && looks_like_full_export(path) {
        name.to_string()
    } else {
        format!("SAMPLE {name}")
    }
}

const PACK_SCHEMA: &str = r#"
PRAGMA journal_mode = OFF;
PRAGMA synchronous = OFF;
CREATE TABLE IF NOT EXISTS puzzles (
    id TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    moves TEXT NOT NULL,
    rating INTEGER NOT NULL,
    themes TEXT NOT NULL,
    game_url TEXT,
    popularity INTEGER,
    rating_deviation INTEGER NOT NULL DEFAULT 0,
    opening_tags TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_puzzles_rating ON puzzles (rating);
CREATE INDEX IF NOT EXISTS idx_puzzles_theme ON puzzles (themes);
CREATE INDEX IF NOT EXISTS idx_puzzles_opening ON puzzles (opening_tags);
CREATE TABLE IF NOT EXISTS puzzle_pack_meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

fn write_pack(
    path: &Path,
    rows: &[PackRow],
    args: &Args,
    label: &str,
    total_matched: usize,
    built_at: &str,
) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("creating output directory: {e}"))?;
    }
    let tmp = path.with_extension("sqlite.tmp");
    let _ = std::fs::remove_file(&tmp);
    let result = (|| -> Result<(), String> {
        let mut conn = Connection::open(&tmp).map_err(|e| e.to_string())?;
        conn.execute_batch(PACK_SCHEMA).map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO puzzles
                        (id, fen, moves, rating, themes, game_url, popularity,
                         rating_deviation, opening_tags)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                )
                .map_err(|e| e.to_string())?;
            for row in rows {
                stmt.execute(params![
                    row.id,
                    row.fen,
                    row.moves.join(" "),
                    row.rating as i64,
                    row.themes.join(" "),
                    row.game_url,
                    row.popularity as i64,
                    row.rating_deviation as i64,
                    row.opening_tags.join(" "),
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        {
            let mut stmt = tx
                .prepare("INSERT INTO puzzle_pack_meta (key, value) VALUES (?1, ?2)")
                .map_err(|e| e.to_string())?;
            let input = args
                .input
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("input");
            let meta = [
                ("version", "1".to_string()),
                ("label", label.to_string()),
                ("source", input.to_string()),
                ("built_at", built_at.to_string()),
                ("rows", rows.len().to_string()),
                ("matched", total_matched.to_string()),
                (
                    "limit",
                    args.limit
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "full".into()),
                ),
                ("min_popularity", args.min_popularity.to_string()),
                ("min_plays", args.min_plays.to_string()),
                ("max_deviation", args.max_deviation.to_string()),
                (
                    "strategy",
                    "primary theme x 400-point rating band balanced".to_string(),
                ),
            ];
            for (key, value) in meta {
                stmt.execute(params![key, value])
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        conn.execute_batch("VACUUM;").map_err(|e| e.to_string())?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(error);
    }
    if path.exists() {
        std::fs::remove_file(path).map_err(|e| format!("replacing output: {e}"))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("renaming output pack: {e}"))?;
    Ok(())
}

fn usage() -> ! {
    eprintln!(
        "usage: build_puzzle_pack <input.csv[.zst]> <output.sqlite> \
         [--limit N | --full] [--label TEXT] \
         [--min-popularity N] [--min-plays N] [--max-deviation N]"
    );
    std::process::exit(2);
}

fn parse_args() -> Args {
    let mut positional = Vec::new();
    let mut limit = Some(DEFAULT_LIMIT);
    let mut label = None;
    let mut min_popularity = DEFAULT_MIN_POPULARITY;
    let mut min_plays = DEFAULT_MIN_PLAYS;
    let mut max_deviation = DEFAULT_MAX_DEVIATION;
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--limit" => {
                let value = iter.next().unwrap_or_else(|| usage());
                limit = Some(value.parse().unwrap_or_else(|_| usage()));
            }
            "--full" => limit = None,
            "--label" => label = Some(iter.next().unwrap_or_else(|| usage())),
            "--min-popularity" => {
                min_popularity = iter
                    .next()
                    .unwrap_or_else(|| usage())
                    .parse()
                    .unwrap_or_else(|_| usage());
            }
            "--min-plays" => {
                min_plays = iter
                    .next()
                    .unwrap_or_else(|| usage())
                    .parse()
                    .unwrap_or_else(|_| usage());
            }
            "--max-deviation" => {
                max_deviation = iter
                    .next()
                    .unwrap_or_else(|| usage())
                    .parse()
                    .unwrap_or_else(|_| usage());
            }
            "-h" | "--help" => usage(),
            other if other.starts_with("--") => usage(),
            other => positional.push(PathBuf::from(other)),
        }
    }
    if positional.len() != 2 {
        usage();
    }
    Args {
        input: positional.remove(0),
        output: positional.remove(0),
        limit,
        label,
        min_popularity,
        min_plays,
        max_deviation,
    }
}

fn run() -> Result<(), String> {
    let args = parse_args();
    if !args.input.is_file() {
        return Err(format!("input CSV not found: {}", args.input.display()));
    }
    let full = args.limit.is_none();
    let mut label = args
        .label
        .clone()
        .unwrap_or_else(|| default_label(&args.input, full));
    let (rows, total) = select_rows(&args.input, &args)?;
    if args.limit.is_some() && !label.starts_with("SAMPLE") {
        label = format!("SAMPLE {label}");
    }
    let built_at = today_utc();
    write_pack(&args.output, &rows, &args, &label, total, &built_at)?;
    println!(
        "wrote {} rows of {} matched ({} filtered) to {} label {} built {}",
        rows.len(),
        total,
        total.saturating_sub(rows.len()),
        args.output.display(),
        label,
        built_at
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("build_puzzle_pack: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, rating: u32, popularity: u32, plays: u32, dev: u32, themes: &str) -> String {
        format!(
            "{id},4k3/8/8/8/8/8/4P3/4K3 w - - 0 1,e2e4 e8d8,{rating},{dev},{popularity},{plays},{themes},https://example.test/{id},\
             kingside pawns"
        )
    }

    fn sample_csv() -> String {
        let mut out = String::from(
            "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags\n",
        );
        for i in 0..30 {
            let rating = 900 + (i % 3) * 500;
            let theme = if i % 2 == 0 { "fork" } else { "pin" };
            out.push_str(&row(&format!("p{i:03}"), rating, 90, 200, 50, theme));
            out.push('\n');
        }
        // Rejected rows: popularity, plays, deviation and an illegal solution.
        out.push_str(&row("lowpop", 1200, 79, 200, 50, "fork"));
        out.push('\n');
        out.push_str(&row("lowplays", 1200, 90, 99, 50, "fork"));
        out.push('\n');
        out.push_str(&row("highdev", 1200, 90, 200, 91, "fork"));
        out.push('\n');
        out.push_str("bad,FEN,e1e8,1200,50,90,200,fork,,\n");
        out
    }

    fn temp_input(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("ct-puzzle-pack-tests");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}-{}.csv", std::process::id()));
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn header_accepts_column_order_and_play_count_alias() {
        let h = Header::parse(
            "Themes,NbPlays,Rating,Popularity,Moves,FEN,PuzzleId,RatingDeviation,OpeningTags,GameUrl",
        )
        .unwrap();
        let parsed = parse_row(
            &row("p1", 1200, 90, 200, 40, "fork"),
            &Header::parse(
                "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags",
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(parsed.id, "p1");
        assert_eq!(parsed.moves, vec!["e2e4", "e8d8"]);
        assert!(h.id.is_some());
        let alias = Header::parse(
            "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NumberOfPlays,Themes,GameUrl,OpeningTags",
        )
        .unwrap();
        assert_eq!(alias.plays, Some(6));
    }

    #[test]
    fn filters_quality_and_rejects_corrupt_rows() {
        let path = temp_input("filters", &sample_csv());
        let args = Args {
            input: path.clone(),
            output: PathBuf::from("unused"),
            limit: Some(1000),
            label: None,
            min_popularity: 80,
            min_plays: 100,
            max_deviation: 90,
        };
        let (rows, total) = select_rows(&path, &args).unwrap();
        assert_eq!(total, 30);
        assert_eq!(rows.len(), 30);
        assert!(!rows.iter().any(|r| r.id == "lowpop" || r.id == "bad"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn balancing_spreads_across_theme_and_rating_band() {
        let path = temp_input("balance", &sample_csv());
        let args = Args {
            input: path.clone(),
            output: PathBuf::from("unused"),
            limit: Some(12),
            label: None,
            min_popularity: 80,
            min_plays: 100,
            max_deviation: 90,
        };
        let (rows, _) = select_rows(&path, &args).unwrap();
        assert_eq!(rows.len(), 12);
        let mut buckets: BTreeMap<Bucket, usize> = BTreeMap::new();
        for r in &rows {
            *buckets.entry(bucket_for(r)).or_insert(0) += 1;
        }
        // Six theme x band buckets, two each.
        assert_eq!(buckets.len(), 6);
        assert!(buckets.values().all(|&n| n == 2));
        // Selection is deterministic by id hash.
        let (again, _) = select_rows(&path, &args).unwrap();
        assert_eq!(
            rows.iter().map(|r| &r.id).collect::<Vec<_>>(),
            again.iter().map(|r| &r.id).collect::<Vec<_>>()
        );
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn pack_database_has_indexes_and_metadata() {
        let input = temp_input("db", &sample_csv());
        let out = std::env::temp_dir()
            .join("ct-puzzle-pack-tests")
            .join(format!("pack-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&out);
        let args = Args {
            input,
            output: out.clone(),
            limit: Some(6),
            label: Some("SAMPLE fixture.csv".into()),
            min_popularity: 80,
            min_plays: 100,
            max_deviation: 90,
        };
        let (rows, total) = select_rows(&args.input, &args).unwrap();
        write_pack(
            &out,
            &rows,
            &args,
            "SAMPLE fixture.csv",
            total,
            "2026-12-17",
        )
        .unwrap();
        let conn = Connection::open(&out).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM puzzles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 6);
        let label: String = conn
            .query_row(
                "SELECT value FROM puzzle_pack_meta WHERE key = 'label'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(label, "SAMPLE fixture.csv");
        let indexes: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index'
                 AND name IN ('idx_puzzles_rating', 'idx_puzzles_theme')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(indexes, 2);
        drop(conn);
        let _ = std::fs::remove_file(out);
        let _ = std::fs::remove_file(args.input);
    }

    #[test]
    fn only_full_standard_exports_skip_the_sample_label() {
        assert!(looks_like_full_export(Path::new(
            "lichess_db_puzzle.csv.zst"
        )));
        assert!(!looks_like_full_export(Path::new("fixture.csv")));
        assert_eq!(
            default_label(Path::new("lichess_db_puzzle.csv.zst"), true),
            "lichess_db_puzzle.csv.zst"
        );
        assert_eq!(
            default_label(Path::new("lichess_db_puzzle.csv.zst"), false),
            "SAMPLE lichess_db_puzzle.csv.zst"
        );
        assert_eq!(
            default_label(Path::new("fixture.csv"), true),
            "SAMPLE fixture.csv"
        );
    }
}
