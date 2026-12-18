//! The chessboard.
//!
//! Drawn with egui's painter on one allocated rect, so a drag never leaves the
//! board's own layer and hit-testing is a plain square lookup. The board reads
//! the game, never its own copy of it: every move you can see is a move that
//! exists in `chess_core::Game`.

use egui::{Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::chess_core::{self, Game};
use crate::review::Classification;
use crate::theme::Theme;
use crate::ui::badges;

use shakmaty::{Color, Move, Role, Square};

/// What the board wants the caller to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardAction {
    /// A complete move, ready to play.
    Move {
        from: Square,
        to: Square,
        promotion: Option<Role>,
    },
    /// The player must choose a promotion piece first.
    Promote { from: Square, to: Square },
}

/// How much input the board accepts this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The player is to move: legal moves only.
    Play { player: Color },
    /// The opponent is to move: a move may be queued, but not played.
    ///
    /// A premove is a *pair of squares*, not a validated move. It is checked
    /// against the board when its turn comes, and discarded if it is not legal
    /// then, which is the only honest way to handle a queued move.
    Premove { player: Color },
    /// Read-only: the game is over.
    Locked,
}

/// Interaction state that must survive between frames.
#[derive(Default)]
pub struct BoardState {
    pub selected: Option<Square>,
    /// Square the pointer went down on, so a drag can start from a piece.
    drag_from: Option<Square>,
    drag_piece: Option<(Color, Role)>,
    /// Last move, as destination squares, for the highlight.
    pub last_move: Option<(Square, Square)>,
    /// Set by the caller when a promotion choice is open.
    pub pending_promotion: Option<(Square, Square)>,
    /// A queued premove, as squares. Never validated here.
    pub premove: Option<(Square, Square)>,
    /// Identity and start time of the current badge set, for the 120 ms pop-in.
    badge_anim: Option<(u64, f64)>,
    /// Screen rect of the last board drawn, so shortcuts can tell when the
    /// pointer is over the board (wheel navigation).
    pub last_rect: Option<Rect>,
    /// The move currently sliding into place, and the position key it belongs
    /// to so a repeated frame never restarts it.
    slide: Option<SlideAnim>,
    slide_key: Option<SlideKey>,
}

/// What the slide animation is anchored to: last move, ply and position hash.
type SlideKey = (Option<(Square, Square)>, usize, u64);

/// Piece slide-in animation: the moving piece eases from its old square to its
/// new one over `SLIDE_SECONDS`. Dragging is never delayed by this.
#[derive(Clone, Copy, Debug)]
struct SlideAnim {
    from: Square,
    to: Square,
    colour: Color,
    role: Role,
    started: f64,
}

/// Piece slide duration in seconds (spec: 120–150 ms ease-out).
pub(crate) const SLIDE_SECONDS: f64 = 0.135;

/// Cubic ease-out: fast start, soft landing. `t` is clamped to 0..=1.
pub(crate) fn slide_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl SlideAnim {
    /// 0..=1 progress at `now` (egui time, seconds).
    fn progress(&self, now: f64) -> f32 {
        (((now - self.started).max(0.0)) / SLIDE_SECONDS).clamp(0.0, 1.0) as f32
    }

    /// Interpolated centre between the two square centres.
    fn centre(&self, from: Pos2, to: Pos2, now: f64) -> Pos2 {
        let t = slide_ease(self.progress(now));
        from + (to - from) * t
    }
}

impl BoardState {
    /// Record the move that was just played, for the highlight.
    pub fn note_move(&mut self, from: Square, to: Square) {
        self.record_move(from, to);
        // A played move consumes the queued premove.
        self.premove = None;
    }

    /// Record the opponent's reply for the highlight without consuming the
    /// player's queued premove: it is answered on the player's next turn.
    pub fn note_opponent_move(&mut self, from: Square, to: Square) {
        self.record_move(from, to);
    }

    fn record_move(&mut self, from: Square, to: Square) {
        self.last_move = Some((from, to));
        self.selected = None;
        self.drag_from = None;
        self.drag_piece = None;
        self.slide = None;
    }

    pub fn clear(&mut self) {
        let rect = self.last_rect;
        *self = Self::default();
        self.last_rect = rect;
    }

    /// Drop transient interaction state without losing the last-move highlight
    /// or the board rect. Used by Escape to cancel a selection or premove.
    pub fn cancel_interaction(&mut self) {
        self.selected = None;
        self.drag_from = None;
        self.drag_piece = None;
        self.pending_promotion = None;
        self.premove = None;
    }
}

/// One classified move to mark on the board. `from` is optional so callers
/// that only know the destination still get the destination fill and badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardMark {
    pub from: Option<Square>,
    pub to: Square,
    pub class: Classification,
}

/// Classification fills are translucent over the board squares: the
/// from-square at ~30% alpha and the destination at ~55%.
pub(crate) const FILL_FROM_ALPHA: u8 = 76;
pub(crate) const FILL_TO_ALPHA: u8 = 140;
/// Badge centre inset from the top-right corner of the destination square.
pub(crate) const BADGE_INSET: f32 = 0.14;
/// Pop-in animation length for a fresh badge set (seconds).
pub(crate) const BADGE_POP_SECONDS: f64 = 0.12;

/// Centre of a board badge: top-right of `cell`, inset by `BADGE_INSET` of a
/// square plus the badge radius, clamped so it never leaves the board rect.
pub(crate) fn badge_centre(rect: Rect, cell: Rect, square: f32, diameter: f32) -> Pos2 {
    let radius = diameter * 0.5;
    let inset = square * BADGE_INSET;
    let centre = pos2(cell.right() - inset - radius, cell.top() + inset + radius);
    pos2(
        centre.x.clamp(rect.left() + radius, rect.right() - radius),
        centre.y.clamp(rect.top() + radius, rect.bottom() - radius),
    )
}

/// Coach marks painted over the position: a best-move arrow and classification
/// marks on the played move's squares. Empty by default, so the theme editor's
/// preview board is untouched.
#[derive(Clone, Debug, Default)]
pub struct BoardOverlay {
    /// From-square and to-square of the engine's preferred move.
    pub arrow: Option<(Square, Square)>,
    /// Lesson arrows in the course colour letters (G, R, Y, B).
    pub arrows: Vec<OverlayArrow>,
    /// Lesson square highlights in the course colour letters.
    pub highlights: Vec<OverlayHighlight>,
    pub marks: Vec<BoardMark>,
    /// Pop-in animation for badges; callers turn this off under reduced motion.
    pub animate: bool,
    /// F35 blindfold mode: hide all pieces while keeping the board interactive.
    pub blindfold: bool,
}

/// One lesson arrow, stored as plain squares so the board does not depend on
/// the course module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayArrow {
    pub from: Square,
    pub to: Square,
    pub colour: char,
}

/// One highlighted square from a lesson annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayHighlight {
    pub square: Square,
    pub colour: char,
}

/// Map a course colour letter onto a theme token.
fn overlay_colour(theme: &Theme, colour: char) -> crate::theme::Rgba {
    match colour.to_ascii_uppercase() {
        'R' => theme.bad,
        'Y' => theme.warn,
        'B' => theme.accent_highlight,
        _ => theme.good,
    }
}

/// Draw the board and handle input.
///
/// `mode` decides what a click means: a legal move, a queued premove, or
/// nothing at all. The position is always drawn, including highlights.
#[allow(clippy::too_many_arguments)] // egui entry point; callers supply independent screen state.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    pieces: &mut PieceArt,
    game: &Game,
    flip: bool,
    size: f32,
    state: &mut BoardState,
    overlay: &BoardOverlay,
    mode: Mode,
) -> (Response, Option<BoardAction>) {
    let _span = tracing::trace_span!("board_paint").entered();
    let side = size.max(160.0);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
    state.last_rect = Some(rect);
    let square = side / 8.0;
    let painter = ui.painter_at(rect.expand(6.0));
    let grid = chess_core::squares(flip);
    let ppp = ui.ctx().pixels_per_point();
    let now_secs = ui.input(|i| i.time);
    pieces.sync_size(ui.ctx(), square * 0.94 * ppp, now_secs);
    let interactive = matches!(mode, Mode::Play { .. });

    // Board surround, so the board reads as an object rather than a texture.
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::same(6),
        theme.glass_border.with_alpha(120),
    );

    let pointer = ui.ctx().pointer_interact_pos();
    // A fast drag can cross into a neighbouring square before egui crosses
    // its drag threshold; the piece to pick up is always under the press.
    let press_at = ui.input(|i| i.pointer.press_origin()).or(pointer);
    let hovered_square = pointer.and_then(|p| square_at(rect, grid, square, flip, p));
    let now = ui.input(|i| i.time);

    // Start a slide when the position key changes. The key includes the ply and
    // Zobrist hash so browsing, takeback and new moves all animate once, while a
    // repaint of the same position never restarts the animation.
    let move_key = (state.last_move, game.ply(), game.hash());
    if state.slide_key != Some(move_key) {
        state.slide_key = Some(move_key);
        state.slide = None;
        if overlay.animate
            && !overlay.blindfold
            && let Some((from, to)) = state.last_move
            && let Some((colour, role)) = chess_core::piece_at(game.board(), to)
            && cell_of(rect, square, grid, from).is_some()
            && cell_of(rect, square, grid, to).is_some()
        {
            state.slide = Some(SlideAnim {
                from,
                to,
                colour,
                role,
                started: now,
            });
        }
    }
    let mut slide_draw: Option<(Color, Role, Pos2)> = None;
    let mut sliding_from_to: Option<Square> = None;
    if let Some(slide) = state.slide {
        if slide.progress(now) >= 1.0 {
            state.slide = None;
        } else if let (Some(a), Some(b)) = (
            cell_of(rect, square, grid, slide.from),
            cell_of(rect, square, grid, slide.to),
        ) {
            sliding_from_to = Some(slide.to);
            slide_draw = Some((
                slide.colour,
                slide.role,
                slide.centre(a.center(), b.center(), now),
            ));
            ui.ctx().request_repaint();
        } else {
            state.slide = None;
        }
    }

    let king_square = if game.is_check() {
        Some(game.turn())
    } else {
        None
    };

    let legal_targets: Vec<Move> = match (state.selected, interactive) {
        (Some(from), true) => game.moves_from(from),
        _ => Vec::new(),
    };

    for (row, grid_row) in grid.iter().enumerate() {
        for (col, &sq) in grid_row.iter().enumerate() {
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * square,
                    rect.top() + row as f32 * square,
                ),
                vec2(square, square),
            );
            let light = (col + row) % 2 == 0;
            let base = if light {
                theme.board_light.c()
            } else {
                theme.board_dark.c()
            };
            painter.rect_filled(cell, CornerRadius::ZERO, base);

            // Move highlights sit over the square colour, not over the piece.
            if let Some((from, to)) = state.last_move
                && (sq == from || sq == to)
            {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.accent.with_alpha(46));
            }
            if state.selected == Some(sq) {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.accent.with_alpha(92));
            }
            // A queued premove reads as a lighter, dashed-feeling highlight.
            if let Some((from, to)) = state.premove
                && (sq == from || sq == to)
            {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.warn.with_alpha(54));
                painter.rect_stroke(
                    cell.shrink(1.0),
                    CornerRadius::ZERO,
                    Stroke::new(1.5, theme.warn.with_alpha(170)),
                    egui::StrokeKind::Inside,
                );
            }
            if hovered_square == Some(sq) && interactive {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.text.with_alpha(16));
            }
            if king_square.and_then(|c| king_of(game, c)) == Some(sq) {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.bad.with_alpha(120));
            }

            // Coordinate labels, inside the edge squares.
            let label_colour = if light {
                theme.board_dark.c()
            } else {
                theme.board_light.c()
            };
            if row == 7 {
                let file = (b'a' + sq.file() as u8) as char;
                painter.text(
                    cell.left_bottom() + vec2(4.0, -3.0),
                    Align2::LEFT_BOTTOM,
                    file,
                    fonts::mono((square * 0.17).clamp(8.0, 12.0)),
                    label_colour,
                );
            }
            if col == 0 {
                let rank = sq.rank() as u8 + 1;
                painter.text(
                    cell.left_top() + vec2(4.0, 3.0),
                    Align2::LEFT_TOP,
                    rank.to_string(),
                    fonts::mono((square * 0.17).clamp(8.0, 12.0)),
                    label_colour,
                );
            }
        }
    }

    // Lesson square highlights sit over the squares and under the pieces.
    for mark in &overlay.highlights {
        if let Some(cell) = cell_of(rect, square, grid, mark.square) {
            painter.rect_filled(
                cell,
                CornerRadius::ZERO,
                overlay_colour(theme, mark.colour).with_alpha(96),
            );
        }
    }

    // Classification fills sit above the board squares and last-move gold and
    // below the pieces: destination ~55% alpha, from-square ~30%.
    for mark in &overlay.marks {
        if let Some(from) = mark.from
            && let Some(cell) = cell_of(rect, square, grid, from)
        {
            painter.rect_filled(
                cell,
                CornerRadius::ZERO,
                badges::with_alpha(badges::colour(mark.class), FILL_FROM_ALPHA),
            );
        }
    }
    for mark in &overlay.marks {
        if let Some(cell) = cell_of(rect, square, grid, mark.to) {
            painter.rect_filled(
                cell,
                CornerRadius::ZERO,
                badges::with_alpha(badges::colour(mark.class), FILL_TO_ALPHA),
            );
        }
    }

    // Legal move markers: a dot on empty squares, a ring on occupied ones.
    for mv in &legal_targets {
        let Some(to) = chess_core::move_to(*mv) else {
            continue;
        };
        let Some(cell) = cell_of(rect, square, grid, to) else {
            continue;
        };
        let occupied = chess_core::piece_at(game.board(), to).is_some();
        if occupied || matches!(mv, Move::EnPassant { .. }) {
            painter.circle_stroke(
                cell.center(),
                square * 0.42,
                Stroke::new(square * 0.055, theme.accent.with_alpha(150)),
            );
        } else {
            painter.circle_filled(cell.center(), square * 0.115, theme.accent.with_alpha(150));
        }
    }

    // Pieces. The dragged piece is drawn last, under the pointer. Blindfold
    // mode skips every piece and the slide animation.
    if !overlay.blindfold {
        for (row, grid_row) in grid.iter().enumerate() {
            for (col, &sq) in grid_row.iter().enumerate() {
                let Some((colour, role)) = chess_core::piece_at(game.board(), sq) else {
                    continue;
                };
                if state.drag_piece.is_some() && state.drag_from == Some(sq) && response.dragged() {
                    continue;
                }
                if sliding_from_to == Some(sq) {
                    continue;
                }
                let cell = Rect::from_min_size(
                    pos2(
                        rect.left() + col as f32 * square,
                        rect.top() + row as f32 * square,
                    ),
                    vec2(square, square),
                );
                draw_piece(
                    &painter,
                    pieces,
                    ui.ctx(),
                    (colour, role),
                    cell,
                    square,
                    ppp,
                );
            }
        }
        if let Some((colour, role, centre)) = slide_draw {
            let cell = Rect::from_center_size(centre, vec2(square, square));
            draw_piece(
                &painter,
                pieces,
                ui.ctx(),
                (colour, role),
                cell,
                square,
                ppp,
            );
        }
    }

    // Coach and lesson arrows. They are drawn after the pieces and before
    // badges so a badge on the destination square stays readable on top.
    let paint_arrow = |from: Square, to: Square, colour: crate::theme::Rgba| {
        if let (Some(a), Some(b)) = (
            cell_of(rect, square, grid, from),
            cell_of(rect, square, grid, to),
        ) {
            let start = a.center();
            let end = b.center();
            let delta = end - start;
            let len = delta.length().max(1.0);
            let dir = delta / len;
            let tip = end - dir * (square * 0.22);
            let tail = start + dir * (square * 0.16);
            painter.line_segment(
                [tail, tip],
                Stroke::new((square * 0.07).clamp(3.0, 7.0), colour.with_alpha(185)),
            );
            let head = (square * 0.26).clamp(10.0, 24.0);
            let half = head * 0.52;
            let normal = vec2(-dir.y, dir.x);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    tip - dir * head + normal * half,
                    tip - dir * head - normal * half,
                ],
                colour.with_alpha(205),
                Stroke::NONE,
            ));
        }
    };
    if let Some((from, to)) = overlay.arrow {
        paint_arrow(from, to, theme.accent);
    }
    for arrow in &overlay.arrows {
        paint_arrow(arrow.from, arrow.to, overlay_colour(theme, arrow.colour));
    }
    // Classification badges use vector icons, above the pieces and below the
    // dragged piece (which the input block paints afterwards).
    let mut badge_scale = 1.0f32;
    if overlay.animate && !overlay.marks.is_empty() {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for mark in &overlay.marks {
            mark.to.hash(&mut hasher);
            mark.class.key().hash(&mut hasher);
        }
        let key = hasher.finish();
        if state.badge_anim.map(|(k, _)| k) != Some(key) {
            state.badge_anim = Some((key, now));
        }
        let elapsed = (now - state.badge_anim.map(|(_, t)| t).unwrap_or(now)).max(0.0);
        let t = (elapsed / BADGE_POP_SECONDS).clamp(0.0, 1.0) as f32;
        let eased = 1.0 - (1.0 - t).powi(3);
        badge_scale = 0.6 + 0.4 * eased;
        if t < 1.0 {
            ui.ctx().request_repaint();
        }
    }
    let diameter = badges::board_diameter(square);
    for mark in &overlay.marks {
        let Some(cell) = cell_of(rect, square, grid, mark.to) else {
            continue;
        };
        let centre = badge_centre(rect, cell, square, diameter);
        badges::paint_badge(&painter, centre, diameter, mark.class, badge_scale);
    }

    // Input.
    let mut action = None;
    match mode {
        Mode::Play { .. } => {
            if response.drag_started()
                && let Some(from) = press_at.and_then(|p| square_at(rect, grid, square, flip, p))
                && let Some((colour, role)) = chess_core::piece_at(game.board(), from)
                && colour == game.turn()
            {
                state.selected = Some(from);
                state.drag_from = Some(from);
                state.drag_piece = Some((colour, role));
                crate::perf::latency::reflect(crate::perf::latency::Kind::DragStart);
            }

            if response.dragged()
                && let (Some((colour, role)), Some(p)) = (state.drag_piece, pointer)
            {
                let cell = Rect::from_center_size(p, vec2(square, square));
                draw_piece(
                    &painter,
                    pieces,
                    ui.ctx(),
                    (colour, role),
                    cell,
                    square * 1.06,
                    ppp,
                );
            }

            if response.clicked()
                && let Some(target) = pointer.and_then(|p| square_at(rect, grid, square, flip, p))
            {
                match state.selected {
                    Some(from) if from != target => {
                        action = resolve(game, from, target, state);
                    }
                    Some(_) => state.selected = None,
                    None => {
                        if let Some(piece) = game.board().piece_at(target)
                            && piece.color == game.turn()
                        {
                            state.selected = Some(target);
                        }
                    }
                }
            }

            if response.drag_stopped() {
                if let (Some(from), Some(p)) = (state.drag_from, pointer)
                    && let Some(target) = square_at(rect, grid, square, flip, p)
                    && target != from
                {
                    action = resolve(game, from, target, state);
                    if matches!(action, Some(BoardAction::Move { .. })) {
                        crate::perf::latency::reflect(crate::perf::latency::Kind::DropPlaced);
                    }
                }
                state.drag_from = None;
                state.drag_piece = None;
            }
        }
        Mode::Premove { player } => {
            if response.drag_started()
                && let Some(from) = press_at.and_then(|p| square_at(rect, grid, square, flip, p))
                && let Some((colour, role)) = chess_core::piece_at(game.board(), from)
                && colour == player
            {
                state.selected = Some(from);
                state.drag_from = Some(from);
                state.drag_piece = Some((colour, role));
                state.premove = None;
            }
            if response.dragged()
                && let (Some((colour, role)), Some(p)) = (state.drag_piece, pointer)
            {
                let cell = Rect::from_center_size(p, vec2(square, square));
                draw_piece(
                    &painter,
                    pieces,
                    ui.ctx(),
                    (colour, role),
                    cell,
                    square * 1.06,
                    ppp,
                );
            }
            if response.clicked()
                && let Some(target) = pointer.and_then(|p| square_at(rect, grid, square, flip, p))
            {
                match state.selected {
                    Some(from) if from != target => {
                        state.premove = Some((from, target));
                        state.selected = None;
                    }
                    Some(_) => {
                        state.selected = None;
                        state.premove = None;
                    }
                    None => {
                        if let Some(piece) = game.board().piece_at(target)
                            && piece.color == player
                        {
                            state.selected = Some(target);
                            state.premove = None;
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if let (Some(from), Some(p)) = (state.drag_from, pointer)
                    && let Some(target) = square_at(rect, grid, square, flip, p)
                    && target != from
                {
                    state.premove = Some((from, target));
                }
                state.drag_from = None;
                state.drag_piece = None;
                state.selected = None;
            }
        }
        Mode::Locked => {
            if response.clicked() {
                state.selected = None;
            }
        }
    }

    (response, action)
}

/// Turn a from/to pair into a move or a promotion request.
fn resolve(game: &Game, from: Square, to: Square, state: &mut BoardState) -> Option<BoardAction> {
    if game.requires_promotion(from, to) {
        state.pending_promotion = Some((from, to));
        return Some(BoardAction::Promote { from, to });
    }
    match game.find_move(from, to, None) {
        Some(mv) => Some(BoardAction::Move {
            from,
            to,
            promotion: chess_core::promotion_role(mv),
        }),
        None => {
            // Illegal drop: keep the piece selected if the target is ours,
            // otherwise clear the selection so the board does not look stuck.
            match chess_core::piece_at(game.board(), to) {
                Some((colour, _role)) if colour == game.turn() => state.selected = Some(to),
                _ => state.selected = None,
            }
            None
        }
    }
}

/// Paint a read-only board thumbnail into `rect`: no interaction, hover,
/// highlights or coordinates. The Game Catalog draws a game's final position
/// with it, so the artwork matches the main board.
pub fn thumbnail(
    painter: &egui::Painter,
    theme: &Theme,
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    board: &shakmaty::Board,
    rect: Rect,
    flip: bool,
) {
    let side = rect.width().min(rect.height());
    let square = side / 8.0;
    let grid = chess_core::squares(flip);
    let ppp = ctx.pixels_per_point();
    let now = ctx.input(|i| i.time);
    pieces.sync_size(ctx, square * 0.94 * ppp, now);
    for (row, grid_row) in grid.iter().enumerate() {
        for (col, &sq) in grid_row.iter().enumerate() {
            let light = (col + row) % 2 == 0;
            let base = if light {
                theme.board_light.c()
            } else {
                theme.board_dark.c()
            };
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * square,
                    rect.top() + row as f32 * square,
                ),
                vec2(square, square),
            );
            painter.rect_filled(cell, CornerRadius::ZERO, base);
            if let Some((colour, role)) = chess_core::piece_at(board, sq) {
                draw_piece(painter, pieces, ctx, (colour, role), cell, square, ppp);
            }
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.glass_border.c()),
        egui::StrokeKind::Inside,
    );
}

fn draw_piece(
    painter: &egui::Painter,
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    (colour, role): (Color, Role),
    cell: Rect,
    square: f32,
    ppp: f32,
) {
    let target = square * 0.94;
    if let Some(texture) = pieces.texture(ctx, colour, role, target * ppp) {
        let image = Rect::from_center_size(cell.center(), vec2(target, target));
        // Near-white warm tint: textures are multiplied by this mask, so the
        // pieces keep their artwork colours without a pure white screen value.
        painter.image(
            texture.id(),
            image,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::from_rgb(248, 244, 235),
        );
    }
}

fn cell_of(rect: Rect, square: f32, grid: [[Square; 8]; 8], target: Square) -> Option<Rect> {
    for (row, grid_row) in grid.iter().enumerate() {
        for (col, &sq) in grid_row.iter().enumerate() {
            if sq == target {
                return Some(Rect::from_min_size(
                    pos2(
                        rect.left() + col as f32 * square,
                        rect.top() + row as f32 * square,
                    ),
                    vec2(square, square),
                ));
            }
        }
    }
    None
}

fn square_at(
    rect: Rect,
    grid: [[Square; 8]; 8],
    square: f32,
    _flip: bool,
    p: Pos2,
) -> Option<Square> {
    if !rect.contains(p) {
        return None;
    }
    let col = ((p.x - rect.left()) / square).floor() as usize;
    let row = ((p.y - rect.top()) / square).floor() as usize;
    if row >= 8 || col >= 8 {
        return None;
    }
    Some(grid[row][col])
}

fn king_of(game: &Game, colour: Color) -> Option<Square> {
    game.board().king_of(colour)
}

/// A four-way promotion picker. Returns the chosen role.
pub fn promotion_picker(
    ui: &mut Ui,
    theme: &Theme,
    pieces: &mut PieceArt,
    colour: Color,
    square: f32,
) -> Option<Role> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        for role in [Role::Queen, Role::Rook, Role::Bishop, Role::Knight] {
            let (rect, response) = ui.allocate_exact_size(vec2(square, square), Sense::click());
            let bg = if response.hovered() {
                theme.accent.with_alpha(70)
            } else {
                theme.glass_tint.with_alpha(200)
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0, theme.accent.with_alpha(120)),
                egui::StrokeKind::Inside,
            );
            draw_piece(
                ui.painter(),
                pieces,
                ui.ctx(),
                (colour, role),
                rect,
                square * 0.92,
                ui.ctx().pixels_per_point(),
            );
            if response.clicked() {
                chosen = Some(role);
            }
            response.on_hover_text(role_name(role));
        }
    });
    chosen
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Queen => "Queen",
        Role::Rook => "Rook",
        Role::Bishop => "Bishop",
        Role::Knight => "Knight",
        Role::Pawn => "Pawn",
        Role::King => "King",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_lookup_matches_the_grid_in_both_orientations() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 80.0));
        let square = 10.0;
        let normal = chess_core::squares(false);
        assert_eq!(
            square_at(rect, normal, square, false, pos2(5.0, 75.0)),
            Some(Square::A1)
        );
        assert_eq!(
            square_at(rect, normal, square, false, pos2(75.0, 5.0)),
            Some(Square::H8)
        );
        let flipped = chess_core::squares(true);
        // Black at the bottom: the top-left square is h1, and a1 is bottom-right.
        assert_eq!(
            square_at(rect, flipped, square, true, pos2(5.0, 5.0)),
            Some(Square::H1)
        );
        assert_eq!(
            square_at(rect, flipped, square, true, pos2(75.0, 75.0)),
            Some(Square::A8)
        );
        assert_eq!(
            square_at(rect, normal, square, false, pos2(85.0, 5.0)),
            None
        );
    }

    #[test]
    fn a_click_on_a_legal_target_resolves_to_that_move() {
        let game = Game::new();
        let mut state = BoardState::default();
        // e2-e4 is legal from the start position.
        let action = resolve(&game, Square::E2, Square::E4, &mut state);
        assert_eq!(
            action,
            Some(BoardAction::Move {
                from: Square::E2,
                to: Square::E4,
                promotion: None
            })
        );
    }

    #[test]
    fn promotion_is_requested_before_the_move_is_made() {
        let game = Game::from_fen("8/P7/8/8/8/8/8/K6k w - - 0 1").unwrap();
        let mut state = BoardState::default();
        let action = resolve(&game, Square::A7, Square::A8, &mut state);
        assert_eq!(
            action,
            Some(BoardAction::Promote {
                from: Square::A7,
                to: Square::A8
            })
        );
        assert_eq!(state.pending_promotion, Some((Square::A7, Square::A8)));
    }

    #[test]
    fn classification_badges_stay_inside_the_board_on_h_file_and_eighth_rank() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 800.0));
        let grid = chess_core::squares(false);
        for square in [40.0f32, 70.0, 100.0, 125.0] {
            let diameter = badges::board_diameter(square);
            let radius = diameter * 0.5;
            for sq in [Square::H8, Square::A8, Square::H1, Square::A1] {
                let mut found = None;
                for (row, rank) in grid.iter().enumerate() {
                    for (col, cell_sq) in rank.iter().enumerate() {
                        if *cell_sq == sq {
                            let cell = Rect::from_min_size(
                                pos2(col as f32 * square, row as f32 * square),
                                vec2(square, square),
                            );
                            found = Some(badge_centre(rect, cell, square, diameter));
                        }
                    }
                }
                let centre = found.expect("square on grid");
                assert!(centre.x - radius >= rect.left() - 0.01);
                assert!(centre.x + radius <= rect.right() + 0.01);
                assert!(centre.y - radius >= rect.top() - 0.01);
                assert!(centre.y + radius <= rect.bottom() + 0.01);
            }
        }
    }

    #[test]
    fn class_fills_are_about_thirty_and_fifty_five_percent_alpha() {
        assert!((FILL_FROM_ALPHA as f32 / 255.0 - 0.30).abs() < 0.01);
        assert!((FILL_TO_ALPHA as f32 / 255.0 - 0.55).abs() < 0.01);
        assert_eq!(BADGE_POP_SECONDS, 0.12);
        assert_eq!(BADGE_INSET, 0.14);
    }

    #[test]
    fn piece_slide_eases_out_over_120_to_150_ms() {
        assert!((0.12..=0.15).contains(&SLIDE_SECONDS));
        assert_eq!(slide_ease(0.0), 0.0);
        assert_eq!(slide_ease(1.0), 1.0);
        // Ease-out means most of the distance is covered early.
        assert!(slide_ease(0.5) > 0.5);
        assert!(slide_ease(0.25) > 0.25);
        let slide = SlideAnim {
            from: Square::E2,
            to: Square::E4,
            colour: Color::White,
            role: Role::Pawn,
            started: 10.0,
        };
        assert_eq!(slide.progress(10.0), 0.0);
        assert_eq!(slide.progress(10.0 + SLIDE_SECONDS), 1.0);
        assert_eq!(slide.progress(10.0 + SLIDE_SECONDS + 1.0), 1.0);
        let from = pos2(0.0, 0.0);
        let to = pos2(100.0, 0.0);
        assert_eq!(slide.centre(from, to, 10.0), from);
        assert_eq!(slide.centre(from, to, 10.0 + SLIDE_SECONDS), to);
        let mid = slide.centre(from, to, 10.0 + SLIDE_SECONDS * 0.5);
        assert!(mid.x > 50.0 && mid.x < 100.0);
        // A fresh move clears any previous slide; clear() resets all state.
        let mut state = BoardState::default();
        state.note_move(Square::E2, Square::E4);
        assert!(state.slide.is_none());
        state.clear();
        assert!(state.last_move.is_none());
    }

    #[test]
    fn an_illegal_drop_clears_the_selection() {
        let game = Game::new();
        let mut state = BoardState {
            selected: Some(Square::E2),
            ..BoardState::default()
        };
        let action = resolve(&game, Square::E2, Square::E5, &mut state);
        assert!(action.is_none());
        assert_eq!(state.selected, None);
    }
}
