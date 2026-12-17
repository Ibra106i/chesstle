//! F50 offline opening tree builder.
//!
//! Streams a Lichess monthly standard-rated PGN (optionally zstd-compressed)
//! through the shared pack module and writes a versioned standalone SQLite
//! pack. The PGN is never loaded whole into memory.
//!
//! Usage:
//!   build_opening_pack <input.pgn[.zst]> <output.sqlite>
//!       [--min-count N] [--label TEXT]
//!
//! The default label is the input filename when it is a full Lichess monthly
//! dump; otherwise the pack is labelled `SAMPLE <filename>` so a partial
//! fixture can never be mistaken for a complete month.

#[path = "../src/learn/opening_pack.rs"]
mod opening_pack;

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opening_pack::{DEFAULT_MIN_COUNT, PackBuild, process_pgn, write_pack_sqlite};

fn usage() -> ! {
    eprintln!(
        "usage: build_opening_pack <input.pgn[.zst]> <output.sqlite> [--min-count N] [--label TEXT]"
    );
    std::process::exit(2);
}

fn main() {
    if let Err(error) = run() {
        eprintln!("build_opening_pack: {error}");
        std::process::exit(1);
    }
}

struct Args {
    input: PathBuf,
    output: PathBuf,
    min_count: u64,
    label: Option<String>,
}

fn parse_args() -> Args {
    let mut positional = Vec::new();
    let mut min_count = DEFAULT_MIN_COUNT;
    let mut label = None;
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--min-count" => {
                let value = iter.next().unwrap_or_else(|| usage());
                min_count = value.parse().unwrap_or_else(|_| usage());
            }
            "--label" => {
                label = Some(iter.next().unwrap_or_else(|| usage()));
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
        min_count,
        label,
    }
}

/// A full Lichess monthly dump is named
/// `lichess_db_standard_rated_YYYY-MM.pgn[.zst]`.
fn looks_like_month_dump(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let stem = name
        .strip_suffix(".zst")
        .unwrap_or(name)
        .strip_suffix(".pgn")
        .unwrap_or(name);
    if !stem.starts_with("lichess_db_standard_rated_") {
        return false;
    }
    let Some((_, ym)) = stem.rsplit_once('_') else {
        return false;
    };
    let mut parts = ym.split('-');
    let (Some(year), Some(month), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    year.len() == 4
        && year.chars().all(|c| c.is_ascii_digit())
        && month.len() == 2
        && month.chars().all(|c| c.is_ascii_digit())
        && matches!(month.parse::<u32>(), Ok(1..=12))
}

fn default_label(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("input.pgn");
    if looks_like_month_dump(path) {
        name.to_string()
    } else {
        format!("SAMPLE {name}")
    }
}

/// Current UTC date as YYYY-MM-DD, without pulling in a date crate.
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

fn run() -> Result<(), String> {
    let args = parse_args();
    if !args.input.is_file() {
        return Err(format!("input PGN not found: {}", args.input.display()));
    }
    let label = args.label.unwrap_or_else(|| default_label(&args.input));
    let file = File::open(&args.input).map_err(|e| format!("opening input: {e}"))?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    let build: PackBuild = if args
        .input
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zst"))
    {
        let decoder = zstd::stream::read::Decoder::new(reader)
            .map_err(|e| format!("starting zstd decoder: {e}"))?;
        process_pgn(decoder, args.min_count)?
    } else {
        let mut reader: Box<dyn Read> = Box::new(reader);
        process_pgn(&mut reader, args.min_count)?
    };
    let built_at = today_utc();
    write_pack_sqlite(&args.output, &build, &label, &built_at)?;
    println!(
        "wrote {} ({} games included of {} seen, positions {}, moves {}, pruned {}) label {} built {}",
        args.output.display(),
        build.games_included,
        build.games_seen,
        build.positions.len(),
        build.moves.len(),
        build.rows_pruned,
        label,
        built_at,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_full_month_dumps_get_the_full_label() {
        assert!(looks_like_month_dump(Path::new(
            "lichess_db_standard_rated_2013-01.pgn.zst"
        )));
        assert!(!looks_like_month_dump(Path::new("fixture.pgn")));
        assert!(!looks_like_month_dump(Path::new(
            "lichess_db_standard_rated_2013-13.pgn.zst"
        )));
        assert_eq!(
            default_label(Path::new("fixture.pgn")),
            "SAMPLE fixture.pgn"
        );
    }
}
