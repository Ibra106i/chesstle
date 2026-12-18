//! F48 Today plan: a pure session builder for the daily Home plan.
//!
//! The builder takes already-queried due SRS items, next pathway nodes, the
//! weakest puzzle theme and the next unreviewed game, then fits them into one
//! of three time boxes. It performs no I/O and reads no clock, so the same
//! inputs always produce the same plan and the quotas are easy to test.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The largest puzzle set a 40 minute plan asks for.
pub const MAX_PUZZLES: u32 = 10;

/// How long the player has for today's session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeBox {
    Ten,
    Twenty,
    #[default]
    Forty,
}

/// Per-module item quotas for one time box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    pub reviews: usize,
    pub pathway: usize,
    pub puzzles: u32,
    pub games: usize,
}

impl TimeBox {
    pub const ALL: [TimeBox; 3] = [TimeBox::Ten, TimeBox::Twenty, TimeBox::Forty];

    pub fn minutes(self) -> u32 {
        match self {
            Self::Ten => 10,
            Self::Twenty => 20,
            Self::Forty => 40,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Ten => "10",
            Self::Twenty => "20",
            Self::Forty => "40",
        }
    }

    pub fn label(self) -> String {
        format!("{} min", self.minutes())
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim() {
            "10" => Some(Self::Ten),
            "20" => Some(Self::Twenty),
            "40" => Some(Self::Forty),
            _ => None,
        }
    }

    /// Quotas per time box. The 40 minute box carries the full 10 puzzles;
    /// shorter boxes trim each module so the session fits the time chosen.
    pub fn caps(self) -> Caps {
        match self {
            Self::Ten => Caps {
                reviews: 2,
                pathway: 1,
                puzzles: 3,
                games: 1,
            },
            Self::Twenty => Caps {
                reviews: 4,
                pathway: 2,
                puzzles: 6,
                games: 1,
            },
            Self::Forty => Caps {
                reviews: 8,
                pathway: 3,
                puzzles: MAX_PUZZLES,
                games: 1,
            },
        }
    }
}

/// The four kinds of work a Today plan can contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Module {
    Reviews,
    Pathway,
    Puzzles,
    GameReview,
}

impl Module {
    pub const ALL: [Module; 4] = [
        Module::Reviews,
        Module::Pathway,
        Module::Puzzles,
        Module::GameReview,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Reviews => "reviews",
            Self::Pathway => "pathway",
            Self::Puzzles => "puzzles",
            Self::GameReview => "game",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Reviews => "Due reviews",
            Self::Pathway => "Pathway",
            Self::Puzzles => "Puzzles",
            Self::GameReview => "Game review",
        }
    }
}

/// Where a plan item sends the player when started.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TodayAction {
    ReviewLesson { lesson_id: i64 },
    ReviewRepertoire { line_id: i64 },
    ReviewMistake { puzzle_id: i64 },
    PathwayLesson { lesson_key: String },
    PathwayTheme { theme: String, band: Option<usize> },
    PathwayMistakes { theme: String },
    PathwayEndgame,
    PathwayOpening { opening: String },
    Puzzles { theme: Option<String> },
    ReviewGame { game_id: i64 },
}

/// One line in a Today module. `steps` is 1 for ordinary items and the
/// puzzle quota for the puzzle set, so finishing a set of 10 advances the
/// module by 10 rather than by one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayItem {
    pub key: String,
    pub title: String,
    pub detail: String,
    pub action: TodayAction,
    pub steps: u32,
    #[serde(default)]
    pub done_steps: u32,
}

impl TodayItem {
    pub fn is_done(&self) -> bool {
        self.done_steps >= self.steps
    }

    pub fn mark_done(&mut self) {
        self.done_steps = self.steps;
    }

    pub fn set_steps_done(&mut self, done: u32) {
        self.done_steps = done.min(self.steps);
    }
}

/// One module in a Today plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayModule {
    pub module: Module,
    pub items: Vec<TodayItem>,
}

impl TodayModule {
    pub fn total_steps(&self) -> u32 {
        self.items.iter().map(|i| i.steps).sum()
    }

    pub fn done_steps(&self) -> u32 {
        self.items.iter().map(|i| i.done_steps.min(i.steps)).sum()
    }

    pub fn is_done(&self) -> bool {
        self.total_steps() > 0 && self.done_steps() >= self.total_steps()
    }
}

/// A stored daily plan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayPlan {
    pub time_box: TimeBox,
    pub modules: Vec<TodayModule>,
}

impl TodayPlan {
    pub fn total_steps(&self) -> u32 {
        self.modules.iter().map(TodayModule::total_steps).sum()
    }

    pub fn done_steps(&self) -> u32 {
        self.modules.iter().map(TodayModule::done_steps).sum()
    }

    pub fn is_complete(&self) -> bool {
        self.total_steps() > 0 && self.done_steps() >= self.total_steps()
    }

    pub fn module(&self, module: Module) -> Option<&TodayModule> {
        self.modules.iter().find(|m| m.module == module)
    }

    pub fn item(&self, key: &str) -> Option<&TodayItem> {
        self.modules
            .iter()
            .flat_map(|m| m.items.iter())
            .find(|i| i.key == key)
    }

    pub fn item_mut(&mut self, key: &str) -> Option<&mut TodayItem> {
        self.modules
            .iter_mut()
            .flat_map(|m| m.items.iter_mut())
            .find(|i| i.key == key)
    }

    /// Copy completion from an earlier plan of the same day, matched by item
    /// key, so switching time boxes does not lose what was already finished.
    pub fn carry_progress_from(&mut self, old: &TodayPlan) {
        for item in self.modules.iter_mut().flat_map(|m| m.items.iter_mut()) {
            if let Some(prev) = old.item(&item.key) {
                item.done_steps = prev.done_steps.min(item.steps);
            }
        }
    }
}

/// One due lesson review candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LessonRef {
    pub lesson_id: i64,
    pub title: String,
    pub course: String,
}

/// One due repertoire line candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepertoireRef {
    pub line_id: i64,
    pub name: String,
    pub repertoire_name: String,
}

/// One due mistake puzzle candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MistakeRef {
    pub puzzle_id: i64,
    pub theme: String,
}

/// One next pathway node candidate, decoded from its stored payload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PathwayRef {
    pub source_key: String,
    pub title: String,
    pub role: String,
    pub lesson_key: Option<String>,
    pub theme: Option<String>,
    pub band: Option<usize>,
    pub opening: Option<String>,
    pub label: Option<String>,
}

/// One unreviewed game candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameRef {
    pub game_id: i64,
    pub title: String,
}

/// Everything the Today builder needs, already read from the database.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TodayInputs {
    pub due_lessons: Vec<LessonRef>,
    pub due_repertoire: Vec<RepertoireRef>,
    pub due_mistakes: Vec<MistakeRef>,
    pub pathway: Vec<PathwayRef>,
    pub weakest_theme: Option<String>,
    pub puzzle_available: bool,
    pub unreviewed_game: Option<GameRef>,
}

/// The weakest puzzle theme by accuracy, breaking ties alphabetically.
pub fn weakest_theme(accuracy: &BTreeMap<String, f64>) -> Option<String> {
    accuracy
        .iter()
        .filter(|(_, value)| value.is_finite())
        .min_by(|(ka, va), (kb, vb)| va.total_cmp(vb).then_with(|| ka.cmp(kb)))
        .map(|(key, _)| key.clone())
}

/// Build a Today plan from the supplied inputs and time box.
pub fn build_plan(inputs: &TodayInputs, time_box: TimeBox) -> TodayPlan {
    let caps = time_box.caps();
    let mut modules = Vec::new();

    // Reviews: due lessons, repertoire lines and mistake puzzles share the cap
    // in that order, so a backlog cannot crowd out the rest of the session.
    let mut review_items = Vec::new();
    for lesson in &inputs.due_lessons {
        if review_items.len() >= caps.reviews {
            break;
        }
        review_items.push(TodayItem {
            key: format!("review:lesson:{}", lesson.lesson_id),
            title: lesson.title.clone(),
            detail: if lesson.course.is_empty() {
                "Lesson review".into()
            } else {
                format!("Lesson review · {}", lesson.course)
            },
            action: TodayAction::ReviewLesson {
                lesson_id: lesson.lesson_id,
            },
            steps: 1,
            done_steps: 0,
        });
    }
    for line in &inputs.due_repertoire {
        if review_items.len() >= caps.reviews {
            break;
        }
        review_items.push(TodayItem {
            key: format!("review:repertoire:{}", line.line_id),
            title: line.name.clone(),
            detail: format!("Repertoire line · {}", line.repertoire_name),
            action: TodayAction::ReviewRepertoire {
                line_id: line.line_id,
            },
            steps: 1,
            done_steps: 0,
        });
    }
    for mistake in &inputs.due_mistakes {
        if review_items.len() >= caps.reviews {
            break;
        }
        review_items.push(TodayItem {
            key: format!("review:mistake:{}", mistake.puzzle_id),
            title: if mistake.theme.is_empty() {
                "Mistake puzzle".into()
            } else {
                format!("Mistake puzzle: {}", mistake.theme.replace('_', " "))
            },
            detail: "Mistake review".into(),
            action: TodayAction::ReviewMistake {
                puzzle_id: mistake.puzzle_id,
            },
            steps: 1,
            done_steps: 0,
        });
    }
    if !review_items.is_empty() {
        modules.push(TodayModule {
            module: Module::Reviews,
            items: review_items,
        });
    }

    // Pathway: the next open steps, in the graph's own order.
    let mut pathway_items = Vec::new();
    for node in &inputs.pathway {
        if pathway_items.len() >= caps.pathway {
            break;
        }
        let Some((action, detail)) = pathway_action(node) else {
            continue;
        };
        pathway_items.push(TodayItem {
            key: format!("pathway:{}", node.source_key),
            title: node.title.clone(),
            detail,
            action,
            steps: 1,
            done_steps: 0,
        });
    }
    if !pathway_items.is_empty() {
        modules.push(TodayModule {
            module: Module::Pathway,
            items: pathway_items,
        });
    }

    // Puzzles: one set on the weakest theme (or mixed before any history).
    if inputs.puzzle_available && caps.puzzles > 0 {
        let (title, detail) = match inputs.weakest_theme.as_deref() {
            Some(theme) => (
                format!("{} puzzles: {}", caps.puzzles, theme.replace('_', " ")),
                "Your weakest puzzle theme".into(),
            ),
            None => (
                format!("{} mixed puzzles", caps.puzzles),
                "No theme history yet, so the set is mixed".into(),
            ),
        };
        modules.push(TodayModule {
            module: Module::Puzzles,
            items: vec![TodayItem {
                key: format!(
                    "puzzles:{}",
                    inputs.weakest_theme.as_deref().unwrap_or("mixed")
                ),
                title,
                detail,
                action: TodayAction::Puzzles {
                    theme: inputs.weakest_theme.clone(),
                },
                steps: caps.puzzles,
                done_steps: 0,
            }],
        });
    }

    // One unreviewed game.
    if caps.games > 0
        && let Some(game) = &inputs.unreviewed_game
    {
        modules.push(TodayModule {
            module: Module::GameReview,
            items: vec![TodayItem {
                key: format!("game:{}", game.game_id),
                title: game.title.clone(),
                detail: "Unreviewed game".into(),
                action: TodayAction::ReviewGame {
                    game_id: game.game_id,
                },
                steps: 1,
                done_steps: 0,
            }],
        });
    }

    TodayPlan { time_box, modules }
}

fn pathway_action(node: &PathwayRef) -> Option<(TodayAction, String)> {
    match node.role.as_str() {
        "lesson" | "middlegame" => {
            let key = node.lesson_key.clone().filter(|k| !k.is_empty())?;
            let detail = match node.role.as_str() {
                "middlegame" => "Middle-game lesson",
                _ => "Tactics lesson",
            };
            Some((
                TodayAction::PathwayLesson { lesson_key: key },
                detail.into(),
            ))
        }
        "puzzles" => {
            let theme = node.theme.clone().filter(|t| !t.is_empty())?;
            Some((
                TodayAction::PathwayTheme {
                    theme: theme.clone(),
                    band: node.band,
                },
                format!("Puzzles: {}", theme.replace('_', " ")),
            ))
        }
        "mistakes" => {
            let theme = node.theme.clone().filter(|t| !t.is_empty())?;
            Some((
                TodayAction::PathwayMistakes {
                    theme: theme.clone(),
                },
                format!("Mistake practice: {}", theme.replace('_', " ")),
            ))
        }
        "endgame" => Some((TodayAction::PathwayEndgame, "Endgame drill".into())),
        "opening_line" | "opening_test" => {
            let opening = node.opening.clone().filter(|o| !o.is_empty())?;
            Some((
                TodayAction::PathwayOpening {
                    opening: opening.clone(),
                },
                format!("Opening: {opening}"),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> TodayInputs {
        TodayInputs {
            due_lessons: (1..=10)
                .map(|id| LessonRef {
                    lesson_id: id,
                    title: format!("Lesson {id}"),
                    course: "Tactics".into(),
                })
                .collect(),
            due_repertoire: vec![RepertoireRef {
                line_id: 20,
                name: "Italian Game".into(),
                repertoire_name: "White".into(),
            }],
            due_mistakes: vec![MistakeRef {
                puzzle_id: 30,
                theme: "fork".into(),
            }],
            pathway: vec![
                PathwayRef {
                    source_key: "tactic:fork:band:0:lesson".into(),
                    title: "Forks lesson".into(),
                    role: "lesson".into(),
                    lesson_key: Some("tactics-fork-0".into()),
                    ..Default::default()
                },
                PathwayRef {
                    source_key: "tactic:fork:band:0:puzzles".into(),
                    title: "Forks puzzles".into(),
                    role: "puzzles".into(),
                    theme: Some("fork".into()),
                    band: Some(0),
                    ..Default::default()
                },
                PathwayRef {
                    source_key: "opening:white:italian".into(),
                    title: "Study the Italian".into(),
                    role: "opening_line".into(),
                    opening: Some("Italian Game".into()),
                    ..Default::default()
                },
                PathwayRef {
                    source_key: "endgame:rook".into(),
                    title: "Rook endings".into(),
                    role: "endgame".into(),
                    ..Default::default()
                },
                PathwayRef {
                    source_key: "mistake:fork".into(),
                    title: "Practice forks".into(),
                    role: "mistakes".into(),
                    theme: Some("fork".into()),
                    ..Default::default()
                },
            ],
            weakest_theme: Some("fork".into()),
            puzzle_available: true,
            unreviewed_game: Some(GameRef {
                game_id: 99,
                title: "White vs Black".into(),
            }),
        }
    }

    #[test]
    fn time_boxes_cap_each_module_and_forty_minutes_reaches_ten_puzzles() {
        let inputs = inputs();
        let ten = build_plan(&inputs, TimeBox::Ten);
        let twenty = build_plan(&inputs, TimeBox::Twenty);
        let forty = build_plan(&inputs, TimeBox::Forty);

        assert_eq!(ten.module(Module::Reviews).unwrap().items.len(), 2);
        assert_eq!(ten.module(Module::Pathway).unwrap().items.len(), 1);
        assert_eq!(ten.module(Module::Puzzles).unwrap().total_steps(), 3);
        assert_eq!(ten.module(Module::GameReview).unwrap().items.len(), 1);

        assert_eq!(twenty.module(Module::Reviews).unwrap().items.len(), 4);
        assert_eq!(twenty.module(Module::Pathway).unwrap().items.len(), 2);
        assert_eq!(twenty.module(Module::Puzzles).unwrap().total_steps(), 6);

        assert_eq!(forty.module(Module::Reviews).unwrap().items.len(), 8);
        assert_eq!(forty.module(Module::Pathway).unwrap().items.len(), 3);
        assert_eq!(forty.module(Module::Puzzles).unwrap().total_steps(), 10);
        assert_eq!(forty.module(Module::GameReview).unwrap().items.len(), 1);
    }

    #[test]
    fn reviews_share_the_cap_across_lessons_repertoire_and_mistakes() {
        let mut inputs = inputs();
        inputs.due_lessons.truncate(1);
        let plan = build_plan(&inputs, TimeBox::Ten);
        let reviews = plan.module(Module::Reviews).unwrap();
        assert_eq!(reviews.items.len(), 2);
        assert!(reviews.items.iter().any(|i| i.key == "review:lesson:1"));
        assert!(
            reviews
                .items
                .iter()
                .any(|i| i.key == "review:repertoire:20")
        );
    }

    #[test]
    fn weakest_theme_prefers_lowest_accuracy_then_name() {
        let map = BTreeMap::from([
            ("pin".to_string(), 55.0),
            ("fork".to_string(), 40.0),
            ("skewer".to_string(), 40.0),
        ]);
        assert_eq!(weakest_theme(&map).as_deref(), Some("fork"));
        assert_eq!(weakest_theme(&BTreeMap::new()), None);
    }

    #[test]
    fn an_empty_profile_produces_an_empty_plan_and_zero_steps() {
        let plan = build_plan(&TodayInputs::default(), TimeBox::Twenty);
        assert!(plan.modules.is_empty());
        assert_eq!(plan.total_steps(), 0);
        assert!(!plan.is_complete());
    }

    #[test]
    fn a_puzzle_set_advances_by_its_steps() {
        let mut plan = build_plan(&inputs(), TimeBox::Forty);
        {
            let item = plan
                .modules
                .iter_mut()
                .find(|m| m.module == Module::Puzzles)
                .unwrap()
                .items
                .first_mut()
                .unwrap();
            item.set_steps_done(4);
            assert!(!item.is_done());
        }
        assert_eq!(plan.done_steps(), 4);
        {
            let item = plan
                .modules
                .iter_mut()
                .find(|m| m.module == Module::Puzzles)
                .unwrap()
                .items
                .first_mut()
                .unwrap();
            item.set_steps_done(10);
            assert!(item.is_done());
        }
        assert_eq!(plan.done_steps(), 10);
    }

    #[test]
    fn changing_time_box_carries_done_items_by_key() {
        let old = build_plan(&inputs(), TimeBox::Ten);
        let mut new = build_plan(&inputs(), TimeBox::Forty);
        let key = old.modules[0].items[0].key.clone();
        let mut old = old;
        old.item_mut(&key).unwrap().mark_done();
        new.carry_progress_from(&old);
        assert!(new.item(&key).unwrap().is_done());
        assert_eq!(new.done_steps(), 1);
    }

    #[test]
    fn time_box_keys_round_trip() {
        for box_ in TimeBox::ALL {
            assert_eq!(TimeBox::from_key(box_.key()), Some(box_));
            assert_eq!(
                box_.minutes(),
                box_.label()
                    .trim_end_matches(" min")
                    .parse::<u32>()
                    .unwrap()
            );
        }
        assert_eq!(TimeBox::from_key("15"), None);
    }
}
