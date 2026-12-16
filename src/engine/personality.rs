//! Bot personality: everything about an opponent that is not raw strength.
//!
//! A saved bot's numbers have to change how it plays, otherwise the builder is
//! decoration. Three layers consume this struct:
//!
//! - the opening book rehearses lines that match `opening_style`;
//! - the style layer chooses between engine lines that are close in
//!   evaluation, using `aggression`, `trade_preference` and `signature`;
//! - the strength layer scales thinking time and the endgame leak.
//!
//! Every choice is still one of the lines the engine actually searched. A
//! style never plays a move the engine did not evaluate, and never leaves a
//! window of [`STYLE_WINDOW_CP`] centipawns from the best line.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Move, Position, Role, Square};

use super::strength::{Candidate, Rng};

/// 1.0 when the flag is set, 0.0 otherwise, so style weights read as sums.
fn on(flag: bool) -> f32 {
    if flag { 1.0 } else { 0.0 }
}

/// How many centipawns behind the best line a styled choice may be.
///
/// Small enough that a personality cannot throw a game, large enough that
/// close alternatives exist in most middlegame positions.
pub const STYLE_WINDOW_CP: i32 = 50;

/// The opening families a bot can be built around.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpeningStyle {
    Balanced,
    E4Attacker,
    GambitLover,
    SolidD4,
    Hypermodern,
}

impl OpeningStyle {
    pub const ALL: [OpeningStyle; 5] = [
        OpeningStyle::Balanced,
        OpeningStyle::E4Attacker,
        OpeningStyle::GambitLover,
        OpeningStyle::SolidD4,
        OpeningStyle::Hypermodern,
    ];

    pub fn key(self) -> &'static str {
        match self {
            OpeningStyle::Balanced => "balanced",
            OpeningStyle::E4Attacker => "e4_attacker",
            OpeningStyle::GambitLover => "gambit_lover",
            OpeningStyle::SolidD4 => "solid_d4",
            OpeningStyle::Hypermodern => "hypermodern",
        }
    }


    pub fn label(self) -> &'static str {
        match self {
            OpeningStyle::Balanced => "Balanced",
            OpeningStyle::E4Attacker => "e4 attacker",
            OpeningStyle::GambitLover => "Gambit lover",
            OpeningStyle::SolidD4 => "Solid d4",
            OpeningStyle::Hypermodern => "Hypermodern",
        }
    }

    pub fn blurb_in(self, locale: crate::locale::Locale) -> &'static str {
        match self {
            OpeningStyle::Balanced => locale.pick(
                "No opening programme; the engine's own choice every move.",
                "No opening program; the engine's own choice every move.",
            ),
            OpeningStyle::E4Attacker => "Open games, quick development, the bishop on c4.",
            OpeningStyle::GambitLover => "Offers a pawn early for activity and lines.",
            OpeningStyle::SolidD4 => locale.pick(
                "Closed centres, careful structure, slow squeeze.",
                "Closed centers, careful structure, slow squeeze.",
            ),
            OpeningStyle::Hypermodern => locale.pick(
                "Fianchettoes first and attacks the centre from a distance.",
                "Fianchettoes first and attacks the center from a distance.",
            ),
        }
    }

    /// The book this style draws from, phrased for the builder.
    pub fn book_title(self) -> &'static str {
        match self {
            OpeningStyle::Balanced => "Balanced repertoire",
            OpeningStyle::E4Attacker => "1.e4 repertoire",
            OpeningStyle::GambitLover => "Gambit repertoire",
            OpeningStyle::SolidD4 => "1.d4 repertoire",
            OpeningStyle::Hypermodern => "Hypermodern repertoire",
        }
    }
}

/// One named behavioural habit, layered on top of the style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureTrait {
    None,
    KingHunter,
    Materialist,
    Fortress,
    Gambiteer,
    Grinder,
}

impl SignatureTrait {
    pub const ALL: [SignatureTrait; 6] = [
        SignatureTrait::None,
        SignatureTrait::KingHunter,
        SignatureTrait::Materialist,
        SignatureTrait::Fortress,
        SignatureTrait::Gambiteer,
        SignatureTrait::Grinder,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SignatureTrait::None => "none",
            SignatureTrait::KingHunter => "king_hunter",
            SignatureTrait::Materialist => "materialist",
            SignatureTrait::Fortress => "fortress",
            SignatureTrait::Gambiteer => "gambiteer",
            SignatureTrait::Grinder => "grinder",
        }
    }


    pub fn label(self) -> &'static str {
        match self {
            SignatureTrait::None => "No signature",
            SignatureTrait::KingHunter => "King hunter",
            SignatureTrait::Materialist => "Materialist",
            SignatureTrait::Fortress => "Fortress",
            SignatureTrait::Gambiteer => "Gambiteer",
            SignatureTrait::Grinder => "Endgame grinder",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            SignatureTrait::None => "Plays the style, nothing extra.",
            SignatureTrait::KingHunter => "Steers pieces at the enemy king whenever it can.",
            SignatureTrait::Materialist => "Takes first and asks questions later.",
            SignatureTrait::Fortress => "Keeps the king covered and declines adventures.",
            SignatureTrait::Gambiteer => "Pushes pawns and parts with material for activity.",
            SignatureTrait::Grinder => "Trades into endings and defends them accurately.",
        }
    }
}

/// The full personality of a bot. Every field is bounded and validated before
/// it is saved or imported.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Personality {
    pub opening_style: OpeningStyle,
    /// 0 = cautious, 1 = all-in.
    pub aggression: f32,
    /// 0 = avoids captures, 1 = seeks them.
    pub trade_preference: f32,
    /// 0 = leaks endings, 1 = defends them accurately.
    pub endgame_skill: f32,
    /// 1.0 is the band's normal thinking time; 2.0 thinks twice as fast.
    pub thinking_speed: f32,
    /// Share of moves the bot is willing to throw away on purpose.
    pub blunder_rate: f32,
    pub signature: SignatureTrait,
    pub book: super::book::BookChoice,
}

impl Default for Personality {
    fn default() -> Self {
        Self {
            opening_style: OpeningStyle::Balanced,
            aggression: 0.5,
            trade_preference: 0.5,
            endgame_skill: 0.5,
            thinking_speed: 1.0,
            blunder_rate: 0.05,
            signature: SignatureTrait::None,
            book: super::book::BookChoice::Style,
        }
    }
}

impl Personality {
    /// A bot with no style at all. Used by the shipped ladder so a measured
    /// rating keeps meaning exactly what the calibration measured.
    pub fn neutral() -> Self {
        Self {
            thinking_speed: 1.0,
            blunder_rate: 0.0,
            book: super::book::BookChoice::Off,
            ..Self::default()
        }
    }

    /// True when any saved value would change move selection.
    pub fn deviates(&self) -> bool {
        self.opening_style != OpeningStyle::Balanced
            || self.signature != SignatureTrait::None
            || (self.aggression - 0.5).abs() > 0.01
            || (self.trade_preference - 0.5).abs() > 0.01
    }

    /// Ranges stated in the builder and enforced on save and import.
    pub fn validate(&self) -> Result<(), String> {
        let unit = |name: &str, v: f32| {
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                Err(format!("{name} must be between 0 and 1"))
            } else {
                Ok(())
            }
        };
        unit("Aggression", self.aggression)?;
        unit("Trade preference", self.trade_preference)?;
        unit("Endgame skill", self.endgame_skill)?;
        unit("Blunder rate", self.blunder_rate)?;
        if !self.thinking_speed.is_finite() || !(0.25..=2.0).contains(&self.thinking_speed) {
            return Err("Thinking speed must be between 0.25 and 2.0".into());
        }
        Ok(())
    }

    /// Thinking time for one move, after the speed setting.
    pub fn think_time(&self, base_ms: u64) -> u64 {
        let speed = self.thinking_speed.clamp(0.25, 2.0);
        ((base_ms as f32) / speed).round().clamp(100.0, 15_000.0) as u64
    }

    /// How much the configured leak grows in an ending. Poor endgame skill
    /// leaks more; a grinder leaks less.
    pub fn endgame_leak_factor(&self) -> f32 {
        (1.55 - 1.1 * self.endgame_skill + self.signature_bonus(SignatureTrait::Grinder, 0.15))
            .clamp(0.5, 1.7)
    }

    fn signature_bonus(&self, want: SignatureTrait, amount: f32) -> f32 {
        if self.signature == want { amount } else { 0.0 }
    }

    /// Score one legal move for this personality. Higher is more in character.
    pub fn style_score(&self, position: &Chess, mv: Move, ply: usize) -> f32 {
        let Some(f) = features(position, mv) else {
            return 0.0;
        };
        let aggression = self.aggression;
        let mut score = 0.0;
        score += aggression
            * (0.50 * on(f.check) + 0.40 * f.king_approach + 0.20 * f.pawn_push);
        score += (self.trade_preference - 0.5) * 2.0 * 0.55 * on(f.capture);
        score += 0.10 * f.centre * aggression;
        score += 0.08 * on(f.promotion);

        match self.signature {
            SignatureTrait::None => {}
            SignatureTrait::KingHunter => {
                score += 0.45 * f.king_approach + 0.35 * on(f.check);
            }
            SignatureTrait::Materialist => {
                score += 0.55 * on(f.capture);
            }
            SignatureTrait::Fortress => {
                score -= 0.30 * f.king_approach + 0.20 * f.pawn_push;
                score += 0.20 * on(f.castle);
            }
            SignatureTrait::Gambiteer => {
                if ply < 20 && f.role == Role::Pawn {
                    score += 0.28 + 0.12 * f.pawn_push;
                }
            }
            SignatureTrait::Grinder => {
                score += 0.25 * on(f.capture);
                if f.endgame {
                    score += 0.20 * f.centre;
                }
            }
        }

        // Style adds its own flavour on top of the numbers above.
        match self.opening_style {
            OpeningStyle::E4Attacker | OpeningStyle::GambitLover => {
                score += 0.10 * f.pawn_push + 0.05 * on(f.check);
            }
            OpeningStyle::SolidD4 => {
                score -= 0.06 * f.king_approach;
                score += 0.05 * f.centre;
            }
            OpeningStyle::Hypermodern => {
                score += 0.04 * f.centre.min(0.6);
            }
            OpeningStyle::Balanced => {}
        }
        score
    }

    /// Pick among near-equal engine lines, or `None` when the plan should play
    /// the engine's first choice.
    ///
    /// `threat[i]` marks lines that allow mate in one; those are never chosen
    /// for style unless every line in the window is threatened.
    pub fn pick(
        &self,
        position: &Chess,
        candidates: &[Candidate],
        ply: usize,
        threat: &[bool],
        rng: &mut Rng,
    ) -> Option<usize> {
        if candidates.len() < 2 || !self.deviates() {
            return None;
        }
        let best = candidates
            .iter()
            .map(|c| c.score.centipawns())
            .max()?;
        let mut options: Vec<(usize, f32)> = Vec::new();
        for (i, candidate) in candidates.iter().enumerate() {
            if best - candidate.score.centipawns() > STYLE_WINDOW_CP {
                continue;
            }
            if threat.get(i).copied().unwrap_or(false) {
                continue;
            }
            let Some(mv) = crate::chess_core::parse_uci(position, &candidate.uci) else {
                continue;
            };
            options.push((i, self.style_score(position, mv, ply)));
        }
        if options.len() < 2 {
            return None;
        }
        // Steep softmax: a clear stylistic preference wins almost every time,
        // while equal scores still vary between games.
        let temperature = 0.12;
        let weights: Vec<f32> = options
            .iter()
            .map(|(_, s)| ((s - options[0].1) / temperature).exp())
            .collect();
        let total: f32 = weights.iter().sum();
        if !total.is_finite() || total <= 0.0 {
            return None;
        }
        let mut roll = rng.next_f32() * total;
        for ((index, _), weight) in options.iter().zip(weights.iter()) {
            roll -= weight;
            if roll <= 0.0 {
                return Some(*index);
            }
        }
        options.last().map(|(i, _)| *i)
    }
}

struct Features {
    capture: bool,
    check: bool,
    promotion: bool,
    pawn_push: f32,
    king_approach: f32,
    centre: f32,
    castle: bool,
    role: Role,
    endgame: bool,
}

fn features(position: &Chess, mv: Move) -> Option<Features> {
    let after = position.clone().play(mv).ok()?;
    let capture = match mv {
        Move::Normal { capture, .. } => capture.is_some(),
        Move::EnPassant { .. } => true,
        _ => false,
    };
    let check = after.is_check();
    let promotion = matches!(mv, Move::Normal { promotion: Some(_), .. });
    let role = mv.role();
    let to = mv.to();
    let pawn_push = if role == Role::Pawn {
        let progress = match position.turn() {
            Color::White => to.rank().to_u32(),
            Color::Black => 7 - to.rank().to_u32(),
        };
        (progress as f32 / 5.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let king_approach = after
        .board()
        .king_of(after.turn())
        .map(|king| {
            let distance = chebyshev(to, king);
            (1.0 - distance as f32 / 7.0).clamp(0.0, 1.0)
        })
        .unwrap_or(0.0);
    let centre = {
        let dx = to.file().to_u32() as f32 - 3.5;
        let dy = to.rank().to_u32() as f32 - 3.5;
        (1.0 - (dx * dx + dy * dy).sqrt() / 4.95).clamp(0.0, 1.0)
    };
    let endgame = after.board().occupied().count() <= 12;
    Some(Features {
        capture,
        check,
        promotion,
        pawn_push,
        king_approach,
        centre,
        castle: matches!(mv, Move::Castle { .. }),
        role,
        endgame,
    })
}

fn chebyshev(a: Square, b: Square) -> u32 {
    a.file()
        .distance(b.file())
        .max(a.rank().distance(b.rank()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Score;

    fn position(fen: &str) -> Chess {
        shakmaty::fen::Fen::from_ascii(fen.as_bytes())
            .unwrap()
            .into_position(shakmaty::CastlingMode::Standard)
            .unwrap()
    }

    fn candidate(uci: &str, cp: i32) -> Candidate {
        Candidate {
            uci: uci.into(),
            score: Score::Cp(cp),
            depth: 12,
        }
    }

    #[test]
    fn personality_round_trips_through_json() {
        let p = Personality {
            opening_style: OpeningStyle::GambitLover,
            aggression: 0.9,
            trade_preference: 0.2,
            endgame_skill: 0.7,
            thinking_speed: 1.5,
            blunder_rate: 0.25,
            signature: SignatureTrait::KingHunter,
            book: super::super::book::BookChoice::Wide,
        };
        let json = serde_json::to_string(&p).unwrap();
        let back: Personality = serde_json::from_str(&json).unwrap();
        assert_eq!(p, back);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let back: Personality = serde_json::from_str("{}").unwrap();
        assert_eq!(back, Personality::default());
        let back: Personality = serde_json::from_str(r#"{"aggression":0.8}"#).unwrap();
        assert_eq!(back.aggression, 0.8);
        assert_eq!(back.opening_style, OpeningStyle::Balanced);
    }

    #[test]
    fn validation_rejects_out_of_range_values() {
        let mut p = Personality {
            aggression: 1.4,
            ..Personality::default()
        };
        assert!(p.validate().is_err());
        p.aggression = 0.5;
        p.blunder_rate = f32::NAN;
        assert!(p.validate().is_err());
        p.blunder_rate = 0.1;
        p.thinking_speed = 0.1;
        assert!(p.validate().is_err());
        p.thinking_speed = 2.0;
        assert!(p.validate().is_ok());
    }

    #[test]
    fn thinking_speed_scales_time_both_ways() {
        let mut p = Personality {
            thinking_speed: 2.0,
            ..Personality::default()
        };
        assert_eq!(p.think_time(1000), 500);
        p.thinking_speed = 0.5;
        assert_eq!(p.think_time(1000), 2000);
    }

    #[test]
    fn aggressive_bot_prefers_the_checking_line() {
        // White to move; both rook moves are close, only h1-h8 gives check.
        let position = position("4k3/8/8/8/8/8/8/4K2R w K - 0 1");
        let candidates = [candidate("h1h7", 50), candidate("h1h8", 45)];
        let mut rng = Rng::new(5);
        let p = Personality {
            aggression: 1.0,
            trade_preference: 0.5,
            ..Personality::default()
        };
        let pick = p.pick(&position, &candidates, 30, &[false, false], &mut rng);
        assert_eq!(pick, Some(1), "the check is the aggressive choice");
    }

    #[test]
    fn trade_seeker_takes_and_trade_shy_does_not() {
        // White pawn c4 can take the d5 knight or push past it.
        let position = position("4k3/8/8/3n4/2P5/8/8/4K3 w - - 0 1");
        let candidates = [candidate("c4c5", 50), candidate("c4d5", 48)];
        let mut rng = Rng::new(9);
        let seeker = Personality {
            aggression: 0.5,
            trade_preference: 1.0,
            ..Personality::default()
        };
        let pick = seeker.pick(&position, &candidates, 40, &[false, false], &mut rng);
        assert_eq!(pick, Some(1), "a trade seeker takes the knight");

        let shy = Personality {
            aggression: 0.5,
            trade_preference: 0.0,
            ..Personality::default()
        };
        let pick = shy.pick(&position, &candidates, 40, &[false, false], &mut rng);
        assert_eq!(pick, Some(0), "a trade-shy bot keeps the tension");
    }

    #[test]
    fn neutral_personality_offers_no_choice() {
        let position = position("4k3/8/8/3n4/2P5/8/8/4K3 w - - 0 1");
        let candidates = [candidate("c4c5", 50), candidate("c4d5", 48)];
        let mut rng = Rng::new(1);
        assert_eq!(
            Personality::neutral().pick(&position, &candidates, 40, &[false, false], &mut rng),
            None
        );
    }

    #[test]
    fn threatened_lines_are_never_chosen_for_style() {
        let position = position("4k3/8/8/3n4/2P5/8/8/4K3 w - - 0 1");
        let candidates = [candidate("c4c5", 50), candidate("c4d5", 60)];
        let mut rng = Rng::new(2);
        let p = Personality {
            trade_preference: 1.0,
            ..Personality::default()
        };
        // d5 is marked as allowing mate in one, so only c5 qualifies.
        let pick = p.pick(&position, &candidates, 40, &[false, true], &mut rng);
        assert!(pick.is_none(), "one safe option is not a style choice");
    }

    #[test]
    fn choices_stay_inside_the_window() {
        let position = position("4k3/8/8/3n4/2P5/8/8/4K3 w - - 0 1");
        let candidates = [candidate("c4c5", 200), candidate("c4d5", 0)];
        let mut rng = Rng::new(2);
        let p = Personality {
            trade_preference: 1.0,
            ..Personality::default()
        };
        let pick = p.pick(&position, &candidates, 40, &[false, false], &mut rng);
        assert!(pick.is_none(), "a 200cp loss is never a style choice");
    }
}
