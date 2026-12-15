//! The chessboard.
//!
//! Drawn with egui's painter on one allocated rect, so a drag never leaves the
//! board's own layer and hit-testing is a plain square lookup. The board reads
//! the game, never its own copy of it: every move you can see is a move that
//! exists in `chess_core::Game`.

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, Response, Sense, Stroke, Ui};

use crate::assets::fonts;
use crate::assets::pieces::PieceArt;
use crate::chess_core::{self, Game};
use crate::theme::Theme;

use shakmaty::{Color, Move, Role, Square};

/// What the board wants the caller to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardAction {
    /// A complete move, ready to play.
    Move { from: Square, to: Square, promotion: Option<Role> },
    /// The player must choose a promotion piece first.
    Promote { from: Square, to: Square },
}

/// How much input the board accepts this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {    /// The player is to move: legal moves only.
    Play { player: Color },
    /// The opponent is to move: a move may be queued, but not played.
    ///
    /// A premove is a *pair of squares*, not a validated move. It is checked
    /// against the board when its turn comes, and discarded if it is not legal
    /// then — which is the only honest way to handle a queued move.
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
}

impl BoardState {
    /// Record the move that was just played, for the highlight.
    pub fn note_move(&mut self, from: Square, to: Square) {
        self.last_move = Some((from, to));
        self.selected = None;
        self.drag_from = None;
        self.drag_piece = None;
        // A played move consumes the queued premove.
        self.premove = None;
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Coach marks painted over the position: a best-move arrow and classification
/// badges on destination squares. Empty by default, so the theme editor's
/// preview board is untouched.
#[derive(Clone, Debug, Default)]
pub struct BoardOverlay {
    /// From-square and to-square of the engine's preferred move.
    pub arrow: Option<(Square, Square)>,
    /// Destination square, badge text, and badge colour.
    pub badges: Vec<(Square, String, Color32)>,
}

/// Draw the board and handle input.
///
/// `mode` decides what a click means: a legal move, a queued premove, or
/// nothing at all. The position is always drawn, including highlights.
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
    let side = size.max(160.0);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
    let square = side / 8.0;
    let painter = ui.painter_at(rect.expand(6.0));
    let grid = chess_core::squares(flip);
    let ppp = ui.ctx().pixels_per_point();
    let interactive = matches!(mode, Mode::Play { .. });

    // Board surround, so the board reads as an object rather than a texture.
    painter.rect_filled(
        rect.expand(2.0),
        CornerRadius::same(6),
        theme.glass_border.with_alpha(120),
    );

    let pointer = ui.ctx().pointer_interact_pos();
    let hovered_square = pointer.and_then(|p| square_at(rect, grid, square, flip, p));

    let king_square = if game.is_check() {
        Some(game.turn())
    } else {
        None
    };

    let legal_targets: Vec<Move> = match (state.selected, interactive) {
        (Some(from), true) => game.moves_from(from),
        _ => Vec::new(),
    };

    for row in 0..8 {
        for col in 0..8 {
            let sq = grid[row][col];
            let cell = Rect::from_min_size(
                pos2(rect.left() + col as f32 * square, rect.top() + row as f32 * square),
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
            if let Some((from, to)) = state.last_move {
                if sq == from || sq == to {
                    painter.rect_filled(cell, CornerRadius::ZERO, theme.accent.with_alpha(46));
                }
            }
            if state.selected == Some(sq) {
                painter.rect_filled(cell, CornerRadius::ZERO, theme.accent.with_alpha(92));
            }
            // A queued premove reads as a lighter, dashed-feeling highlight.
            if let Some((from, to)) = state.premove {
                if sq == from || sq == to {
                    painter.rect_filled(cell, CornerRadius::ZERO, theme.warn.with_alpha(54));
                    painter.rect_stroke(
                        cell.shrink(1.0),
                        CornerRadius::ZERO,
                        Stroke::new(1.5, theme.warn.with_alpha(170)),
                        egui::StrokeKind::Inside,
                    );
                }
            }
            if hovered_square == Some(sq) && interactive {
                painter.rect_filled(cell, CornerRadius::ZERO, Color32::from_white_alpha(16));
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
            painter.circle_filled(
                cell.center(),
                square * 0.115,
                theme.accent.with_alpha(150),
            );
        }
    }

    // Pieces. The dragged piece is drawn last, under the pointer.
    for row in 0..8 {
        for col in 0..8 {
            let sq = grid[row][col];
            let Some((colour, role)) = chess_core::piece_at(game.board(), sq) else {
                continue;
            };
            if state.drag_piece.is_some() && state.drag_from == Some(sq) && response.dragged() {
                continue;
            }
            let cell = Rect::from_min_size(
                pos2(rect.left() + col as f32 * square, rect.top() + row as f32 * square),
                vec2(square, square),
            );
            draw_piece(&painter, pieces, ui.ctx(), colour, role, cell, square, ppp);
        }
    }

    // Coach overlays. The arrow is drawn first so a badge on its destination
    // square stays readable on top.
    if let Some((from, to)) = overlay.arrow {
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
                Stroke::new((square * 0.07).clamp(3.0, 7.0), theme.accent.with_alpha(185)),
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
                theme.accent.with_alpha(205),
                Stroke::NONE,
            ));
        }
    }
    for (sq, symbol, colour) in &overlay.badges {
        if symbol.is_empty() {
            continue;
        }
        let Some(cell) = cell_of(rect, square, grid, *sq) else {
            continue;
        };
        let radius = (square * 0.15).clamp(7.0, 13.0);
        let centre = pos2(cell.right() - radius - 2.0, cell.top() + radius + 2.0);
        painter.circle_filled(centre, radius, *colour);
        let bg = theme.bg.c();
        painter.circle_stroke(
            centre,
            radius,
            Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 140),
            ),
        );
        let luminance =
            0.299 * colour.r() as f32 + 0.587 * colour.g() as f32 + 0.114 * colour.b() as f32;
        let ink = if luminance > 150.0 {
            Color32::from_rgb(12, 12, 12)
        } else {
            Color32::from_rgb(250, 250, 250)
        };
        painter.text(
            centre,
            Align2::CENTER_CENTER,
            symbol,
            fonts::mono((radius * 1.02).max(8.0)),
            ink,
        );
    }

    // Input.
    let mut action = None;
    match mode {
        Mode::Play { .. } => {
            if response.drag_started() {
                if let Some(from) = pointer.and_then(|p| square_at(rect, grid, square, flip, p)) {
                    if let Some((colour, role)) = chess_core::piece_at(game.board(), from) {
                        if colour == game.turn() {
                            state.selected = Some(from);
                            state.drag_from = Some(from);
                            state.drag_piece = Some((colour, role));
                        }
                    }
                }
            }

            if response.dragged() {
                if let (Some((colour, role)), Some(p)) = (state.drag_piece, pointer) {
                    let cell = Rect::from_center_size(p, vec2(square, square));
                    draw_piece(&painter, pieces, ui.ctx(), colour, role, cell, square * 1.06, ppp);
                }
            }

            if response.clicked() {
                if let Some(target) = pointer.and_then(|p| square_at(rect, grid, square, flip, p)) {
                    match state.selected {
                        Some(from) if from != target => {
                            action = resolve(game, from, target, state);
                        }
                        Some(_) => state.selected = None,
                        None => {
                            if let Some(piece) = game.board().piece_at(target) {
                                if piece.color == game.turn() {
                                    state.selected = Some(target);
                                }
                            }
                        }
                    }
                }
            }

            if response.drag_stopped() {
                if let (Some(from), Some(p)) = (state.drag_from, pointer) {
                    if let Some(target) = square_at(rect, grid, square, flip, p) {
                        if target != from {
                            action = resolve(game, from, target, state);
                        }
                    }
                }
                state.drag_from = None;
                state.drag_piece = None;
            }
        }
        Mode::Premove { player } => {
            if response.drag_started() {
                if let Some(from) = pointer.and_then(|p| square_at(rect, grid, square, flip, p)) {
                    if let Some((colour, role)) = chess_core::piece_at(game.board(), from) {
                        if colour == player {
                            state.selected = Some(from);
                            state.drag_from = Some(from);
                            state.drag_piece = Some((colour, role));
                            state.premove = None;
                        }
                    }
                }
            }
            if response.dragged() {
                if let (Some((colour, role)), Some(p)) = (state.drag_piece, pointer) {
                    let cell = Rect::from_center_size(p, vec2(square, square));
                    draw_piece(&painter, pieces, ui.ctx(), colour, role, cell, square * 1.06, ppp);
                }
            }
            if response.clicked() {
                if let Some(target) = pointer.and_then(|p| square_at(rect, grid, square, flip, p)) {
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
                            if let Some(piece) = game.board().piece_at(target) {
                                if piece.color == player {
                                    state.selected = Some(target);
                                    state.premove = None;
                                }
                            }
                        }
                    }
                }
            }
            if response.drag_stopped() {
                if let (Some(from), Some(p)) = (state.drag_from, pointer) {
                    if let Some(target) = square_at(rect, grid, square, flip, p) {
                        if target != from {
                            state.premove = Some((from, target));
                        }
                    }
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
    for row in 0..8 {
        for col in 0..8 {
            let sq = grid[row][col];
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
                draw_piece(painter, pieces, ctx, colour, role, cell, square, ppp);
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
    colour: Color,
    role: Role,
    cell: Rect,
    square: f32,
    ppp: f32,
) {
    let target = square * 0.94;
    if let Some(texture) = pieces.texture(ctx, colour, role, target * ppp) {
        let image = Rect::from_center_size(cell.center(), vec2(target, target));
        painter.image(
            texture.id(),
            image,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

fn cell_of(rect: Rect, square: f32, grid: [[Square; 8]; 8], target: Square) -> Option<Rect> {
    for row in 0..8 {
        for col in 0..8 {
            if grid[row][col] == target {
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

fn square_at(rect: Rect, grid: [[Square; 8]; 8], square: f32, _flip: bool, p: Pos2) -> Option<Square> {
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
            ui.painter()
                .rect_filled(rect, CornerRadius::same(6), bg);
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
                colour,
                role,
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
        assert_eq!(square_at(rect, normal, square, false, pos2(85.0, 5.0)), None);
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
    fn an_illegal_drop_clears_the_selection() {
        let game = Game::new();
        let mut state = BoardState::default();
        state.selected = Some(Square::E2);
        let action = resolve(&game, Square::E2, Square::E5, &mut state);
        assert!(action.is_none());
        assert_eq!(state.selected, None);
    }
}
