//! Accuracy: the per-move formula and the game-level blend.
//!
//! Two numbers come out of a review. A per-move accuracy says how well one move
//! was played; a game accuracy says how well the whole game was, and is built
//! from the move accuracies rather than from a single average.
//!
//! The per-move formula is fixed by the specification:
//!
//! ```text
//! accuracy = 103.1668 * e^(-0.04354 * winLoss) - 3.1669
//! ```
//!
//! where `winLoss` is the loss of expected score in **percentage points**
//! (0–100), not a fraction. That reading is forced by the constants: at zero
//! loss the expression must return 100, and `103.1668 - 3.1669 = 99.9999`.
//!
//! The game blend mixes the arithmetic and harmonic means of the move
//! accuracies. The specification fixes the shape of that blend but not its
//! weights, so they are constants here (harmonic-weighted, because a single
//! blunder must dent the game score and an arithmetic mean would hide it.

/// The constants behind both accuracy formulas.
///
/// Held in one struct so a review can record what it used and a test can pin
/// the arithmetic without duplicating the numbers.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AccuracyConfig {
    /// Multiplier of the exponential term.
    pub scale: f64,
    /// Decay per percentage point of expected-score loss.
    pub decay: f64,
    /// Constant subtracted after the exponential.
    pub offset: f64,
    /// Weight of the arithmetic mean in the game blend.
    pub arithmetic_weight: f64,
    /// Weight of the harmonic mean in the game blend.
    pub harmonic_weight: f64,
    /// Floor applied to each move before the harmonic mean.
    ///
    /// A harmonic mean is undefined at zero, and one zero-accuracy move would
    /// otherwise force the whole game to zero regardless of the other moves.
    pub harmonic_floor: f64,
}

impl Default for AccuracyConfig {
    fn default() -> Self {
        Self {
            scale: 103.1668,
            decay: 0.04354,
            offset: 3.1669,
            arithmetic_weight: 0.25,
            harmonic_weight: 0.75,
            harmonic_floor: 1.0,
        }
    }
}

impl AccuracyConfig {
    pub fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("scale", self.scale),
            ("decay", self.decay),
            ("offset", self.offset),
        ] {
            if !value.is_finite() {
                return Err(format!("{name} must be a finite number"));
            }
        }
        if self.scale <= 0.0 || self.decay <= 0.0 {
            return Err("scale and decay must be positive".into());
        }
        if !(self.arithmetic_weight.is_finite() && self.harmonic_weight.is_finite()) {
            return Err("weights must be finite".into());
        }
        if self.arithmetic_weight < 0.0 || self.harmonic_weight < 0.0 {
            return Err("weights cannot be negative".into());
        }
        if self.arithmetic_weight + self.harmonic_weight <= 0.0 {
            return Err("at least one weight must be positive".into());
        }
        if self.harmonic_floor <= 0.0 {
            return Err("harmonic_floor must be positive".into());
        }
        Ok(())
    }

    pub fn to_json(self) -> String {
        serde_json::to_string(&self).unwrap_or_else(|_| "{}".into())
    }

    /// Parse stored constants, falling back to the defaults when they are
    /// unreadable or invalid.
    pub fn from_json(text: &str) -> Self {
        match serde_json::from_str::<Self>(text) {
            Ok(config) if config.validate().is_ok() => config,
            _ => Self::default(),
        }
    }

    /// Accuracy for one move, from its expected-score loss as a fraction
    /// (0.0–1.0). Clamped to 0–100.
    pub fn move_accuracy(&self, win_loss: f64) -> f64 {
        let points = (win_loss.max(0.0) * 100.0).min(100.0);
        let raw = self.scale * (-self.decay * points).exp() - self.offset;
        raw.clamp(0.0, 100.0)
    }

    /// Game accuracy from per-move accuracies, as the weighted blend of their
    /// arithmetic and harmonic means.
    ///
    /// An empty list is `None`: a game with no graded moves has no accuracy,
    /// which is why a live-coach pass never claims one.
    pub fn game_accuracy(&self, moves: &[f64]) -> Option<f64> {
        let graded: Vec<f64> = moves.iter().copied().filter(|a| a.is_finite()).collect();
        if graded.is_empty() {
            return None;
        }
        let n = graded.len() as f64;
        let arithmetic = graded.iter().sum::<f64>() / n;
        let harmonic = n / graded
            .iter()
            .map(|a| 1.0 / a.max(self.harmonic_floor))
            .sum::<f64>();
        let total = self.arithmetic_weight + self.harmonic_weight;
        if total <= 0.0 {
            return Some(arithmetic.clamp(0.0, 100.0));
        }
        let blended =
            (self.arithmetic_weight * arithmetic + self.harmonic_weight * harmonic) / total;
        Some(blended.clamp(0.0, 100.0))
    }
}

/// Both accuracies for a reviewed game, plus the config that produced them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameAccuracy {
    pub white: Option<f64>,
    pub black: Option<f64>,
}

/// Compute both sides' accuracy from the per-move losses.
///
/// `losses[i]` belongs to the move at ply `i`, so White's moves are the even
/// indices. Losses are fractions, matching `Judgement::loss`.
pub fn game_accuracy(losses: &[Option<f64>], config: &AccuracyConfig) -> GameAccuracy {
    let side = |offset: usize| -> Option<f64> {
        let grades: Vec<f64> = losses
            .iter()
            .skip(offset)
            .step_by(2)
            .filter_map(|l| l.map(|loss| config.move_accuracy(loss)))
            .collect();
        config.game_accuracy(&grades)
    };
    GameAccuracy {
        white: side(0),
        black: side(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn a_flawless_move_is_one_hundred_percent() {
        let config = AccuracyConfig::default();
        assert!(close(config.move_accuracy(0.0), 100.0));
        // The constants are chosen so the offset cancels the scale exactly.
        assert!(close(config.scale - config.offset, 100.0));
    }

    #[test]
    fn the_formula_matches_the_specified_values() {
        let config = AccuracyConfig::default();
        // 10 percentage points of expected score lost.
        assert!(close(config.move_accuracy(0.10), 63.58));
        // 20 points: a blunder at the boundary.
        assert!(close(config.move_accuracy(0.20), 40.02));
        // 50 points: a decisive error.
        assert!(close(config.move_accuracy(0.50), 8.53));
    }

    #[test]
    fn accuracy_is_clamped_and_never_negative() {
        let config = AccuracyConfig::default();
        assert_eq!(config.move_accuracy(1.0), 0.0);
        assert_eq!(config.move_accuracy(0.9), 0.0);
        assert!(close(config.move_accuracy(-0.5), 100.0));
    }

    #[test]
    fn a_single_blunder_dents_the_game_more_than_the_average_would() {
        let config = AccuracyConfig::default();
        let mut scores = vec![100.0; 20];
        scores[10] = 40.0;
        let blended = config.game_accuracy(&scores).unwrap();
        let arithmetic = scores.iter().sum::<f64>() / scores.len() as f64;

        assert!(
            blended < arithmetic,
            "{blended} should be under {arithmetic}"
        );
        // One bad move among twenty still leaves a high but imperfect score.
        assert!((85.0..97.0).contains(&blended), "got {blended}");
    }

    #[test]
    fn the_harmonic_floor_keeps_a_zero_move_from_zeroing_the_game() {
        let config = AccuracyConfig::default();
        let scores = vec![100.0, 100.0, 0.0, 100.0];
        let blended = config.game_accuracy(&scores).unwrap();
        assert!(blended > 0.0);
        assert!(blended.is_finite());
    }

    #[test]
    fn a_game_with_no_graded_moves_has_no_accuracy() {
        let config = AccuracyConfig::default();
        assert_eq!(config.game_accuracy(&[]), None);
    }

    #[test]
    fn the_weights_are_configurable_and_normalised() {
        let arithmetic_only = AccuracyConfig {
            arithmetic_weight: 1.0,
            harmonic_weight: 0.0,
            ..AccuracyConfig::default()
        };
        let scores = vec![100.0, 40.0];
        let accuracy = arithmetic_only.game_accuracy(&scores).unwrap();
        assert!(close(accuracy, 70.0));

        // Doubling both weights must not change the result.
        let doubled = AccuracyConfig {
            arithmetic_weight: 0.5,
            harmonic_weight: 1.5,
            ..AccuracyConfig::default()
        };
        assert!(close(
            doubled.game_accuracy(&scores).unwrap(),
            AccuracyConfig::default().game_accuracy(&scores).unwrap()
        ));
    }

    #[test]
    fn each_side_is_graded_on_its_own_moves() {
        let config = AccuracyConfig::default();
        // White's two moves are clean; Black's are not.
        let losses = [Some(0.0), Some(0.30), Some(0.0), Some(0.30)];
        let acc = game_accuracy(&losses, &config);
        assert!(close(acc.white.unwrap(), 100.0));
        assert!(acc.black.unwrap() < 40.0);

        let uneven = [Some(0.0), None, Some(0.05)];
        let acc = game_accuracy(&uneven, &config);
        assert!(acc.white.unwrap() < 100.0);
        assert_eq!(acc.black, None, "no graded move for Black");
    }
}
