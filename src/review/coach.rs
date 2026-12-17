//! Live coach state: the per-ply evaluation history and classifications.
//!
//! The live screen and the game review must judge moves identically, so both
//! read the category from `review::mod` and the sentence from
//! `review::commentary`. This module only keeps the bookkeeping: what the
//! engine said about each position, which move led to it, and the resulting
//! note.
//!
//! One engine search is outstanding at a time. Results are keyed by request id
//! so a reply for an abandoned position can never overwrite a newer one.

use shakmaty::{Chess, Position, Square};

use crate::engine::{Score, SearchInfo};

use super::commentary::{self, Note};
use super::{Classification, Judgement, Line, PositionEval, captures_equal_or_lesser};

/// MultiPV width for the live coach. Three lines is enough to tell "best"
/// from "only good move" without spending the whole second on analysis.
pub const MULTIPV: u32 = 3;

/// Search budget per position. This keeps the evaluation inside the one-second
/// target on the default settings while still reaching a useful depth.
pub const MOVETIME_MS: u64 = 700;

/// How much the coach interrupts the player. The mapping lives here so the
/// live panel and the settings row cannot disagree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strictness {
    Silent,
    BlundersOnly,
    Full,
}

impl Strictness {
    pub const ALL: [Strictness; 3] = [
        Strictness::Silent,
        Strictness::BlundersOnly,
        Strictness::Full,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Strictness::Silent => "silent",
            Strictness::BlundersOnly => "blunders",
            Strictness::Full => "full",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Strictness::Silent => "Silent",
            Strictness::BlundersOnly => "Blunders only",
            Strictness::Full => "Full feedback",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Strictness::Silent => {
                "Feedback is off. Evaluation and classification still run, so the review stays accurate."
            }
            Strictness::BlundersOnly => "Only mistakes, misses and blunders are shown.",
            Strictness::Full => "Every classified move is explained.",
        }
    }

    /// Whether a move of this category is shown under this strictness.
    pub fn shows(self, class: Classification) -> bool {
        match self {
            Strictness::Silent => false,
            Strictness::BlundersOnly => matches!(
                class,
                Classification::Mistake | Classification::Miss | Classification::Blunder
            ),
            Strictness::Full => true,
        }
    }
}

/// A move as it was played, with everything needed to judge it later.
#[derive(Clone, Debug)]
pub struct MoveRecord {
    /// The position index before the move: 0 for the first ply.
    pub ply: usize,
    /// FEN of the position before the move, for SAN and sacrifice checks.
    pub fen_before: String,
    pub uci: String,
    pub san: String,
    /// Destination square, with castling written as the king's target.
    pub to: Option<Square>,
    /// The opponent's repertoire produced this move.
    pub in_book: bool,
    /// The clock was under thirty seconds when the move was played.
    pub time_pressure: bool,
    /// The move leaves real material en prise.
    pub sacrifice: bool,
    /// The move captured a piece, so the opponent's reply can be a recapture.
    pub captured: bool,
}

/// One classified move, ready for the board and the move report.
#[derive(Clone, Debug)]
pub struct MoveReport {
    pub ply: usize,
    pub san: String,
    pub from: Option<Square>,
    pub to: Option<Square>,
    pub class: Classification,
    pub note: Note,
    pub eval_before: Score,
    pub eval_after: Score,
}

impl MoveReport {
    /// "12." or "12..." for the side that played it.
    pub fn move_label(&self) -> String {
        let number = self.ply / 2 + 1;
        if self.ply.is_multiple_of(2) {
            format!("{number}.")
        } else {
            format!("{number}...")
        }
    }
}

/// One graded move, flattened for storage.
///
/// The live coach and the full review both persist through this shape, so a
/// stored pass always carries the same fields whichever produced it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredGrade {
    pub ply: usize,
    pub san: String,
    /// The category key, as `Classification::key` spells it.
    pub classification: String,
    pub cp_before: i32,
    pub cp_after: i32,
    /// Share of the expected score the move cost, 0.0–1.0.
    pub win_loss: f64,
    /// The accuracy formula's output for this move, 0–100.
    pub accuracy: f64,
    pub best_move: Option<String>,
    /// The note's paragraphs, joined for one text column.
    pub comment: String,
}

/// Everything the live coach knows about this game.
#[derive(Clone, Debug)]
pub struct CoachState {
    pub strictness: Strictness,
    pub show_eval: bool,
    pub show_arrow: bool,
    /// Settings have been read from the profile once.
    pub loaded: bool,
    /// `evals[i]` is the engine's view of the position at ply `i`.
    pub evals: Vec<Option<PositionEval>>,
    /// `records[i]` is the move played from position `i`, or `None` for a ply
    /// the coach joined after it was played.
    records: Vec<Option<MoveRecord>>,
    pub reports: Vec<Option<MoveReport>>,
    /// The outstanding search: (request id, target ply).
    request: Option<(u64, usize)>,
    pending: Vec<Option<Line>>,
    pending_depth: u32,
    pub analysing: bool,
    pub last_error: Option<String>,
}

impl Default for CoachState {
    fn default() -> Self {
        Self::new()
    }
}

impl CoachState {
    pub fn new() -> Self {
        Self {
            strictness: Strictness::Full,
            show_eval: true,
            show_arrow: true,
            loaded: false,
            evals: vec![None],
            records: Vec::new(),
            reports: Vec::new(),
            request: None,
            pending: Vec::new(),
            pending_depth: 0,
            analysing: false,
            last_error: None,
        }
    }

    /// Start a new game: keep the player's preferences, drop the analysis.
    pub fn reset(&mut self) {
        self.evals = vec![None];
        self.records.clear();
        self.reports.clear();
        self.request = None;
        self.pending.clear();
        self.pending_depth = 0;
        self.analysing = false;
        self.last_error = None;
    }

    /// Grow the history to cover a game loaded with moves already played.
    /// Past plies stay unevaluated; they simply have no report.
    pub fn cover(&mut self, ply: usize) {
        if self.evals.len() < ply + 1 {
            self.evals.resize(ply + 1, None);
        }
        if self.reports.len() < ply {
            self.reports.resize(ply, None);
        }
    }

    /// Drop everything after a takeback.
    pub fn truncate(&mut self, ply: usize) {
        self.evals.truncate(ply + 1);
        if self.evals.is_empty() {
            self.evals.push(None);
        }
        self.records.truncate(ply);
        self.reports.truncate(ply);
        self.request = None;
        self.pending.clear();
        self.analysing = false;
    }

    pub fn record(&mut self, record: MoveRecord) {
        let ply = record.ply;
        self.records.truncate(ply);
        if self.records.len() < ply {
            self.records.resize(ply, None);
        }
        self.records.push(Some(record));
        self.reports.truncate(ply);
        self.reports.push(None);
        if self.evals.len() < ply + 2 {
            self.evals.resize(ply + 2, None);
        } else {
            self.evals.truncate(ply + 2);
            self.evals[ply + 1] = None;
        }
    }

    pub fn begin(&mut self, ply: usize, id: u64) {
        self.request = Some((id, ply));
        self.pending = vec![None; MULTIPV as usize];
        self.pending_depth = 0;
        self.analysing = true;
        self.last_error = None;
    }

    pub fn is_waiting(&self) -> bool {
        self.request.is_some()
    }

    pub fn request_id(&self) -> Option<u64> {
        self.request.map(|(id, _)| id)
    }

    pub fn feed(&mut self, info: &SearchInfo) {
        if self.request.is_none() {
            return;
        }
        // Bound scores at a cutoff can carry a truncated PV. Keep the last
        // complete line, matching the review pipeline.
        if info.is_bound {
            return;
        }
        if let Some(score) = info.score {
            let slot = info.multipv.saturating_sub(1) as usize;
            if slot < self.pending.len() && !info.pv.is_empty() {
                self.pending[slot] = Some(Line {
                    uci: info.pv[0].clone(),
                    score,
                    pv: info.pv.clone(),
                });
            }
            self.pending_depth = self.pending_depth.max(info.depth);
        }
    }

    /// Store the finished search and classify the move that led to it.
    pub fn finish(&mut self, id: u64) -> bool {
        let Some((rid, ply)) = self.request else {
            return false;
        };
        if rid != id {
            return false;
        }
        self.request = None;
        self.analysing = false;
        let lines: Vec<Line> = self.pending.drain(..).flatten().collect();
        let depth = self.pending_depth;
        if lines.is_empty() {
            return false;
        }
        if ply >= self.evals.len() {
            self.evals.resize(ply + 1, None);
        }
        self.evals[ply] = Some(PositionEval { ply, lines, depth });
        self.classify(ply);
        true
    }

    pub fn cancel(&mut self, id: u64) {
        if matches!(self.request, Some((rid, _)) if rid == id) {
            self.request = None;
            self.pending.clear();
            self.analysing = false;
        }
    }

    pub fn fail(&mut self, message: impl Into<String>) {
        if self.request.is_some() {
            self.request = None;
            self.pending.clear();
            self.analysing = false;
            self.last_error = Some(message.into());
        }
    }

    /// Build the report for the move that ended at `ply`.
    fn classify(&mut self, ply: usize) {
        if ply == 0 {
            return;
        }
        if self.reports.len() < ply {
            self.reports.resize(ply, None);
        }
        let Some(record) = self.records.get(ply - 1).cloned().flatten() else {
            return;
        };
        let (Some(before_eval), Some(after_eval)) = (
            self.evals.get(ply - 1).and_then(|e| e.clone()),
            self.evals.get(ply).and_then(|e| e.clone()),
        ) else {
            return;
        };
        let (Some(before), Some(after)) = (before_eval.score(), after_eval.score()) else {
            return;
        };
        let Ok(game) = crate::chess_core::Game::from_fen(&record.fen_before) else {
            return;
        };
        let position: &Chess = game.position();
        let Some(mv) = crate::chess_core::parse_uci(position, &record.uci) else {
            return;
        };
        let played_pv = before_eval
            .lines
            .iter()
            .find(|l| l.uci.eq_ignore_ascii_case(&record.uci))
            .map(|l| l.pv.clone())
            .unwrap_or_else(|| vec![record.uci.clone()]);
        let legal_moves = position.legal_moves().len();
        let is_capture = super::is_capture(mv);
        let prev_record = self
            .records
            .get(ply.wrapping_sub(2))
            .and_then(|r| r.as_ref());
        let prev_to = prev_record.and_then(|r| r.to);
        let prev_captured = prev_record.is_some_and(|r| r.captured);
        let is_recapture = is_capture
            && prev_captured
            && crate::chess_core::move_to(mv).is_some_and(|to| Some(to) == prev_to);
        let prev_loss = if ply >= 2 {
            match (
                self.evals
                    .get(ply - 2)
                    .and_then(|e| e.as_ref())
                    .and_then(|e| e.score()),
                self.evals
                    .get(ply - 1)
                    .and_then(|e| e.as_ref())
                    .and_then(|e| e.score()),
            ) {
                (Some(before_prev), Some(after_prev)) => Some(
                    (super::expectation(before_prev.centipawns())
                        - (1.0 - super::expectation(after_prev.centipawns())))
                    .max(0.0),
                ),
                _ => None,
            }
        } else {
            None
        };
        let sacrifice = record.sacrifice
            && super::is_true_sacrifice(position, mv, &played_pv, &super::Rules::load_default());
        let judgement = Judgement {
            played_uci: record.uci.clone(),
            best_uci: before_eval.best_uci().map(str::to_string),
            alternatives: before_eval.lines.clone(),
            before: Some(before),
            after: Some(after),
            in_book: record.in_book,
            sacrifice,
            legal_moves,
            is_recapture,
            capture_excluded: captures_equal_or_lesser(mv),
            prev_loss,
            time_pressure: record.time_pressure,
            ply: record.ply,
        };
        let Some(class) = judgement.classification() else {
            return;
        };
        let Some(note) = commentary::note(position, mv, &judgement, class) else {
            return;
        };
        self.reports[ply - 1] = Some(MoveReport {
            ply: record.ply,
            san: record.san,
            from: crate::chess_core::move_from(mv),
            to: record.to,
            class,
            note,
            eval_before: before,
            eval_after: after,
        });
    }

    /// The evaluation of the position at `ply`, if the coach has it.
    pub fn eval_at(&self, ply: usize) -> Option<&PositionEval> {
        self.evals.get(ply).and_then(Option::as_ref)
    }

    pub fn report_at(&self, ply: usize) -> Option<&MoveReport> {
        self.reports.get(ply).and_then(Option::as_ref)
    }

    /// Every graded move, flattened for the database.
    ///
    /// Scores are stored from the mover's own point of view, matching the review
    /// pipeline's convention; win loss is the share of the expected score the
    /// move cost, not a percentage.
    pub fn grades(&self) -> Vec<StoredGrade> {
        let config = super::accuracy::AccuracyConfig::default();
        self.reports()
            .map(|report| {
                let win_loss = (report.note.loss_pct / 100.0).clamp(0.0, 1.0);
                StoredGrade {
                    ply: report.ply,
                    san: report.san.clone(),
                    classification: report.class.key().to_string(),
                    cp_before: report.eval_before.centipawns(),
                    cp_after: report.eval_after.centipawns(),
                    win_loss,
                    accuracy: config.move_accuracy(win_loss),
                    best_move: report.note.engine.clone(),
                    comment: report.note.paragraphs().join("\n\n"),
                }
            })
            .collect()
    }

    /// The deepest search behind any graded move, for the stored settings.
    pub fn graded_depth(&self) -> Option<u32> {
        self.reports()
            .flat_map(|report| [report.ply, report.ply + 1])
            .filter_map(|ply| self.eval_at(ply).map(|e| e.depth))
            .max()
    }

    /// Classified moves, oldest first, skipping plies the coach never saw.
    pub fn reports(&self) -> impl DoubleEndedIterator<Item = &MoveReport> {
        self.reports.iter().flatten()
    }

    pub fn graded_count(&self) -> usize {
        self.reports.iter().flatten().count()
    }
}

/// The first `limit` moves of an engine line in SAN, played out legally from
/// `position`. A line that stops being legal is cut there rather than guessed.
pub fn pv_san(position: &Chess, pv: &[String], limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut pos = position.clone();
    for uci in pv.iter().take(limit) {
        let Some(mv) = crate::chess_core::parse_uci(&pos, uci) else {
            break;
        };
        out.push(commentary::san_of(&pos, mv));
        let Ok(next) = pos.play(mv) else {
            break;
        };
        pos = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(multipv: u32, cp: i32, pv: &str) -> SearchInfo {
        SearchInfo {
            depth: 12,
            seldepth: 14,
            multipv,
            score: Some(Score::Cp(cp)),
            pv: vec![pv.to_string()],
            nodes: 100,
            nps: 1_000,
            time_ms: 100,
            hashfull: 0,
            tbhits: 0,
            is_bound: false,
        }
    }

    #[test]
    fn strictness_filters_by_category() {
        assert!(!Strictness::Silent.shows(Classification::Blunder));
        assert!(Strictness::BlundersOnly.shows(Classification::Blunder));
        assert!(Strictness::BlundersOnly.shows(Classification::Mistake));
        assert!(!Strictness::BlundersOnly.shows(Classification::Inaccuracy));
        assert!(Strictness::Full.shows(Classification::Best));
        for s in Strictness::ALL {
            assert_eq!(Strictness::from_key(s.key()), Some(s));
        }
    }

    #[test]
    fn a_finished_search_is_stored_and_classified() {
        let mut coach = CoachState::new();
        // Position before e4, evaluated at +30 with e4 best.
        coach.begin(0, 7);
        coach.feed(&info(1, 30, "e2e4"));
        coach.feed(&info(2, -40, "d2d4"));
        assert!(coach.finish(7));
        assert_eq!(coach.eval_at(0).unwrap().lines.len(), 2);
        assert_eq!(coach.eval_at(0).unwrap().depth, 12);
        assert!(coach.reports().count() == 0);
    }

    #[test]
    fn a_stale_result_is_ignored() {
        let mut coach = CoachState::new();
        coach.begin(0, 3);
        coach.feed(&info(1, 20, "e2e4"));
        assert!(!coach.finish(4));
        assert!(coach.is_waiting());
        assert!(coach.finish(3));
        assert!(!coach.is_waiting());
    }

    #[test]
    fn a_played_move_gets_a_report_with_a_full_note() {
        let mut coach = CoachState::new();
        // The position before the move: White to play, e4 is best.
        coach.begin(0, 1);
        coach.feed(&info(1, 25, "e2e4"));
        coach.feed(&info(2, 10, "d2d4"));
        assert!(coach.finish(1));
        // White plays e4; the coach then evaluates the position it reached.
        coach.record(MoveRecord {
            ply: 0,
            fen_before: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1".into(),
            uci: "e2e4".into(),
            san: "e4".into(),
            to: Some(shakmaty::Square::E4),
            in_book: false,
            time_pressure: false,
            sacrifice: false,
            captured: false,
        });
        coach.cover(1);
        coach.begin(1, 2);
        coach.feed(&info(1, -20, "e7e5"));
        assert!(coach.finish(2));
        let report = coach.report_at(0).expect("the first move is graded");
        assert_eq!(report.class, Classification::Best);
        assert!(report.note.swing.contains("%"));
        assert!(report.note.engine.is_some());
        assert!(report.note.paragraphs().len() >= 3);
    }

    /// Real engine, real blunder: 1.e4 e5 2.Qh5 Nc6 3.Qxf7+?? drops the queen
    /// to Kxf7. The coach must classify it, explain it and name a better move.
    #[test]
    fn a_real_blunder_is_classified_explained_and_corrected() {
        use crate::engine::{
            AnalyzeRequest, EngineEvent, EngineManager, EngineMode, EngineOptions, EngineRole,
        };
        use std::time::{Duration, Instant};

        let Some(binary) = crate::engine::discover() else {
            eprintln!("no Stockfish found; skipping live coach test");
            return;
        };
        let mut manager =
            EngineManager::start(Some(binary), EngineMode::Split, EngineOptions::coach(32, 1));
        // Handshake.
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
        assert!(ready, "the coach engine never started");

        // The game up to the blunder.
        let mut game = crate::chess_core::Game::new();
        for uci in ["e2e4", "e7e5", "d1h5", "b8c6"] {
            game.play_uci(uci).expect("legal opening move");
        }
        let fen_before = game.fen();
        let start_fen = game.start().fen.clone();
        let history = game.uci_history();

        let mut coach = CoachState::new();
        let run = |coach: &mut CoachState,
                   manager: &mut EngineManager,
                   ply: usize,
                   moves: Vec<String>| {
            let mut request = AnalyzeRequest::new(0, start_fen.clone());
            request.moves = moves;
            request.movetime_ms = Some(400);
            request.multipv = Some(MULTIPV);
            let id = manager
                .analyze(EngineRole::Coach, request)
                .expect("search submitted");
            coach.begin(ply, id);
            let deadline = Instant::now() + Duration::from_secs(20);
            while Instant::now() < deadline {
                for event in manager.poll() {
                    match event {
                        EngineEvent::Info { id: got, info, .. } if got == id => coach.feed(&info),
                        EngineEvent::BestMove { id: got, .. } if got == id => {
                            assert!(coach.finish(got));
                            return;
                        }
                        _ => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("the coach search never finished");
        };

        run(&mut coach, &mut manager, 0, Vec::new());
        coach.cover(5);
        run(&mut coach, &mut manager, 4, history.clone());

        game.play_uci("h5f7").expect("Qxf7 is legal");
        coach.record(MoveRecord {
            ply: 4,
            fen_before,
            uci: "h5f7".into(),
            san: "Qxf7+".into(),
            to: Some(shakmaty::Square::F7),
            in_book: false,
            time_pressure: false,
            sacrifice: false,
            captured: false,
        });
        let mut with_blunder = history.clone();
        with_blunder.push("h5f7".into());
        run(&mut coach, &mut manager, 5, with_blunder);

        let report = coach.report_at(4).expect("the blunder is graded");
        assert!(
            matches!(
                report.class,
                Classification::Mistake | Classification::Miss | Classification::Blunder
            ),
            "queen sacrifice graded as {:?}",
            report.class
        );
        assert!(
            report.note.engine.is_some(),
            "the note must name a better move"
        );
        assert!(report.note.engine.as_deref().unwrap().contains("Stockfish"));
        assert!(report.note.swing.contains("%"));
        assert!(!report.note.consequence.is_empty());
        assert!(report.note.primary.is_some(), "a queen blunder has a theme");
        assert_eq!(coach.graded_count(), 1);

        // The same grade, flattened for storage: the database row must carry the
        // category, both evaluations, the engine's recommendation and the note.
        let grades = coach.grades();
        assert_eq!(grades.len(), 1);
        assert_eq!(grades[0].san, "Qxf7+");
        assert_eq!(grades[0].classification, report.class.key());
        assert!(
            grades[0].cp_after > grades[0].cp_before.abs(),
            "the swing is stored"
        );
        assert!((0.0..=1.0).contains(&grades[0].win_loss));
        assert!(grades[0].best_move.is_some());
        assert!(grades[0].comment.contains("Stockfish"));
        assert!(coach.graded_depth().is_some_and(|d| d >= 8));

        // The same grades persist and read back, which is exactly what saving a
        // game with the coach's pass does.
        let mut db = crate::data::Db::open_in_memory().expect("in-memory db");
        let profile = db.create_profile("Player", "").unwrap();
        let stored_game = db
            .save_game(
                profile,
                &crate::data::NewGame {
                    white: "Player",
                    black: "Stockfish 19",
                    white_elo: None,
                    black_elo: None,
                    result: "0-1",
                    time_control: Some("300+0"),
                    eco: None,
                    opening: None,
                    played_at: 1_700_000_000,
                    pgn: "1. e4 e5 2. Qh5 Nc6 3. Qxf7+ Kxf7 0-1",
                    time_class: Some("blitz"),
                    player_colour: Some("white"),
                },
            )
            .unwrap();
        let inputs: Vec<crate::data::ReviewMoveInput<'_>> = grades
            .iter()
            .map(|g| crate::data::ReviewMoveInput {
                ply: g.ply,
                san: &g.san,
                classification: &g.classification,
                cp_before: Some(g.cp_before),
                cp_after: Some(g.cp_after),
                win_loss: Some(g.win_loss),
                accuracy: Some(g.accuracy),
                best_move: g.best_move.as_deref(),
                comment: Some(g.comment.as_str()),
                themes: None,
                alternatives: None,
            })
            .collect();
        let review = crate::data::ReviewInput {
            engine_name: "Stockfish",
            engine_version: "19",
            nnue: None,
            settings_hash: "live-coach|Stockfish 19|multipv=3|movetime=700",
            accuracy_white: None,
            accuracy_black: None,
            depth: coach.graded_depth(),
            thresholds: None,
            accuracy_config: None,
            moves: inputs,
        };
        let review_id = db.save_review(profile, stored_game, &review).unwrap();
        let back = db.review_moves(profile, review_id).unwrap();
        assert_eq!(back.len(), grades.len());
        assert_eq!(back[0].san, grades[0].san);
        assert_eq!(
            back[0].classification.as_deref(),
            Some(grades[0].classification.as_str())
        );
        assert_eq!(back[0].best_move, grades[0].best_move);
        assert!(back[0].win_loss.is_some_and(|w| w >= 0.0));
        // A live pass grades the game but does not close the review queue.
        assert_eq!(db.unreviewed_count(profile).unwrap(), 1);
    }

    #[test]
    fn pv_san_stops_at_the_first_illegal_move() {
        let pos = Chess::default();
        let san = pv_san(&pos, &["e2e4".into(), "e7e5".into(), "zzzz".into()], 5);
        assert_eq!(san, vec!["e4", "e5"]);
    }
}
