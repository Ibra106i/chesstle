//! Stockfish integration over UCI.
//!
//! Layout:
//! - `process` owns the child process and its stdout reader thread.
//! - `worker` is the per-engine thread: handshake, option application, one
//!   search at a time, crash detection and automatic recovery.
//! - `manager` owns the two roles (opponent and coach), or a single process
//!   for Low-end mode, and hands the UI a channel of events.
//!
//! Nothing in this module blocks the UI thread: every call either posts to a
//! channel or drains one.

mod book;
mod calibration;
mod manager;
mod personality;
mod process;
mod strength;
pub mod update;
mod worker;

pub use book::{BookChoice, OpeningBook, lines_for as book_lines_for};
pub use calibration::{
    CalibrationReport, Gauntlet, GauntletConfig, GauntletEvent, MAX_MARGIN_FOR_MEASUREMENT,
    MIN_GAMES_FOR_MEASUREMENT, PairingResult, apply_report, elo_from_score, expected_score, spawn,
    z_for_confidence,
};
pub use manager::{EngineManager, EngineMode, EngineRole};
pub use personality::{OpeningStyle, Personality, SignatureTrait};
pub use strength::{CandidateSet, Rng, StrengthBand, StrengthPlan, ThinkDelay};
pub use worker::EngineEvent;

use std::path::{Path, PathBuf};

/// A search score, in the two forms UCI reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Score {
    /// Centipawns from the side to move's point of view.
    Cp(i32),
    /// Moves until mate; positive means the side to move mates.
    Mate(i32),
}

impl Score {
    /// Centipawns, saturating mate scores so arithmetic stays finite.
    ///
    /// A forced mate is a win/loss, not a large advantage: the ±10,000 sentinel
    /// makes `review::expectation` answer exactly 1.0 or 0.0.
    pub fn centipawns(self) -> i32 {
        match self {
            Score::Cp(cp) => cp,
            Score::Mate(n) => {
                if n > 0 {
                    10_000
                } else {
                    -10_000
                }
            }
        }
    }

    /// White-relative centipawns, for the evaluation bar.
    pub fn white_cp(self, white_to_move: bool) -> i32 {
        if white_to_move {
            self.centipawns()
        } else {
            -self.centipawns()
        }
    }
}

/// One `info` line, reduced to the fields the interface uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchInfo {
    pub depth: u32,
    pub seldepth: u32,
    pub multipv: u32,
    pub score: Option<Score>,
    pub pv: Vec<String>,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
    pub hashfull: u32,
    pub tbhits: u64,
    /// True when Stockfish labelled the score `lowerbound` or `upperbound`.
    /// Such lines can carry a truncated PV at the time cutoff and must not
    /// replace the last complete principal variation.
    pub is_bound: bool,
}

impl SearchInfo {
    #[allow(dead_code)] // convenience accessor for the first PV move.
    pub fn best_move(&self) -> Option<&str> {
        self.pv.first().map(String::as_str)
    }
}

/// A UCI option advertised by the engine, with its range where it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct UciOption {
    pub name: String,
    pub kind: String,
    pub default: Option<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
}

/// What the engine said about itself during the handshake.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineInfo {
    pub name: String,
    pub author: String,
    pub options: Vec<UciOption>,
    pub path: PathBuf,
    pub bundled: bool,
}

impl EngineInfo {
    pub fn option(&self, name: &str) -> Option<&UciOption> {
        self.options.iter().find(|o| o.name == name)
    }

    /// The engine name split into product and version, so a review can record
    /// them separately: Stockfish advertises `id name Stockfish 19`. A name with
    /// no numeric tail keeps the whole string as the product.
    pub fn name_and_version(&self) -> (String, String) {
        match self.name.rsplit_once(' ') {
            Some((product, version))
                if !product.is_empty()
                    && version.chars().next().is_some_and(|c| c.is_ascii_digit())
                    && version.chars().all(|c| c.is_ascii_digit() || c == '.') =>
            {
                (product.to_string(), version.to_string())
            }
            _ => (self.name.clone(), String::new()),
        }
    }

    /// The engine's supported `UCI_Elo` range, discovered rather than assumed.
    pub fn elo_range(&self) -> Option<(i64, i64)> {
        let opt = self.option("UCI_Elo")?;
        Some((opt.min?, opt.max?))
    }
}

/// Settings applied to a process after the handshake.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineOptions {
    pub hash_mb: u32,
    pub threads: u32,
    pub multipv: u32,
    pub limit_strength: bool,
    pub elo: Option<u32>,
    pub syzygy: Option<PathBuf>,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            hash_mb: 64,
            threads: 1,
            multipv: 1,
            limit_strength: false,
            elo: None,
            syzygy: None,
        }
    }
}

impl EngineOptions {
    /// The opponent role: small hash, one thread, strength left to the bot.
    pub fn opponent(hash_mb: u32) -> Self {
        Self {
            hash_mb: hash_mb.clamp(32, 64),
            threads: 1,
            multipv: 1,
            ..Default::default()
        }
    }

    /// The coach role: full strength, optional extra thread for analysis.
    pub fn coach(hash_mb: u32, threads: u32) -> Self {
        Self {
            hash_mb: hash_mb.clamp(64, 128),
            threads: threads.max(1),
            multipv: 1,
            limit_strength: false,
            elo: None,
            syzygy: None,
        }
    }
}

/// One search request. `id` is echoed with every event so stale results from a
/// superseded search can be discarded instead of corrupting the board.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalyzeRequest {
    pub id: u64,
    pub fen: String,
    /// Moves from `fen`, in UCI, so the engine sees repetition history.
    pub moves: Vec<String>,
    pub depth: Option<u32>,
    pub movetime_ms: Option<u64>,
    pub nodes: Option<u64>,
    pub multipv: Option<u32>,
    pub searchmoves: Vec<String>,
}

impl AnalyzeRequest {
    pub fn new(id: u64, fen: impl Into<String>) -> Self {
        Self {
            id,
            fen: fen.into(),
            moves: Vec::new(),
            depth: None,
            movetime_ms: None,
            nodes: None,
            multipv: None,
            searchmoves: Vec::new(),
        }
    }

    /// The `position` command body.
    pub fn position_command(&self) -> String {
        let mut s = format!("position fen {}", self.fen);
        if !self.moves.is_empty() {
            s.push_str(" moves ");
            s.push_str(&self.moves.join(" "));
        }
        s
    }

    /// The `go` command body.
    pub fn go_command(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(depth) = self.depth {
            parts.push(format!("depth {depth}"));
        }
        if let Some(ms) = self.movetime_ms {
            parts.push(format!("movetime {ms}"));
        }
        if let Some(nodes) = self.nodes {
            parts.push(format!("nodes {nodes}"));
        }
        // `multipv` is applied as a UCI option before the search, not here:
        // Stockfish does not accept it as a `go` parameter and would ignore
        // every token that followed it.
        if !self.searchmoves.is_empty() {
            parts.push("searchmoves".into());
            parts.push(self.searchmoves.join(" "));
        }
        if parts.is_empty() {
            parts.push("depth 18".into());
        }
        format!("go {}", parts.join(" "))
    }
}

/// A Stockfish binary the app can launch.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineBinary {
    pub path: PathBuf,
    /// True when the binary shipped with the application rather than being
    /// found on the system.
    pub bundled: bool,
}

impl EngineBinary {
    /// Human-readable name including which bundled CPU variant was chosen.
    pub fn display_name(&self) -> String {
        let file = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("stockfish");
        let stem = file
            .strip_suffix(".exe")
            .or_else(|| file.strip_suffix(".EXE"))
            .unwrap_or(file);
        let variant = match stem {
            "stockfish-avx2" => Some("AVX2/BMI2 build"),
            "stockfish-sse41-popcnt" => Some("SSE4.1/POPCNT build"),
            "stockfish-x86-64" => Some("generic x86-64 build"),
            _ => None,
        };
        match (variant, self.bundled) {
            (Some(v), _) => format!("Stockfish ({v})"),
            (None, true) => "Stockfish (bundled)".into(),
            (None, false) => "Stockfish (system)".into(),
        }
    }
}

/// Which platform directory holds the bundled engine for this build.
fn bundled_platform_dir() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x86-64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "x86_64" | "aarch64") => Some("macos-universal"),
        ("windows", "x86_64") => Some("windows-x86-64"),
        ("windows", "aarch64") => Some("windows-arm64"),
        _ => None,
    }
}

fn executable_name() -> &'static str {
    if cfg!(windows) {
        "stockfish.exe"
    } else {
        "stockfish"
    }
}

/// Find Stockfish: the bundled build first, then the system.
///
/// The bundled build wins so every install plays against the same engine
/// version, which keeps review results comparable across machines.
pub fn discover() -> Option<EngineBinary> {
    crate::ui_thread_guard!("engine discovery (fs)");
    if let Some(path) = update::installed_binary_path() {
        return Some(EngineBinary {
            path,
            bundled: true,
        });
    }
    if let Some(platform) = bundled_platform_dir() {
        let roots = bundled_roots();
        for name in bundled_candidates(platform) {
            for base in &roots {
                let candidate = base.join(platform).join(name);
                if is_executable(&candidate) {
                    return Some(EngineBinary {
                        path: candidate,
                        bundled: true,
                    });
                }
            }
        }
    }
    for candidate in system_candidates() {
        if is_executable(&candidate) {
            return Some(EngineBinary {
                path: candidate,
                bundled: false,
            });
        }
    }
    None
}

/// Candidate executable names for a platform, best first for this CPU.
///
/// The Windows package ships per-microarchitecture builds of the same
/// Stockfish release. AVX2+BMI2 machines pick the fastest build, older
/// x86-64 CPUs fall back to SSE4.1+POPCNT or the generic x86-64 build, and a
/// plain `stockfish.exe` is still accepted for portable layouts.
fn bundled_candidates(platform: &str) -> Vec<&'static str> {
    if platform == "windows-x86-64" {
        let mut out = windows_variant_candidates();
        if !out.contains(&"stockfish-x86-64.exe") {
            out.push("stockfish-x86-64.exe");
        }
        if !out.contains(&executable_name()) {
            out.push(executable_name());
        }
        return out;
    }
    vec![executable_name()]
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
fn windows_variant_candidates() -> Vec<&'static str> {
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi2") {
        vec![
            "stockfish-avx2.exe",
            "stockfish-sse41-popcnt.exe",
            "stockfish-x86-64.exe",
        ]
    } else if is_x86_feature_detected!("sse4.1") && is_x86_feature_detected!("popcnt") {
        vec!["stockfish-sse41-popcnt.exe", "stockfish-x86-64.exe"]
    } else {
        vec!["stockfish-x86-64.exe"]
    }
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
fn windows_variant_candidates() -> Vec<&'static str> {
    vec!["stockfish-x86-64.exe"]
}

/// A short description of the CPU capabilities the engine selection used.
/// Included in start-up failures so a user can report unusable hardware.
pub fn cpu_description() -> String {
    let arch = std::env::consts::ARCH;
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let mut features = Vec::new();
        if is_x86_feature_detected!("sse4.1") {
            features.push("sse4.1");
        }
        if is_x86_feature_detected!("popcnt") {
            features.push("popcnt");
        }
        if is_x86_feature_detected!("avx2") {
            features.push("avx2");
        }
        if is_x86_feature_detected!("bmi2") {
            features.push("bmi2");
        }
        if features.is_empty() {
            format!("{arch} (baseline x86-64)")
        } else {
            format!("{arch} ({})", features.join(", "))
        }
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        arch.to_string()
    }
}

/// Places the bundled engine may live, relative to the running binary or the
/// source tree during development.
fn bundled_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent().map(Path::to_path_buf);
        // target/debug/chess-trainer -> target/debug, target, repo root
        for _ in 0..4 {
            let Some(current) = dir.clone() else { break };
            roots.push(current.join("engine"));
            roots.push(current.join("assets").join("engine"));
            dir = current.parent().map(Path::to_path_buf);
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    roots.push(manifest.join("assets").join("engine"));
    roots
}

fn system_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(path) = std::env::var("CHESS_TRAINER_ENGINE") {
        out.push(PathBuf::from(path));
    }
    for dir in std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .unwrap_or_default()
    {
        out.push(dir.join(executable_name()));
    }
    for fixed in [
        "/usr/games/stockfish",
        "/usr/bin/stockfish",
        "/usr/local/bin/stockfish",
    ] {
        out.push(PathBuf::from(fixed));
    }
    out
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Parse a UCI `info` line. Returns `None` for lines carrying no search data
/// (`info string`, `info currmove`) so the UI is not woken for nothing.
pub fn parse_info(line: &str) -> Option<SearchInfo> {
    let mut info = SearchInfo::default();
    let mut saw_data = false;
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "info" {
        return None;
    }
    let rest: Vec<&str> = tokens.collect();
    let mut i = 0;
    while i < rest.len() {
        match rest[i] {
            "depth" => {
                if let Some(v) = rest.get(i + 1).and_then(|v| v.parse().ok()) {
                    info.depth = v;
                    saw_data = true;
                }
                i += 2;
            }
            "seldepth" => {
                if let Some(v) = rest.get(i + 1).and_then(|v| v.parse().ok()) {
                    info.seldepth = v;
                }
                i += 2;
            }
            "multipv" => {
                if let Some(v) = rest.get(i + 1).and_then(|v| v.parse().ok()) {
                    info.multipv = v;
                }
                i += 2;
            }
            "score" => {
                match rest.get(i + 1).copied() {
                    Some("cp") => {
                        if let Some(v) = rest.get(i + 2).and_then(|v| v.parse().ok()) {
                            info.score = Some(Score::Cp(v));
                            saw_data = true;
                        }
                        i += 3;
                    }
                    Some("mate") => {
                        if let Some(v) = rest.get(i + 2).and_then(|v| v.parse().ok()) {
                            info.score = Some(Score::Mate(v));
                            saw_data = true;
                        }
                        i += 3;
                    }
                    _ => i += 2,
                }
                // Mark a bound score; its PV may be truncated at a cutoff.
                if matches!(rest.get(i), Some(&"lowerbound") | Some(&"upperbound")) {
                    info.is_bound = true;
                    i += 1;
                }
            }
            "nodes" => {
                info.nodes = rest.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "nps" => {
                info.nps = rest.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "time" => {
                info.time_ms = rest.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "hashfull" => {
                info.hashfull = rest.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "tbhits" => {
                info.tbhits = rest.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0);
                i += 2;
            }
            "pv" => {
                info.pv = rest[i + 1..].iter().map(|s| s.to_string()).collect();
                saw_data = true;
                break;
            }
            "currmove" | "currmovenumber" | "string" | "refutation" | "currline" => break,
            _ => i += 1,
        }
    }
    saw_data.then_some(info)
}

/// Parse a `bestmove` line into (move, ponder).
pub fn parse_bestmove(line: &str) -> Option<(String, Option<String>)> {
    let mut tokens = line.split_whitespace();
    if tokens.next()? != "bestmove" {
        return None;
    }
    let mv = tokens.next()?.to_string();
    let mut ponder = None;
    if tokens.next() == Some("ponder") {
        ponder = tokens.next().map(str::to_string);
    }
    Some((mv, ponder))
}

/// Parse an `option name ...` line from the handshake.
pub fn parse_option(line: &str) -> Option<UciOption> {
    let rest = line.strip_prefix("option name ")?;
    let (name, tail) = rest.split_once(" type ")?;
    let mut parts = tail.split_whitespace();
    let kind = parts.next()?.to_string();
    let mut opt = UciOption {
        name: name.to_string(),
        kind,
        default: None,
        min: None,
        max: None,
    };
    let fields: Vec<&str> = parts.collect();
    let mut i = 0;
    while i < fields.len() {
        match fields[i] {
            "default" => {
                // Default values may contain spaces up to the next keyword.
                let mut value = vec![fields.get(i + 1).copied().unwrap_or("")];
                let mut j = i + 2;
                while j < fields.len() && !is_option_keyword(fields[j]) {
                    value.push(fields[j]);
                    j += 1;
                }
                opt.default = Some(value.join(" "));
                i = j;
            }
            "min" => {
                opt.min = fields.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            "max" => {
                opt.max = fields.get(i + 1).and_then(|v| v.parse().ok());
                i += 2;
            }
            _ => i += 1,
        }
    }
    Some(opt)
}

fn is_option_keyword(word: &str) -> bool {
    matches!(word, "default" | "min" | "max" | "var")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn info_line_is_parsed_completely() {
        let line = "info depth 22 seldepth 31 multipv 2 score cp -47 nodes 8452133 nps 4210000 hashfull 321 tbhits 0 time 2008 pv e2e4 e7e5 g1f3";
        let info = parse_info(line).expect("info parses");
        assert_eq!(info.depth, 22);
        assert_eq!(info.seldepth, 31);
        assert_eq!(info.multipv, 2);
        assert_eq!(info.score, Some(Score::Cp(-47)));
        assert_eq!(info.pv, vec!["e2e4", "e7e5", "g1f3"]);
        assert_eq!(info.nodes, 8_452_133);
        assert_eq!(info.nps, 4_210_000);
        assert_eq!(info.time_ms, 2008);
        assert_eq!(info.hashfull, 321);
        assert!(!info.is_bound);
    }

    #[test]
    fn bound_lines_are_marked_and_preserve_truncated_pv() {
        let line = "info depth 21 seldepth 30 multipv 1 score cp -49 lowerbound nodes 1 nps 1 hashfull 1 tbhits 0 time 700 pv f8g7 e2e4";
        let info = parse_info(line).expect("bound info parses");
        assert!(info.is_bound);
        assert_eq!(info.score, Some(Score::Cp(-49)));
        assert_eq!(info.pv, vec!["f8g7", "e2e4"]);
    }

    #[test]
    fn mate_scores_parse_and_convert() {
        let info = parse_info("info depth 12 score mate -3 pv h7h8q").unwrap();
        assert_eq!(info.score, Some(Score::Mate(-3)));
        let s = info.score.unwrap();
        assert!(s.centipawns() < -9000);
        assert_eq!(Score::Cp(50).white_cp(false), -50);
    }

    #[test]
    fn info_strings_are_ignored() {
        assert!(parse_info("info string NNUE evaluation using nn-1111.nnue").is_none());
        assert!(parse_info("info currmove e2e4 currmovenumber 1").is_none());
    }

    #[test]
    fn bestmove_and_ponder_parse() {
        assert_eq!(
            parse_bestmove("bestmove e2e4 ponder e7e5"),
            Some(("e2e4".into(), Some("e7e5".into())))
        );
        assert_eq!(parse_bestmove("bestmove 0000"), Some(("0000".into(), None)));
    }

    #[test]
    fn option_lines_parse_with_ranges_and_spaced_defaults() {
        let opt = parse_option("option name UCI_Elo type spin default 1320 min 1320 max 3190")
            .expect("option parses");
        assert_eq!(opt.name, "UCI_Elo");
        assert_eq!(opt.kind, "spin");
        assert_eq!(opt.default.as_deref(), Some("1320"));
        assert_eq!(opt.min, Some(1320));
        assert_eq!(opt.max, Some(3190));

        let path = parse_option("option name SyzygyPath type string default <empty>").unwrap();
        assert_eq!(path.default.as_deref(), Some("<empty>"));

        let check = parse_option("option name Clear Hash type button").unwrap();
        assert_eq!(check.kind, "button");
        assert!(check.min.is_none());
    }

    #[test]
    fn an_engine_name_is_split_into_product_and_version() {
        let info = EngineInfo {
            name: "Stockfish 19".into(),
            author: "the Stockfish developers".into(),
            options: Vec::new(),
            path: PathBuf::from("/usr/games/stockfish"),
            bundled: false,
        };
        assert_eq!(
            info.name_and_version(),
            ("Stockfish".to_string(), "19".to_string())
        );

        let unnamed = EngineInfo {
            name: "Stockfish".into(),
            ..info
        };
        assert_eq!(
            unnamed.name_and_version(),
            ("Stockfish".to_string(), String::new())
        );
    }

    #[test]
    fn analyze_commands_are_well_formed() {
        let mut req = AnalyzeRequest::new(7, "8/8/8/8/8/8/8/K6k w - - 0 1");
        req.moves = vec!["e2e4".into()];
        req.depth = Some(12);
        req.movetime_ms = Some(500);
        assert_eq!(
            req.position_command(),
            "position fen 8/8/8/8/8/8/8/K6k w - - 0 1 moves e2e4"
        );
        assert_eq!(req.go_command(), "go depth 12 movetime 500");

        let empty = AnalyzeRequest::new(1, "startpos");
        assert_eq!(empty.go_command(), "go depth 18");
    }

    /// End-to-end check against the real binary: handshake, search, legal move.
    ///
    /// Skipped with a message when no Stockfish is installed, so a machine
    /// without an engine still gets a green unit test run.
    const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    /// A fake UCI engine that exits during its first search, then behaves.
    /// The worker must restart it, emit `Recovered`, and serve a new search.
    #[cfg(unix)]
    #[test]
    fn a_crashed_engine_is_restarted_and_serves_the_next_search() {
        use std::os::unix::fs::PermissionsExt;

        let id = std::process::id();
        let path = std::env::temp_dir().join(format!("fakefish-{id}.sh"));
        let counter = std::env::temp_dir().join(format!("fakefish-{id}.count"));
        let _ = std::fs::remove_file(&counter);
        let script = format!(
            "#!/bin/sh\n\
             c=\"{}\"\n\
             if [ -f \"$c\" ]; then n=$(( $(cat \"$c\") + 1 )); else n=1; fi\n\
             echo $n > \"$c\"\n\
             while IFS= read -r line; do\n\
               case \"$line\" in\n\
                 uci) printf 'id name Fakefish\\nid author tests\\noption name Hash type spin default 16 min 1 max 1024\\nuciok\\n' ;;\n\
                 isready) printf 'readyok\\n' ;;\n\
                 go*) if [ \"$n\" -eq 1 ]; then exit 1; else printf 'bestmove e2e4\\n'; fi ;;\n\
                 quit) exit 0 ;;\n\
               esac\n\
             done\n",
            counter.display()
        );
        std::fs::write(&path, script).expect("write fake engine");
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).unwrap();

        let mut manager = EngineManager::start(
            Some(EngineBinary {
                path: path.clone(),
                bundled: false,
            }),
            EngineMode::Single,
            EngineOptions::opponent(16),
        );

        let wait_for = |manager: &mut EngineManager, what: &str| {
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                for event in manager.poll() {
                    if what == "recovered" && matches!(event, EngineEvent::Recovered { .. }) {
                        return true;
                    }
                    if what == "ready" && matches!(event, EngineEvent::Ready { .. }) {
                        return true;
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        };

        assert!(
            wait_for(&mut manager, "ready"),
            "fake engine never became ready"
        );
        let first = manager
            .analyze(EngineRole::Opponent, AnalyzeRequest::new(0, START_FEN))
            .expect("first search submitted");
        assert!(first > 0);
        assert!(
            wait_for(&mut manager, "recovered"),
            "the crash was never reported and recovered from"
        );
        assert!(manager.is_ready(EngineRole::Opponent));

        // The restarted process answers the next search.
        let id = manager
            .analyze(EngineRole::Opponent, AnalyzeRequest::new(0, START_FEN))
            .expect("second search submitted");
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut best = None;
        while Instant::now() < deadline && best.is_none() {
            for event in manager.poll() {
                if let EngineEvent::BestMove { id: got, mv, .. } = event
                    && got == id
                {
                    best = Some(mv);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(best.as_deref(), Some("e2e4"));

        manager.stop(EngineRole::Opponent);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&counter);
    }

    #[test]
    fn real_engine_completes_a_handshake_and_moves() {
        let Some(binary) = discover() else {
            eprintln!("no Stockfish found; skipping live engine test");
            return;
        };
        let mut manager =
            EngineManager::start(Some(binary), EngineMode::Split, EngineOptions::opponent(32));

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for event in manager.poll() {
                if let EngineEvent::Ready { info, .. } = event {
                    assert!(info.name.starts_with("Stockfish"), "got {}", info.name);
                    assert!(
                        info.elo_range().is_some(),
                        "UCI_Elo range was not advertised"
                    );
                    ready = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            ready,
            "engine never completed the handshake: {:?}",
            manager.last_error()
        );

        let game = crate::chess_core::Game::new();
        let mut request = AnalyzeRequest::new(0, game.fen());
        request.depth = Some(8);
        let id = manager
            .analyze(EngineRole::Opponent, request)
            .expect("search submitted");

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut best: Option<String> = None;
        while Instant::now() < deadline && best.is_none() {
            for event in manager.poll() {
                if let EngineEvent::BestMove { id: got, mv, .. } = event
                    && got == id
                {
                    best = Some(mv);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let mv = best.expect("engine returned a move");
        assert_ne!(mv, "0000");
        let mut played = game;
        played
            .play_uci(&mv)
            .unwrap_or_else(|e| panic!("engine move {mv} was illegal: {e}"));
    }

    /// The coach asks for three lines. MultiPV is an option, not a `go`
    /// parameter, so this fails with a single line if the width is only put in
    /// the `go` command.
    #[test]
    fn a_requested_width_really_returns_that_many_lines() {
        let Some(binary) = discover() else {
            eprintln!("no Stockfish found; skipping MultiPV test");
            return;
        };
        let mut manager =
            EngineManager::start(Some(binary), EngineMode::Split, EngineOptions::coach(32, 1));

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for event in manager.poll() {
                if let EngineEvent::Ready { .. } = event {
                    ready = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ready, "engine never completed the handshake");

        let game = crate::chess_core::Game::new();
        let mut request = AnalyzeRequest::new(0, game.fen());
        request.movetime_ms = Some(400);
        request.multipv = Some(3);
        let id = manager
            .analyze(EngineRole::Coach, request)
            .expect("search submitted");

        let mut seen: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        let mut scores = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut done = false;
        while Instant::now() < deadline && !done {
            for event in manager.poll() {
                match event {
                    EngineEvent::Info { id: got, info, .. } if got == id => {
                        seen.insert(info.multipv);
                        if let Some(score) = info.score {
                            scores.push((info.pv.first().cloned(), score));
                        }
                    }
                    EngineEvent::BestMove { id: got, .. } if got == id => done = true,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(done, "the search never finished");
        assert_eq!(
            seen.into_iter().collect::<Vec<_>>(),
            vec![1, 2, 3],
            "three lines were requested; got {scores:?}"
        );
        assert!(scores.len() >= 3);
    }

    #[test]
    fn single_engine_mode_serves_both_roles() {
        let Some(binary) = discover() else {
            eprintln!("no Stockfish found; skipping single-engine test");
            return;
        };
        let mut manager = EngineManager::start(
            Some(binary),
            EngineMode::Single,
            EngineOptions::opponent(32),
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut ready = false;
        while Instant::now() < deadline && !ready {
            for event in manager.poll() {
                if matches!(event, EngineEvent::Ready { .. }) {
                    ready = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(ready, "engine never became ready");
        assert!(manager.is_ready(EngineRole::Opponent));
        assert!(manager.is_ready(EngineRole::Coach));

        let mut request = AnalyzeRequest::new(0, crate::chess_core::Game::new().fen());
        request.depth = Some(6);
        let id = manager
            .analyze(EngineRole::Coach, request)
            .expect("coach search");
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut got = false;
        while Instant::now() < deadline && !got {
            for event in manager.poll() {
                if let EngineEvent::BestMove {
                    role, id: got_id, ..
                } = event
                    && got_id == id
                {
                    assert_eq!(role, EngineRole::Coach);
                    got = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(got, "single engine did not answer the coach job");
    }

    #[test]
    fn elo_range_comes_from_the_engine_options() {
        let info = EngineInfo {
            name: "Stockfish 19".into(),
            author: "the Stockfish developers".into(),
            options: vec![UciOption {
                name: "UCI_Elo".into(),
                kind: "spin".into(),
                default: Some("1320".into()),
                min: Some(1320),
                max: Some(3190),
            }],
            path: PathBuf::from("/nonexistent"),
            bundled: false,
        };
        assert_eq!(info.elo_range(), Some((1320, 3190)));
    }

    #[test]
    fn windows_variants_fall_back_to_the_generic_build() {
        let candidates = bundled_candidates("windows-x86-64");
        assert!(candidates.contains(&"stockfish-avx2.exe") || cfg!(not(any(target_arch = "x86", target_arch = "x86_64"))));
        assert!(candidates.contains(&"stockfish-x86-64.exe"));
        assert_eq!(candidates.last(), Some(&"stockfish.exe"));
        let generic = EngineBinary {
            path: PathBuf::from("/tmp/stockfish-x86-64.exe"),
            bundled: true,
        };
        assert!(generic.display_name().contains("generic x86-64"));
        let plain = EngineBinary {
            path: PathBuf::from("/tmp/stockfish.exe"),
            bundled: true,
        };
        assert_eq!(plain.display_name(), "Stockfish (bundled)");
        assert!(!cpu_description().is_empty());
    }
}
