//! Calibration: bot-versus-bot gauntlets, Elo arithmetic and confidence.
//!
//! A gauntlet plays real games between two strength plans and converts the
//! score into an Elo gap. The confidence interval is reported alongside the
//! estimate, because a handful of games cannot establish an exact rating.
//!
//! The runner owns its own engine processes, so a long gauntlet never blocks
//! the board. It reports progress through a channel and stops when the caller
//! sets the cancel flag.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use shakmaty::Color;

use crate::chess_core::{self, Game, GameEnd};
use crate::data::RatingCurve;
use crate::data::ratings::RatingPoint;

use super::manager::{EngineManager, EngineMode, EngineRole};
use super::{
    AnalyzeRequest, CandidateSet, EngineBinary, EngineEvent, EngineOptions, Rng, StrengthPlan,
};

/// What a gauntlet was asked to do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GauntletConfig {
    /// The ladder bot being tested, when it is one. `None` means an ad-hoc
    /// reference with no catalog row behind it, which cannot be recorded.
    pub tested_bot: Option<i64>,
    pub tested_reference: u32,
    pub opponent_reference: u32,
    /// Games per side of the pairing. Two games means one as each colour.
    pub games: u32,
    /// Thinking time per move.
    pub move_ms: u64,
    /// Games that reach this many plies are recorded as unfinished.
    pub max_plies: u32,
    /// Statistical confidence the measured value must reach, in `(0, 1)`.
    /// The interval is reported at this level and the evidence bar is applied
    /// to it, so a stricter setting needs more games.
    #[serde(default = "default_confidence")]
    pub confidence: f64,
}

pub fn default_confidence() -> f64 {
    0.95
}

impl Default for GauntletConfig {
    fn default() -> Self {
        Self {
            tested_bot: None,
            tested_reference: 800,
            opponent_reference: 1200,
            games: 12,
            move_ms: 120,
            max_plies: 260,
            confidence: default_confidence(),
        }
    }
}

/// The score of one gauntlet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingResult {
    pub games: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    /// Games abandoned at the ply cap. Excluded from the score.
    pub unfinished: u32,
}

impl PairingResult {
    /// Games that produced a result.
    pub fn played(&self) -> u32 {
        self.wins + self.draws + self.losses
    }

    /// The tested bot's score, draws counting half. `0.0` when nothing was
    /// played, which callers must treat as "no information", not as a loss.
    pub fn score(&self) -> f64 {
        if self.played() == 0 {
            0.0
        } else {
            (f64::from(self.wins) + 0.5 * f64::from(self.draws)) / f64::from(self.played())
        }
    }

    pub fn add(&mut self, outcome: Outcome) {
        self.games += 1;
        match outcome {
            Outcome::Win => self.wins += 1,
            Outcome::Draw => self.draws += 1,
            Outcome::Loss => self.losses += 1,
            Outcome::Unfinished => self.unfinished += 1,
        }
    }
}

/// The result of one game, from the tested bot's point of view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Win,
    Draw,
    Loss,
    Unfinished,
}

/// One completed calibration, as persisted.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CalibrationReport {
    pub config: GauntletConfig,
    pub result: PairingResult,
    /// The Elo the tested bot measured, when the sample supports an estimate.
    pub measured_elo: Option<u32>,
    /// Half-width of the interval around the measured value, at the run's
    /// confidence level. `None` when the sample produced no interval at all;
    /// an infinite width is not a number, and must not be stored as one.
    pub margin: Option<f64>,
    /// The rating the opponent was anchored at for the calculation.
    pub opponent_anchor: u32,
    /// The rating map as it stood before the run. The map after the run is
    /// whatever the database holds once the measured point is written.
    pub before: Vec<RatingPoint>,
    /// Plain-language limits of what this run established.
    pub note: String,
}

impl CalibrationReport {
    /// Elo gap from the tested bot's side, with draws counting half.
    pub fn elo_gap(&self) -> f64 {
        elo_from_score(self.result.score())
    }
}

/// Elo difference implied by a score in `(0, 1)`.
///
/// The score is clamped away from the endpoints: a 0% or 100% result only
/// bounds the gap, and reporting an infinite rating would be dishonest.
pub fn elo_from_score(score: f64) -> f64 {
    let s = score.clamp(1e-4, 1.0 - 1e-4);
    -400.0 * ((1.0 - s) / s).log10()
}

/// Expected score of a player rated `diff` Elo above the opponent.
pub fn expected_score(diff: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf(-diff / 400.0))
}

/// Half-width of the 95% score interval, converted to Elo.
///
/// Uses the normal approximation on the score and the derivative of the Elo
/// curve at the observed score. With few games the interval is wide, which is
/// the point: the number is reported, not hidden.
/// Two-sided normal quantile for a confidence level, without pulling in a
/// statistics crate. Values outside `(0, 1)` fall back to 95%.
pub fn z_for_confidence(confidence: f64) -> f64 {
    match confidence {
        c if c < 0.80 => 1.2816,
        c if c < 0.87 => 1.4395,
        c if c < 0.93 => 1.6449,
        c if c < 0.97 => 1.9600,
        _ => 2.5758,
    }
}

/// Half-width of the interval around the observed score at `z` standard
/// errors, converted to Elo at the same point of the curve.
pub fn margin_at(result: &PairingResult, z: f64) -> f64 {
    let n = f64::from(result.played());
    if n < 2.0 {
        return f64::INFINITY;
    }
    let s = result.score();
    let se = (s * (1.0 - s) / n).sqrt();
    let hi = elo_from_score((s + z * se).clamp(0.0, 1.0));
    let lo = elo_from_score((s - z * se).clamp(0.0, 1.0));
    (hi - lo) / 2.0
}

/// The smallest sample that may move a rating, and the widest interval that
/// still counts as evidence.
pub const MIN_GAMES_FOR_MEASUREMENT: u32 = 8;
pub const MAX_MARGIN_FOR_MEASUREMENT: f64 = 350.0;

/// Convert a gauntlet score into a measured Elo for the tested bot.
///
/// `opponent_anchor` is the opponent's rating on the same scale, so the result
/// is only as good as that anchor. Returns `None` when the sample is too small
/// or too one-sided to support a number.
/// The Elo a score implies against an opponent at `opponent_anchor`, with the
/// evidence bar applied. A clean sweep or a sample that is too small or too
/// noisy returns `None`: that is a bound, not a measurement.
pub fn measurement_at(result: &PairingResult, opponent_anchor: u32, z: f64) -> Option<(u32, f64)> {
    if result.played() < MIN_GAMES_FOR_MEASUREMENT {
        return None;
    }
    let score = result.score();
    // A clean sweep is a bound, not a measurement.
    if !(0.0..1.0).contains(&score) || score <= 0.0 || score >= 1.0 {
        return None;
    }
    let margin = margin_at(result, z);
    if !margin.is_finite() || margin > MAX_MARGIN_FOR_MEASUREMENT {
        return None;
    }
    let elo = (f64::from(opponent_anchor) + elo_from_score(score)).round();
    if !(100.0..=4000.0).contains(&elo) {
        return None;
    }
    Some((elo as u32, margin))
}

/// The rating-map point a measured Elo implies.
///
/// The cross-system columns come from the curve that is being extended, so a
/// calibration never invents its own Chess.com or FIDE conversion.
pub fn point_for(curve: &RatingCurve, stockfish: u32) -> RatingPoint {
    RatingPoint {
        stockfish,
        chesscom: curve.chesscom_at(stockfish).unwrap_or(stockfish),
        fide: curve.fide_at(stockfish).unwrap_or(stockfish),
        calibrated: true,
    }
}

/// What persisting a report actually changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppliedCalibration {
    /// The run row was closed with its report.
    pub run_finished: bool,
    /// The bot's measured columns were updated.
    pub bot_updated: bool,
    /// The rating map gained a calibrated point.
    pub point: Option<RatingPoint>,
}

/// Store a finished gauntlet: close the run, record what was measured against
/// the tested bot, and write the calibrated point into the map.
///
/// A report without a usable measurement still closes the run, so history is
/// honest about what was attempted; it just moves no rating. Nothing is
/// recorded for a bot id that does not exist, and no value is invented.
pub fn apply_report(
    db: &crate::data::Db,
    run_id: i64,
    report: &CalibrationReport,
) -> anyhow::Result<AppliedCalibration> {
    let mut applied = AppliedCalibration::default();
    let json = serde_json::to_string(report)?;
    applied.run_finished = db.finish_calibration_run(run_id, report.result.games, &json)?;

    let Some(elo) = report.measured_elo else {
        return Ok(applied);
    };
    let Some(bot_id) = report.config.tested_bot else {
        return Ok(applied);
    };

    applied.bot_updated = db.record_measurement(bot_id, elo, report.result.played())?;
    if !applied.bot_updated {
        // No such bot: report the run, but do not seed the map with a rating
        // that belongs to nothing.
        return Ok(applied);
    }

    let curve = db.rating_curve()?;
    let point = point_for(&curve, elo);
    db.set_rating_point(point)?;
    applied.point = Some(point);
    Ok(applied)
}

/// A running gauntlet: poll events, set the flag to stop it.
pub struct Gauntlet {
    pub rx: Receiver<GauntletEvent>,
    pub cancel: Arc<AtomicBool>,
}

impl Gauntlet {
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Debug)]
pub enum GauntletEvent {
    Progress {
        played: u32,
        total: u32,
        result: PairingResult,
    },
    Finished(Box<CalibrationReport>),
    Failed(String),
}

/// Start a gauntlet on its own thread.
///
/// `before` is the current mapping, snapshotted so the report can show what
/// changed. `opponent_anchor` is the opponent's rating for the Elo arithmetic.
pub fn spawn(
    binary: EngineBinary,
    config: GauntletConfig,
    before: Vec<RatingPoint>,
    opponent_anchor: u32,
    tested_blunder: f32,
    opponent_blunder: f32,
) -> Gauntlet {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let _ = std::thread::Builder::new()
        .name("calibration-gauntlet".into())
        .spawn(move || {
            let outcome = run(
                binary,
                &config,
                &tx,
                &flag,
                opponent_anchor,
                tested_blunder,
                opponent_blunder,
            );
            match outcome {
                Ok(mut report) => {
                    // The map as it stood when the run started; persisting the
                    // measured point is the UI thread's job.
                    report.before = before;
                    let _ = tx.send(GauntletEvent::Finished(Box::new(report)));
                }
                Err(e) => {
                    let _ = tx.send(GauntletEvent::Failed(e));
                }
            }
        });
    Gauntlet { rx, cancel }
}

#[allow(clippy::too_many_arguments)] // worker loop needs the manager, cancellation and progress handles separately.
fn run(
    binary: EngineBinary,
    config: &GauntletConfig,
    tx: &Sender<GauntletEvent>,
    cancel: &Arc<AtomicBool>,
    opponent_anchor: u32,
    tested_blunder: f32,
    opponent_blunder: f32,
) -> Result<CalibrationReport, String> {
    let mut manager =
        EngineManager::start(Some(binary), EngineMode::Split, EngineOptions::opponent(32));

    // Wait for both processes to identify themselves.
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut info: Option<super::EngineInfo> = None;
    while Instant::now() < deadline {
        for event in manager.poll() {
            match event {
                EngineEvent::Ready { info: i, .. } => info = Some(i),
                EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. } => {
                    return Err(message);
                }
                _ => {}
            }
        }
        if manager.is_ready(EngineRole::Opponent) && manager.is_ready(EngineRole::Coach) {
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !(manager.is_ready(EngineRole::Opponent) && manager.is_ready(EngineRole::Coach)) {
        return Err("the engine did not finish its handshake".into());
    }

    let range = info.as_ref().and_then(super::EngineInfo::elo_range);
    let floor = match range {
        Some((min, _)) => min.clamp(0, u32::MAX as i64) as u32,
        None => config.tested_reference.max(config.opponent_reference) + 400,
    };
    let tested = StrengthPlan::for_bot(config.tested_reference, tested_blunder, range, floor, 32);
    let opponent = StrengthPlan::for_bot(
        config.opponent_reference,
        opponent_blunder,
        range,
        floor,
        32,
    );

    let mut rng = Rng::from_entropy();
    let mut result = PairingResult::default();
    let total = config.games;
    let started = Instant::now();

    for game_index in 0..total {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }
        // Alternate colours so neither bot keeps the first move.
        let tested_white = game_index % 2 == 0;
        let (white, black) = if tested_white {
            (&tested, &opponent)
        } else {
            (&opponent, &tested)
        };
        manager.set_options(EngineRole::Opponent, white.options.clone());
        manager.set_options(EngineRole::Coach, black.options.clone());

        let mut game = Game::new();
        let mut plies = 0u32;
        while game.end().is_none() && plies < config.max_plies {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let plan = if game.turn() == Color::White {
                white
            } else {
                black
            };
            let role = if game.turn() == Color::White {
                EngineRole::Opponent
            } else {
                EngineRole::Coach
            };
            let mv = best_move(
                &mut manager,
                role,
                plan,
                &game,
                config.move_ms,
                &mut rng,
                cancel,
            )?;
            game.play_uci(&mv)
                .map_err(|e| format!("engine move {mv}: {e}"))?;
            plies += 1;
        }

        let outcome = match game.end() {
            Some(GameEnd::Checkmate { winner }) => {
                let tested_colour = if tested_white {
                    Color::White
                } else {
                    Color::Black
                };
                if winner == tested_colour {
                    Outcome::Win
                } else {
                    Outcome::Loss
                }
            }
            Some(_) => Outcome::Draw,
            None => Outcome::Unfinished,
        };
        result.add(outcome);
        let _ = tx.send(GauntletEvent::Progress {
            played: game_index + 1,
            total,
            result,
        });
    }

    let elapsed = started.elapsed().as_secs_f64();
    let z = z_for_confidence(config.confidence);
    let measured = measurement_at(&result, opponent_anchor, z);
    let interval = margin_at(&result, z);
    // `margin_at` reports infinity when no two games finished. Nothing finite
    // exists to store in that case, and JSON has no infinity.
    let margin = interval.is_finite().then_some(interval);
    let level = (config.confidence * 100.0).round();
    let note = if let (Some(_), Some(width)) = (measured, margin) {
        format!(
            "{} finished games in {:.0}s. A {level:.0}% interval of ±{width:.0} Elo means the \
             measured value is an estimate, not an exact rating.",
            result.played(),
            elapsed
        )
    } else if result.played() < MIN_GAMES_FOR_MEASUREMENT {
        format!(
            "{} finished games is too small a sample to move the rating map. \
             Run at least {MIN_GAMES_FOR_MEASUREMENT} games.",
            result.played()
        )
    } else if let Some(width) = margin {
        format!(
            "The result was too one-sided, or ±{width:.0} Elo at {level:.0}% confidence is too \
             wide to move the map. Opponents closer in strength give a usable measurement."
        )
    } else {
        "No game reached a result, so there is no interval to report and the map is unchanged."
            .to_string()
    };

    Ok(CalibrationReport {
        config: config.clone(),
        result,
        measured_elo: measured.map(|(elo, _)| elo),
        margin,
        opponent_anchor,
        before: Vec::new(),
        note,
    })
}

/// Ask one role for a move and wait for it, applying the weakening layer when
/// the plan has one.
#[allow(clippy::too_many_arguments)] // benchmark search takes position, limits and its own engine session.
fn best_move(
    manager: &mut EngineManager,
    role: EngineRole,
    plan: &StrengthPlan,
    game: &Game,
    move_ms: u64,
    rng: &mut Rng,
    cancel: &Arc<AtomicBool>,
) -> Result<String, String> {
    let mut request = AnalyzeRequest::new(0, game.start().fen.clone());
    request.moves = game.uci_history();
    request.movetime_ms = Some(if plan.is_weakened() {
        // The gauntlet's own budget is shorter than a live game's.
        let factor = move_ms as f32 / plan.move_ms as f32;
        (plan.think_time(rng) as f32 * factor)
            .round()
            .clamp(20.0, 60_000.0) as u64
    } else {
        move_ms
    });
    if plan.multipv > 1 {
        request.multipv = Some(plan.multipv);
    }
    let id = manager
        .analyze(role, request)
        .ok_or_else(|| "the engine channel closed".to_string())?;

    let mut candidates = CandidateSet::new();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        for event in manager.poll() {
            match event {
                EngineEvent::Info { id: i, info, .. } if i == id => candidates.observe(&info),
                EngineEvent::BestMove { id: i, mv, .. } if i == id => {
                    let list = candidates.candidates();
                    let chosen = if plan.is_weakened() && !list.is_empty() {
                        let threat: Vec<bool> = list
                            .iter()
                            .map(|c| {
                                game.fen_after_uci(&c.uci)
                                    .map(|fen| chess_core::has_mate_in_one(&fen))
                                    .unwrap_or(false)
                            })
                            .collect();
                        plan.choose(&list, &threat, 0.0, rng)
                            .and_then(|i| list.get(i).map(|c| c.uci.clone()))
                    } else {
                        None
                    };
                    return Ok(chosen.unwrap_or(mv));
                }
                EngineEvent::Cancelled { id: i, .. } if i == id => {
                    return Err("search cancelled".into());
                }
                EngineEvent::Crashed { message, .. } | EngineEvent::Failed { message, .. } => {
                    return Err(message);
                }
                _ => {}
            }
        }
        if cancel.load(Ordering::Relaxed) {
            manager.stop(role);
            return Err("cancelled".into());
        }
        if Instant::now() > deadline {
            manager.stop(role);
            return Err("the engine did not answer within 15s".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elo_arithmetic_round_trips() {
        assert!((elo_from_score(0.5)).abs() < 1e-9);
        let up = elo_from_score(0.75);
        assert!((up - 190.85).abs() < 0.1, "{up}");
        assert!((elo_from_score(0.25) + 190.85).abs() < 0.1);
        // Expected score and the inverse agree.
        assert!((expected_score(up) - 0.75).abs() < 0.001);
        assert!((expected_score(0.0) - 0.5).abs() < 1e-9);
        // Endpoints are bounded rather than infinite.
        assert!(elo_from_score(0.0).is_finite());
        assert!((elo_from_score(0.0) + 1600.0).abs() < 1.0);
    }

    #[test]
    fn a_score_converts_to_the_documented_gap() {
        let mut result = PairingResult::default();
        for _ in 0..6 {
            result.add(Outcome::Win);
        }
        for _ in 0..2 {
            result.add(Outcome::Draw);
        }
        for _ in 0..4 {
            result.add(Outcome::Loss);
        }
        assert_eq!(result.played(), 12);
        assert!((result.score() - 7.0 / 12.0).abs() < 1e-9);
        // 7/12 is a 58% score: Perf = opponent + 400*log10(0.7/0.3) ~ +58.
        let gap = elo_from_score(result.score());
        assert!((gap - 58.45).abs() < 1.0, "gap {gap}");
        // The gap and the score are two views of the same result.
        assert!((expected_score(gap) - result.score()).abs() < 0.001);
    }

    #[test]
    fn confidence_narrows_with_more_games_and_is_reported() {
        let small = PairingResult {
            games: 10,
            wins: 6,
            draws: 1,
            losses: 3,
            unfinished: 1,
        };
        let large = PairingResult {
            games: 200,
            wins: 120,
            draws: 20,
            losses: 60,
            unfinished: 0,
        };
        let z = z_for_confidence(0.95);
        let small_margin = margin_at(&small, z);
        let large_margin = margin_at(&large, z);
        assert!(small_margin > large_margin);
        assert!(small_margin.is_finite());
        assert!(large_margin < 60.0, "large margin {large_margin}");

        // One game carries no interval at all.
        let single = PairingResult {
            games: 1,
            wins: 1,
            draws: 0,
            losses: 0,
            unfinished: 0,
        };
        assert!(!margin_at(&single, z).is_finite());
    }

    #[test]
    fn a_small_or_one_sided_sample_does_not_move_the_map() {
        let small = PairingResult {
            games: 4,
            wins: 3,
            draws: 0,
            losses: 1,
            unfinished: 0,
        };
        assert!(measurement_at(&small, 1200, z_for_confidence(0.95)).is_none());

        let sweep = PairingResult {
            games: 20,
            wins: 20,
            draws: 0,
            losses: 0,
            unfinished: 0,
        };
        assert!(measurement_at(&sweep, 1200, z_for_confidence(0.95)).is_none());

        let real = PairingResult {
            games: 20,
            wins: 12,
            draws: 3,
            losses: 5,
            unfinished: 1,
        };
        let (elo, margin) =
            measurement_at(&real, 1200, z_for_confidence(0.95)).expect("a usable estimate");
        assert!(elo > 1200 && elo < 1500, "elo {elo}");
        assert!(margin > 0.0 && margin < MAX_MARGIN_FOR_MEASUREMENT);
    }

    #[test]
    fn progress_counts_every_game_including_unfinished_ones() {
        let mut result = PairingResult::default();
        result.add(Outcome::Win);
        result.add(Outcome::Unfinished);
        result.add(Outcome::Loss);
        assert_eq!(result.games, 3);
        assert_eq!(
            result.played(),
            2,
            "unfinished games do not enter the score"
        );
        // The score and its complement are derived, not stored.
        assert!((result.score() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_report_round_trips_through_json() {
        let report = CalibrationReport {
            config: GauntletConfig::default(),
            result: PairingResult {
                games: 12,
                wins: 7,
                draws: 2,
                losses: 3,
                unfinished: 0,
            },
            measured_elo: Some(1430),
            margin: Some(120.0),
            opponent_anchor: 1320,
            before: vec![
                RatingPoint {
                    stockfish: 800,
                    chesscom: 850,
                    fide: 800,
                    calibrated: false,
                },
                RatingPoint {
                    stockfish: 1200,
                    chesscom: 1300,
                    fide: 1250,
                    calibrated: false,
                },
            ],
            note: "test".into(),
        };
        let json = serde_json::to_string(&report).unwrap();
        let back: CalibrationReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back.measured_elo, Some(1430));
        assert_eq!(back.result.wins, 7);
        assert_eq!(back.before.len(), report.before.len());

        // A run that established nothing has no interval to store. This must
        // survive JSON: an infinite width would serialise as `null` and fail.
        let empty = CalibrationReport {
            measured_elo: None,
            margin: None,
            ..report
        };
        let json = serde_json::to_string(&empty).unwrap();
        assert!(!json.contains("Infinity"));
        let back: CalibrationReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back.margin, None);
        assert_eq!(back.measured_elo, None);
    }

    fn test_db() -> crate::data::Db {
        let db = crate::data::Db::open_in_memory().unwrap();
        db.seed_rating_map().unwrap();
        db.seed_builtin_bots().unwrap();
        db
    }

    fn report_for(bot: Option<i64>, elo: Option<u32>, games: u32) -> CalibrationReport {
        CalibrationReport {
            config: GauntletConfig {
                tested_bot: bot,
                tested_reference: 800,
                opponent_reference: 1200,
                games,
                move_ms: 60,
                max_plies: 200,
                confidence: 0.95,
            },
            result: PairingResult {
                games,
                wins: games / 2,
                draws: games / 4,
                losses: games - games / 2 - games / 4,
                unfinished: 0,
            },
            measured_elo: elo,
            margin: Some(90.0),
            opponent_anchor: 1200,
            before: Vec::new(),
            note: "test".into(),
        }
    }

    #[test]
    fn applying_a_report_moves_the_ladder_and_keeps_the_reference() {
        let db = test_db();
        let profile = db.profiles().unwrap()[0].id;
        let before = db
            .ladder()
            .unwrap()
            .into_iter()
            .find(|b| b.name == "Pawn Sprout")
            .unwrap();
        assert!(!before.measured(), "the shipped bot starts provisional");
        let reference = before.reference_elo;

        let run = db.start_calibration_run(profile).unwrap();
        let report = report_for(Some(before.id), Some(912), 16);
        let applied = apply_report(&db, run, &report).unwrap();
        assert!(applied.run_finished);
        assert!(applied.bot_updated);
        let point = applied.point.expect("the map gained a point");
        assert_eq!(point.stockfish, 912);
        assert!(point.calibrated);
        assert_eq!(
            point.chesscom,
            db.rating_map().unwrap().chesscom_at(912).unwrap()
        );

        let after = db.bot(before.id, profile).unwrap().unwrap();
        assert_eq!(
            after.reference_elo, reference,
            "the engine setting is untouched"
        );
        assert_eq!(after.measured_elo, Some(912));
        assert_eq!(after.measured_games, 16);
        assert_eq!(after.display_elo(), 912);
        assert!(after.measured());
        assert_eq!(after.stockfish_label(), "912");
        assert!(after.calibrated);

        // The run is closed with the report attached.
        let runs = db.calibration_runs(profile, 5).unwrap();
        assert_eq!(runs[0].id, run);
        assert_eq!(runs[0].games, 16);
        let stored: CalibrationReport =
            serde_json::from_str(runs[0].result_json.as_deref().unwrap()).unwrap();
        assert_eq!(stored.measured_elo, Some(912));

        // The ladder shows the measured value on that row only.
        let ladder = db.ladder().unwrap();
        let row = ladder.iter().find(|b| b.id == before.id).unwrap();
        assert_eq!(row.display_elo(), 912);
        assert_eq!(
            ladder.iter().filter(|b| b.measured()).count(),
            1,
            "nothing else is marked measured"
        );
    }

    #[test]
    fn a_report_without_evidence_closes_the_run_and_moves_nothing() {
        let db = test_db();
        let profile = db.profiles().unwrap()[0].id;
        let bot = db.ladder().unwrap()[0].id;
        let reference = db.bot(bot, profile).unwrap().unwrap().reference_elo;

        // Too small a sample: `None` from `measurement`, so no rating.
        let run = db.start_calibration_run(profile).unwrap();
        let applied = apply_report(&db, run, &report_for(Some(bot), None, 4)).unwrap();
        assert!(applied.run_finished);
        assert!(!applied.bot_updated);
        assert!(applied.point.is_none());
        let row = db.bot(bot, profile).unwrap().unwrap();
        assert_eq!(row.reference_elo, reference);
        assert_eq!(row.measured_elo, None);
        assert!(
            db.calibration_runs(profile, 5).unwrap()[0]
                .result_json
                .is_some()
        );

        // A measurement for a bot that does not exist moves no map point.
        let run = db.start_calibration_run(profile).unwrap();
        let applied = apply_report(&db, run, &report_for(Some(999_999), Some(1500), 20)).unwrap();
        assert!(applied.run_finished);
        assert!(!applied.bot_updated);
        assert!(applied.point.is_none());
        assert!(db.rating_curve().unwrap().chesscom_at(1500).is_some());
        assert_eq!(
            db.calibrated_point_count().unwrap(),
            0,
            "no calibrated point was invented"
        );
    }

    #[test]
    fn a_stricter_confidence_setting_widens_the_interval() {
        let result = PairingResult {
            games: 10,
            wins: 6,
            draws: 1,
            losses: 3,
            unfinished: 0,
        };
        let loose = margin_at(&result, z_for_confidence(0.90));
        let normal = margin_at(&result, z_for_confidence(0.95));
        let strict = margin_at(&result, z_for_confidence(0.99));
        assert!(
            loose < normal && normal < strict,
            "{loose} {normal} {strict}"
        );
        assert!((normal - margin_at(&result, 1.96)).abs() < 1.0);
        assert!(z_for_confidence(0.95) > z_for_confidence(0.90));

        // The same sample can clear one bar and miss a stricter one.
        let borderline = PairingResult {
            games: 12,
            wins: 8,
            draws: 1,
            losses: 3,
            unfinished: 0,
        };
        assert!((loose..strict).contains(&margin_at(&borderline, z_for_confidence(0.95))));
        assert!(
            margin_at(&borderline, z_for_confidence(0.99))
                > margin_at(&borderline, z_for_confidence(0.90))
        );
    }

    /// Ordering check against a real engine; skips itself when Stockfish is
    /// not installed, so it runs in CI where the binary is present.
    #[cfg(unix)]
    #[test]
    fn a_stronger_bot_outperforms_a_weaker_one_over_repeated_games() {
        let Some(binary) = super::super::discover() else {
            eprintln!("no Stockfish installed; skipping the ordering check");
            return;
        };
        let config = GauntletConfig {
            tested_bot: None,
            tested_reference: 2600,
            opponent_reference: 1400,
            games: 12,
            move_ms: 20,
            max_plies: 120,
            confidence: 0.95,
        };
        let gauntlet = spawn(binary, config, Vec::new(), 1400, 0.0, 0.0);
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            match gauntlet.rx.recv_timeout(Duration::from_millis(500)) {
                Ok(GauntletEvent::Finished(report)) => {
                    let score = report.result.score();
                    eprintln!(
                        "2600 vs 1400: {}W {}D {}L ({:.0}%), gap {:+.0}",
                        report.result.wins,
                        report.result.draws,
                        report.result.losses,
                        score * 100.0,
                        report.elo_gap()
                    );
                    assert!(
                        report.result.played() >= 8,
                        "not enough finished games: {report:?}"
                    );
                    assert!(score >= 0.75, "the stronger bot only scored {score:.2}");
                    return;
                }
                Ok(GauntletEvent::Failed(message)) => panic!("gauntlet failed: {message}"),
                Ok(GauntletEvent::Progress { .. }) => {}
                Err(_) => assert!(Instant::now() < deadline, "the ordering check timed out"),
            }
        }
    }

    /// A real gauntlet against the bundled engine, kept short. It proves the
    /// runner drives two processes, collects games, publishes a report, and
    /// that the report closes the run row the UI opened.
    #[cfg(unix)]
    #[test]
    fn a_short_gauntlet_completes_and_reports_real_games() {
        let Some(binary) = super::super::discover() else {
            eprintln!("no Stockfish installed; skipping the gauntlet test");
            return;
        };
        let db = test_db();
        let profile = db.profiles().unwrap()[0].id;
        let ladder = db.ladder().unwrap();
        let bot = ladder
            .iter()
            .filter(|b| b.reference_elo >= 1320)
            .min_by_key(|b| b.reference_elo)
            .expect("a bot inside the engine's range")
            .clone();
        let run = db.start_calibration_run(profile).unwrap();

        let config = GauntletConfig {
            tested_bot: Some(bot.id),
            tested_reference: bot.reference_elo,
            opponent_reference: 3190,
            games: 2,
            move_ms: 30,
            max_plies: 12,
            confidence: 0.95,
        };
        let gauntlet = spawn(binary, config, Vec::new(), 3190, 0.0, 0.0);
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            match gauntlet.rx.recv_timeout(Duration::from_millis(500)) {
                Ok(GauntletEvent::Finished(report)) => {
                    assert_eq!(report.result.games, 2);
                    assert!(report.result.played() + report.result.unfinished == 2);
                    assert!(report.opponent_anchor == 3190);
                    // The identity the UI sent survives the worker thread.
                    assert_eq!(report.config.tested_bot, Some(bot.id));

                    // Persisting is exactly what the UI thread does on this event.
                    let applied = apply_report(&db, run, &report).unwrap();
                    assert!(applied.run_finished);
                    assert!(!applied.bot_updated, "two games are not evidence");
                    assert!(applied.point.is_none());
                    let runs = db.calibration_runs(profile, 5).unwrap();
                    assert_eq!(runs[0].id, run);
                    assert_eq!(runs[0].games, 2);
                    assert!(runs[0].finished_at.is_some());
                    let stored: CalibrationReport =
                        serde_json::from_str(runs[0].result_json.as_deref().unwrap()).unwrap();
                    assert_eq!(stored.result.games, 2);
                    return;
                }
                Ok(GauntletEvent::Failed(message)) => panic!("gauntlet failed: {message}"),
                Ok(GauntletEvent::Progress { played, total, .. }) => {
                    assert!(played <= total);
                }
                Err(_) => {
                    assert!(Instant::now() < deadline, "the gauntlet did not finish");
                }
            }
        }
    }
}
