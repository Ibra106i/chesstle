//! The chessboard.
//!
//! Drawn with egui's painter on one allocated rect, so a drag never leaves the
//! board's own layer and hit-testing is a plain square lookup. The board reads
//! the game, never its own copy of it: every move you can see is a move that
//! exists in `chess_core::Game`.

use egui::{
    Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, pos2, vec2,
};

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
    /// An illegal drag returning to its home square over `SNAP_SECONDS`.
    snap_back: Option<SnapBack>,
    /// Cached painted shapes for each of the 64 squares. A move only dirties
    /// the squares whose content, highlight or marker changed.
    paint: PaintCache,
}

/// What the slide animation is anchored to: last move, ply and position hash.
type SlideKey = (Option<(Square, Square)>, usize, u64);

/// Board-wide geometry and resources. When any of these change every square
/// is rebuilt; during a game they stay constant and only dirty squares are.
#[derive(Clone, Copy, PartialEq)]
struct PaintGeo {
    rect: Rect,
    side: f32,
    corner_radius: f32,
    flip: bool,
    ppp: f32,
    theme_key: u64,
    art_rev: u64,
    art_bucket: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LegalMark {
    Dot,
    Ring,
}

/// Outer corner of the board rounded on a corner square.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// Everything that affects one square's painted layers. Comparison against
/// the cached key decides whether that square is rebuilt this frame.
#[derive(Clone, PartialEq)]
struct SquareKey {
    light: bool,
    corner: Option<Corner>,
    piece: Option<(Color, Role)>,
    hidden: bool,
    blindfold: bool,
    last_move: bool,
    selected: bool,
    premove: bool,
    hovered: bool,
    check: bool,
    legal: Option<LegalMark>,
    overlay_highlights: Vec<Color32>,
    mark_from: Vec<Color32>,
    mark_to: Vec<Color32>,
}

#[derive(Clone, Default)]
struct SquareCache {
    key: Option<SquareKey>,
    shapes: Vec<Shape>,
}

#[derive(Default)]
struct PaintCache {
    geo: Option<PaintGeo>,
    squares: Vec<SquareCache>,
    #[cfg(test)]
    rebuilds: usize,
}

impl PaintCache {
    fn begin(&mut self, geo: PaintGeo) {
        if self.geo != Some(geo) || self.squares.len() != 64 {
            self.geo = Some(geo);
            self.squares = vec![SquareCache::default(); 64];
        }
    }
}

fn theme_paint_key(theme: &Theme) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for c in [
        theme.board_light,
        theme.board_dark,
        theme.accent,
        theme.text,
        theme.warn,
        theme.bad,
        theme.highlight,
        theme.highlight_selected,
    ] {
        c.0.hash(&mut hasher);
    }
    hasher.finish()
}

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

/// Illegal-drop snap-back duration in seconds.
pub(crate) const SNAP_SECONDS: f64 = 0.10;

/// A dragged piece that was dropped on an illegal square easing back home.
#[derive(Clone, Copy, Debug)]
struct SnapBack {
    from: Square,
    piece: (Color, Role),
    /// Where the pointer released the piece.
    start: Pos2,
    started: f64,
}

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
        self.snap_back = None;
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
    let bucket = pieces.sync_size(ui.ctx(), square * 0.94 * ppp, now_secs);
    let interactive = matches!(mode, Mode::Play { .. });

    // Outer corner rounding for the board (slightly rounded, spec).
    let corner_radius = (square * 0.09).clamp(2.0, 8.0);

    // Board surround, so the board reads as an object rather than a texture.
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::same((corner_radius + 2.0).round() as u8),
        theme.border.with_alpha(120),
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
    let mut slide_draw: Option<(Color, Role, Pos2, bool)> = None;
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
                is_light_square(slide.to),
            ));
            ui.ctx().request_repaint();
        } else {
            state.slide = None;
        }
    }

    // An illegal drop eases the piece back to its home square over 100 ms.
    let mut snap_draw: Option<(Color, Role, Pos2, bool)> = None;
    let mut snapping_from: Option<Square> = None;
    if let Some(snap) = state.snap_back {
        let t = (((now - snap.started).max(0.0)) / SNAP_SECONDS).clamp(0.0, 1.0) as f32;
        if t >= 1.0 {
            state.snap_back = None;
        } else if let Some(home) = cell_of(rect, square, grid, snap.from) {
            snapping_from = Some(snap.from);
            let centre = snap.start + (home.center() - snap.start) * slide_ease(t);
            snap_draw = Some((
                snap.piece.0,
                snap.piece.1,
                centre,
                is_light_square(snap.from),
            ));
            ui.ctx().request_repaint();
        } else {
            state.snap_back = None;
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

    // Square cache: only squares whose key changed are rebuilt. Everything
    // else reuses the shapes built on an earlier frame, so a move updates the
    // two moved squares (plus any highlight or marker they touched) instead of
    // recomputing all 64 squares.
    state.paint.begin(PaintGeo {
        rect,
        side,
        corner_radius,
        flip,
        ppp,
        theme_key: theme_paint_key(theme),
        art_rev: pieces.revision(),
        art_bucket: bucket,
    });
    let dragging = response.dragged();
    for (row, grid_row) in grid.iter().enumerate() {
        for (col, &sq) in grid_row.iter().enumerate() {
            let idx = row * 8 + col;
            let cell = Rect::from_min_size(
                pos2(
                    rect.left() + col as f32 * square,
                    rect.top() + row as f32 * square,
                ),
                vec2(square, square),
            );
            let light = (col + row) % 2 == 0;
            let piece = chess_core::piece_at(game.board(), sq);
            let hidden = overlay.blindfold
                || (state.drag_piece.is_some() && state.drag_from == Some(sq) && dragging)
                || sliding_from_to == Some(sq)
                || snapping_from == Some(sq)
                || piece.is_none();
            let last_move = state
                .last_move
                .is_some_and(|(from, to)| sq == from || sq == to);
            let selected = state.selected == Some(sq);
            let premove = state
                .premove
                .is_some_and(|(from, to)| sq == from || sq == to);
            let hovered = hovered_square == Some(sq) && interactive;
            let check = king_square.and_then(|c| king_of(game, c)) == Some(sq);
            let legal = legal_targets.iter().find_map(|mv| {
                let to = chess_core::move_to(*mv)?;
                if to != sq {
                    return None;
                }
                let occupied = chess_core::piece_at(game.board(), to).is_some();
                Some(if occupied || matches!(mv, Move::EnPassant { .. }) {
                    LegalMark::Ring
                } else {
                    LegalMark::Dot
                })
            });
            let overlay_highlights: Vec<Color32> = overlay
                .highlights
                .iter()
                .filter(|mark| mark.square == sq)
                .map(|mark| overlay_colour(theme, mark.colour).with_alpha(96))
                .collect();
            let mark_from: Vec<Color32> = overlay
                .marks
                .iter()
                .filter(|mark| mark.from == Some(sq))
                .map(|mark| badges::with_alpha(badges::colour(mark.class), FILL_FROM_ALPHA))
                .collect();
            let mark_to: Vec<Color32> = overlay
                .marks
                .iter()
                .filter(|mark| mark.to == sq)
                .map(|mark| badges::with_alpha(badges::colour(mark.class), FILL_TO_ALPHA))
                .collect();
            let corner = match (row, col) {
                (0, 0) => Some(Corner::TopLeft),
                (0, 7) => Some(Corner::TopRight),
                (7, 0) => Some(Corner::BottomLeft),
                (7, 7) => Some(Corner::BottomRight),
                _ => None,
            };
            let key = SquareKey {
                light,
                corner,
                piece,
                hidden,
                blindfold: overlay.blindfold,
                last_move,
                selected,
                premove,
                hovered,
                check,
                legal,
                overlay_highlights,
                mark_from,
                mark_to,
            };
            let mut rebuilt = false;
            {
                let cache = &mut state.paint.squares[idx];
                if cache.key.as_ref() != Some(&key) {
                    cache.shapes = build_square_shapes(
                        &painter,
                        theme,
                        pieces,
                        ui.ctx(),
                        &key,
                        cell,
                        square,
                        corner_radius,
                        ppp,
                        (row == 7).then(|| (b'a' + sq.file() as u8) as char),
                        (col == 0).then(|| sq.rank() as u8 + 1),
                    );
                    cache.key = Some(key);
                    rebuilt = true;
                }
            }
            #[cfg(test)]
            if rebuilt {
                state.paint.rebuilds += 1;
            }
            let _ = rebuilt;
        }
    }
    for cache in &state.paint.squares {
        for shape in &cache.shapes {
            painter.add(shape.clone());
        }
    }

    if !overlay.blindfold
        && let Some((colour, role, centre, light)) = slide_draw
    {
        let cell = Rect::from_center_size(centre, vec2(square, square));
        draw_piece(
            &painter,
            pieces,
            ui.ctx(),
            (colour, role),
            cell,
            square,
            ppp,
            Some(light),
        );
    }

    if !overlay.blindfold
        && let Some((colour, role, centre, light)) = snap_draw
    {
        let cell = Rect::from_center_size(centre, vec2(square, square));
        draw_piece(
            &painter,
            pieces,
            ui.ctx(),
            (colour, role),
            cell,
            square * 1.04,
            ppp,
            Some(light),
        );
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
                state.snap_back = None;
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
                    None,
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
                if action.is_none()
                    && let (Some(from), Some(p), Some(piece)) =
                        (state.drag_from, pointer, state.drag_piece)
                {
                    state.snap_back = Some(SnapBack {
                        from,
                        piece,
                        start: p,
                        started: now,
                    });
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
                    None,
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

/// Apply one resolved piece source to a cache when its revision changed.
/// Shared by screen boards and the live screen so every board picks up a
/// piece-set change on its very next draw.
pub fn apply_piece_sources(
    pieces: &mut PieceArt,
    revision: &mut Option<u64>,
    source_revision: u64,
    sources: Option<crate::assets::pieces::PieceSources>,
) {
    if *revision != Some(source_revision) {
        pieces.set_sources(sources);
        *revision = Some(source_revision);
    }
}

/// Keep a screen's piece cache in step with the profile's selected piece set.
/// Storing just the revision keeps this O(1) on every frame, and bumping the
/// revision when the set changes makes every open board re-render at once.
pub fn sync_pieces(pieces: &mut PieceArt, revision: &mut Option<u64>, app: &crate::app::App) {
    apply_piece_sources(pieces, revision, app.pieces_revision, app.piece_sources());
}

/// Paint the two-knight set preview used by the Appearance panel through the
/// same [`PieceArt`] texture path as a board square.
pub fn piece_preview(
    painter: &egui::Painter,
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    rect: Rect,
) {
    let side = rect.width().min(rect.height()).max(1.0);
    let cell = side * 0.5;
    let ppp = ctx.pixels_per_point();
    let now = ctx.input(|i| i.time);
    pieces.sync_size(ctx, cell * ppp, now);
    for (colour, centre_x) in [
        (Color::White, rect.left() + side * 0.25),
        (Color::Black, rect.left() + side * 0.75),
    ] {
        let cell_rect = Rect::from_center_size(pos2(centre_x, rect.center().y), vec2(cell, cell));
        draw_piece(
            painter,
            pieces,
            ctx,
            (colour, Role::Knight),
            cell_rect,
            cell,
            ppp,
            None,
        );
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
            let corner = match (row, col) {
                (0, 0) => Some(Corner::TopLeft),
                (0, 7) => Some(Corner::TopRight),
                (7, 0) => Some(Corner::BottomLeft),
                (7, 7) => Some(Corner::BottomRight),
                _ => None,
            };
            painter.add(cell_fill(cell, 3.0, corner, base));
            if let Some((colour, role)) = chess_core::piece_at(board, sq) {
                draw_piece(
                    painter,
                    pieces,
                    ctx,
                    (colour, role),
                    cell,
                    square,
                    ppp,
                    Some(light),
                );
            }
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.border.c()),
        egui::StrokeKind::Inside,
    );
}

/// Fill one square, rounding it when it sits at an outer board corner.
fn cell_fill(cell: Rect, radius: f32, corner: Option<Corner>, colour: Color32) -> Shape {
    let Some(corner) = corner else {
        return Shape::rect_filled(cell, CornerRadius::ZERO, colour);
    };
    let r = radius.min(cell.width() * 0.5).max(0.0);
    let (l, t, rg, b) = (cell.left(), cell.top(), cell.right(), cell.bottom());
    let mut pts = Vec::with_capacity(10);
    let arc = |cx: f32, cy: f32, start: f32, pts: &mut Vec<Pos2>| {
        const SEGMENTS: usize = 6;
        for i in 0..=SEGMENTS {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / SEGMENTS as f32;
            pts.push(pos2(cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    match corner {
        Corner::TopLeft => {
            arc(l + r, t + r, std::f32::consts::PI, &mut pts);
            pts.push(pos2(rg, t));
            pts.push(pos2(rg, b));
            pts.push(pos2(l, b));
        }
        Corner::TopRight => {
            pts.push(pos2(l, t));
            arc(rg - r, t + r, -std::f32::consts::FRAC_PI_2, &mut pts);
            pts.push(pos2(rg, b));
            pts.push(pos2(l, b));
        }
        Corner::BottomRight => {
            pts.push(pos2(l, t));
            pts.push(pos2(rg, t));
            arc(rg - r, b - r, 0.0, &mut pts);
            pts.push(pos2(l, b));
        }
        Corner::BottomLeft => {
            pts.push(pos2(l, t));
            pts.push(pos2(rg, t));
            pts.push(pos2(rg, b));
            arc(l + r, b - r, std::f32::consts::FRAC_PI_2, &mut pts);
        }
    }
    Shape::convex_polygon(pts, colour, Stroke::NONE)
}

fn push_text(
    shapes: &mut Vec<Shape>,
    painter: &egui::Painter,
    pos: Pos2,
    anchor: Align2,
    text: String,
    font: egui::FontId,
    colour: Color32,
) {
    let galley = painter.layout_no_wrap(text, font, colour);
    let rect = anchor.anchor_size(pos, galley.size());
    shapes.push(Shape::galley(rect.min, galley, colour));
}

#[allow(clippy::too_many_arguments)]
fn build_square_shapes(
    painter: &egui::Painter,
    theme: &Theme,
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    key: &SquareKey,
    cell: Rect,
    square: f32,
    corner_radius: f32,
    ppp: f32,
    file: Option<char>,
    rank: Option<u8>,
) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(8);
    let base = if key.light {
        theme.board_light.c()
    } else {
        theme.board_dark.c()
    };
    let cell_shape = |colour: Color32| cell_fill(cell, corner_radius, key.corner, colour);
    shapes.push(cell_shape(base));

    // Move highlights sit over the square colour, not over the piece. Both
    // use the muted highlight token so the move stays readable without
    // competing with the pieces.
    if key.last_move {
        shapes.push(cell_shape(theme.highlight.c()));
    }
    if key.selected {
        shapes.push(cell_shape(theme.highlight_selected.c()));
    }
    if key.premove {
        shapes.push(cell_shape(theme.warn.with_alpha(54)));
        shapes.push(Shape::rect_stroke(
            cell.shrink(1.0),
            CornerRadius::ZERO,
            Stroke::new(1.5, theme.warn.with_alpha(170)),
            egui::StrokeKind::Inside,
        ));
    }
    if key.hovered {
        shapes.push(cell_shape(theme.text.with_alpha(16)));
    }
    if key.check {
        shapes.push(cell_shape(theme.bad.with_alpha(120)));
    }

    // Coordinate labels, inside the edge squares: 11–12 px and low contrast
    // so they orient the board without competing with the pieces.
    let label_colour = if key.light {
        theme.board_dark.with_alpha(175)
    } else {
        theme.board_light.with_alpha(155)
    };
    let label_font = fonts::mono((square * 0.17).clamp(11.0, 12.0));
    if let Some(file) = file {
        push_text(
            &mut shapes,
            painter,
            cell.left_bottom() + vec2(4.0, -3.0),
            Align2::LEFT_BOTTOM,
            file.to_string(),
            label_font.clone(),
            label_colour,
        );
    }
    if let Some(rank) = rank {
        push_text(
            &mut shapes,
            painter,
            cell.left_top() + vec2(4.0, 3.0),
            Align2::LEFT_TOP,
            rank.to_string(),
            label_font,
            label_colour,
        );
    }

    // Lesson highlights and classification fills sit over the square and
    // under the pieces, in the same order as the full-board painter.
    for colour in &key.overlay_highlights {
        shapes.push(cell_shape(*colour));
    }
    for colour in &key.mark_from {
        shapes.push(cell_shape(*colour));
    }
    for colour in &key.mark_to {
        shapes.push(cell_shape(*colour));
    }

    // Legal move markers: a dot on empty squares, a ring on occupied ones.
    match key.legal {
        Some(LegalMark::Ring) => shapes.push(Shape::circle_stroke(
            cell.center(),
            square * 0.42,
            Stroke::new(square * 0.055, theme.accent.with_alpha(150)),
        )),
        Some(LegalMark::Dot) => shapes.push(Shape::circle_filled(
            cell.center(),
            square * 0.115,
            theme.accent.with_alpha(150),
        )),
        None => {}
    }

    // Pieces. Blindfold hides every piece; drag and slide hide only the
    // square they lift the piece from.
    if let Some(piece) = key.piece
        && !key.hidden
        && !key.blindfold
    {
        shapes.extend(piece_shapes(
            pieces,
            ctx,
            piece,
            cell,
            square,
            ppp,
            Some(key.light),
        ));
    }
    shapes
}

/// Whether a piece needs the outlined texture variant on a square of this
/// tone: white pieces on light squares, black pieces on dark squares.
fn needs_outline(colour: Color, light_square: bool) -> bool {
    (colour == Color::White) == light_square
}

/// Light squares are those whose file and rank sum to an odd number (h1 is
/// light, a1 is dark).
fn is_light_square(sq: Square) -> bool {
    (sq.file() as usize + sq.rank() as usize) % 2 == 1
}

/// Painted layer for one piece: the outlined texture variant on similarly
/// toned squares (outline baked in, no separate halo layer), otherwise the
/// plain artwork texture.
fn piece_shapes(
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    (colour, role): (Color, Role),
    cell: Rect,
    square: f32,
    ppp: f32,
    square_light: Option<bool>,
) -> Vec<Shape> {
    let target = square * 0.94;
    let px = target * ppp;
    let outlined = square_light.is_some_and(|light| needs_outline(colour, light));
    let texture_id = if outlined {
        pieces.outlined(ctx, colour, role, px)
    } else {
        pieces.texture(ctx, colour, role, px)
    }
    .map(|t| t.id());
    let Some(texture_id) = texture_id else {
        return Vec::new();
    };
    let image = Rect::from_center_size(cell.center(), vec2(target, target));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    vec![Shape::image(texture_id, image, uv, Color32::WHITE)]
}

#[allow(clippy::too_many_arguments)]
fn draw_piece(
    painter: &egui::Painter,
    pieces: &mut PieceArt,
    ctx: &egui::Context,
    piece: (Color, Role),
    cell: Rect,
    square: f32,
    ppp: f32,
    square_light: Option<bool>,
) {
    for shape in piece_shapes(pieces, ctx, piece, cell, square, ppp, square_light) {
        painter.add(shape);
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
                theme.surface_2.with_alpha(200)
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
                None,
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
    fn illegal_drop_snaps_back_in_100_ms() {
        assert_eq!(SNAP_SECONDS, 0.10);
        assert!(SNAP_SECONDS < SLIDE_SECONDS);
        let mut state = BoardState::default();
        state.snap_back = Some(SnapBack {
            from: Square::E2,
            piece: (Color::White, Role::Pawn),
            start: pos2(0.0, 100.0),
            started: 5.0,
        });
        state.cancel_interaction();
        assert!(state.snap_back.is_none());
    }

    #[test]
    fn piece_outlines_follow_square_tone() {
        assert!(needs_outline(Color::White, true));
        assert!(!needs_outline(Color::White, false));
        assert!(needs_outline(Color::Black, false));
        assert!(!needs_outline(Color::Black, true));
        assert!(!is_light_square(Square::A1));
        assert!(is_light_square(Square::H1));
        assert!(is_light_square(Square::A8));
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
