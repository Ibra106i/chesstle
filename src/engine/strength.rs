//! Engine strength: which mechanism plays a bot, and how a sub-minimum bot
//! is weakened without turning into a random-move generator.
//!
//! Three bands, selected from the range the engine actually advertises:
//!
//! - **Beginner**: the reference is below the engine's minimum `UCI_Elo`.
//!   A weakening layer runs a short MultiPV search and chooses among the
//!   evaluated candidates, weighted by how much evaluation it gives away.
//! - **Calibrated**: inside the range. The engine's own strength limiter
//!   plays, so the bot's rating comes from the engine's published curve.
//! - **Max**: above the range. Full strength, a larger transposition table
//!   and more think time; the ladder labels it `Max` instead of inventing a
//!   rating the engine cannot produce.
//!
//! The range is never hard-coded: [`StrengthBand::for_reference`] takes what
//! the handshake reported.

use shakmaty::{Chess, Position};

use super::personality::{Personality, STYLE_WINDOW_CP};
use super::{EngineOptions, Score, SearchInfo};

/// How many candidate moves the weakening search asks for.
pub const CANDIDATE_MOVES: u32 = 6;

/// Which mechanism plays the bot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrengthBand {
    /// Below the engine's minimum: the weakening layer plays.
    Beginner,
    /// Inside the engine's `UCI_Elo` range: the engine's limiter plays.
    Calibrated,
    /// Above the engine's maximum: full strength.
    Max,
}

impl StrengthBand {
    /// Select the band for a reference rating.
    ///
    /// `range` is what `EngineInfo::elo_range` discovered. When the engine
    /// advertises no `UCI_Elo` at all, the caller supplies its own weaken
    /// floor and the band is `Beginner` below it and `Max` at or above it.
    /// The engine cannot self-limit, so the layer has to do the work.
    pub fn for_reference(reference: u32, range: Option<(i64, i64)>, weaken_floor: u32) -> Self {
        match range {
            Some((min, max)) => {
                let min = min.clamp(0, u32::MAX as i64) as u32;
                let max = max.clamp(0, u32::MAX as i64) as u32;
                if reference < min {
                    StrengthBand::Beginner
                } else if reference > max {
                    StrengthBand::Max
                } else {
                    StrengthBand::Calibrated
                }
            }
            None if reference < weaken_floor => StrengthBand::Beginner,
            None => StrengthBand::Max,
        }
    }
}

/// What the weakening layer does with the candidate list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weakening {
    /// 0 at the top of the weakened band, 1 at its weakest reference.
    pub severity: f32,
    /// Softmax scale in centipawns: larger spreads more freely.
    pub temperature: f32,
    /// Chance of taking a clearly inferior move before the softmax runs.
    pub blunder_rate: f32,
    /// How much a sharp position raises the blunder chance.
    pub complexity_weight: f32,
    /// How much a low clock raises the blunder chance.
    pub time_pressure_weight: f32,
    /// Extra chance of overlooking an immediate mate at the weakest ratings.
    pub oversight_rate: f32,
    /// Fraction by which thinking time may stretch or shrink.
    pub time_jitter: f32,
}

impl Weakening {
    /// The weakest reference the ladder starts from. A catalog constant, not
    /// an engine claim: it only shapes how quickly severity falls away.
    pub const WEAKEST_REFERENCE: f32 = 400.0;

    /// Weakening for a reference below `floor`.
    pub fn for_reference(reference: u32, floor: u32) -> Self {
        let floor = (floor.max(reference + 1)) as f32;
        let span = (floor - Self::WEAKEST_REFERENCE).max(1.0);
        let severity = ((floor - reference as f32) / span).clamp(0.0, 1.0);
        Self {
            severity,
            temperature: 40.0 + 160.0 * severity,
            blunder_rate: 0.04 + 0.20 * severity * severity,
            complexity_weight: 1.2,
            time_pressure_weight: 1.5,
            // Only the bottom of the band overlooks a one-move mate at all.
            oversight_rate: if severity < 0.5 {
                0.0
            } else {
                0.10 * ((severity - 0.5) / 0.5).powi(2)
            },
            time_jitter: 0.15 + 0.35 * severity,
        }
    }

    /// A calibrated bot that carries a configured blunder rate. Everything
    /// else stays inert so the engine's own strength limiting is preserved:
    /// the bot still plays at its rated Elo, it just has a known leak.
    pub fn personality(blunder_rate: f32) -> Self {
        Self {
            severity: 0.0,
            temperature: 20.0,
            blunder_rate: blunder_rate.clamp(0.0, 0.9),
            complexity_weight: 0.4,
            time_pressure_weight: 1.0,
            oversight_rate: 0.0,
            time_jitter: 0.10,
        }
    }

    /// Thinking time for one move: the base stretched by a rating-dependent
    /// fraction, so a weak bot does not answer in a perfectly constant time.
    pub fn think_time(&self, base_ms: u64, rng: &mut Rng) -> u64 {
        let jitter = self.time_jitter.clamp(0.0, 0.9);
        let factor = 1.0 + jitter * (rng.next_f32() * 2.0 - 1.0);
        ((base_ms as f32 * factor).round() as u64).clamp(60, 60_000)
    }
}

/// One MultiPV line, reduced to what selection needs.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub uci: String,
    pub score: Score,
    pub depth: u32,
}

/// The candidate list accumulated from a MultiPV search.
#[derive(Clone, Debug, Default)]
pub struct CandidateSet {
    depth: u32,
    entries: std::collections::BTreeMap<u32, Candidate>,
}

impl CandidateSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.depth = 0;
        self.entries.clear();
    }

    /// Record one `info` line. Search lines arrive shallow-first, so a line is
    /// kept only when it is at least as deep as the stored one for that index;
    /// `info` lines without a score or a principal variation carry no move.
    pub fn observe(&mut self, info: &SearchInfo) {
        if info.multipv == 0 {
            return;
        }
        let (Some(score), Some(pv)) = (info.score, info.pv.first()) else {
            return;
        };
        if info.depth < self.depth {
            return;
        }
        self.depth = self.depth.max(info.depth);
        self.entries.insert(
            info.multipv,
            Candidate {
                uci: pv.clone(),
                score,
                depth: info.depth,
            },
        );
    }

    /// Candidates in engine order (multi-PV 1 first).
    pub fn candidates(&self) -> Vec<Candidate> {
        self.entries.values().cloned().collect()
    }
}

/// SplitMix64. Small, deterministic, and good enough for weighting a move
/// choice; it is not used for anything security-sensitive.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    /// Seed from the clock, for in-game variation between moves.
    pub fn from_entropy() -> Self {
        #[cfg(feature = "capture-tool")]
        if let Some(seed) = crate::capture::next_rng_seed() {
            return Self::new(seed);
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5EED);
        Self::new(nanos)
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn index(&mut self, len: usize) -> usize {
        debug_assert!(len > 0);
        ((self.next_f32() * len as f32) as usize).min(len - 1)
    }
}

/// Pick a move from the evaluated candidates.
///
/// `threat[i]` is true when candidate `i` allows the opponent an immediate
/// mate in one. `time_pressure` is `0.0` in an untimed game and rises towards
/// `1.0` as the clock runs down. The return value indexes `candidates`.
///
/// The strongest move is never replaced by a random legal move: every choice
/// is one of the lines the engine actually searched.
pub fn choose(
    candidates: &[Candidate],
    threat: &[bool],
    time_pressure: f32,
    weakening: &Weakening,
    rng: &mut Rng,
) -> Option<usize> {
    match candidates.len() {
        0 => return None,
        1 => return Some(0),
        _ => {}
    }

    let scores: Vec<i32> = candidates.iter().map(|c| c.score.centipawns()).collect();
    let best = scores.iter().copied().max()?;
    let losses: Vec<f32> = scores.iter().map(|&cp| (best - cp) as f32).collect();
    let spread = losses.iter().copied().fold(0.0_f32, f32::max);
    let pressure = time_pressure.clamp(0.0, 1.0);

    // A wide spread means the position punishes loose moves: a weak bot is
    // more likely to err exactly there, which is how real weak play looks.
    let complexity = (spread / 900.0).clamp(0.0, 1.0);
    let blunder = (weakening.blunder_rate
        * (1.0
            + weakening.complexity_weight * complexity
            + weakening.time_pressure_weight * pressure))
        .clamp(0.0, 0.9);

    if rng.next_f32() < blunder {
        let inferior: Vec<usize> = losses
            .iter()
            .enumerate()
            .filter(|pair| *pair.1 >= 120.0)
            .map(|(i, _)| i)
            .collect();
        if !inferior.is_empty() {
            return Some(inferior[rng.index(inferior.len())]);
        }
    }

    // Rare oversight: only moves that lose to a one-move mate qualify, and
    // only when the rating is low enough for the bot not to look that far.
    let oversight = (weakening.oversight_rate * (1.0 + pressure)).clamp(0.0, 0.5);
    if oversight > 0.0 && rng.next_f32() < oversight {
        let blind: Vec<usize> = threat
            .iter()
            .enumerate()
            .filter(|pair| *pair.1 && losses.get(pair.0).is_some_and(|l| *l >= 100.0))
            .map(|(i, _)| i)
            .collect();
        if !blind.is_empty() {
            return Some(blind[rng.index(blind.len())]);
        }
    }

    let temperature = (weakening.temperature * (1.0 + 0.5 * pressure)).max(1.0);
    let weights: Vec<f32> = losses.iter().map(|&l| (-l / temperature).exp()).collect();
    let total: f32 = weights.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return Some(0);
    }
    let mut pick = rng.next_f32() * total;
    for (i, w) in weights.iter().enumerate() {
        pick -= w;
        if pick <= 0.0 {
            return Some(i);
        }
    }
    Some(weights.len() - 1)
}

/// Artificial pause before the bot starts its search, so the opponent feels
/// like it is considering the position rather than replying mechanically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThinkDelay {
    /// Send `go` immediately.
    Off,
    /// Short human-like pause derived from the planned think time.
    #[default]
    Natural,
    /// Longer pause, still capped so the bot never feels stuck.
    Slow,
}

/// The pause is never longer than this, whatever the setting.
pub const THINK_DELAY_CAP_MS: u64 = 1_500;
/// Obvious recaptures (and forced moves) reply almost immediately.
pub const RECAPTURE_DELAY_MS: u64 = 60;

impl ThinkDelay {
    pub const ALL: [ThinkDelay; 3] = [ThinkDelay::Off, ThinkDelay::Natural, ThinkDelay::Slow];

    pub fn key(self) -> &'static str {
        match self {
            ThinkDelay::Off => "off",
            ThinkDelay::Natural => "natural",
            ThinkDelay::Slow => "slow",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThinkDelay::Off => "Off",
            ThinkDelay::Natural => "Natural",
            ThinkDelay::Slow => "Slow",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.key() == key)
    }

    /// Pause in milliseconds before the engine is asked for its move.
    ///
    /// `think_ms` is the move budget the plan sampled; `obvious_recapture` is
    /// true when the bot is simply taking back or has one legal move, which
    /// should not feel like deep thought.
    pub fn delay_ms(self, think_ms: u64, obvious_recapture: bool) -> u64 {
        if self == ThinkDelay::Off {
            return 0;
        }
        if obvious_recapture {
            return RECAPTURE_DELAY_MS;
        }
        let raw = match self {
            ThinkDelay::Off => 0,
            ThinkDelay::Natural => (think_ms / 2).clamp(300, THINK_DELAY_CAP_MS),
            ThinkDelay::Slow => think_ms.clamp(600, THINK_DELAY_CAP_MS),
        };
        raw.min(THINK_DELAY_CAP_MS)
    }
}

/// Everything needed to play one opponent move at a chosen strength.
#[derive(Clone, Debug, PartialEq)]
pub struct StrengthPlan {
    pub band: StrengthBand,
    pub options: EngineOptions,
    /// Base thinking time before the weakening layer's variation.
    pub move_ms: u64,
    /// Candidate count the search must report (1 outside the weak band).
    pub multipv: u32,
    pub weakening: Option<Weakening>,
    /// The bot's style. Neutral for the shipped ladder and for calibration,
    /// so a measured rating keeps measuring the same thing.
    pub personality: Personality,
}

impl StrengthPlan {
    /// A plan for one bot.
    ///
    /// `blunder_rate` is the bot's configured personality leak; it is only
    /// consulted inside the engine's calibrated range, where the engine sets
    /// the strength and the layer must not touch the rating.
    /// `weaken_floor` is the caller's own scale top, used only when the engine
    /// advertises no `UCI_Elo`.
    pub fn for_bot(
        reference: u32,
        blunder_rate: f32,
        range: Option<(i64, i64)>,
        weaken_floor: u32,
        hash_mb: u32,
    ) -> Self {
        let mut personality = Personality::neutral();
        personality.blunder_rate = blunder_rate;
        Self::for_persona(reference, &personality, range, weaken_floor, hash_mb)
    }

    /// A plan for one bot with its saved personality. Opening book, style
    /// selection, thinking speed and the endgame leak all come from here.
    pub fn for_persona(
        reference: u32,
        personality: &Personality,
        range: Option<(i64, i64)>,
        weaken_floor: u32,
        hash_mb: u32,
    ) -> Self {
        let personality = personality.clone();
        let blunder_rate = personality.blunder_rate;
        let band = StrengthBand::for_reference(reference, range, weaken_floor);
        let mut options = EngineOptions::opponent(hash_mb);
        match band {
            StrengthBand::Beginner => {
                // Below the engine's minimum: the layer plays. The limiter is
                // left off because a clamped UCI_Elo would not be the rating
                // the ladder advertises.
                let floor = match range {
                    Some((min, _)) => min.clamp(0, u32::MAX as i64) as u32,
                    None => weaken_floor,
                };
                let weakening = Weakening::for_reference(reference, floor);
                options.multipv = CANDIDATE_MOVES;
                options.limit_strength = false;
                options.elo = None;
                Self {
                    band,
                    options,
                    move_ms: 550,
                    multipv: CANDIDATE_MOVES,
                    weakening: Some(weakening),
                    personality,
                }
            }
            StrengthBand::Calibrated => {
                options.limit_strength = true;
                options.elo = Some(reference);
                let weakening = (blunder_rate > 0.0).then(|| {
                    options.multipv = 4;
                    Weakening::personality(blunder_rate)
                });
                // A styled bot needs alternatives to choose between; a
                // neutral one keeps the single engine line.
                if weakening.is_none() && personality.deviates() {
                    options.multipv = 3;
                }
                let multipv = options.multipv;
                Self {
                    band,
                    options,
                    move_ms: 1200,
                    multipv,
                    weakening,
                    personality,
                }
            }
            StrengthBand::Max => {
                // Full strength with room to think: a larger hash for the
                // longer search, and three times the calibrated think time.
                options.hash_mb = hash_mb.saturating_mul(2).clamp(128, 512);
                options.limit_strength = false;
                options.elo = None;
                let multipv = if personality.deviates() {
                    options.multipv = 3;
                    3
                } else {
                    1
                };
                Self {
                    band,
                    options,
                    move_ms: 3000,
                    multipv,
                    weakening: None,
                    personality,
                }
            }
        }
    }

    /// Today's unconfigured opponent: full strength, no weakening.
    pub fn unlimited(hash_mb: u32) -> Self {
        Self {
            band: StrengthBand::Max,
            options: EngineOptions::opponent(hash_mb),
            move_ms: 1200,
            multipv: 1,
            weakening: None,
            personality: Personality::neutral(),
        }
    }

    /// Thinking time for this move, including the layer's variation.
    pub fn think_time(&self, rng: &mut Rng) -> u64 {
        // Thinking speed scales the band's base time; the weakening layer's
        // jitter is applied on top so a weak bot still varies.
        let base = self.personality.think_time(self.move_ms);
        match &self.weakening {
            Some(w) => w.think_time(base, rng),
            None => base,
        }
    }

    pub fn is_weakened(&self) -> bool {
        self.weakening.is_some()
    }

    /// One line describing how this plan plays, shown in the game panel.
    pub fn mechanism(&self) -> String {
        let mut text = match self.band {
            StrengthBand::Beginner => format!("Weakening layer · {} candidates", self.multipv),
            StrengthBand::Calibrated => {
                format!("UCI_Elo {} · engine limiter", self.options.elo.unwrap_or(0))
            }
            StrengthBand::Max => "Full strength · larger hash".to_string(),
        };
        if let Some(w) = &self.weakening
            && w.blunder_rate > 0.0
            && self.band == StrengthBand::Calibrated
        {
            text.push_str(&format!(
                " · configured leak {:.0}%",
                w.blunder_rate * 100.0
            ));
        }
        if self.personality.deviates() {
            text.push_str(&format!(
                " · {} · {}",
                self.personality.opening_style.label(),
                self.personality.signature.label()
            ));
        }
        text
    }

    /// Choose among the searched candidates, or `None` when the plan plays
    /// the engine's own best move.
    pub fn choose(
        &self,
        candidates: &[Candidate],
        threat: &[bool],
        time_pressure: f32,
        rng: &mut Rng,
    ) -> Option<usize> {
        let weakening = self.weakening.as_ref()?;
        choose(candidates, threat, time_pressure, weakening, rng)
    }

    /// The full in-game choice: the weakening layer first, then the bot's
    /// personality among the lines that are still close. Every returned index
    /// is one of the searched candidates.
    pub fn choose_styled(
        &self,
        position: &Chess,
        ply: usize,
        candidates: &[Candidate],
        threat: &[bool],
        time_pressure: f32,
        rng: &mut Rng,
    ) -> Option<usize> {
        let endgame = position.board().occupied().count() <= 12;
        let base = match &self.weakening {
            Some(w) => {
                let mut adjusted = *w;
                if endgame {
                    adjusted.blunder_rate = (adjusted.blunder_rate
                        * self.personality.endgame_leak_factor())
                    .clamp(0.0, 0.9);
                }
                choose(candidates, threat, time_pressure, &adjusted, rng)
            }
            None => None,
        };
        if !self.personality.deviates() || candidates.len() < 2 {
            return base;
        }
        // Style inside the window around the line the strength layer chose
        // (or the best line when it left the choice to the engine).
        let anchor = base
            .and_then(|i| candidates.get(i))
            .map(|c| c.score.centipawns())
            .unwrap_or_else(|| {
                candidates
                    .iter()
                    .map(|c| c.score.centipawns())
                    .max()
                    .unwrap_or(0)
            });
        let mut index_map = Vec::new();
        let mut window = Vec::new();
        let mut window_threat = Vec::new();
        for (i, candidate) in candidates.iter().enumerate() {
            if anchor - candidate.score.centipawns() > STYLE_WINDOW_CP {
                continue;
            }
            // Never style a line that is better than the anchor by a margin:
            // the strength layer already saw it and decided against it.
            if candidate.score.centipawns() - anchor > STYLE_WINDOW_CP {
                continue;
            }
            index_map.push(i);
            window.push(candidate.clone());
            window_threat.push(threat.get(i).copied().unwrap_or(false));
        }
        match self
            .personality
            .pick(position, &window, ply, &window_threat, rng)
        {
            Some(i) => index_map.get(i).copied().or(base),
            None => base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{EngineInfo, UciOption};

    fn candidate(uci: &str, cp: i32) -> Candidate {
        Candidate {
            uci: uci.into(),
            score: Score::Cp(cp),
            depth: 14,
        }
    }

    fn info_with_range(min: i64, max: i64) -> EngineInfo {
        EngineInfo {
            name: "Stockfish 19".into(),
            author: "the Stockfish developers".into(),
            options: vec![UciOption {
                name: "UCI_Elo".into(),
                kind: "spin".into(),
                default: Some(min.to_string()),
                min: Some(min),
                max: Some(max),
            }],
            path: "/tmp/stockfish".into(),
            bundled: true,
        }
    }

    #[test]
    fn bands_follow_the_discovered_range_exactly() {
        let info = info_with_range(1320, 3190);
        let range = info.elo_range();
        assert_eq!(
            StrengthBand::for_reference(400, range, 0),
            StrengthBand::Beginner
        );
        assert_eq!(
            StrengthBand::for_reference(1319, range, 0),
            StrengthBand::Beginner
        );
        assert_eq!(
            StrengthBand::for_reference(1320, range, 0),
            StrengthBand::Calibrated
        );
        assert_eq!(
            StrengthBand::for_reference(2600, range, 0),
            StrengthBand::Calibrated
        );
        assert_eq!(
            StrengthBand::for_reference(3190, range, 0),
            StrengthBand::Calibrated
        );
        assert_eq!(
            StrengthBand::for_reference(3191, range, 0),
            StrengthBand::Max
        );
        assert_eq!(
            StrengthBand::for_reference(3200, range, 0),
            StrengthBand::Max
        );

        // With no advertised range, the caller's own scale decides.
        assert_eq!(
            StrengthBand::for_reference(1200, None, 3200),
            StrengthBand::Beginner
        );
        assert_eq!(
            StrengthBand::for_reference(3200, None, 3200),
            StrengthBand::Max
        );
    }

    #[test]
    fn a_different_engine_range_moves_the_band_boundaries() {
        // Nothing about 1320 is baked in: a narrower engine range changes
        // which bot is calibrated.
        let narrow = Some((2000_i64, 2600_i64));
        assert_eq!(
            StrengthBand::for_reference(1500, narrow, 0),
            StrengthBand::Beginner
        );
        assert_eq!(
            StrengthBand::for_reference(2000, narrow, 0),
            StrengthBand::Calibrated
        );
        assert_eq!(
            StrengthBand::for_reference(2600, narrow, 0),
            StrengthBand::Calibrated
        );
        assert_eq!(
            StrengthBand::for_reference(2700, narrow, 0),
            StrengthBand::Max
        );
    }

    #[test]
    fn plans_select_the_right_engine_options() {
        let range = Some((1320_i64, 3190_i64));

        let weak = StrengthPlan::for_bot(600, 0.0, range, 0, 64);
        assert_eq!(weak.band, StrengthBand::Beginner);
        assert!(!weak.options.limit_strength);
        assert_eq!(weak.options.elo, None);
        assert_eq!(weak.multipv, CANDIDATE_MOVES);
        assert!(weak.is_weakened());

        let calibrated = StrengthPlan::for_bot(2000, 0.0, range, 0, 64);
        assert_eq!(calibrated.band, StrengthBand::Calibrated);
        assert!(calibrated.options.limit_strength);
        assert_eq!(calibrated.options.elo, Some(2000));
        assert_eq!(calibrated.multipv, 1);
        assert!(!calibrated.is_weakened());

        let max = StrengthPlan::for_bot(3200, 0.0, range, 0, 64);
        assert_eq!(max.band, StrengthBand::Max);
        assert!(!max.options.limit_strength);
        assert!(max.options.hash_mb >= 128, "max gets a larger hash");
        assert!(max.move_ms > calibrated.move_ms, "max gets more think time");
        assert!(!max.is_weakened());
    }

    #[test]
    fn a_configured_blunder_rate_keeps_a_calibrated_bot_at_its_rating() {
        let range = Some((1320_i64, 3190_i64));
        let leaky = StrengthPlan::for_bot(1800, 0.15, range, 0, 64);
        assert_eq!(leaky.band, StrengthBand::Calibrated);
        assert_eq!(
            leaky.options.elo,
            Some(1800),
            "strength limiting is untouched"
        );
        assert_eq!(leaky.multipv, 4);
        let w = leaky.weakening.expect("personality uses the layer");
        assert_eq!(w.severity, 0.0);
        assert_eq!(w.blunder_rate, 0.15);
        assert_eq!(w.oversight_rate, 0.0);
    }

    #[test]
    fn severity_falls_from_one_to_zero_across_the_weak_band() {
        let weakest = Weakening::for_reference(400, 1320);
        let middle = Weakening::for_reference(1000, 1320);
        let almost = Weakening::for_reference(1319, 1320);
        assert!((weakest.severity - 1.0).abs() < 1e-6);
        assert!(middle.severity > 0.0 && middle.severity < weakest.severity);
        assert!(
            almost.severity < 0.01,
            "the top of the band is barely weakened"
        );
        assert!(weakest.temperature > middle.temperature);
        assert!(weakest.blunder_rate > middle.blunder_rate);
        assert!(weakest.oversight_rate > 0.0);
        assert_eq!(
            almost.oversight_rate, 0.0,
            "the top of the band never overlooks"
        );
    }

    #[test]
    fn weakening_picks_only_moves_the_engine_searched() {
        let candidates = vec![candidate("e2e4", 60), candidate("d2d4", 40)];
        let w = Weakening::for_reference(400, 1320);
        let mut rng = Rng::new(7);
        for _ in 0..500 {
            let i = choose(&candidates, &[], 0.0, &w, &mut rng).expect("a move");
            assert!(i < candidates.len());
        }
        assert_eq!(choose(&[], &[], 0.0, &w, &mut rng), None);
        assert_eq!(
            choose(&[candidate("e2e4", 0)], &[], 0.0, &w, &mut rng),
            Some(0)
        );
    }

    /// The core rating claim: weaker references give away more evaluation, on
    /// the same candidate list and the same seeds.
    #[test]
    fn average_evaluation_loss_rises_as_the_rating_falls() {
        let candidates = vec![
            candidate("e2e4", 50),
            candidate("d2d4", 35),
            candidate("g1f3", 20),
            candidate("a2a3", 0),
            candidate("h2h4", -90),
            candidate("g2g4", -260),
        ];
        let average = |reference: u32| {
            let w = Weakening::for_reference(reference, 1320);
            let mut rng = Rng::new(0xC0FFEE);
            let mut total = 0.0;
            let draws = 4000;
            for _ in 0..draws {
                let i = choose(&candidates, &[], 0.0, &w, &mut rng).unwrap();
                total += (50 - candidates[i].score.centipawns()) as f64;
            }
            total / draws as f64
        };

        let bottom = average(400);
        let low = average(800);
        let top = average(1300);
        assert!(bottom > low, "{bottom} should exceed {low}");
        assert!(low > top, "{low} should exceed {top}");
        assert!(
            top < 60.0,
            "a nearly-calibrated bot gives away little: {top}"
        );
        assert!(bottom > 20.0, "the weakest bot errs visibly: {bottom}");
    }

    #[test]
    fn a_maximum_blunder_rate_always_takes_a_clearly_inferior_move() {
        let candidates = vec![
            candidate("e2e4", 50),
            candidate("d2d4", 30),
            candidate("g2g4", -300),
        ];
        let w = Weakening {
            blunder_rate: 1.0,
            complexity_weight: 0.0,
            time_pressure_weight: 0.0,
            ..Weakening::personality(0.0)
        };
        let mut rng = Rng::new(11);
        let mut inferior = 0;
        let mut better = 0;
        for _ in 0..400 {
            let i = choose(&candidates, &[], 0.0, &w, &mut rng).unwrap();
            assert!(i < candidates.len());
            if i == 2 {
                inferior += 1;
            } else {
                better += 1;
            }
        }
        // A bot configured to blunder still keeps a small share of sound
        // moves; it never blunders on literally every move.
        assert!(inferior >= 320, "inferior picks: {inferior}");
        assert!(better > 0, "a 0.9 cap leaves sound moves");
        // Without an inferior candidate, the rate falls back to the softmax
        // instead of inventing a move.
        let equal = vec![candidate("e2e4", 10), candidate("d2d4", 10)];
        for _ in 0..50 {
            let i = choose(&equal, &[], 0.0, &w, &mut rng).unwrap();
            assert!(i < equal.len());
        }
    }

    #[test]
    fn one_move_threats_are_missed_only_at_the_weakest_ratings() {
        let candidates = vec![candidate("g1f3", 40), candidate("f2f3", -120)];
        let threat = [false, true];
        let weakest = Weakening {
            oversight_rate: 1.0,
            blunder_rate: 0.0,
            temperature: 1.0,
            ..Weakening::for_reference(400, 1320)
        };
        let mut rng = Rng::new(3);
        let mut missed = 0;
        for _ in 0..400 {
            if choose(&candidates, &threat, 0.0, &weakest, &mut rng) == Some(1) {
                missed += 1;
            }
        }
        // Oversight is capped at one half so it stays an occasional lapse.
        assert!((140..=260).contains(&missed), "overlooked {missed} of 400");

        // A bot near the top of the band has no oversight path at all. Its
        // blunder rate is off and its softmax is tight, so only an oversight
        // branch could produce the losing move.
        let steady = Weakening {
            blunder_rate: 0.0,
            temperature: 1.0,
            ..Weakening::for_reference(1300, 1320)
        };
        assert_eq!(steady.oversight_rate, 0.0);
        let mut rng = Rng::new(3);
        let mut missed = 0;
        for _ in 0..200 {
            if choose(&candidates, &threat, 0.0, &steady, &mut rng) == Some(1) {
                missed += 1;
            }
        }
        assert_eq!(
            missed, 0,
            "no threat oversight above the bottom of the band"
        );
    }

    #[test]
    fn time_pressure_and_complexity_raise_the_blunder_chance() {
        let candidates = vec![
            candidate("e2e4", 50),
            candidate("d2d4", 20),
            candidate("g2g4", -400),
        ];
        let w = Weakening {
            severity: 1.0,
            temperature: 1.0,
            blunder_rate: 0.10,
            complexity_weight: 1.2,
            time_pressure_weight: 1.5,
            oversight_rate: 0.0,
            time_jitter: 0.0,
        };
        let rate = |pressure: f32, seed: u64| {
            let mut rng = Rng::new(seed);
            let mut bad = 0;
            for _ in 0..4000 {
                if choose(&candidates, &[], pressure, &w, &mut rng) == Some(2) {
                    bad += 1;
                }
            }
            bad as f32 / 4000.0
        };
        let calm = rate(0.0, 42);
        let rushed = rate(1.0, 42);
        assert!(rushed > calm * 1.4, "calm {calm}, rushed {rushed}");
    }

    #[test]
    fn thinking_time_varies_and_stays_inside_its_bounds() {
        let weak = Weakening::for_reference(400, 1320);
        let mut rng = Rng::new(99);
        let times: Vec<u64> = (0..200).map(|_| weak.think_time(600, &mut rng)).collect();
        let min = *times.iter().min().unwrap();
        let max = *times.iter().max().unwrap();
        assert!(min >= 300, "min {min}");
        assert!(max <= 900, "max {max}");
        assert!(
            max - min > 60,
            "a weak bot should not answer metronomically"
        );
        assert!(times.iter().any(|&t| t != times[0]));

        // A calibrated bot varies far less.
        let calm = Weakening::personality(0.0);
        let mut rng = Rng::new(5);
        let spread: Vec<u64> = (0..200).map(|_| calm.think_time(1200, &mut rng)).collect();
        let calm_span = spread.iter().max().unwrap() - spread.iter().min().unwrap();
        assert!(calm_span <= 240, "calibrated span {calm_span}");
    }

    #[test]
    fn candidate_set_keeps_the_deepest_line_per_index() {
        let mut set = CandidateSet::new();
        let shallow = SearchInfo {
            depth: 8,
            multipv: 1,
            score: Some(Score::Cp(30)),
            pv: vec!["e2e4".into()],
            ..SearchInfo::default()
        };
        set.observe(&shallow);

        let deep = SearchInfo {
            depth: 12,
            multipv: 1,
            score: Some(Score::Cp(10)),
            pv: vec!["d2d4".into()],
            ..SearchInfo::default()
        };
        set.observe(&deep);
        assert_eq!(set.candidates()[0].uci, "d2d4");
        assert_eq!(set.candidates()[0].depth, 12);

        // An out-of-order shallow line must not overwrite the deep one.
        set.observe(&shallow);
        assert_eq!(set.candidates()[0].uci, "d2d4");
        assert_eq!(set.candidates()[0].depth, 12);

        // Lines without a move or score are ignored.
        let no_move = SearchInfo {
            depth: 20,
            multipv: 2,
            score: Some(Score::Cp(0)),
            ..SearchInfo::default()
        };
        set.observe(&no_move);
        assert_eq!(set.candidates().len(), 1);

        let second = SearchInfo {
            depth: 12,
            multipv: 2,
            score: Some(Score::Mate(-2)),
            pv: vec!["g2g4".into()],
            ..SearchInfo::default()
        };
        set.observe(&second);
        assert_eq!(set.candidates().len(), 2);
        assert_eq!(set.candidates()[1].score, Score::Mate(-2));

        set.clear();
        assert!(set.candidates().is_empty());
    }

    #[test]
    fn think_delay_defaults_to_natural_and_is_capped_for_recaptures() {
        assert_eq!(ThinkDelay::default(), ThinkDelay::Natural);
        assert_eq!(ThinkDelay::from_key("off"), Some(ThinkDelay::Off));
        assert_eq!(ThinkDelay::from_key("slow"), Some(ThinkDelay::Slow));
        assert_eq!(ThinkDelay::from_key("nope"), None);
        // Off never pauses.
        assert_eq!(ThinkDelay::Off.delay_ms(3000, false), 0);
        // Natural takes a fraction of the think time, with a small floor.
        assert_eq!(ThinkDelay::Natural.delay_ms(1200, false), 600);
        assert_eq!(ThinkDelay::Natural.delay_ms(100, false), 300);
        // Slow takes the full budget but is capped.
        assert_eq!(ThinkDelay::Slow.delay_ms(1200, false), 1200);
        assert_eq!(ThinkDelay::Slow.delay_ms(600, false), 600);
        assert_eq!(ThinkDelay::Slow.delay_ms(10_000, false), THINK_DELAY_CAP_MS);
        assert_eq!(
            ThinkDelay::Natural.delay_ms(10_000, false),
            THINK_DELAY_CAP_MS
        );
        // Obvious recaptures and forced moves are near-instant.
        for mode in ThinkDelay::ALL {
            if mode == ThinkDelay::Off {
                continue;
            }
            let d = mode.delay_ms(1200, true);
            assert!(d <= 100, "{mode:?} recapture delay {d}");
        }
    }

    #[test]
    fn plans_are_ordered_weakest_first_for_the_ladder() {
        let range = Some((1320_i64, 3190_i64));
        let mut previous: f32 = 0.0;
        for reference in [400, 800, 1100, 1319] {
            let plan = StrengthPlan::for_bot(reference, 0.0, range, 0, 64);
            let severity = plan.weakening.expect("beginner plan").severity;
            assert!(severity < previous.max(1.01) + 0.001);
            if reference > 400 {
                assert!(severity < previous, "{reference} should be less severe");
            }
            previous = severity;
        }
    }
}
