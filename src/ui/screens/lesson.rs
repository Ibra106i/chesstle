//! Lesson Player (Step 10, F42).
//!
//! Plays every lesson type with the shared board. The pure state machine lives
//! in `learn::player`; this screen loads the lesson off the UI thread, feeds
//! the session keyboard and board input, asks the coach engine for Play it out
//! defences, and saves progress and SRS state back to the database.

use egui::{FontId, RichText};

use crate::app::shell::page_header;
use crate::app::{App, Route};
use crate::assets::fonts;
use crate::data::courses::{LessonRow, ProgressRow};
use crate::jobs::Job;
use crate::learn::course::LessonKind;
use crate::learn::player::{Advance, Attempt, PlayOutcome, Session};
use crate::learn::srs::{self, SrsCard};
use crate::ui::board::{
    self, BoardAction, BoardOverlay, BoardState, Mode, OverlayArrow, OverlayHighlight,
};
use crate::ui::widgets::{self, ButtonKind};

/// Everything loaded for one open lesson.
pub struct LoadedLesson {
    pub row: LessonRow,
    pub course_title: String,
    pub ordinal: i64,
    pub total_lessons: usize,
    pub progress: Option<ProgressRow>,
}

/// Screen state for the open lesson.
pub struct LessonPlayerUi {
    pub lesson_id: i64,
    pub loading: bool,
    load_job: Option<Job<Result<LoadedLesson, String>>>,
    pub loaded: Option<LoadedLesson>,
    pub session: Option<Session>,
    pub course_title: String,
    pub lesson_title: String,
    pub ordinal: i64,
    pub total_lessons: usize,
    board: BoardState,
    pieces: crate::assets::pieces::PieceArt,
    pieces_rev: Option<u64>,
    card: SrsCard,
    saved_complete: bool,
    last_step_saved: usize,
    request: Option<u64>,
    awaiting_defence: bool,
    play_message: Option<String>,
    plan_request: Option<u64>,
    plan_white_to_move: bool,
    plan_eval: Option<(i32, u32)>,
    plan_message: Option<String>,
    find_input: String,
    play_input: String,
    pub error: Option<String>,
    pub just_finished: bool,
    pub finish_saved: bool,
}

impl LessonPlayerUi {
    pub fn new(lesson_id: i64) -> Self {
        Self {
            lesson_id,
            loading: false,
            load_job: None,
            loaded: None,
            session: None,
            course_title: String::new(),
            lesson_title: String::new(),
            ordinal: 0,
            total_lessons: 0,
            board: BoardState::default(),
            pieces: crate::assets::pieces::PieceArt::new(),
            pieces_rev: None,
            card: SrsCard::default(),
            saved_complete: false,
            last_step_saved: 0,
            request: None,
            awaiting_defence: false,
            play_message: None,
            plan_request: None,
            plan_white_to_move: true,
            plan_eval: None,
            plan_message: None,
            find_input: String::new(),
            play_input: String::new(),
            error: None,
            just_finished: false,
            finish_saved: false,
        }
    }
}

/// Open one lesson in the player.
pub fn open_lesson(app: &mut App, lesson_id: i64, ctx: &egui::Context) {
    app.lesson_player = Some(LessonPlayerUi::new(lesson_id));
    app.navigate(Route::LessonPlayer, ctx);
}

/// Save the resume step before the screen is dropped.
pub fn on_leave(app: &mut App) {
    let profile = app.active_profile;
    if let Some(state) = app.lesson_player.as_ref()
        && let Some(session) = state.session.as_ref()
    {
        let id = state.lesson_id;
        let step = session.step as i64;
        if step != state.last_step_saved as i64 {
            app.spawn_db_bg(move |db| {
                let _ = db.save_lesson_position(profile, id, step);
            });
        }
    }
    app.lesson_events.clear();
    app.engine.stop(crate::engine::EngineRole::Coach);
}

fn load(app: &mut App, state: &mut LessonPlayerUi) {
    if state.load_job.is_some() || state.loaded.is_some() {
        return;
    }
    state.loading = true;
    let profile = app.active_profile;
    let lesson_id = state.lesson_id;
    state.load_job = Some(app.db_job(move |db| {
        let row = db
            .course_lesson(profile, lesson_id)
            .map_err(|e| format!("Could not read the lesson: {e}"))?
            .ok_or_else(|| "This lesson is not in your installed courses.".to_string())?;
        let progress = db
            .lesson_progress(profile, lesson_id)
            .map_err(|e| format!("Could not read progress: {e}"))?;
        let courses = db.list_courses(profile).unwrap_or_default();
        let mut course_title = String::new();
        let mut total_lessons = 0usize;
        let mut ordinal = 0i64;
        for course in &courses {
            let lessons = db.course_lessons(profile, course.id).unwrap_or_default();
            if let Some(pos) = lessons.iter().position(|l| l.id == lesson_id) {
                course_title = course.title.clone();
                total_lessons = lessons.len();
                ordinal = (pos + 1) as i64;
                break;
            }
        }
        Ok(LoadedLesson {
            row,
            course_title,
            ordinal,
            total_lessons,
            progress,
        })
    }));
}

fn format_eval(white_cp: i32) -> String {
    let pawns = white_cp as f64 / 100.0;
    if pawns > 0.0 {
        format!("+{pawns:.2}")
    } else {
        format!("{pawns:.2}")
    }
}

fn apply_engine_event(state: &mut LessonPlayerUi, event: crate::engine::EngineEvent) {
    use crate::engine::EngineEvent;
    match event {
        EngineEvent::Info {
            role: crate::engine::EngineRole::Coach,
            id,
            info,
        } if Some(id) == state.plan_request => {
            if let Some(score) = info.score {
                let white_cp = score.white_cp(state.plan_white_to_move);
                state.plan_eval = Some((white_cp, info.depth));
            }
        }
        EngineEvent::BestMove {
            role: crate::engine::EngineRole::Coach,
            id,
            ..
        } if Some(id) == state.plan_request => {
            state.plan_request = None;
            let eval = state.plan_eval.map(|(cp, _)| cp);
            state.plan_message = Some(match state.plan_eval {
                Some((cp, depth)) => format!(
                    "Engine after the model line: {} (depth {depth}).",
                    format_eval(cp)
                ),
                None => "Engine finished the plan review.".into(),
            });
            if let Some(session) = state.session.as_mut() {
                session.complete_plan(eval);
            }
        }
        EngineEvent::BestMove {
            role: crate::engine::EngineRole::Coach,
            id,
            mv,
            ..
        } if Some(id) == state.request => {
            state.request = None;
            state.awaiting_defence = false;
            let Some(uci) = mv.split_whitespace().next().map(str::to_string) else {
                state.play_message = Some("The engine had no reply. Try again.".into());
                return;
            };
            if let Some(session) = state.session.as_mut() {
                if !session.apply_defence(&uci) {
                    state.play_message = Some("The engine reply was not legal here.".into());
                } else if session.play_goal_met {
                    state.play_message = Some("Goal met.".into());
                } else if session.play_goal_failed {
                    state.play_message = Some("The game ended against the stated goal.".into());
                } else {
                    state.play_message = None;
                }
            }
        }
        EngineEvent::Crashed {
            role: crate::engine::EngineRole::Coach,
            message,
        }
        | EngineEvent::Failed {
            role: crate::engine::EngineRole::Coach,
            message,
        } if state.awaiting_defence || state.plan_request.is_some() => {
            if state.awaiting_defence {
                state.awaiting_defence = false;
                state.request = None;
                state.play_message = Some(format!("The coach engine is unavailable: {message}"));
            }
            if state.plan_request.is_some() {
                state.plan_request = None;
                state.plan_message = Some(format!("The coach engine is unavailable: {message}"));
                if let Some(session) = state.session.as_mut() {
                    session.complete_plan(None);
                }
            }
        }
        _ => {}
    }
}

fn request_plan_score(app: &mut App, state: &mut LessonPlayerUi) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let game = session.display_game();
    state.plan_eval = None;
    state.plan_message = None;
    state.plan_white_to_move = game.turn() == shakmaty::Color::White;
    let mut req = crate::engine::AnalyzeRequest::new(0, game.fen());
    req.movetime_ms = Some(400);
    req.depth = Some(14);
    match app.engine.analyze(crate::engine::EngineRole::Coach, req) {
        Some(id) => state.plan_request = Some(id),
        None => {
            state.plan_message = Some("No chess engine is available to score this plan.".into());
            if let Some(session) = state.session.as_mut() {
                session.complete_plan(None);
            }
        }
    }
}

fn request_defence(app: &mut App, state: &mut LessonPlayerUi) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let Some(game) = session.play_game.clone() else {
        return;
    };
    if game.is_over() || session.awaiting_engine_turn_is_over() {
        return;
    }
    let mut req = crate::engine::AnalyzeRequest::new(0, game.fen());
    req.movetime_ms = Some(300);
    req.depth = Some(10);
    match app.engine.analyze(crate::engine::EngineRole::Coach, req) {
        Some(id) => {
            state.request = Some(id);
            state.awaiting_defence = true;
            state.play_message = None;
        }
        None => {
            state.play_message =
                Some("No chess engine is available for the opponent's reply.".into());
        }
    }
}

trait SessionExt {
    fn awaiting_engine_turn_is_over(&self) -> bool;
}
impl SessionExt for Session {
    fn awaiting_engine_turn_is_over(&self) -> bool {
        let Some(game) = self.play_game.as_ref() else {
            return true;
        };
        game.is_over() || game.turn() == self.player_colour
    }
}

fn save_position(app: &mut App, state: &LessonPlayerUi, step: usize) {
    let profile = app.active_profile;
    let id = state.lesson_id;
    app.spawn_db_bg(move |db| {
        let _ = db.save_lesson_position(profile, id, step as i64);
    });
}

fn persist_completion(app: &mut App, state: &mut LessonPlayerUi) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    if !session.completed || state.saved_complete || state.finish_saved {
        return;
    }
    let profile = app.active_profile;
    let id = state.lesson_id;
    let score = session.score();
    let quality = match session.kind() {
        LessonKind::Quiz => match score.unwrap_or(0.0) {
            s if s >= 90.0 => 5,
            s if s >= 70.0 => 4,
            s if s >= 50.0 => 3,
            _ => 2,
        },
        LessonKind::FindMove => {
            if session.solved {
                if session.hint_shown { 4 } else { 5 }
            } else {
                2
            }
        }
        LessonKind::PlayItOut => {
            if session.play_goal_met {
                4
            } else if session.play_goal_failed {
                2
            } else {
                3
            }
        }
        LessonKind::FindPlan => {
            if session.plan_correct == Some(true) {
                if session.hint_shown { 4 } else { 5 }
            } else {
                2
            }
        }
        _ => 4,
    };
    let now = crate::data::now();
    let card = srs::review(&state.card, quality, now);
    state.card = card.clone();
    app.spawn_db_bg(move |db| {
        let _ = db.save_lesson_progress(profile, id, true, score, Some(&card));
    });
    state.finish_saved = true;
    state.just_finished = true;
}

/// Keyboard entry point for the Lesson Player.
pub fn handle_key(app: &mut App, key: LessonKey, now: i64) {
    let _ = now;
    let Some(mut state) = app.lesson_player.take() else {
        return;
    };
    let mut plan_started = false;
    if let Some(session) = state.session.as_mut() {
        match key {
            LessonKey::Back => {
                session.step_by(-1);
            }
            LessonKey::Forward => {
                session.step_by(1);
            }
            LessonKey::Enter => {
                if matches!(session.advance(), Advance::Finished) {
                    state.just_finished = true;
                }
            }
            LessonKey::Hint => {
                session.show_hint();
            }
            LessonKey::Select(choice) => {
                if session.kind() == LessonKind::Quiz {
                    session.quiz_select(choice);
                } else if session.kind() == LessonKind::FindPlan
                    && session.select_plan(choice).is_some()
                {
                    plan_started = true;
                }
            }
        }
    }
    if plan_started {
        request_plan_score(app, &mut state);
    }
    let step = state.session.as_ref().map(|s| s.step).unwrap_or(0);
    if step != state.last_step_saved {
        state.last_step_saved = step;
        save_position(app, &state, step);
    }
    persist_completion(app, &mut state);
    app.lesson_player = Some(state);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LessonKey {
    Back,
    Forward,
    Enter,
    Hint,
    Select(usize),
}

fn square_to_uci(
    from: shakmaty::Square,
    to: shakmaty::Square,
    promotion: Option<shakmaty::Role>,
) -> String {
    let name = |sq: shakmaty::Square| {
        let f = (b'a' + sq.file() as u8) as char;
        let r = sq.rank() as u8 + 1;
        format!("{f}{r}")
    };
    let promo = match promotion {
        Some(shakmaty::Role::Knight) => "n",
        Some(shakmaty::Role::Bishop) => "b",
        Some(shakmaty::Role::Rook) => "r",
        Some(shakmaty::Role::Queen) => "q",
        _ => "",
    };
    format!("{}{}{}", name(from), name(to), promo)
}

fn overlay_for(session: &Session, app: &App) -> BoardOverlay {
    let mut overlay = BoardOverlay {
        animate: !app.perf.reduced_motion,
        ..BoardOverlay::default()
    };
    if matches!(
        session.kind(),
        LessonKind::WatchLine | LessonKind::Read | LessonKind::FindPlan
    ) && session.step > 0
        && let Some(mv) = session.lesson.moves.get(session.step - 1)
    {
        overlay.arrows = mv
            .arrows
            .iter()
            .map(|a| OverlayArrow {
                from: a.from,
                to: a.to,
                colour: a.colour,
            })
            .collect();
        overlay.highlights = mv
            .highlights
            .iter()
            .map(|h| OverlayHighlight {
                square: h.square,
                colour: h.colour,
            })
            .collect();
    }
    overlay
}

pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    let theme = app.theme().clone();
    let board_theme = app.board_theme();
    if app.lesson_player.is_none() {
        app.lesson_player = Some(LessonPlayerUi::new(0));
    }
    let mut state = app.lesson_player.take().expect("lesson state");
    board::sync_pieces(&mut state.pieces, &mut state.pieces_rev, app);
    load(app, &mut state);
    if let Some(job) = state.load_job.as_mut()
        && let Some(result) = job.poll()
    {
        state.load_job = None;
        state.loading = false;
        match result {
            Ok(loaded) => {
                state.course_title = loaded.course_title.clone();
                state.lesson_title = loaded.row.title.clone();
                state.ordinal = loaded.ordinal;
                state.total_lessons = loaded.total_lessons;
                let resume = loaded
                    .progress
                    .as_ref()
                    .map(|p| p.resume_step.max(0) as usize)
                    .unwrap_or(0);
                let completed = loaded.row.completed;
                state.saved_complete = completed;
                state.finish_saved = completed;
                state.card = match loaded.progress.as_ref() {
                    Some(p) => SrsCard::from_stored(
                        p.ease,
                        p.interval_days,
                        p.due_at,
                        &p.state,
                        p.reviews,
                        p.lapses,
                    ),
                    None => SrsCard::default(),
                };
                let lesson = loaded.row.payload.clone();
                let session = Session::open(lesson, resume, completed);
                state.last_step_saved = session.step;
                state.session = Some(session);
                state.loaded = Some(loaded);
            }
            Err(e) => state.error = Some(e),
        }
    }

    // Consume coach events routed to this screen.
    let events = std::mem::take(&mut app.lesson_events);
    for event in events {
        apply_engine_event(&mut state, event);
    }

    let profile_name = app
        .profiles
        .iter()
        .find(|p| p.id == app.active_profile)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let mut action_open: Option<Route> = None;
    let mut board_action: Option<BoardAction> = None;
    let mut pending_key: Option<LessonKey> = None;
    let mut play_clicked = false;
    let mut reset_clicked = false;
    let mut quiz_choice: Option<usize> = None;
    let mut quiz_check = false;
    let mut quiz_next = false;
    let mut find_ucio: Option<String> = None;
    let mut play_ucio: Option<String> = None;
    let mut plan_choice: Option<usize> = None;
    let mut plan_started = false;
    let mut link_puzzle: Option<String> = None;
    let mut link_opening: Option<String> = None;

    page_header(
        ui,
        &theme,
        if state.lesson_title.is_empty() {
            "Lesson"
        } else {
            &state.lesson_title
        },
        if state.course_title.is_empty() {
            "Lesson Player"
        } else {
            &state.course_title
        },
        |ui| {
            if widgets::button(ui, &theme, "Back to Learn", ButtonKind::Secondary).clicked() {
                action_open = Some(Route::LearnHome);
            }
        },
    );

    if let Some(err) = &state.error {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.label(RichText::new(err).color(theme.bad.c()));
            ui.add_space(8.0);
            if widgets::button(ui, &theme, "Back to Learn", ButtonKind::Primary).clicked() {
                action_open = Some(Route::LearnHome);
            }
        });
        app.lesson_player = Some(state);
        if let Some(route) = action_open {
            app.navigate(route, ui.ctx());
        }
        return;
    }

    if state.session.is_none() {
        widgets::card(ui, &theme, 18.0, |ui| {
            ui.label(
                RichText::new("Loading lesson…")
                    .font(FontId::proportional(13.0))
                    .color(theme.text_dim.c()),
            );
        });
        app.lesson_player = Some(state);
        return;
    }

    let total = ui.available_width();
    let board_w = (total * 0.54).clamp(360.0, 640.0);
    let window = ui.ctx().content_rect();
    let side = crate::theme::fit_board_side(
        window.width(),
        window.height(),
        board_w - 24.0,
        f32::MAX,
    );
    let detail_w = (total - board_w - widgets::GAP - 24.0).max(280.0);

    let mut session = state.session.take().expect("session");
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(board_w);
            widgets::card(ui, &theme, 12.0, |ui| {
                let game = session.display_game();
                let overlay = overlay_for(&session, app);
                let mode = match session.kind() {
                    LessonKind::FindMove if !session.solved => Mode::Play {
                        player: game.turn(),
                    },
                    LessonKind::PlayItOut
                        if !session.play_goal_met
                            && !session.play_goal_failed
                            && !state.awaiting_defence
                            && !game.is_over()
                            && game.turn() == session.player_colour =>
                    {
                        Mode::Play {
                            player: session.player_colour,
                        }
                    }
                    _ => Mode::Locked,
                };
                ui.horizontal(|ui| {
                    let pad = ((ui.available_width() - side) * 0.5).max(0.0);
                    ui.add_space(pad);
                    let (_, action) = board::show(
                        ui,
                        &board_theme,
                        &mut state.pieces,
                        &game,
                        false,
                        side,
                        &mut state.board,
                        &overlay,
                        mode,
                    );
                    if let Some(a) = action {
                        board_action = Some(a);
                    }
                });
                if let Some((from, to)) = state.board.pending_promotion {
                    let mut chosen = None;
                    ui.horizontal(|ui| {
                        widgets::section_label(ui, &theme, "Promote to");
                        chosen = board::promotion_picker(
                            ui,
                            &theme,
                            &mut state.pieces,
                            game.turn(),
                            42.0,
                        );
                    });
                    if let Some(role) = chosen {
                        state.board.pending_promotion = None;
                        board_action = Some(BoardAction::Move {
                            from,
                            to,
                            promotion: Some(role),
                        });
                    }
                }
            });
            ui.add_space(widgets::GAP);
            widgets::card(ui, &theme, 16.0, |ui| {
                widgets::section_label(ui, &theme, "Move list");
                ui.add_space(8.0);
                if session.uci.is_empty() {
                    ui.label(
                        RichText::new(session.lesson.intro.clone())
                            .font(FontId::proportional(12.5))
                            .color(theme.text_dim.c()),
                    );
                } else {
                    let half = session.uci.len().div_ceil(2);
                    let mut i = 0usize;
                    while i < session.uci.len() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("{}.", i / 2 + 1))
                                    .font(fonts::mono(11.5))
                                    .color(theme.text_dim.c()),
                            );
                            for k in 0..2 {
                                if let Some(mv) = session.lesson.moves.get(i + k) {
                                    let active = session.step == i + k + 1;
                                    ui.label(
                                        RichText::new(if mv.san.is_empty() {
                                            session.uci[i + k].clone()
                                        } else {
                                            mv.san.clone()
                                        })
                                        .font(fonts::mono(12.0))
                                        .color(
                                            if active {
                                                theme.accent.c()
                                            } else {
                                                theme.text.c()
                                            },
                                        ),
                                    );
                                }
                            }
                        });
                        i += 2;
                    }
                    let _ = half;
                    ui.add_space(8.0);
                    widgets::progress(
                        ui,
                        &theme,
                        session.step as f32 / session.uci.len().max(1) as f32,
                        5.0,
                    );
                }
            });
        });
        ui.add_space(widgets::GAP);
        ui.vertical(|ui| {
            ui.set_width(detail_w);
            widgets::card(ui, &theme, 18.0, |ui| {
                ui.horizontal(|ui| {
                    widgets::chip(ui, &theme, session.kind().label(), theme.accent.c());
                    if state.total_lessons > 0 {
                        widgets::chip(
                            ui,
                            &theme,
                            &format!("lesson {} of {}", state.ordinal.max(1), state.total_lessons),
                            theme.text_dim.c(),
                        );
                    }
                    if state.saved_complete {
                        widgets::chip(ui, &theme, "completed", theme.good.c());
                    }
                });
                ui.add_space(10.0);
                ui.label(
                    RichText::new(&session.lesson.title)
                        .font(fonts::heading(19.0))
                        .color(theme.text.c()),
                );
                if !session.lesson.intro.is_empty() && !session.uci.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(&session.lesson.intro)
                            .font(FontId::proportional(12.5))
                            .color(theme.text_dim.c()),
                    );
                }
                ui.add_space(12.0);
                match session.kind() {
                    LessonKind::Read | LessonKind::WatchLine => {
                        widgets::section_label(ui, &theme, "Step");
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} / {} moves",
                                session.step,
                                session.total_steps()
                            ))
                            .font(fonts::mono(13.0))
                            .color(theme.text.c()),
                        );
                        if let Some(san) = session.current_move_san() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(san)
                                    .font(fonts::heading(16.0))
                                    .color(theme.accent.c()),
                            );
                        }
                        if let Some(comment) = session.current_comment() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(comment)
                                    .font(FontId::proportional(13.0))
                                    .color(theme.text.c()),
                            );
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if widgets::button(ui, &theme, "Back", ButtonKind::Secondary).clicked()
                            {
                                pending_key = Some(LessonKey::Back);
                            }
                            if widgets::button(ui, &theme, "Next", ButtonKind::Primary).clicked() {
                                pending_key = Some(LessonKey::Enter);
                            }
                            if session.step >= session.total_steps()
                                && widgets::button(
                                    ui,
                                    &theme,
                                    "Mark complete",
                                    ButtonKind::Secondary,
                                )
                                .clicked()
                            {
                                session.completed = true;
                            }
                        });
                    }
                    LessonKind::FindMove => {
                        ui.label(
                            RichText::new("Find the best move for the side to move.")
                                .font(FontId::proportional(13.0))
                                .color(theme.text.c()),
                        );
                        ui.add_space(10.0);
                        if session.solved {
                            widgets::chip(ui, &theme, "solved", theme.good.c());
                        } else if session.last_attempt == Some(Attempt::Wrong) {
                            widgets::chip(ui, &theme, "not that move", theme.bad.c());
                        }
                        if session.hint_shown
                            && let Some(hint) = session.lesson.hint.as_deref()
                        {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("Hint: {hint}"))
                                    .font(FontId::proportional(12.5))
                                    .color(theme.warn.c()),
                            );
                        }
                        if session.explanation_shown
                            && let Some(explanation) = session.lesson.explanation.as_deref()
                        {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(explanation)
                                    .font(FontId::proportional(12.5))
                                    .color(theme.text.c()),
                            );
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if session.has_hint() {
                                if widgets::button(ui, &theme, "Hint (H)", ButtonKind::Secondary)
                                    .clicked()
                                {
                                    pending_key = Some(LessonKey::Hint);
                                }
                            } else if widgets::disabled_button(ui, &theme, "Hint (H)").clicked() {
                                // No hint was written for this lesson.
                            }
                            if widgets::button(ui, &theme, "Show answer", ButtonKind::Ghost)
                                .clicked()
                            {
                                session.reveal();
                            }
                        });
                        if !session.solved && !session.explanation_shown {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let response = widgets::text_field_sized(
                                    ui,
                                    &theme,
                                    &mut state.find_input,
                                    "or type a move: Nf3 or g1f3",
                                    false,
                                    200.0,
                                );
                                let entered = response.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if widgets::button(ui, &theme, "Try", ButtonKind::Secondary)
                                    .clicked()
                                    || entered
                                {
                                    find_ucio = Some(state.find_input.trim().to_string());
                                }
                            });
                        }
                    }
                    LessonKind::PlayItOut => {
                        if !session.lesson.intro.is_empty() {
                            ui.label(
                                RichText::new(&session.lesson.intro)
                                    .font(FontId::proportional(12.5))
                                    .color(theme.text_dim.c()),
                            );
                            ui.add_space(6.0);
                        }
                        ui.label(
                            RichText::new(format!(
                                "Goal: {}",
                                session.lesson.goal.as_deref().unwrap_or("win the game")
                            ))
                            .font(FontId::proportional(13.0))
                            .color(theme.text.c()),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "You play {}.",
                                if session.player_colour == shakmaty::Color::White {
                                    "White"
                                } else {
                                    "Black"
                                }
                            ))
                            .font(FontId::proportional(12.0))
                            .color(theme.text_dim.c()),
                        );
                        ui.add_space(8.0);
                        if state.awaiting_defence {
                            ui.label(
                                RichText::new("Opponent is thinking…")
                                    .font(FontId::proportional(12.0))
                                    .color(theme.text_dim.c()),
                            );
                        }
                        if let Some(msg) = &state.play_message {
                            ui.label(
                                RichText::new(msg)
                                    .font(FontId::proportional(12.0))
                                    .color(theme.warn.c()),
                            );
                        }
                        if session.play_goal_met {
                            ui.add_space(8.0);
                            widgets::chip(ui, &theme, "goal met", theme.good.c());
                        } else if session.play_goal_failed {
                            ui.add_space(8.0);
                            widgets::chip(ui, &theme, "goal missed", theme.bad.c());
                        }
                        ui.add_space(10.0);
                        let can_move = !session.play_goal_met
                            && !session.play_goal_failed
                            && !state.awaiting_defence
                            && session
                                .play_game
                                .as_ref()
                                .is_some_and(|g| !g.is_over() && g.turn() == session.player_colour);
                        if can_move {
                            ui.horizontal(|ui| {
                                let response = widgets::text_field_sized(
                                    ui,
                                    &theme,
                                    &mut state.play_input,
                                    "Type your move: Nf3 or g1f3",
                                    false,
                                    220.0,
                                );
                                let entered = response.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if widgets::button(ui, &theme, "Play move", ButtonKind::Secondary)
                                    .clicked()
                                    || entered
                                {
                                    play_ucio = Some(state.play_input.trim().to_string());
                                }
                            });
                            ui.add_space(6.0);
                        }
                        if widgets::button(ui, &theme, "Reset attempt", ButtonKind::Secondary)
                            .clicked()
                        {
                            reset_clicked = true;
                        }
                    }
                    LessonKind::FindPlan => {
                        if !session.lesson.intro.is_empty() {
                            ui.label(
                                RichText::new(&session.lesson.intro)
                                    .font(FontId::proportional(13.0))
                                    .color(theme.text.c()),
                            );
                            ui.add_space(8.0);
                        }
                        if let Some(item) = session.plan_item().cloned() {
                            ui.label(
                                RichText::new(item.prompt)
                                    .font(FontId::proportional(13.0))
                                    .color(theme.text_dim.c()),
                            );
                            ui.add_space(8.0);
                            for (i, choice) in item.choices.iter().enumerate() {
                                let selected = session.plan_selected == Some(i);
                                let resp = widgets::selectable_row(
                                    ui,
                                    &theme,
                                    selected,
                                    &format!("{}. {}", (b'A' + i as u8) as char, choice),
                                );
                                if resp.clicked() && session.plan_selected.is_none() {
                                    plan_choice = Some(i);
                                }
                                ui.add_space(4.0);
                            }
                            if session.hint_shown
                                && let Some(hint) = session.lesson.hint.as_deref()
                            {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!("Hint: {hint}"))
                                        .font(FontId::proportional(12.5))
                                        .color(theme.warn.c()),
                                );
                            }
                            if let Some(correct) = session.plan_correct {
                                ui.add_space(8.0);
                                widgets::chip(
                                    ui,
                                    &theme,
                                    if correct {
                                        "matches the model plan"
                                    } else {
                                        "another plan fits better"
                                    },
                                    if correct { theme.good.c() } else { theme.bad.c() },
                                );
                                ui.add_space(8.0);
                                if !item.explanation.is_empty() {
                                    ui.label(
                                        RichText::new(&item.explanation)
                                            .font(FontId::proportional(12.5))
                                            .color(theme.text.c()),
                                    );
                                }
                                if !session.uci.is_empty() {
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new(format!(
                                            "Model line shown on the board: {} moves.",
                                            session.uci.len()
                                        ))
                                        .font(FontId::proportional(12.0))
                                        .color(theme.text_dim.c()),
                                    );
                                }
                                if state.plan_request.is_some() {
                                    ui.label(
                                        RichText::new("Scoring the plan with the engine…")
                                            .font(FontId::proportional(12.0))
                                            .color(theme.text_dim.c()),
                                    );
                                }
                                if let Some(msg) = &state.plan_message {
                                    ui.label(
                                        RichText::new(msg)
                                            .font(FontId::proportional(12.0))
                                            .color(theme.accent.c()),
                                    );
                                }
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if session.has_hint()
                                    && session.plan_selected.is_none()
                                    && widgets::button(
                                        ui,
                                        &theme,
                                        "Hint (H)",
                                        ButtonKind::Secondary,
                                    )
                                    .clicked()
                                {
                                    pending_key = Some(LessonKey::Hint);
                                }
                            });
                        } else {
                            ui.label(
                                RichText::new("This lesson has no plan choices yet.")
                                    .font(FontId::proportional(12.5))
                                    .color(theme.text_dim.c()),
                            );
                        }
                    }
                    LessonKind::Quiz => {
                        let total_q = session.quiz_total();
                        if total_q == 0 {
                            ui.label(
                                RichText::new("This quiz has no questions yet.")
                                    .font(FontId::proportional(12.5))
                                    .color(theme.text_dim.c()),
                            );
                        } else if session.quiz_index >= total_q {
                            ui.label("Quiz complete.");
                        } else {
                            widgets::section_label(
                                ui,
                                &theme,
                                &format!("Question {} of {total_q}", session.quiz_index + 1),
                            );
                            ui.add_space(8.0);
                            if let Some(item) = session.current_quiz().cloned() {
                                ui.label(
                                    RichText::new(item.prompt)
                                        .font(FontId::proportional(13.5))
                                        .color(theme.text.c()),
                                );
                                ui.add_space(10.0);
                                for (i, choice) in item.choices.iter().enumerate() {
                                    let selected = session.quiz_selected == Some(i);
                                    let resp = widgets::selectable_row(
                                        ui,
                                        &theme,
                                        selected,
                                        &format!("{}. {}", (b'A' + i as u8) as char, choice),
                                    );
                                    if resp.clicked() && !session.quiz_checked {
                                        quiz_choice = Some(i);
                                    }
                                    ui.add_space(4.0);
                                }
                                if session.quiz_checked {
                                    let right = session.quiz_last_correct.unwrap_or(false);
                                    ui.add_space(8.0);
                                    widgets::chip(
                                        ui,
                                        &theme,
                                        if right { "correct" } else { "not quite" },
                                        if right { theme.good.c() } else { theme.bad.c() },
                                    );
                                    if !item.explanation.is_empty() {
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(&item.explanation)
                                                .font(FontId::proportional(12.5))
                                                .color(theme.text_dim.c()),
                                        );
                                    }
                                }
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    if !session.quiz_checked {
                                        if widgets::button(ui, &theme, "Check", ButtonKind::Primary)
                                            .clicked()
                                        {
                                            quiz_check = true;
                                        }
                                    } else if widgets::button(
                                        ui,
                                        &theme,
                                        if session.quiz_index + 1 >= total_q {
                                            "Finish"
                                        } else {
                                            "Next question"
                                        },
                                        ButtonKind::Primary,
                                    )
                                    .clicked()
                                    {
                                        quiz_next = true;
                                    }
                                });
                            }
                        }
                        if let Some(score) = session.score() {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(format!("Score: {score:.0}%"))
                                    .font(fonts::heading(14.0))
                                    .color(theme.accent.c()),
                            );
                        }
                    }
                }
                if session.lesson.puzzle_theme.is_some() || session.lesson.opening.is_some() {
                    ui.add_space(12.0);
                    widgets::section_label(ui, &theme, "Keep practising");
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if let Some(theme_slug) = session.lesson.puzzle_theme.clone()
                            && widgets::button(
                                ui,
                                &theme,
                                &format!("Puzzles: {}", theme_slug.replace('_', " ")),
                                ButtonKind::Secondary,
                            )
                            .clicked()
                        {
                            link_puzzle = Some(theme_slug);
                        }
                        if let Some(opening) = session.lesson.opening.clone()
                            && widgets::button(
                                ui,
                                &theme,
                                &format!("Opening: {opening}"),
                                ButtonKind::Ghost,
                            )
                            .clicked()
                        {
                            link_opening = Some(opening);
                        }
                    });
                }
                if state.just_finished && session.completed {
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Lesson complete. Progress saved.")
                            .font(FontId::proportional(12.5))
                            .color(theme.good.c()),
                    );
                    ui.add_space(8.0);
                    if widgets::button(ui, &theme, "Back to Learn", ButtonKind::Secondary).clicked()
                    {
                        action_open = Some(Route::LearnHome);
                    }
                }
            });
            ui.add_space(widgets::GAP);
            widgets::card(ui, &theme, 16.0, |ui| {
                widgets::section_label(ui, &theme, "Controls");
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "Left and Right step through the line. Enter advances or checks. H shows the hint. In a quiz or Find the plan, 1 to 9 picks an answer. Type a move and press Enter in Find the move and Play it out. Find the plan scores the model line with the engine.",
                    )
                    .font(FontId::proportional(11.5))
                    .color(theme.text_dim.c()),
                );
                if !profile_name.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Progress saved for {profile_name}."))
                            .font(FontId::proportional(11.0))
                            .color(theme.text_dim.c()),
                    );
                }
            });
        });
    });

    // Apply board and button actions to the session.
    if let Some(action) = board_action {
        match action {
            BoardAction::Move {
                from,
                to,
                promotion,
            } => {
                let uci = square_to_uci(from, to, promotion);
                match session.kind() {
                    LessonKind::FindMove => {
                        let _ = session.try_move(&uci);
                    }
                    LessonKind::PlayItOut => {
                        let outcome = session.play_move(&uci);
                        match outcome {
                            PlayOutcome::Played => play_clicked = true,
                            PlayOutcome::GoalMet => {
                                state.play_message = Some("Goal met.".into());
                            }
                            PlayOutcome::GoalFailed => {
                                state.play_message =
                                    Some("The game ended against the goal.".into());
                            }
                            PlayOutcome::Illegal => {
                                state.play_message = Some("That move is not legal.".into());
                            }
                            PlayOutcome::NotApplicable => {}
                        }
                    }
                    _ => {}
                }
            }
            BoardAction::Promote { from, to } => {
                state.board.pending_promotion = Some((from, to));
            }
        }
    }
    if let Some(text) = find_ucio {
        let mut uci = text;
        if uci.split_whitespace().count() == 1
            && let Ok(mv) = shakmaty::san::SanPlus::from_ascii(uci.as_bytes())
            && let Ok(m) = mv.san.to_move(session.position().position())
        {
            uci = crate::chess_core::move_to_uci(m);
        }
        let _ = session.try_move(&uci);
        state.find_input.clear();
    }
    if let Some(text) = play_ucio {
        let uci = if let Some(mv) = session.display_game().parse_move_input(&text) {
            crate::chess_core::move_to_uci(mv)
        } else {
            text
        };
        match session.play_move(&uci) {
            PlayOutcome::Played => play_clicked = true,
            PlayOutcome::GoalMet => state.play_message = Some("Goal met.".into()),
            PlayOutcome::GoalFailed => {
                state.play_message = Some("The game ended against the goal.".into());
            }
            PlayOutcome::Illegal => state.play_message = Some("That move is not legal.".into()),
            PlayOutcome::NotApplicable => {}
        }
        state.play_input.clear();
    }
    if let Some(choice) = quiz_choice {
        session.quiz_select(choice);
    }
    if quiz_check {
        session.quiz_check();
    }
    if quiz_next {
        session.quiz_next();
    }
    if let Some(choice) = plan_choice
        && session.select_plan(choice).is_some()
    {
        plan_started = true;
    }
    if reset_clicked {
        session.reset_play();
        state.play_message = None;
        state.awaiting_defence = false;
        state.request = None;
        if !state.saved_complete {
            state.finish_saved = false;
        }
    }
    if let Some(key) = pending_key {
        match key {
            LessonKey::Back => {
                session.step_by(-1);
            }
            LessonKey::Forward => {
                session.step_by(1);
            }
            LessonKey::Enter => {
                if matches!(session.advance(), Advance::Finished) {
                    state.just_finished = true;
                }
            }
            LessonKey::Hint => session.show_hint(),
            LessonKey::Select(choice) => {
                if session.kind() == LessonKind::Quiz {
                    session.quiz_select(choice);
                } else if session.kind() == LessonKind::FindPlan
                    && session.select_plan(choice).is_some()
                {
                    plan_started = true;
                }
            }
        }
    }
    if plan_started {
        state.session = Some(session);
        request_plan_score(app, &mut state);
        session = state.session.take().expect("session");
    }
    if play_clicked {
        state.session = Some(session);
        request_defence(app, &mut state);
        session = state.session.take().expect("session");
    }
    // Save the resume step when it moved.
    if session.step != state.last_step_saved {
        state.last_step_saved = session.step;
        save_position(app, &state, session.step);
    }
    // Completion saves score and SRS card once per attempt.
    state.session = Some(session);
    persist_completion(app, &mut state);

    if let Some(theme_slug) = link_puzzle {
        on_leave(app);
        app.lesson_player = None;
        app.puzzles_ui.start_from_pathway(Some(theme_slug), None);
        app.navigate(Route::Puzzles, ui.ctx());
    } else if let Some(opening) = link_opening {
        on_leave(app);
        app.lesson_player = None;
        crate::ui::screens::training::open_opening_search(app, &opening);
        app.navigate(Route::Training, ui.ctx());
    } else if let Some(route) = action_open {
        on_leave(app);
        app.lesson_player = None;
        app.navigate(route, ui.ctx());
    } else {
        app.lesson_player = Some(state);
    }
}
