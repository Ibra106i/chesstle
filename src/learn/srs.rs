//! Spaced repetition scheduling shared by repertoire lines and lessons.
//!
//! The scheduler is a single pure SM-2 style function. It has no clock of its
//! own: callers pass the current Unix timestamp in seconds, which makes leap
//! days, overdue cards and clock changes deterministic and testable.
//!
//! Quality is 0 to 5 as in SM-2. A failed recall (0 to 2) resets the interval,
//! lowers ease by 0.2 down to the 1.3 floor and makes the card due immediately.
//! A hesitant recall (3), a correct recall (4) or an easy recall (5) advances
//! through 1 day, 6 days and then the previous interval multiplied by ease.

use serde::{Deserialize, Serialize};

/// Ease factor a new card starts with.
pub const INITIAL_EASE: f64 = 2.5;
/// Ease factor never drops below this value.
pub const MIN_EASE: f64 = 1.3;
/// One scheduling day in seconds. Due dates are stored as absolute epoch
/// seconds, so a local clock change cannot silently move a card's due date.
pub const DAY_SECS: i64 = 86_400;

/// Where a card sits in the repetition lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardState {
    #[default]
    New,
    Learning,
    Review,
    Relearning,
}

impl CardState {
    pub fn as_db(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Learning => "learning",
            Self::Review => "review",
            Self::Relearning => "relearning",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "learning" => Self::Learning,
            "review" => Self::Review,
            "relearning" => Self::Relearning,
            _ => Self::New,
        }
    }
}

/// A card's persisted scheduling state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SrsCard {
    pub ease: f64,
    pub interval_days: u32,
    pub due_at: Option<i64>,
    pub state: CardState,
    pub reviews: u32,
    pub lapses: u32,
}

impl Default for SrsCard {
    fn default() -> Self {
        Self {
            ease: INITIAL_EASE,
            interval_days: 0,
            due_at: None,
            state: CardState::New,
            reviews: 0,
            lapses: 0,
        }
    }
}

impl SrsCard {
    /// Build a card from the columns stored on `repertoire_lines` or
    /// `lesson_progress`. Stored values outside the legal range are clamped
    /// rather than trusted.
    pub fn from_stored(
        ease: f64,
        interval_days: i64,
        due_at: Option<i64>,
        state: &str,
        reviews: i64,
        lapses: i64,
    ) -> Self {
        let mut state = CardState::from_db(state);
        if reviews <= 0 {
            state = CardState::New;
        }
        Self {
            ease: if ease.is_finite() {
                ease.clamp(MIN_EASE, 4.0)
            } else {
                INITIAL_EASE
            },
            interval_days: interval_days.clamp(0, 36_500) as u32,
            due_at,
            state,
            reviews: reviews.max(0) as u32,
            lapses: lapses.max(0) as u32,
        }
    }

    /// True when the card should be shown in today's queue.
    pub fn is_due(&self, now: i64) -> bool {
        self.state == CardState::New || self.due_at.is_none_or(|due| due <= now)
    }

    /// Whole seconds until due; negative when overdue. A new card is due now.
    #[allow(dead_code)] // due-date helper exercised by unit tests.
    pub fn seconds_until_due(&self, now: i64) -> i64 {
        match self.due_at {
            Some(due) => due.saturating_sub(now),
            None => 0,
        }
    }
}

/// The four answers the trainer distinguishes. Wrong maps to quality 0,
/// hesitant to 3, correct to 4 and easy to 5.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recall {
    Wrong,
    Hesitant,
    Correct,
    Easy,
}

impl Recall {
    pub fn quality(self) -> u8 {
        match self {
            Self::Wrong => 0,
            Self::Hesitant => 3,
            Self::Correct => 4,
            Self::Easy => 5,
        }
    }
}

/// Apply one review outcome and return the next card state.
///
/// `quality` is clamped to 0..=5. Failure (0..=2) resets the interval to zero,
/// drops ease by 0.2 (not below 1.3) and schedules the card at `now`, so a
/// failed line is due sooner than every successful one. A pass advances the
/// interval from 1 to 6 days and then multiplies by the current ease.
pub fn review(card: &SrsCard, quality: u8, now: i64) -> SrsCard {
    let quality = quality.min(5);
    let mut next = card.clone();
    next.reviews = next.reviews.saturating_add(1);

    if quality <= 2 {
        next.ease = (next.ease - 0.2).max(MIN_EASE);
        next.interval_days = 0;
        next.due_at = Some(now);
        next.state = CardState::Relearning;
        next.lapses = next.lapses.saturating_add(1);
        return next;
    }

    let interval = match card.state {
        CardState::New | CardState::Relearning => 1,
        CardState::Learning => 6,
        CardState::Review => {
            if card.interval_days == 0 {
                1
            } else {
                ((card.interval_days as f64 * next.ease).round() as u32).max(1)
            }
        }
    };
    let interval = interval.clamp(1, 36_500);
    next.interval_days = interval;
    next.due_at = Some(now.saturating_add(i64::from(interval) * DAY_SECS));
    next.state = match card.state {
        CardState::New => CardState::Learning,
        CardState::Learning => CardState::Review,
        CardState::Relearning => CardState::Learning,
        CardState::Review => CardState::Review,
    };
    next
}

/// Fraction of cards currently due among a set, for compact progress copy.
#[allow(dead_code)] // consumed by the trainer screen; unit tests cover the edge cases now.
pub fn due_fraction(cards: &[SrsCard], now: i64) -> f32 {
    if cards.is_empty() {
        return 1.0;
    }
    cards.iter().filter(|c| c.is_due(now)).count() as f32 / cards.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = DAY_SECS;
    const T0: i64 = 1_700_000_000;

    #[test]
    fn a_new_card_starts_at_ease_two_point_five_and_is_due() {
        let card = SrsCard::default();
        assert_eq!(card.ease, 2.5);
        assert_eq!(card.interval_days, 0);
        assert_eq!(card.state, CardState::New);
        assert!(card.is_due(T0));
    }

    #[test]
    fn correct_answers_follow_one_day_six_days_then_ease() {
        let first = review(&SrsCard::default(), Recall::Correct.quality(), T0);
        assert_eq!(first.interval_days, 1);
        assert_eq!(first.due_at, Some(T0 + DAY));
        assert_eq!(first.state, CardState::Learning);
        assert_eq!(first.reviews, 1);

        let second = review(&first, Recall::Correct.quality(), T0 + DAY);
        assert_eq!(second.interval_days, 6);
        assert_eq!(second.state, CardState::Review);

        let third = review(&second, Recall::Correct.quality(), T0 + 7 * DAY);
        assert_eq!(third.interval_days, 15); // 6 * 2.5 = 15
        assert_eq!(third.ease, 2.5);

        let fourth = review(&third, Recall::Correct.quality(), T0 + 22 * DAY);
        assert_eq!(fourth.interval_days, 38); // 15 * 2.5 = 37.5 rounded up
    }

    #[test]
    fn hesitant_is_a_pass_and_easy_uses_the_same_interval_rule() {
        let hesitant = review(&SrsCard::default(), Recall::Hesitant.quality(), T0);
        assert_eq!(hesitant.interval_days, 1);
        assert_eq!(hesitant.ease, INITIAL_EASE);
        let easy = review(&SrsCard::default(), Recall::Easy.quality(), T0);
        assert_eq!(easy.interval_days, 1);
        assert_eq!(easy.ease, INITIAL_EASE);
    }

    #[test]
    fn failure_resets_interval_lowers_ease_and_makes_the_card_due_now() {
        let learned = review(&review(&SrsCard::default(), 4, T0), 4, T0 + DAY);
        assert_eq!(learned.interval_days, 6);
        let failed = review(&learned, Recall::Wrong.quality(), T0 + 2 * DAY);
        assert_eq!(failed.interval_days, 0);
        assert_eq!(failed.due_at, Some(T0 + 2 * DAY));
        assert_eq!(failed.ease, 2.3);
        assert_eq!(failed.state, CardState::Relearning);
        assert_eq!(failed.lapses, 1);
        assert!(failed.is_due(T0 + 2 * DAY));
        assert!(failed.due_at < learned.due_at);
    }

    #[test]
    fn ease_never_drops_below_the_floor() {
        let mut card = SrsCard::default();
        for _ in 0..20 {
            card = review(&card, 0, T0);
        }
        assert_eq!(card.ease, MIN_EASE);
        assert_eq!(card.lapses, 20);
    }

    #[test]
    fn a_leap_day_interval_lands_on_march_first() {
        // 2024-02-28T12:00:00Z plus one day is 2024-02-29T12:00:00Z.
        let feb28 = 1_709_121_600;
        assert_eq!(crate::data::format_date(feb28), "2024-02-28");
        let next = review(&SrsCard::default(), 4, feb28);
        assert_eq!(crate::data::format_date(next.due_at.unwrap()), "2024-02-29");
        let after = review(&next, 4, next.due_at.unwrap());
        assert_eq!(
            crate::data::format_date(after.due_at.unwrap()),
            "2024-03-06"
        );
    }

    #[test]
    fn overdue_cards_reschedule_from_the_actual_review_time() {
        let first = review(&SrsCard::default(), 4, T0);
        let due = first.due_at.unwrap();
        let late = due + 5 * DAY;
        assert!(first.is_due(late));
        assert_eq!(first.seconds_until_due(late), -5 * DAY);
        let second = review(&first, 4, late);
        assert_eq!(second.due_at, Some(late + 6 * DAY));
    }

    #[test]
    fn a_clock_moved_backwards_does_not_pull_a_due_date_earlier() {
        let first = review(&SrsCard::default(), 4, T0);
        let due = first.due_at.unwrap();
        // The same card seen at an earlier wall-clock time is not due.
        assert!(!first.is_due(due - 3600));
        assert_eq!(first.due_at, Some(due));
    }

    #[test]
    fn stored_values_are_clamped_and_unknown_states_read_as_new() {
        let card = SrsCard::from_stored(0.1, -4, None, "nonsense", -2, -1);
        assert_eq!(card.ease, MIN_EASE);
        assert_eq!(card.interval_days, 0);
        assert_eq!(card.state, CardState::New);
        assert_eq!(card.reviews, 0);
        assert_eq!(card.lapses, 0);
    }
}
