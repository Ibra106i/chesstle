//! Pure board-vision drills (F35): coordinates, square colour and knight paths.
//!
//! Everything here is deterministic from a seed so tests can pin prompts and
//! answers. The interface only tracks the timer and forwards the player's
//! answers to these rules.

use std::collections::{HashMap, VecDeque};

/// The three vision drill families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisionDrill {
    Coordinate,
    SquareColour,
    KnightPath,
}

impl VisionDrill {
    pub const ALL: [VisionDrill; 3] = [
        VisionDrill::Coordinate,
        VisionDrill::SquareColour,
        VisionDrill::KnightPath,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Coordinate => "coordinate",
            Self::SquareColour => "square-colour",
            Self::KnightPath => "knight-path",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Coordinate => "Find the square",
            Self::SquareColour => "Square colour",
            Self::KnightPath => "Knight path",
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Coordinate)
    }

    pub fn index(self) -> usize {
        match self {
            Self::Coordinate => 0,
            Self::SquareColour => 1,
            Self::KnightPath => 2,
        }
    }
}

/// One drill round in 60 seconds.
pub const VISION_ROUND_MS: i64 = 60_000;

/// Convert 0..63 into a square name, `a1` first then files within a rank.
pub fn square_name(index: usize) -> String {
    let index = index % 64;
    let file = index % 8;
    let rank = index / 8;
    let mut out = String::with_capacity(2);
    out.push((b'a' + file as u8) as char);
    out.push((b'1' + rank as u8) as char);
    out
}

/// Parse a square name like `e4` into its 0..63 index.
pub fn parse_square(name: &str) -> Option<usize> {
    let bytes = name.trim().as_bytes();
    if bytes.len() != 2 {
        return None;
    }
    let file = bytes[0].to_ascii_lowercase().checked_sub(b'a')?;
    let rank = bytes[1].checked_sub(b'1')?;
    (file < 8 && rank < 8).then(|| rank as usize * 8 + file as usize)
}

/// `a1` is a dark square; true means light.
pub fn square_is_light(name: &str) -> Option<bool> {
    let index = parse_square(name)?;
    let file = index % 8;
    let rank = index / 8;
    Some((file + rank) % 2 == 1)
}

/// Legal knight destinations from a square, sorted for determinism.
pub fn knight_moves(square: usize) -> Vec<usize> {
    const DELTAS: [(i32, i32); 8] = [
        (1, 2),
        (2, 1),
        (2, -1),
        (1, -2),
        (-1, -2),
        (-2, -1),
        (-2, 1),
        (-1, 2),
    ];
    let file = (square % 8) as i32;
    let rank = (square / 8) as i32;
    let mut out = Vec::new();
    for (df, dr) in DELTAS {
        let f = file + df;
        let r = rank + dr;
        if (0..8).contains(&f) && (0..8).contains(&r) {
            out.push((r * 8 + f) as usize);
        }
    }
    out.sort_unstable();
    out
}

/// Shortest knight path from `from` to `to`, inclusive of both endpoints.
/// Returns `None` for invalid input or an unreachable pair (only equal squares
/// are unreachable here since a knight reaches every square on an empty board).
pub fn knight_path(from: &str, to: &str) -> Option<Vec<String>> {
    let start = parse_square(from)?;
    let goal = parse_square(to)?;
    if start == goal {
        return Some(vec![square_name(start)]);
    }
    let mut previous: HashMap<usize, usize> = HashMap::new();
    let mut queue = VecDeque::new();
    queue.push_back(start);
    previous.insert(start, start);
    while let Some(current) = queue.pop_front() {
        for next in knight_moves(current) {
            if previous.contains_key(&next) {
                continue;
            }
            previous.insert(next, current);
            if next == goal {
                let mut path = vec![goal];
                let mut cursor = goal;
                while cursor != start {
                    cursor = *previous.get(&cursor)?;
                    path.push(cursor);
                }
                path.reverse();
                return Some(path.into_iter().map(square_name).collect());
            }
            queue.push_back(next);
        }
    }
    None
}

/// True when `step` is one legal knight move after `current`.
pub fn is_knight_step(current: &str, step: &str) -> bool {
    let (Some(a), Some(b)) = (parse_square(current), parse_square(step)) else {
        return false;
    };
    knight_moves(a).contains(&b)
}

/// A generated prompt for one drill.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisionPrompt {
    pub drill: VisionDrill,
    /// Coordinate/colour: the named square. Knight path: the destination.
    pub target: String,
    /// Knight path only: the starting square.
    pub start: Option<String>,
}

/// Deterministic round prompt derived from a seed.
pub fn prompt_for(drill: VisionDrill, seed: u64) -> VisionPrompt {
    let first = (seed % 64) as usize;
    match drill {
        VisionDrill::Coordinate | VisionDrill::SquareColour => VisionPrompt {
            drill,
            target: square_name(first),
            start: None,
        },
        VisionDrill::KnightPath => {
            let start = first;
            // Find squares at knight distance 2 or 3, then pick one from the seed.
            let candidates: Vec<usize> = (0..64)
                .filter(|&goal| {
                    goal != start
                        && knight_path(&square_name(start), &square_name(goal))
                            .is_some_and(|p| (3..=4).contains(&p.len()))
                })
                .collect();
            let target = candidates
                .get((seed as usize / 64) % candidates.len().max(1))
                .copied()
                .unwrap_or((start + 17) % 64);
            VisionPrompt {
                drill,
                target: square_name(target),
                start: Some(square_name(start)),
            }
        }
    }
}

/// Advance a seed deterministically without external RNG crates.
pub fn next_seed(seed: u64) -> u64 {
    seed.wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_names_and_colours_follow_chessboard_rules() {
        assert_eq!(square_name(0), "a1");
        assert_eq!(square_name(63), "h8");
        assert_eq!(parse_square("e4"), Some(28));
        assert_eq!(parse_square("z9"), None);
        assert_eq!(square_is_light("a1"), Some(false));
        assert_eq!(square_is_light("h1"), Some(true));
        assert_eq!(square_is_light("e4"), Some(true));
        assert_eq!(square_is_light("d4"), Some(false));
    }

    #[test]
    fn knight_paths_are_legal_and_shortest() {
        let path = knight_path("a1", "c2").unwrap();
        assert_eq!(path, vec!["a1", "c2"]);
        let path = knight_path("a1", "h8").unwrap();
        assert_eq!(path.first().map(String::as_str), Some("a1"));
        assert_eq!(path.last().map(String::as_str), Some("h8"));
        for pair in path.windows(2) {
            assert!(is_knight_step(&pair[0], &pair[1]), "{pair:?}");
        }
        assert_eq!(knight_path("a1", "a1").unwrap(), vec!["a1"]);
        assert!(knight_path("a1", "bad").is_none());
    }

    #[test]
    fn prompts_are_deterministic_and_knight_targets_have_a_short_path() {
        for drill in VisionDrill::ALL {
            let a = prompt_for(drill, 12345);
            assert_eq!(a, prompt_for(drill, 12345));
            if drill == VisionDrill::KnightPath {
                let start = a.start.unwrap();
                let path = knight_path(&start, &a.target).unwrap();
                assert!((3..=4).contains(&path.len()));
            }
        }
        assert_ne!(next_seed(1), 1);
    }
}
