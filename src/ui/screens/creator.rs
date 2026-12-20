//! Course Creator (Step 10, F47).
//!
//! Authors build a course from scratch: record lines on the analysis board,
//! annotate moves with comments, arrows and square highlights, write
//! Find-the-move and quiz lessons, reorder lessons, preview as a learner,
//! validate and export a `.course` archive. Drafts auto-save per profile.

use std::path::PathBuf;

use egui::{FontId, RichText};
use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Position, Square};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::data::courses::DraftRow;
use crate::data::openings::RepertoireLineInput;
use crate::engine::Score;
use crate::jobs::Job;
use crate::learn::course::{Arrow, Course, Highlight, Lesson, LessonKind, LessonMove, QuizItem};
use crate::learn::player::Session;
use crate::review::{Classification, Judgement, Line};
use crate::ui::board::{self, BoardAction, BoardOverlay, BoardState, Mode};
use crate::ui::widgets::{self, ButtonKind};

/// Serializable draft shape. Lessons round-trip with the same JSON as the
/// database payload and the archive.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DraftFile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub licence: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub lessons: Vec<Lesson>,
}

impl DraftFile {
    fn to_course(&self) -> Course {
        Course {
            id: self.id.clone(),
            title: self.title.clone(),
            author: self.author.clone(),
            version: self.version.clone(),
            language: self.language.clone(),
            licence: self.licence.clone(),
            created: self.created.clone(),
            description: self.description.clone(),
            lessons: self.lessons.clone(),
            assets: Default::default(),
        }
    }

    fn fresh() -> Self {
        Self {
            id: "my-course".into(),
            title: "Untitled course".into(),
            author: "Learner".into(),
            version: "1.0".into(),
            language: "en".into(),
            licence: "CC-BY-4.0".into(),
            created: today_string(),
            description: String::new(),
            lessons: Vec::new(),
        }
    }
}

fn today_string() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Engine-side "generate notes" progress for one lesson.
struct NoteWork {
    lesson: usize,
    cursor: usize,
    phase: u8, // 0 = before, 1 = after
    request: Option<u64>,
    info: Option<crate::engine::SearchInfo>,
    before_score: Option<Score>,
    best_before: Option<String>,
    fen_before: String,
    fen_after: String,
    played: String,
}

/// Screen state for the Course Creator.
pub struct CreatorUi {
    pub draft: DraftFile,
    pub drafts: Vec<DraftRow>,
    drafts_job: Option<Job<Result<Vec<DraftRow>, String>>>,
    load_draft_job: Option<Job<Result<Option<DraftFile>, String>>>,
    pub selected_lesson: Option<usize>,
    selected_move: Option<usize>,
    board: BoardState,
    preview_board: BoardState,
    pieces: PieceArt,
    pieces_rev: Option<u64>,
    arrow_from: String,
    arrow_to: String,
    arrow_colour: char,
    highlight_square: String,
    highlight_colour: char,
    answer_input: String,
    pub preview: Option<Session>,
    pub validation: Vec<String>,
    pub status: Option<String>,
    export_job: Option<Job<Result<(PathBuf, usize), String>>>,
    note_work: Option<NoteWork>,
    dirty: bool,
    last_save: f64,
    loaded: bool,
    note_cursor: usize,
}

impl Default for CreatorUi {
    fn default() -> Self {
        Self {
            draft: DraftFile::fresh(),
            drafts: Vec::new(),
            drafts_job: None,
            load_draft_job: None,
            selected_lesson: None,
            selected_move: None,
            board: BoardState::default(),
            preview_board: BoardState::default(),
            pieces: PieceArt::new(),
            pieces_rev: None,
            arrow_from: String::new(),
            arrow_to: String::new(),
            arrow_colour: 'G',
            highlight_square: String::new(),
            highlight_colour: 'G',
            answer_input: String::new(),
            preview: None,
            validation: Vec::new(),
            status: None,
            export_job: None,
            note_work: None,
            dirty: false,
            last_save: 0.0,
            loaded: false,
            note_cursor: 0,
        }
    }
}

fn draft_slug(draft: &DraftFile) -> String {
    let id = draft.id.trim();
    if crate::learn::course::valid_slug(id) {
        id.to_string()
    } else {
        "draft".to_string()
    }
}

fn draft_json(draft: &DraftFile) -> String {
    serde_json::to_string(draft).unwrap_or_else(|_| "{}".into())
}

fn save_draft(app: &mut App, draft: &DraftFile) {
    let profile = app.active_profile;
    let slug = draft_slug(draft);
    let title = draft.title.clone();
    let json = draft_json(draft);
    app.spawn_db_bg(move |db| {
        let _ = db.save_course_draft(profile, &slug, &title, &json);
    });
}

/// Save the open draft before leaving the route.
pub fn on_leave(app: &mut App) {
    if let Some(state) = app.creator.as_ref() {
        let draft = state.draft.clone();
        save_draft(app, &draft);
    }
    app.creator_events.clear();
    app.engine.stop(crate::engine::EngineRole::Coach);
}

fn sq_name(sq: Square) -> String {
    let f = (b'a' + sq.file() as u8) as char;
    let r = sq.rank() as u8 + 1;
    format!("{f}{r}")
}

fn square_to_uci(from: Square, to: Square, promotion: Option<shakmaty::Role>) -> String {
    let promo = match promotion {
        Some(shakmaty::Role::Knight) => "n",
        Some(shakmaty::Role::Bishop) => "b",
        Some(shakmaty::Role::Rook) => "r",
        Some(shakmaty::Role::Queen) => "q",
        _ => "",
    };
    format!("{}{}{}", sq_name(from), sq_name(to), promo)
}

fn max_depth_info(
    current: Option<crate::engine::SearchInfo>,
    next: &crate::engine::SearchInfo,
) -> Option<crate::engine::SearchInfo> {
    match current {
        Some(cur) if cur.depth > next.depth => Some(cur),
        _ => Some(next.clone()),
    }
}

fn submit_note_request(app: &mut App, work: &mut NoteWork, fen: String, phase: u8) -> bool {
    let mut req = crate::engine::AnalyzeRequest::new(0, fen);
    req.movetime_ms = Some(250);
    req.depth = Some(10);
    match app.engine.analyze(crate::engine::EngineRole::Coach, req) {
        Some(id) => {
            work.request = Some(id);
            work.phase = phase;
            work.info = None;
            true
        }
        None => false,
    }
}

fn apply_note_event(app: &mut App, state: &mut CreatorUi, event: crate::engine::EngineEvent) {
    use crate::engine::EngineEvent;
    if state.note_work.is_none() {
        return;
    }
    match event {
        EngineEvent::Info {
            role: crate::engine::EngineRole::Coach,
            id,
            info,
        } => {
            if let Some(work) = state.note_work.as_mut()
                && Some(id) == work.request
            {
                work.info = max_depth_info(work.info.take(), &info);
            }
        }
        EngineEvent::BestMove {
            role: crate::engine::EngineRole::Coach,
            id,
            mv,
            ..
        } => {
            let Some(work) = state.note_work.as_mut() else {
                return;
            };
            if Some(id) != work.request {
                return;
            }
            work.request = None;
            let info = work.info.take();
            let score = info.as_ref().and_then(|i| i.score);
            let pv_best = info
                .as_ref()
                .and_then(|i| i.pv.first().cloned())
                .or_else(|| {
                    (!mv.is_empty()).then(|| mv.split_whitespace().next().unwrap_or("").to_string())
                });
            if work.phase == 0 {
                work.before_score = score;
                work.best_before = pv_best;
                let fen_after = work.fen_after.clone();
                if !submit_note_request(app, work, fen_after, 1) {
                    state.status = Some("No chess engine is available for notes.".into());
                    state.note_work = None;
                }
                return;
            }
            let after_score = score;
            let before_score = work.before_score;
            let before_chess = fen_chess(&work.fen_before);
            let played = work.played.clone();
            let best = work.best_before.clone();
            let cursor = work.cursor;
            let lesson_idx = work.lesson;
            if let (Some(before), Some(b), Some(a)) =
                (before_chess.as_ref(), before_score, after_score)
                && let Some(mv) = crate::chess_core::parse_uci(before, &played)
            {
                let judgement = Judgement {
                    played_uci: played.clone(),
                    best_uci: best.clone(),
                    alternatives: best
                        .clone()
                        .map(|u| {
                            vec![Line {
                                uci: u,
                                score: b,
                                pv: Vec::new(),
                            }]
                        })
                        .unwrap_or_default(),
                    before: Some(b),
                    after: Some(a),
                    in_book: false,
                    sacrifice: false,
                    legal_moves: before.legal_moves().len(),
                    is_recapture: false,
                    capture_excluded: false,
                    prev_loss: None,
                    time_pressure: false,
                    ply: cursor * 2,
                };
                let loss = judgement.loss().unwrap_or(0.0);
                let class = if loss > 0.3 {
                    Classification::Blunder
                } else if loss > 0.15 {
                    Classification::Mistake
                } else {
                    Classification::Inaccuracy
                };
                if let Some(note) =
                    crate::review::commentary::generated_comment(before, mv, &judgement, class)
                    && let Some(lesson) = state.draft.lessons.get_mut(lesson_idx)
                    && let Some(lm) = lesson.moves.get_mut(cursor)
                {
                    if lm.comment.trim().is_empty() {
                        lm.comment = note;
                    } else {
                        lm.comment = format!("{} {note}", lm.comment.trim());
                    }
                    state.dirty = true;
                }
            }
            state.note_cursor = cursor + 1;
            state.note_work = None;
            start_note_work(app, state);
        }
        EngineEvent::Crashed {
            role: crate::engine::EngineRole::Coach,
            message,
        }
        | EngineEvent::Failed {
            role: crate::engine::EngineRole::Coach,
            message,
        } if state
            .note_work
            .as_ref()
            .is_some_and(|w| w.request.is_some()) =>
        {
            state.status = Some(format!("The engine stopped: {message}"));
            state.note_work = None;
        }
        _ => {}
    }
}

fn fen_chess(fen: &str) -> Option<Chess> {
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;
    fen.parse::<Fen>()
        .ok()
        .and_then(|f| f.into_position(CastlingMode::Standard).ok())
}

fn start_note_work(app: &mut App, state: &mut CreatorUi) {
    if state.note_work.is_some() {
        return;
    }
    let Some(idx) = state.selected_lesson else {
        return;
    };
    let Some(lesson) = state.draft.lessons.get(idx).cloned() else {
        return;
    };
    let Ok(game) = lesson.replay() else {
        state.status = Some("Fix the lesson line before generating notes.".into());
        return;
    };
    if state.note_cursor >= lesson.moves.len() {
        state.status = Some("Notes generated for this lesson.".into());
        state.note_cursor = 0;
        return;
    }
    let cursor = state.note_cursor;
    if lesson.moves[cursor].san.trim().is_empty() {
        state.note_cursor += 1;
        start_note_work(app, state);
        return;
    }
    let before_game = game.position_at(cursor);
    let after_game = game.position_at(cursor + 1);
    let Some(entry) = after_game.entries().last().cloned() else {
        return;
    };
    let mut work = NoteWork {
        lesson: idx,
        cursor,
        phase: 0,
        request: None,
        info: None,
        before_score: None,
        best_before: None,
        fen_before: before_game.fen(),
        fen_after: after_game.fen(),
        played: entry.uci.clone(),
    };
    let fen = work.fen_before.clone();
    if !submit_note_request(app, &mut work, fen, 0) {
        state.status = Some("No chess engine is available for notes.".into());
        return;
    }
    state.note_work = Some(work);
}

fn refresh_drafts(app: &mut App, state: &mut CreatorUi) {
    let profile = app.active_profile;
    state.drafts_job = Some(app.db_job(move |db| {
        db.list_course_drafts(profile)
            .map_err(|e| format!("Could not list drafts: {e}"))
    }));
}

fn new_lesson(kind: LessonKind) -> Lesson {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(1);
    let key = format!("{}-{stamp}", kind.key().replace('_', "-"));
    let title = match kind {
        LessonKind::Read => "Read".to_string(),
        LessonKind::WatchLine => "Watch the line".to_string(),
        LessonKind::FindMove => "Find the move".to_string(),
        LessonKind::PlayItOut => "Play it out".to_string(),
        LessonKind::FindPlan => "Find the plan".to_string(),
        LessonKind::Quiz => "Quiz".to_string(),
    };
    let mut lesson = Lesson {
        key,
        kind,
        title,
        ..Lesson::default()
    };
    match kind {
        LessonKind::FindMove => {
            lesson.hint = Some(String::new());
            lesson.explanation = Some(String::new());
        }
        LessonKind::PlayItOut => {
            lesson.goal = Some("win".into());
            lesson.player_colour = Some("white".into());
        }
        LessonKind::FindPlan => {
            lesson.hint = Some(String::new());
            lesson.quiz.push(QuizItem {
                id: "p1".into(),
                prompt: "Which plan fits this position?".into(),
                choices: vec!["Plan one".into(), "Plan two".into()],
                answers: vec![0],
                explanation: String::new(),
            });
        }
        LessonKind::Quiz => {
            lesson.quiz.push(QuizItem {
                id: "q1".into(),
                prompt: "Question".into(),
                choices: vec!["Choice one".into(), "Choice two".into()],
                answers: vec![0],
                explanation: String::new(),
            });
        }
        _ => {}
    }
    lesson
}

fn move_overlay(lesson: &Lesson, move_idx: Option<usize>) -> BoardOverlay {
    let mut overlay = BoardOverlay::default();
    if let Some(mv) = move_idx.and_then(|i| lesson.moves.get(i)) {
        overlay.arrows = mv
            .arrows
            .iter()
            .map(|a| board::OverlayArrow {
                from: a.from,
                to: a.to,
                colour: a.colour,
            })
            .collect();
        overlay.highlights = mv
            .highlights
            .iter()
            .map(|h| board::OverlayHighlight {
                square: h.square,
                colour: h.colour,
            })
            .collect();
    }
    overlay
}

fn record_move(lesson: &mut Lesson, action: BoardAction) {
    let Ok(game) = lesson.replay() else { return };
    let BoardAction::Move {
        from,
        to,
        promotion,
    } = action
    else {
        return;
    };
    let uci = square_to_uci(from, to, promotion);
    let mut next = game.clone();
    if let Ok(entry) = next.play_uci(&uci) {
        lesson.moves.push(LessonMove {
            san: entry.san.clone(),
            ..LessonMove::default()
        });
    }
}

fn selected_game(lesson: &Lesson) -> crate::chess_core::Game {
    lesson.replay().unwrap_or_else(|_| match &lesson.fen {
        Some(fen) => crate::chess_core::Game::from_fen(fen).unwrap_or_default(),
        None => crate::chess_core::Game::new(),
    })
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    if app.creator.is_none() {
        app.creator = Some(CreatorUi::default());
    }
    let mut state = app.creator.take().expect("creator state");
    board::sync_pieces(&mut state.pieces, &mut state.pieces_rev, app);
    let events = std::mem::take(&mut app.creator_events);
    for event in events {
        apply_note_event(app, &mut state, event);
    }

    if !state.loaded {
        state.loaded = true;
        refresh_drafts(app, &mut state);
    }
    if let Some(mut job) = state.drafts_job.take() {
        if let Some(result) = job.poll() {
            match result {
                Ok(rows) => state.drafts = rows,
                Err(e) => state.status = Some(e),
            }
        } else {
            state.drafts_job = Some(job);
        }
    }
    if let Some(mut job) = state.load_draft_job.take() {
        if let Some(result) = job.poll() {
            match result {
                Ok(Some(draft)) => {
                    state.draft = draft;
                    state.selected_lesson = if state.draft.lessons.is_empty() {
                        None
                    } else {
                        Some(0)
                    };
                    state.selected_move = None;
                    state.preview = None;
                    state.validation.clear();
                    state.status = Some("Draft loaded.".into());
                }
                Ok(None) => state.status = Some("Draft not found.".into()),
                Err(e) => state.status = Some(e),
            }
        } else {
            state.load_draft_job = Some(job);
        }
    }
    if let Some(mut job) = state.export_job.take() {
        if let Some(result) = job.poll() {
            match result {
                Ok((path, bytes)) => {
                    state.status = Some(format!("Exported {} ({} bytes)", path.display(), bytes));
                }
                Err(e) => state.status = Some(e),
            }
        } else {
            state.export_job = Some(job);
        }
    }

    let now_time = ui.input(|i| i.time);
    if state.dirty && now_time - state.last_save > 0.7 {
        save_draft(app, &state.draft);
        state.dirty = false;
        state.last_save = now_time;
    }

    let mut navigate: Option<Route> = None;
    let mut load_slug: Option<String> = None;
    let mut refresh = false;
    let mut start_notes = false;
    let mut do_validate = false;
    let mut do_export = false;
    let mut do_trainer = false;
    let mut add_kind: Option<LessonKind> = None;
    let mut delete_lesson: Option<usize> = None;
    let mut reorder: Option<(usize, i32)> = None;
    let mut board_action: Option<BoardAction> = None;
    let mut start_preview = false;
    let mut preview_action: Option<PreviewAction> = None;
    let mut add_arrow = false;
    let mut add_highlight = false;
    let mut add_answer_from_move = false;

    page_header(
        ui,
        &theme,
        "Course Creator",
        "Record lines, add comments and annotations, then export a .course file.",
        |ui| {
            if widgets::button(ui, &theme, "New course", ButtonKind::Ghost).clicked() {
                state.draft = DraftFile::fresh();
                state.selected_lesson = None;
                state.selected_move = None;
                state.preview = None;
                state.validation.clear();
                state.note_cursor = 0;
                state.dirty = true;
                state.status = Some("New course started.".into());
            }
            if widgets::button(ui, &theme, "Validate", ButtonKind::Secondary).clicked() {
                do_validate = true;
            }
            if widgets::button(ui, &theme, "Export .course", ButtonKind::Primary).clicked() {
                do_export = true;
            }
            if widgets::button(ui, &theme, "Back to Learn", ButtonKind::Ghost).clicked() {
                navigate = Some(Route::LearnHome);
            }
        },
    );

    if let Some(status) = state.status.clone() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(status)
                    .font(FontId::proportional(12.0))
                    .color(theme.text_dim.c()),
            );
        });
        ui.add_space(8.0);
    }
    if !state.validation.is_empty() {
        widgets::card(ui, &theme, 14.0, |ui| {
            widgets::section_label(ui, &theme, "Validation");
            ui.add_space(4.0);
            for err in state.validation.clone() {
                ui.label(
                    RichText::new(format!("- {err}"))
                        .font(FontId::proportional(12.0))
                        .color(theme.bad.c()),
                );
            }
        });
        ui.add_space(widgets::GAP);
    }

    let total = ui.available_width();
    let left_w = (total * 0.27).clamp(240.0, 330.0);
    let main_w = total - left_w - widgets::GAP;

    ui.horizontal_top(|ui| {
        // ---- Left column: drafts and lesson list -------------------------
        ui.vertical(|ui| {
            ui.set_width(left_w);
            widgets::card(ui, &theme, 16.0, |ui| {
                widgets::section_label(ui, &theme, "Your drafts");
                ui.add_space(6.0);
                if state.drafts.is_empty() {
                    ui.label(
                        RichText::new("Drafts save automatically as you edit.")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                }
                for draft in state.drafts.clone() {
                    ui.horizontal(|ui| {
                        if widgets::selectable_row(ui, &theme, false, &draft.title).clicked() {
                            load_slug = Some(draft.slug.clone());
                        }
                        if widgets::text_button(
                            ui,
                            &theme,
                            "x",
                            FontId::proportional(11.0),
                            theme.text_dim.c(),
                            false,
                        )
                        .clicked()
                        {
                            let profile = app.active_profile;
                            let slug = draft.slug.clone();
                            app.spawn_db_bg(move |db| {
                                let _ = db.delete_course_draft(profile, &slug);
                            });
                            refresh = true;
                        }
                    });
                }
            });
            ui.add_space(widgets::GAP);
            widgets::card(ui, &theme, 16.0, |ui| {
                widgets::section_label(ui, &theme, "Lessons");
                ui.add_space(6.0);
                if state.draft.lessons.is_empty() {
                    ui.label(
                        RichText::new("No lessons yet. Add one below.")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    ui.add_space(6.0);
                }
                for (i, lesson) in state.draft.lessons.iter().enumerate() {
                    let selected = state.selected_lesson == Some(i);
                    if widgets::selectable_row(
                        ui,
                        &theme,
                        selected,
                        &format!("{}. {} [{}]", i + 1, lesson.title, lesson.kind.label()),
                    )
                    .clicked()
                    {
                        state.selected_lesson = Some(i);
                        state.selected_move = None;
                        state.preview = None;
                        state.note_cursor = 0;
                    }
                }
                ui.add_space(8.0);
                widgets::section_label(ui, &theme, "Add lesson");
                ui.add_space(4.0);
                for kind in LessonKind::ALL {
                    if widgets::button(ui, &theme, kind.label(), ButtonKind::Ghost).clicked() {
                        add_kind = Some(kind);
                    }
                }
            });
        });
        ui.add_space(widgets::GAP);
        // ---- Main column: metadata and lesson editor ---------------------
        ui.vertical(|ui| {
            ui.set_width(main_w);
            widgets::card(ui, &theme, 18.0, |ui| {
                widgets::section_label(ui, &theme, "Course details");
                ui.add_space(6.0);
                let mut changed = false;
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Title")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.title,
                            "Course title",
                            false,
                            (main_w - 70.0) * 0.42,
                        )
                        .changed();
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Course id")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.id,
                            "letters, digits, dash, dot",
                            false,
                            (main_w - 70.0) * 0.24,
                        )
                        .changed();
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Author")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.author,
                            "Author",
                            false,
                            (main_w - 70.0) * 0.28,
                        )
                        .changed();
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Version")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.version,
                            "1.0",
                            false,
                            (main_w - 70.0) * 0.18,
                        )
                        .changed();
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Language")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.language,
                            "en",
                            false,
                            (main_w - 70.0) * 0.16,
                        )
                        .changed();
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Licence")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.licence,
                            "CC-BY-4.0",
                            false,
                            (main_w - 70.0) * 0.24,
                        )
                        .changed();
                    });
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("Created")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        changed |= widgets::text_field_sized(
                            ui,
                            &theme,
                            &mut state.draft.created,
                            "YYYY-MM-DD",
                            false,
                            (main_w - 70.0) * 0.24,
                        )
                        .changed();
                    });
                });
                ui.add_space(6.0);
                let mut desc = state.draft.description.clone();
                let resp = widgets::text_area(
                    ui,
                    &theme,
                    &mut desc,
                    2,
                    FontId::proportional(12.0),
                    main_w - 40.0,
                );
                if resp.changed() {
                    state.draft.description = desc;
                    changed = true;
                }
                if changed {
                    state.dirty = true;
                }
            });
            ui.add_space(widgets::GAP);

            let idx_opt = state.selected_lesson.or(if state.draft.lessons.is_empty() {
                None
            } else {
                Some(0)
            });
            if idx_opt.is_none() {
                widgets::card(ui, &theme, 18.0, |ui| {
                    ui.label(
                        RichText::new("Add a lesson to start recording.")
                            .font(FontId::proportional(13.0))
                            .color(theme.text_dim.c()),
                    );
                });
            }
            if let Some(idx) = idx_opt {
                if state.selected_lesson.is_none() {
                    state.selected_lesson = Some(idx);
                }
                let mut lesson = state.draft.lessons[idx].clone();
                let mut lesson_changed = false;

                widgets::card(ui, &theme, 18.0, |ui| {
                    ui.horizontal(|ui| {
                        widgets::section_label(ui, &theme, "Lesson");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::button(ui, &theme, "Delete lesson", ButtonKind::Danger)
                                .clicked()
                            {
                                delete_lesson = Some(idx);
                            }
                            if widgets::button(ui, &theme, "Down", ButtonKind::Ghost).clicked() {
                                reorder = Some((idx, 1));
                            }
                            if widgets::button(ui, &theme, "Up", ButtonKind::Ghost).clicked() {
                                reorder = Some((idx, -1));
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Lesson title")
                                    .font(FontId::proportional(11.0))
                                    .color(theme.text_dim.c()),
                            );
                            lesson_changed |= widgets::text_field_sized(
                                ui,
                                &theme,
                                &mut lesson.title,
                                "Title",
                                false,
                                (main_w - 70.0) * 0.5,
                            )
                            .changed();
                        });
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("Lesson id")
                                    .font(FontId::proportional(11.0))
                                    .color(theme.text_dim.c()),
                            );
                            lesson_changed |= widgets::text_field_sized(
                                ui,
                                &theme,
                                &mut lesson.key,
                                "stable id",
                                false,
                                (main_w - 70.0) * 0.42,
                            )
                            .changed();
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Type")
                                .font(FontId::proportional(11.0))
                                .color(theme.text_dim.c()),
                        );
                        let mut kind_idx = LessonKind::ALL
                            .iter()
                            .position(|k| *k == lesson.kind)
                            .unwrap_or(0);
                        if widgets::segmented(
                            ui,
                            &theme,
                            egui::Id::unique("creator-kind"),
                            &["Read", "Watch", "Find", "Play", "Plan", "Quiz"],
                            &mut kind_idx,
                        ) {
                            lesson.kind = LessonKind::ALL[kind_idx];
                            lesson_changed = true;
                        }
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Start FEN (optional)")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    let mut fen = lesson.fen.clone().unwrap_or_default();
                    if widgets::text_field_sized(
                        ui,
                        &theme,
                        &mut fen,
                        "leave empty for the standard start",
                        false,
                        main_w - 40.0,
                    )
                    .changed()
                    {
                        lesson.fen = if fen.trim().is_empty() {
                            None
                        } else {
                            Some(fen.trim().to_string())
                        };
                        lesson_changed = true;
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Intro text")
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                    let mut intro = lesson.intro.clone();
                    if widgets::text_area(
                        ui,
                        &theme,
                        &mut intro,
                        2,
                        FontId::proportional(12.0),
                        main_w - 40.0,
                    )
                    .changed()
                    {
                        lesson.intro = intro;
                        lesson_changed = true;
                    }
                });
                ui.add_space(widgets::GAP);

                if matches!(
                    lesson.kind,
                    LessonKind::Read
                        | LessonKind::WatchLine
                        | LessonKind::FindMove
                        | LessonKind::PlayItOut
                        | LessonKind::FindPlan
                ) {
                    let avail = ui.available_width();
                    let board_w = (avail * 0.44).clamp(300.0, 480.0);
                    let right_w = (avail - board_w - widgets::GAP - 24.0).max(240.0);
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(board_w);
                            widgets::card(ui, &theme, 12.0, |ui| {
                                let game = selected_game(&lesson);
                                let overlay = move_overlay(
                                    &lesson,
                                    state
                                        .selected_move
                                        .or_else(|| lesson.moves.len().checked_sub(1)),
                                );
                                let window = ui.ctx().content_rect();
                                let side = crate::theme::fit_board_side(
                                    window.width(),
                                    window.height(),
                                    board_w - 24.0,
                                    f32::MAX,
                                );
                                let (_, action) = board::show(
                                    ui,
                                    &board_theme,
                                    &mut state.pieces,
                                    &game,
                                    false,
                                    side,
                                    &mut state.board,
                                    &overlay,
                                    Mode::Play {
                                        player: game.turn(),
                                    },
                                );
                                if let Some(a) = action {
                                    board_action = Some(a);
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if widgets::button(
                                        ui,
                                        &theme,
                                        "Remove last move",
                                        ButtonKind::Ghost,
                                    )
                                    .clicked()
                                    {
                                        lesson.moves.pop();
                                        let len = lesson.moves.len();
                                        state.selected_move = len.checked_sub(1);
                                        lesson_changed = true;
                                    }
                                    if widgets::button(
                                        ui,
                                        &theme,
                                        "Preview lesson",
                                        ButtonKind::Secondary,
                                    )
                                    .clicked()
                                    {
                                        start_preview = true;
                                    }
                                });
                                if !lesson.moves.is_empty() {
                                    ui.add_space(6.0);
                                    widgets::section_label(ui, &theme, "Line");
                                    for (i, mv) in lesson.moves.iter().enumerate() {
                                        let label = if mv.san.trim().is_empty() {
                                            format!("{}. (empty)", i + 1)
                                        } else {
                                            format!("{}. {}", i + 1, mv.san)
                                        };
                                        if widgets::selectable_row(
                                            ui,
                                            &theme,
                                            state.selected_move == Some(i),
                                            &label,
                                        )
                                        .clicked()
                                        {
                                            state.selected_move = Some(i);
                                            state.answer_input.clear();
                                        }
                                    }
                                }
                            });
                        });
                        ui.add_space(widgets::GAP);
                        ui.vertical(|ui| {
                            ui.set_width(right_w);
                            widgets::card(ui, &theme, 16.0, |ui| {
                                widgets::section_label(ui, &theme, "Annotations");
                                ui.add_space(6.0);
                                let target = state
                                    .selected_move
                                    .or_else(|| lesson.moves.len().checked_sub(1));
                                if let Some(mi) = target
                                    && let Some(mv) = lesson.moves.get_mut(mi)
                                {
                                    ui.label(
                                        RichText::new(format!(
                                            "Editing move {} ({})",
                                            mi + 1,
                                            mv.san
                                        ))
                                        .font(FontId::proportional(11.0))
                                        .color(theme.text_dim.c()),
                                    );
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new("Comment")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut comment = mv.comment.clone();
                                    if widgets::text_area(
                                        ui,
                                        &theme,
                                        &mut comment,
                                        3,
                                        FontId::proportional(12.0),
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        mv.comment = comment;
                                        lesson_changed = true;
                                    }
                                    ui.add_space(8.0);
                                    let mut colour_idx = match state.arrow_colour {
                                        'R' => 1,
                                        'Y' => 2,
                                        'B' => 3,
                                        _ => 0,
                                    };
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new("Colour")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                        if widgets::segmented(
                                            ui,
                                            &theme,
                                            egui::Id::unique("creator-colour"),
                                            &["G", "R", "Y", "B"],
                                            &mut colour_idx,
                                        ) {
                                            state.arrow_colour = ['G', 'R', 'Y', 'B'][colour_idx];
                                            state.highlight_colour = state.arrow_colour;
                                        }
                                    });
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut state.arrow_from,
                                            "from e2",
                                            false,
                                            (right_w - 70.0) * 0.3,
                                        );
                                        widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut state.arrow_to,
                                            "to e4",
                                            false,
                                            (right_w - 70.0) * 0.3,
                                        );
                                        if widgets::button(
                                            ui,
                                            &theme,
                                            "Add arrow",
                                            ButtonKind::Secondary,
                                        )
                                        .clicked()
                                        {
                                            add_arrow = true;
                                        }
                                    });
                                    let mut remove_arrow: Option<usize> = None;
                                    for (ai, arrow) in mv.arrows.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Arrow {} {} -> {}",
                                                    arrow.colour,
                                                    sq_name(arrow.from),
                                                    sq_name(arrow.to)
                                                ))
                                                .font(FontId::proportional(11.5))
                                                .color(theme.text.c()),
                                            );
                                            if widgets::text_button(
                                                ui,
                                                &theme,
                                                "remove",
                                                FontId::proportional(11.0),
                                                theme.text_dim.c(),
                                                false,
                                            )
                                            .clicked()
                                            {
                                                remove_arrow = Some(ai);
                                            }
                                        });
                                    }
                                    if let Some(ai) = remove_arrow {
                                        mv.arrows.remove(ai);
                                        lesson_changed = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let mut sq = state.highlight_square.clone();
                                        if widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut sq,
                                            "square e4",
                                            false,
                                            (right_w - 70.0) * 0.4,
                                        )
                                        .changed()
                                        {
                                            state.highlight_square = sq;
                                        }
                                        if widgets::button(
                                            ui,
                                            &theme,
                                            "Add highlight",
                                            ButtonKind::Secondary,
                                        )
                                        .clicked()
                                        {
                                            add_highlight = true;
                                        }
                                    });
                                    let mut remove_highlight: Option<usize> = None;
                                    for (hi, h) in mv.highlights.iter().enumerate() {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Highlight {} {}",
                                                    h.colour,
                                                    sq_name(h.square)
                                                ))
                                                .font(FontId::proportional(11.5))
                                                .color(theme.text.c()),
                                            );
                                            if widgets::text_button(
                                                ui,
                                                &theme,
                                                "remove",
                                                FontId::proportional(11.0),
                                                theme.text_dim.c(),
                                                false,
                                            )
                                            .clicked()
                                            {
                                                remove_highlight = Some(hi);
                                            }
                                        });
                                    }
                                    if let Some(hi) = remove_highlight {
                                        mv.highlights.remove(hi);
                                        lesson_changed = true;
                                    }
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        if widgets::button(
                                            ui,
                                            &theme,
                                            "Generate engine notes",
                                            ButtonKind::Secondary,
                                        )
                                        .clicked()
                                        {
                                            start_notes = true;
                                            state.note_cursor = 0;
                                        }
                                        if widgets::button(
                                            ui,
                                            &theme,
                                            "Send line to trainer",
                                            ButtonKind::Ghost,
                                        )
                                        .clicked()
                                        {
                                            do_trainer = true;
                                        }
                                    });
                                    if state.note_work.is_some() {
                                        ui.label(
                                            RichText::new("Generating notes…")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        RichText::new("Record a move on the board to annotate it.")
                                            .font(FontId::proportional(12.0))
                                            .color(theme.text_dim.c()),
                                    );
                                }
                            });

                            if lesson.kind == LessonKind::FindMove {
                                ui.add_space(widgets::GAP);
                                widgets::card(ui, &theme, 16.0, |ui| {
                                    widgets::section_label(ui, &theme, "Find the move");
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(
                                            "Accepted answers, one per line (SAN or UCI).",
                                        )
                                        .font(FontId::proportional(11.0))
                                        .color(theme.text_dim.c()),
                                    );
                                    let mut answers = lesson.answers.join("\n");
                                    if widgets::text_area(
                                        ui,
                                        &theme,
                                        &mut answers,
                                        3,
                                        FontId::proportional(12.0),
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.answers = answers
                                            .lines()
                                            .map(|l| l.trim().to_string())
                                            .filter(|l| !l.is_empty())
                                            .collect();
                                        lesson_changed = true;
                                    }
                                    ui.add_space(4.0);
                                    ui.horizontal(|ui| {
                                        let mut input = state.answer_input.clone();
                                        if widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut input,
                                            "add answer, e.g. Nf3",
                                            false,
                                            (right_w - 70.0) * 0.55,
                                        )
                                        .changed()
                                        {
                                            state.answer_input = input;
                                        }
                                        if widgets::button(
                                            ui,
                                            &theme,
                                            "Add answer",
                                            ButtonKind::Secondary,
                                        )
                                        .clicked()
                                            && !state.answer_input.trim().is_empty()
                                        {
                                            lesson
                                                .answers
                                                .push(state.answer_input.trim().to_string());
                                            state.answer_input.clear();
                                            lesson_changed = true;
                                        }
                                    });
                                    if !lesson.moves.is_empty()
                                        && widgets::text_button(
                                            ui,
                                            &theme,
                                            "Use first recorded move as answer",
                                            FontId::proportional(11.0),
                                            theme.accent.c(),
                                            false,
                                        )
                                        .clicked()
                                    {
                                        add_answer_from_move = true;
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Hint")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut hint = lesson.hint.clone().unwrap_or_default();
                                    if widgets::text_field_sized(
                                        ui,
                                        &theme,
                                        &mut hint,
                                        "hint",
                                        false,
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.hint = Some(hint);
                                        lesson_changed = true;
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Explanation")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut expl = lesson.explanation.clone().unwrap_or_default();
                                    if widgets::text_area(
                                        ui,
                                        &theme,
                                        &mut expl,
                                        3,
                                        FontId::proportional(12.0),
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.explanation = Some(expl);
                                        lesson_changed = true;
                                    }
                                });
                            }
                            if lesson.kind == LessonKind::PlayItOut {
                                ui.add_space(widgets::GAP);
                                widgets::card(ui, &theme, 16.0, |ui| {
                                    widgets::section_label(ui, &theme, "Play it out");
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Stated goal")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut goal = lesson.goal.clone().unwrap_or_default();
                                    if widgets::text_field_sized(
                                        ui,
                                        &theme,
                                        &mut goal,
                                        "win or draw",
                                        false,
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.goal = Some(goal);
                                        lesson_changed = true;
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Learner colour")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut colour_idx = if lesson
                                        .player_colour
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case("black"))
                                    {
                                        1
                                    } else {
                                        0
                                    };
                                    if widgets::segmented(
                                        ui,
                                        &theme,
                                        egui::Id::unique("creator-player-colour"),
                                        &["White", "Black"],
                                        &mut colour_idx,
                                    ) {
                                        lesson.player_colour = Some(if colour_idx == 1 {
                                            "black".into()
                                        } else {
                                            "white".into()
                                        });
                                        lesson_changed = true;
                                    }
                                });
                            }
                            if lesson.kind == LessonKind::FindPlan {
                                if lesson.quiz.is_empty() {
                                    lesson.quiz.push(QuizItem {
                                        id: "p1".into(),
                                        prompt: "Which plan fits this position?".into(),
                                        choices: vec!["Plan one".into(), "Plan two".into()],
                                        answers: vec![0],
                                        explanation: String::new(),
                                    });
                                    lesson_changed = true;
                                }
                                ui.add_space(widgets::GAP);
                                widgets::card(ui, &theme, 16.0, |ui| {
                                    widgets::section_label(ui, &theme, "Find the plan");
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Record the model continuation on the board. The board jumps to the end of this line after the learner picks a plan and the engine scores that position.")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    if let Some(item) = lesson.quiz.first_mut() {
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new("Prompt")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                        let mut prompt = item.prompt.clone();
                                        if widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut prompt,
                                            "question",
                                            false,
                                            right_w - 40.0,
                                        )
                                        .changed()
                                        {
                                            item.prompt = prompt;
                                            lesson_changed = true;
                                        }
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new("Plan options, one per line")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                        let mut choices = item.choices.join("\n");
                                        if widgets::text_area(
                                            ui,
                                            &theme,
                                            &mut choices,
                                            3,
                                            FontId::proportional(12.0),
                                            right_w - 40.0,
                                        )
                                        .changed()
                                        {
                                            item.choices =
                                                choices.lines().map(|l| l.to_string()).collect();
                                            lesson_changed = true;
                                        }
                                        let mut answers_buf = item
                                            .answers
                                            .iter()
                                            .map(|a| (a + 1).to_string())
                                            .collect::<Vec<_>>()
                                            .join(", ");
                                        ui.label(
                                            RichText::new("Accepted plans (1-based, comma separated)")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                        if widgets::text_field_sized(
                                            ui,
                                            &theme,
                                            &mut answers_buf,
                                            "1",
                                            false,
                                            120.0,
                                        )
                                        .changed()
                                        {
                                            item.answers = answers_buf
                                                .split(',')
                                                .filter_map(|p| p.trim().parse::<usize>().ok())
                                                .filter(|n| *n >= 1)
                                                .map(|n| n - 1)
                                                .collect();
                                            lesson_changed = true;
                                        }
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new("Explanation")
                                                .font(FontId::proportional(11.0))
                                                .color(theme.text_dim.c()),
                                        );
                                        let mut expl = item.explanation.clone();
                                        if widgets::text_area(
                                            ui,
                                            &theme,
                                            &mut expl,
                                            3,
                                            FontId::proportional(12.0),
                                            right_w - 40.0,
                                        )
                                        .changed()
                                        {
                                            item.explanation = expl;
                                            lesson_changed = true;
                                        }
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Hint")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut hint = lesson.hint.clone().unwrap_or_default();
                                    if widgets::text_field_sized(
                                        ui,
                                        &theme,
                                        &mut hint,
                                        "hint",
                                        false,
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.hint = Some(hint);
                                        lesson_changed = true;
                                    }
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("Related puzzle theme and opening (optional)")
                                            .font(FontId::proportional(11.0))
                                            .color(theme.text_dim.c()),
                                    );
                                    let mut theme_slug =
                                        lesson.puzzle_theme.clone().unwrap_or_default();
                                    if widgets::text_field_sized(
                                        ui,
                                        &theme,
                                        &mut theme_slug,
                                        "puzzle theme, e.g. pin",
                                        false,
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.puzzle_theme = (!theme_slug.trim().is_empty())
                                            .then(|| theme_slug.trim().to_string());
                                        lesson_changed = true;
                                    }
                                    let mut opening = lesson.opening.clone().unwrap_or_default();
                                    if widgets::text_field_sized(
                                        ui,
                                        &theme,
                                        &mut opening,
                                        "opening name",
                                        false,
                                        right_w - 40.0,
                                    )
                                    .changed()
                                    {
                                        lesson.opening = (!opening.trim().is_empty())
                                            .then(|| opening.trim().to_string());
                                        lesson_changed = true;
                                    }
                                });
                            }
                            if let Some(preview) = state.preview.as_ref() {
                                let _ = preview;
                            }
                        });
                    });
                } else if lesson.kind == LessonKind::Quiz {
                    widgets::card(ui, &theme, 18.0, |ui| {
                        widgets::section_label(ui, &theme, "Quiz questions");
                        ui.add_space(6.0);
                        let mut remove_q = None;
                        for (qi, item) in lesson.quiz.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("Question {}", qi + 1))
                                        .font(FontId::proportional(11.0))
                                        .color(theme.text_dim.c()),
                                );
                                if widgets::text_button(
                                    ui,
                                    &theme,
                                    "remove",
                                    FontId::proportional(11.0),
                                    theme.text_dim.c(),
                                    false,
                                )
                                .clicked()
                                {
                                    remove_q = Some(qi);
                                }
                            });
                            let mut prompt = item.prompt.clone();
                            if widgets::text_field_sized(
                                ui,
                                &theme,
                                &mut prompt,
                                "question",
                                false,
                                main_w - 60.0,
                            )
                            .changed()
                            {
                                item.prompt = prompt;
                                lesson_changed = true;
                            }
                            let mut choices = item.choices.join("\n");
                            if widgets::text_area(
                                ui,
                                &theme,
                                &mut choices,
                                3,
                                FontId::proportional(12.0),
                                main_w - 60.0,
                            )
                            .changed()
                            {
                                item.choices = choices.lines().map(|l| l.to_string()).collect();
                                lesson_changed = true;
                            }
                            let answers_text = item
                                .answers
                                .iter()
                                .map(|a| (a + 1).to_string())
                                .collect::<Vec<_>>()
                                .join(", ");
                            let mut answers_buf = answers_text;
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Accepted answers (1-based, comma separated)")
                                        .font(FontId::proportional(11.0))
                                        .color(theme.text_dim.c()),
                                );
                                if widgets::text_field_sized(
                                    ui,
                                    &theme,
                                    &mut answers_buf,
                                    "1",
                                    false,
                                    120.0,
                                )
                                .changed()
                                {
                                    item.answers = answers_buf
                                        .split(',')
                                        .filter_map(|p| p.trim().parse::<usize>().ok())
                                        .filter(|n| *n >= 1)
                                        .map(|n| n - 1)
                                        .collect();
                                    lesson_changed = true;
                                }
                            });
                            let mut expl = item.explanation.clone();
                            if widgets::text_field_sized(
                                ui,
                                &theme,
                                &mut expl,
                                "explanation",
                                false,
                                main_w - 60.0,
                            )
                            .changed()
                            {
                                item.explanation = expl;
                                lesson_changed = true;
                            }
                            ui.add_space(8.0);
                        }
                        if let Some(q) = remove_q {
                            lesson.quiz.remove(q);
                            lesson_changed = true;
                        }
                        if widgets::button(ui, &theme, "Add question", ButtonKind::Secondary)
                            .clicked()
                        {
                            let n = lesson.quiz.len() + 1;
                            lesson.quiz.push(QuizItem {
                                id: format!("q{n}"),
                                prompt: "Question".into(),
                                choices: vec!["Choice one".into(), "Choice two".into()],
                                answers: vec![0],
                                explanation: String::new(),
                            });
                            lesson_changed = true;
                        }
                    });
                }

                if start_preview {
                    state.preview = Some(Session::open(lesson.clone(), 0, false));
                }
                if let Some(preview) = state.preview.as_mut() {
                    ui.add_space(widgets::GAP);
                    widgets::card(ui, &theme, 16.0, |ui| {
                        widgets::section_label(ui, &theme, "Learner preview");
                        ui.add_space(8.0);
                        ui.horizontal_top(|ui| {
                            let game = preview.display_game();
                            let overlay =
                                move_overlay(&preview.lesson, preview.step.checked_sub(1));
                            let window = ui.ctx().content_rect();
                            let side = crate::theme::fit_board_side(
                                window.width(),
                                window.height(),
                                280.0,
                                f32::MAX,
                            );
                            let (_, _) = board::show(
                                ui,
                                &board_theme,
                                &mut state.pieces,
                                &game,
                                false,
                                side,
                                &mut state.preview_board,
                                &overlay,
                                Mode::Locked,
                            );
                            ui.vertical(|ui| {
                                match preview.kind() {
                                    LessonKind::FindPlan => {
                                        if let Some(item) = preview.lesson.quiz.first().cloned() {
                                            ui.label(
                                                RichText::new(item.prompt)
                                                    .font(fonts::heading(14.0))
                                                    .color(theme.text.c()),
                                            );
                                            for (i, choice) in item.choices.iter().enumerate() {
                                                if widgets::selectable_row(
                                                    ui,
                                                    &theme,
                                                    preview.plan_selected == Some(i),
                                                    choice,
                                                )
                                                .clicked()
                                                {
                                                    preview_action =
                                                        Some(PreviewAction::PlanSelect(i));
                                                }
                                            }
                                            if let Some(correct) = preview.plan_correct {
                                                ui.label(
                                                    RichText::new(if correct {
                                                        "Matches the model plan"
                                                    } else {
                                                        "Another plan fits better"
                                                    })
                                                    .color(if correct {
                                                        theme.good.c()
                                                    } else {
                                                        theme.bad.c()
                                                    }),
                                                );
                                            }
                                        }
                                        if let Some(san) = preview.current_move_san() {
                                            ui.label(
                                                RichText::new(san)
                                                    .font(fonts::heading(14.0))
                                                    .color(theme.accent.c()),
                                            );
                                        }
                                    }
                                    LessonKind::Quiz => {
                                        if let Some(item) = preview.current_quiz().cloned() {
                                            ui.label(
                                                RichText::new(item.prompt)
                                                    .font(fonts::heading(14.0))
                                                    .color(theme.text.c()),
                                            );
                                            for (i, choice) in item.choices.iter().enumerate() {
                                                if widgets::selectable_row(
                                                    ui,
                                                    &theme,
                                                    preview.quiz_selected == Some(i),
                                                    choice,
                                                )
                                                .clicked()
                                                {
                                                    preview_action =
                                                        Some(PreviewAction::QuizSelect(i));
                                                }
                                            }
                                            if preview.quiz_checked {
                                                ui.label(
                                                    RichText::new(
                                                        if preview.quiz_last_correct == Some(true) {
                                                            "Correct"
                                                        } else {
                                                            "Not quite"
                                                        },
                                                    )
                                                    .color(
                                                        if preview.quiz_last_correct == Some(true) {
                                                            theme.good.c()
                                                        } else {
                                                            theme.bad.c()
                                                        },
                                                    ),
                                                );
                                            }
                                        } else {
                                            ui.label("Quiz complete.");
                                        }
                                    }
                                    _ => {
                                        if let Some(san) = preview.current_move_san() {
                                            ui.label(
                                                RichText::new(san)
                                                    .font(fonts::heading(16.0))
                                                    .color(theme.accent.c()),
                                            );
                                        } else {
                                            ui.label(
                                                RichText::new(&preview.lesson.intro)
                                                    .font(FontId::proportional(12.0))
                                                    .color(theme.text_dim.c()),
                                            );
                                        }
                                        if let Some(comment) = preview.current_comment() {
                                            ui.label(
                                                RichText::new(comment)
                                                    .font(FontId::proportional(12.0))
                                                    .color(theme.text.c()),
                                            );
                                        }
                                    }
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if widgets::button(ui, &theme, "Back", ButtonKind::Secondary)
                                        .clicked()
                                    {
                                        preview_action = Some(PreviewAction::Back);
                                    }
                                    if widgets::button(ui, &theme, "Next", ButtonKind::Secondary)
                                        .clicked()
                                    {
                                        preview_action = Some(PreviewAction::Next);
                                    }
                                    if widgets::button(ui, &theme, "Close", ButtonKind::Ghost)
                                        .clicked()
                                    {
                                        preview_action = Some(PreviewAction::Close);
                                    }
                                });
                            });
                        });
                    });
                }

                if lesson_changed {
                    // Apply annotation/answer edits that targeted the lesson.
                    if add_arrow
                        && let (Ok(from), Ok(to)) = (
                            Square::from_ascii(state.arrow_from.trim().as_bytes()),
                            Square::from_ascii(state.arrow_to.trim().as_bytes()),
                        )
                        && let Some(mi) = state
                            .selected_move
                            .or_else(|| lesson.moves.len().checked_sub(1))
                        && let Some(mv) = lesson.moves.get_mut(mi)
                    {
                        mv.arrows.push(Arrow {
                            colour: state.arrow_colour,
                            from,
                            to,
                        });
                        state.arrow_from.clear();
                        state.arrow_to.clear();
                    }
                    if add_highlight
                        && let Ok(sq) = Square::from_ascii(state.highlight_square.trim().as_bytes())
                        && let Some(mi) = state
                            .selected_move
                            .or_else(|| lesson.moves.len().checked_sub(1))
                        && let Some(mv) = lesson.moves.get_mut(mi)
                    {
                        mv.highlights.push(Highlight {
                            colour: state.highlight_colour,
                            square: sq,
                        });
                        state.highlight_square.clear();
                    }
                    if add_answer_from_move
                        && let Some(mv) = lesson.moves.first()
                        && !mv.san.trim().is_empty()
                    {
                        lesson.answers.push(mv.san.clone());
                    }
                    state.dirty = true;
                }
                if add_arrow || add_highlight || add_answer_from_move {
                    state.dirty = true;
                }
                if let Some(action) = board_action {
                    let before = lesson.moves.len();
                    record_move(&mut lesson, action);
                    if lesson.moves.len() > before {
                        state.selected_move = Some(lesson.moves.len() - 1);
                        state.dirty = true;
                    }
                }
                if let Some(action) = preview_action.take() {
                    apply_preview_action(&mut state, action);
                }
                if (lesson_changed
                    || board_action.is_some()
                    || add_arrow
                    || add_highlight
                    || add_answer_from_move)
                    && let Some(slot) = state.draft.lessons.get_mut(idx)
                {
                    *slot = lesson;
                }
            }
        });
    });

    // Apply structural and header actions outside the layout borrows.
    let actions = Actions {
        load_slug,
        refresh,
        add_kind,
        delete_lesson,
        reorder,
        start_notes,
        do_validate,
        do_export,
        do_trainer,
        navigate,
    };
    apply_creator_actions(app, &mut state, actions, ui);
    if let Some(route) = navigate {
        save_draft(app, &state.draft);
        app.engine.stop(crate::engine::EngineRole::Coach);
        app.creator_events.clear();
        app.creator = None;
        app.navigate(route, ui.ctx());
    } else {
        app.creator = Some(state);
    }
}

#[derive(Clone, Copy)]
enum PreviewAction {
    Back,
    Next,
    QuizSelect(usize),
    PlanSelect(usize),
    Close,
}

fn apply_preview_action(state: &mut CreatorUi, action: PreviewAction) {
    match action {
        PreviewAction::Back => {
            if let Some(p) = state.preview.as_mut() {
                p.step_by(-1);
            }
        }
        PreviewAction::Next => {
            if let Some(p) = state.preview.as_mut() {
                let _ = p.advance();
            }
        }
        PreviewAction::QuizSelect(i) => {
            if let Some(p) = state.preview.as_mut() {
                p.quiz_select(i);
            }
        }
        PreviewAction::PlanSelect(i) => {
            if let Some(p) = state.preview.as_mut() {
                p.select_plan(i);
            }
        }
        PreviewAction::Close => state.preview = None,
    }
}

/// Keyboard actions for the Course Creator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreatorKey {
    New,
    Validate,
    Export,
    PreviewNext,
    PreviewBack,
    PreviewClose,
}

pub fn handle_shortcut(app: &mut App, key: CreatorKey) {
    let Some(mut state) = app.creator.take() else {
        return;
    };
    match key {
        CreatorKey::New => {
            state.draft = DraftFile::fresh();
            state.selected_lesson = None;
            state.selected_move = None;
            state.preview = None;
            state.validation.clear();
            state.note_cursor = 0;
            state.dirty = true;
            state.status = Some("New course started.".into());
        }
        CreatorKey::Validate => {
            state.validation = state.draft.to_course().validate();
            state.status = Some(if state.validation.is_empty() {
                "Course is valid.".into()
            } else {
                format!("{} issue(s) to fix.", state.validation.len())
            });
        }
        CreatorKey::Export => export_draft(app, &mut state),
        CreatorKey::PreviewNext => {
            if state.preview.is_some() {
                apply_preview_action(&mut state, PreviewAction::Next);
            } else if let Some(idx) = state.selected_lesson
                && let Some(lesson) = state.draft.lessons.get(idx).cloned()
            {
                state.preview = Some(Session::open(lesson, 0, false));
            }
        }
        CreatorKey::PreviewBack => apply_preview_action(&mut state, PreviewAction::Back),
        CreatorKey::PreviewClose => apply_preview_action(&mut state, PreviewAction::Close),
    }
    app.creator = Some(state);
}

fn export_draft(app: &mut App, state: &mut CreatorUi) {
    let course = state.draft.to_course();
    let errors = course.validate();
    if !errors.is_empty() {
        state.validation = errors;
        state.status = Some("Fix validation issues before exporting.".into());
        return;
    }
    let default_name = format!(
        "{}.course",
        if course.id.is_empty() {
            "course"
        } else {
            &course.id
        }
    );
    if let Some(path) = rfd::FileDialog::new()
        .add_filter("Chesstle course", &["course"])
        .set_file_name(&default_name)
        .save_file()
    {
        state.export_job = Some(app.io_job(move || {
            let bytes = course.export()?;
            std::fs::write(&path, &bytes).map_err(|e| format!("Could not write the file: {e}"))?;
            Ok((path, bytes.len()))
        }));
    }
}

#[derive(Default)]
struct Actions {
    load_slug: Option<String>,
    refresh: bool,
    add_kind: Option<LessonKind>,
    delete_lesson: Option<usize>,
    reorder: Option<(usize, i32)>,
    start_notes: bool,
    do_validate: bool,
    do_export: bool,
    do_trainer: bool,
    navigate: Option<Route>,
}

fn apply_creator_actions(
    app: &mut App,
    state: &mut CreatorUi,
    actions: Actions,
    ui: &mut egui::Ui,
) {
    if actions.refresh {
        refresh_drafts(app, state);
    }
    if let Some(slug) = actions.load_slug {
        let profile = app.active_profile;
        state.load_draft_job = Some(app.db_job(move |db| {
            let rows = db.list_course_drafts(profile).map_err(|e| e.to_string())?;
            let row = rows.into_iter().find(|r| r.slug == slug);
            match row {
                Some(row) => serde_json::from_str::<DraftFile>(&row.payload_json)
                    .map(Some)
                    .map_err(|e| format!("Draft is not valid: {e}")),
                None => Ok(None),
            }
        }));
    }
    if let Some(kind) = actions.add_kind {
        state.draft.lessons.push(new_lesson(kind));
        state.selected_lesson = Some(state.draft.lessons.len() - 1);
        state.selected_move = None;
        state.preview = None;
        state.note_cursor = 0;
        state.dirty = true;
    }
    if let Some(idx) = actions.delete_lesson
        && idx < state.draft.lessons.len()
    {
        state.draft.lessons.remove(idx);
        state.selected_lesson = if state.draft.lessons.is_empty() {
            None
        } else {
            Some(idx.min(state.draft.lessons.len() - 1))
        };
        state.selected_move = None;
        state.preview = None;
        state.dirty = true;
    }
    if let Some((idx, delta)) = actions.reorder {
        let target = idx as i32 + delta;
        if target >= 0 && (target as usize) < state.draft.lessons.len() {
            state.draft.lessons.swap(idx, target as usize);
            state.selected_lesson = Some(target as usize);
            state.dirty = true;
        }
    }
    if actions.start_notes {
        start_note_work(app, state);
    }
    if actions.do_validate {
        state.validation = state.draft.to_course().validate();
        if state.validation.is_empty() {
            state.status = Some("Course is valid.".into());
        } else {
            state.status = Some(format!("{} issue(s) to fix.", state.validation.len()));
        }
    }
    if actions.do_export {
        export_draft(app, state);
    }
    if actions.do_trainer
        && let Some(idx) = state.selected_lesson
        && let Some(lesson) = state.draft.lessons.get(idx).cloned()
    {
        if let Ok(game) = lesson.replay()
            && !game.uci_history().is_empty()
        {
            let profile = app.active_profile;
            let title = state.draft.title.clone();
            let rep_name = format!("{title} lines");
            let name = lesson.title.clone();
            let moves = game.uci_history();
            state.status = Some("Adding lesson line to the line trainer…".into());
            let mut job = app.db_job(move |db| {
                let reps = db.repertoires(profile).map_err(|e| e.to_string())?;
                let rep_id = match reps.into_iter().find(|r| r.name == rep_name) {
                    Some(rep) => rep.id,
                    None => db
                        .create_repertoire(profile, &rep_name, "white")
                        .map_err(|e| e.to_string())?,
                };
                let existing = db
                    .repertoire_lines_for(profile, rep_id)
                    .map_err(|e| e.to_string())?;
                let mut inputs: Vec<RepertoireLineInput> = existing
                    .iter()
                    .map(|l| RepertoireLineInput {
                        moves: l.moves.clone(),
                        eco: l.eco.clone(),
                        name: l.name.clone(),
                    })
                    .collect();
                if !inputs.iter().any(|l| l.moves == moves) {
                    inputs.push(RepertoireLineInput {
                        moves: moves.clone(),
                        eco: None,
                        name,
                    });
                }
                db.replace_repertoire_lines(profile, rep_id, &inputs)
                    .map_err(|e| e.to_string())
            });
            if let Some(result) = job.poll() {
                state.status = Some(match result {
                    Ok(_) => "Line added to the line trainer.".into(),
                    Err(e) => format!("Could not add the line: {e}"),
                });
            }
        } else {
            state.status = Some("Record a legal line first.".into());
        }
    }
    if let Some(route) = actions.navigate {
        save_draft(app, &state.draft);
        app.engine.stop(crate::engine::EngineRole::Coach);
        app.creator_events.clear();
        app.creator = None;
        app.navigate(route, ui.ctx());
    }
    let _ = ui;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Db;
    use crate::learn::course::Course;
    use crate::learn::player::{Attempt, Session};

    #[test]
    fn three_lesson_course_export_delete_reimport_and_play() {
        let mut draft = DraftFile::fresh();
        draft.id = "three-lesson-test".into();
        draft.title = "Three lessons".into();
        draft.author = "Tester".into();

        let mut read = new_lesson(LessonKind::Read);
        read.key = "read-1".into();
        read.title = "Read me".into();
        read.moves.push(LessonMove {
            san: "e4".into(),
            comment: "Take the centre.".into(),
            ..LessonMove::default()
        });

        let mut find = new_lesson(LessonKind::FindMove);
        find.key = "find-1".into();
        find.title = "Find e4".into();
        find.answers = vec!["e2e4".into(), "e4".into()];
        find.hint = Some("Centre pawn.".into());
        find.explanation = Some("e4 takes the centre.".into());

        let mut quiz = new_lesson(LessonKind::Quiz);
        quiz.key = "quiz-1".into();
        quiz.title = "Quiz".into();
        quiz.quiz = vec![QuizItem {
            id: "q1".into(),
            prompt: "Which moves are good?".into(),
            choices: vec!["e4".into(), "d4".into(), "f3".into()],
            answers: vec![0, 1],
            explanation: "e4 and d4 both take the centre.".into(),
        }];

        draft.lessons = vec![read, find, quiz];
        let course = draft.to_course();
        assert!(course.validate().is_empty(), "{:?}", course.validate());
        let bytes = course.export().unwrap();

        // Export to a .course file and read it back through the archive
        // importer, as the Learn hub does.
        let path =
            std::env::temp_dir().join(format!("ct-three-lessons-{}.course", std::process::id()));
        std::fs::write(&path, &bytes).unwrap();
        let imported = Course::import(&std::fs::read(&path).unwrap()).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(imported.lessons.len(), 3);

        let db = Db::open_in_memory().unwrap();
        let profile = db.create_profile("Tester", "").unwrap();
        let summary = db.import_course(profile, &imported).unwrap();
        assert_eq!(summary.inserted, 3);
        let courses = db.list_courses(profile).unwrap();
        assert_eq!(courses.len(), 1);
        let rows = db.course_lessons(profile, courses[0].id).unwrap();
        assert_eq!(rows.len(), 3);

        // Play all three lessons from the stored payloads.
        let mut session = Session::open(rows[0].payload.clone(), 0, false);
        assert!(session.step_forward());
        assert_eq!(session.current_comment(), Some("Take the centre."));

        let mut session = Session::open(rows[1].payload.clone(), 0, false);
        assert_eq!(session.try_move("e2e4"), Attempt::Correct);

        let mut session = Session::open(rows[2].payload.clone(), 0, false);
        session.quiz_select(1);
        assert_eq!(session.quiz_check(), Some(true));
        assert_eq!(session.score(), Some(100.0));

        // Delete the course, confirm it is gone, re-import the same archive
        // and play again.
        assert!(db.delete_course(profile, courses[0].id).unwrap());
        assert!(db.list_courses(profile).unwrap().is_empty());
        let again = db
            .import_course(profile, &Course::import(&bytes).unwrap())
            .unwrap();
        assert_eq!(again.inserted, 3);
        let courses = db.list_courses(profile).unwrap();
        let rows = db.course_lessons(profile, courses[0].id).unwrap();
        assert_eq!(rows.len(), 3);
        let mut session = Session::open(rows[0].payload.clone(), 0, false);
        assert!(session.step_forward());
        assert_eq!(session.current_comment(), Some("Take the centre."));
    }
}
