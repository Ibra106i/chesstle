//! Design-token system for the two shipped themes: Graphite and Walnut.
//!
//! Every colour, radius and stroke the application paints comes from
//! [`Theme`]. Each theme has a static diagonal gradient background, hairline
//! bordered surfaces, a green primary action and semantic status colours.
//! No other decorative colours, animations or wood textures.

use egui::Color32;

/// RGBA colour stored as bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    pub const fn from_rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
        }
    }

    pub fn c(self) -> Color32 {
        let [r, g, b, a] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// Linear blend between two token colours, alpha ignored (both opaque).
    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let blend = |a: u8, b: u8| -> u8 {
            (a as f32 + (b as f32 - a as f32) * t)
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Self([
            blend(self.0[0], other.0[0]),
            blend(self.0[1], other.0[1]),
            blend(self.0[2], other.0[2]),
            blend(self.0[3], other.0[3]),
        ])
    }

    /// Same colour with a different alpha.
    pub fn with_alpha(self, a: u8) -> Color32 {
        let [r, g, b, _] = self.0;
        Color32::from_rgba_unmultiplied(r, g, b, a)
    }

    /// True for pure white and any near-white triple (all channels >= 240).
    #[cfg(test)]
    pub fn is_near_white(self) -> bool {
        self.0[0] >= 240 && self.0[1] >= 240 && self.0[2] >= 240
    }
}

/// Monochrome shades for the ten move classifications, in the order of
/// `Classification::ALL`. Kept here so badges, move lists and charts all read
/// the same neutral palette.
pub const CLASS_SHADES: [u8; 10] = [0xF2, 0xDC, 0xE6, 0xC6, 0xB4, 0x9C, 0xCE, 0xD6, 0xA8, 0x88];

/// Classification badge ink and outline colours. They are neutral so every
/// review class keeps its readable disc in both themes.
pub const BADGE_OUTLINE: Color32 = Color32::from_rgb(10, 10, 10);
pub const BADGE_INK_DARK: Color32 = Color32::from_rgb(12, 12, 12);
pub const BADGE_INK_LIGHT: Color32 = Color32::from_rgb(250, 250, 250);

/// Multiplier tint for board and piece textures (pure white = unchanged).
pub const IMAGE_TINT: Color32 = Color32::WHITE;

/// Neutral shade for classification index `index` in [`crate::review::Classification::ALL`].
pub fn class_shade(index: usize) -> Color32 {
    let shade = CLASS_SHADES[index.min(CLASS_SHADES.len() - 1)];
    Color32::from_rgb(shade, shade, shade)
}

/// Shared control metrics on the 8 px spacing grid.
pub const CONTROL_RADIUS: f32 = 10.0;
pub const CARD_PAD: f32 = 16.0;
pub const BUTTON_PAD_X: f32 = 16.0;
pub const BUTTON_PAD_Y: f32 = 8.0;
pub const BUTTON_EDGE: f32 = 2.0;
pub const ICON_BUTTON: f32 = 32.0;
pub const BUTTON_ICON: f32 = 16.0;
pub const BUTTON_ICON_GAP: f32 = 8.0;
pub const CHIP_PAD_X: f32 = 14.0;
pub const CHIP_PAD_Y: f32 = 6.0;
pub const SEGMENT_H: f32 = 32.0;
pub const TABLE_ROW_H: f32 = 64.0;
pub const TABLE_ROW_PAD_X: f32 = 12.0;

/// Floating left rail: 68 px container, inset 8 px from the window edge. The
/// slot is what the content layout reserves; the container floats inside it.
pub const RAIL_W: f32 = 68.0;
pub const RAIL_INSET: f32 = 8.0;
pub const RAIL_SLOT_W: f32 = RAIL_W + 2.0 * RAIL_INSET;
/// Active rail tile and its corner radius (spec: 44–48 px, radius 12–14).
pub const RAIL_TILE: f32 = 46.0;

/// Theme picker preview tiles shared by the Appearance drawer and Settings.
pub const THEME_TILE_H: f32 = 92.0;
pub const THEME_TILE_GAP: f32 = 8.0;
pub const THEME_TILE_PAD: f32 = 10.0;
pub const THEME_TILE_SWATCH_H: f32 = 8.0;
pub const THEME_TILE_BUTTON_H: f32 = 18.0;
pub const THEME_TILE_MIN_W: f32 = 120.0;

/// Side drawer opened by the rail's three-dots button. Every spacing value
/// used by the drawer lives here so the rail and drawer stay in one rhythm.
pub const DRAWER_W: f32 = 268.0;
/// Gap between the rail's right edge and the drawer (matches the rail inset,
/// so the drawer starts where the rail's layout slot ends).
pub const DRAWER_GAP: f32 = RAIL_INSET;
/// Inner padding of the drawer panel around its scroll viewport.
pub const DRAWER_PAD_X: f32 = 10.0;
pub const DRAWER_PAD_Y: f32 = 12.0;
/// Navigation row height and the horizontal padding inside each row.
pub const DRAWER_ROW_H: f32 = 40.0;
pub const DRAWER_ROW_PAD_X: f32 = 12.0;
/// Vertical gap between consecutive rows in a section.
pub const DRAWER_ROW_GAP: f32 = 2.0;
/// Row corner radius on the 0/2/4/6/8 scale.
pub const DRAWER_ROW_RADIUS: f32 = 8.0;
/// Height of a section header row.
pub const DRAWER_HEADER_H: f32 = 24.0;
/// Gap between one section's last row and the next section header.
pub const DRAWER_SECTION_GAP: f32 = 18.0;
/// Padding below the final row so it can scroll fully clear of the edge.
pub const DRAWER_SCROLL_BOTTOM: f32 = 16.0;
/// Scrollbar geometry and minimum handle size.
pub const DRAWER_SCROLLBAR_W: f32 = 5.0;
pub const DRAWER_SCROLLBAR_THIN_W: f32 = 3.0;
pub const DRAWER_SCROLLBAR_MIN_H: f32 = 28.0;
/// Active-entry left marker.
pub const DRAWER_MARKER_W: f32 = 3.0;
pub const DRAWER_MARKER_H: f32 = 18.0;
pub const DRAWER_MARKER_INSET: f32 = 4.0;
/// Drawer slide distance and animation durations (open 180 ms, close 140 ms).
pub const DRAWER_SLIDE: f32 = 24.0;
pub const DRAWER_OPEN_S: f32 = 0.18;
pub const DRAWER_CLOSE_S: f32 = 0.14;
/// Breathing room between the open drawer and the page content it makes room
/// for, so the page header is never covered.
pub const DRAWER_CONTENT_GAP: f32 = 20.0;

/// Live game layout: board-dominant column with 48 px player strips above and
/// below, 12 px gaps, 24 px between column and side panel, and a flexible side
/// panel sized at 28% of the window clamped to 320–460 px.
pub const LIVE_MARGIN_Y: f32 = 12.0;
pub const LIVE_GAP: f32 = 24.0;
pub const LIVE_STRIP_H: f32 = 48.0;
pub const LIVE_STRIP_GAP: f32 = 12.0;
/// Player-strip typography and spacing. The two-line text block is
/// 20 + 2 + 16 = 38 px tall, centered inside the 48 px strip with 5 px above
/// and below, and sits 10 px right of the 36 px avatar.
pub const LIVE_STRIP_NAME_SIZE: f32 = 15.0;
pub const LIVE_STRIP_NAME_LINE_H: f32 = 20.0;
pub const LIVE_STRIP_SUB_SIZE: f32 = 12.0;
pub const LIVE_STRIP_SUB_LINE_H: f32 = 16.0;
/// Vertical gap between the player's name and the rating / strength line.
pub const LIVE_STRIP_LINE_GAP: f32 = 2.0;
pub const LIVE_STRIP_AVATAR_GAP: f32 = 10.0;
pub const LIVE_PANEL_PCT: f32 = 28.0;
pub const LIVE_PANEL_MIN: f32 = 320.0;
pub const LIVE_PANEL_MAX: f32 = 460.0;
pub const LIVE_PANEL_COLLAPSED: f32 = 56.0;
pub const LIVE_BOARD_STEP: f32 = 8.0;
pub const LIVE_AVATAR_PX: f32 = 36.0;
pub const LIVE_CLOCK_W: f32 = 104.0;
pub const LIVE_CLOCK_FONT: f32 = 23.0;
pub const LIVE_COORD_FONT: f32 = 11.5;
pub const LIVE_PANEL_PAD: f32 = 16.0;
pub const LIVE_ACTION_ROW_H: f32 = 44.0;
pub const LIVE_STATUS_H: f32 = 30.0;
pub const LIVE_MOVE_ROW_H: f32 = 26.0;

/// Game Review side panel: one hairline-divided container the same height as
/// the live board column, mirroring the live panel rhythm.
pub const REVIEW_GRAPH_H: f32 = 96.0;
pub const REVIEW_GRAPH_PAD_X: f32 = 10.0;
pub const REVIEW_GRAPH_PAD_Y: f32 = 8.0;
pub const REVIEW_ACC_NUM_SIZE: f32 = 34.0;
pub const REVIEW_ACC_NAME_SIZE: f32 = 11.5;
pub const REVIEW_HEADER_SIZE: f32 = 11.0;
pub const REVIEW_EVAL_SIZE: f32 = 14.0;
pub const REVIEW_SECTION_GAP: f32 = 12.0;
pub const REVIEW_CTRL_ROW_H: f32 = 44.0;
pub const REVIEW_MOVE_ROW_H: f32 = 26.0;
pub const REVIEW_MOVE_ROW_GAP: f32 = 2.0;
pub const REVIEW_QUALITY_HEADER_H: f32 = 14.0;
pub const REVIEW_QUALITY_ROW_H: f32 = 15.5;
pub const REVIEW_MOVE_NUM_W: f32 = 30.0;
pub const REVIEW_MOVE_CELL_PAD: f32 = 5.0;
pub const REVIEW_MOVE_BADGE: f32 = 14.0;
pub const REVIEW_CTRL_GAP: f32 = 4.0;
/// Shared right-side drawer sheet padding and header spacing.
pub const DRAWER_SHEET_PAD: f32 = 18.0;
pub const DRAWER_SHEET_HEADER_GAP: f32 = 10.0;
/// Default sound level (40%) and the longest allowed sound duration.
pub const SOUND_DEFAULT_VOLUME: f32 = 0.4;
pub const SOUND_MAX_MS: u32 = 250;
/// Appearance list row height (56–64 px) and preview tile.
pub const APPEARANCE_ROW_H: f32 = 60.0;
pub const APPEARANCE_TILE: f32 = 44.0;
pub const APPEARANCE_DRAWER_W: f32 = 360.0;
/// Sentinel board id for the monochrome theme's own square colours.
pub const APPEARANCE_DEFAULT_BOARD: &str = "mono";
/// Piece set id that uses the bundled/imported artwork.
pub const APPEARANCE_DEFAULT_PIECE: &str = "cburnett";

/// Home dashboard layout metrics on the 8 px grid.
pub const HOME_MAX_W: f32 = 1200.0;
/// Play column and side column widths (percent of the content width).
pub const HOME_PLAY_PCT: f32 = 28.0;
pub const HOME_SIDE_PCT: f32 = 24.0;
/// Gap between columns and between stacked cards.
pub const HOME_CARD_GAP: f32 = 16.0;
/// Square shared-board thumbnail on the Puzzles, Learn and Review cards.
pub const HOME_THUMB: f32 = 112.0;
pub const HOME_THUMB_GAP: f32 = 16.0;
/// Rating sparkline height.
pub const HOME_SPARK_H: f32 = 56.0;
/// Recent games shown in the Game History table.
pub const HOME_HISTORY_LIMIT: u32 = 10;
/// Game History column widths (the Players column takes the remaining room).
pub const HOME_HISTORY_RESULT_W: f32 = 88.0;
pub const HOME_HISTORY_ACC_W: f32 = 128.0;
pub const HOME_HISTORY_MOVES_W: f32 = 88.0;
pub const HOME_HISTORY_DATE_W: f32 = 104.0;
pub const HOME_HISTORY_COL_GAP: f32 = 16.0;
pub const HOME_HISTORY_MIN_PLAYERS_W: f32 = 160.0;
/// Weekday mark diameter and spacing in the Streak card.
pub const HOME_STREAK_MARK: f32 = 24.0;
pub const HOME_STREAK_MARK_GAP: f32 = 8.0;
/// Header flame glyph size.
pub const HOME_FLAME: f32 = 20.0;
/// Full-width secondary row height in the Play card.
pub const HOME_ROW_BUTTON_H: f32 = 40.0;
/// Play card minute presets.
pub const HOME_PLAY_MINUTES: [u32; 3] = [10, 20, 40];
/// Home typography sizes.
pub const HOME_NAME_SIZE: f32 = 24.0;
pub const HOME_STREAK_SIZE: f32 = 16.0;
pub const HOME_CARD_TITLE_SIZE: f32 = 16.0;
pub const HOME_BODY_SIZE: f32 = 13.0;
pub const HOME_SMALL_SIZE: f32 = 11.0;
pub const HOME_TINY_SIZE: f32 = 10.0;

/// Learn and Puzzles split-panel metrics.
pub const SPLIT_PANEL_RADIUS: f32 = 12.0;
pub const SPLIT_HEADER_ICON: f32 = 32.0;
pub const SPLIT_HEADER_GAP: f32 = 10.0;
pub const SPLIT_TITLE_SIZE: f32 = 20.0;
pub const SPLIT_BODY_SIZE: f32 = 13.0;
pub const SPLIT_SMALL_SIZE: f32 = 11.5;
pub const SPLIT_SECTION_GAP: f32 = 12.0;
pub const SPLIT_AVATAR: f32 = 32.0;
pub const SPLIT_AVATAR_GAP: f32 = 8.0;
pub const SPLIT_BUBBLE_PAD_X: f32 = 12.0;
pub const SPLIT_BUBBLE_PAD_Y: f32 = 8.0;
pub const SPLIT_BUBBLE_RADIUS: f32 = 10.0;
pub const SPLIT_BUBBLE_LINE: f32 = 17.0;
pub const SPLIT_FOOTER_H: f32 = 40.0;
pub const SPLIT_FOOTER_GAP: f32 = 12.0;
pub const SPLIT_SECTION_H: f32 = 18.0;
pub const SPLIT_LIST_BTN: f32 = 40.0;
pub const PATH_NODE: f32 = 44.0;
pub const PATH_NODE_RADIUS: f32 = 12.0;
pub const PATH_NODE_ICON: f32 = 22.0;
pub const PATH_ROW_H: f32 = 60.0;
pub const PATH_AMP: f32 = 52.0;
pub const PATH_LINE_W: f32 = 2.0;
pub const PATH_LABEL_SIZE: f32 = 12.0;
pub const PATH_LABEL_GAP: f32 = 10.0;
pub const PATH_EDGE_PAD: f32 = 24.0;
pub const PATH_RING_W: f32 = 2.0;
pub const PATH_NODE_STATE_GAP: f32 = 2.0;
pub const PUZZLE_CHIP_H: f32 = 32.0;
pub const PUZZLE_MARK: f32 = 20.0;
pub const PUZZLE_MARK_GAP: f32 = 4.0;
pub const PUZZLE_MARK_ICON: f32 = 12.0;
pub const PUZZLE_PROGRESS_H: f32 = 6.0;
pub const PUZZLE_BOARD_PAD: f32 = 0.0;
pub const PUZZLE_STAT_H: f32 = 28.0;
pub const PUZZLE_STAT_PAD_X: f32 = 10.0;
pub const PUZZLE_STAT_ICON: f32 = 14.0;
pub const PUZZLE_STAT_ICON_GAP: f32 = 6.0;
pub const PUZZLE_STAT_SIZE: f32 = 12.0;
pub const PUZZLE_STAT_GAP: f32 = 8.0;
pub const PUZZLE_FOOTER_GAP: f32 = 8.0;
pub const PUZZLE_CTRL_H: f32 = 36.0;
pub const PUZZLE_CTRL_GAP: f32 = 6.0;
pub const PUZZLE_SECTION_GAP: f32 = 10.0;

/// Accounts & Import game archive metrics.
pub const ARCHIVE_ROW_H: f32 = 96.0;
pub const ARCHIVE_ROW_GAP: f32 = 8.0;
pub const ARCHIVE_ROW_PAD_X: f32 = 12.0;
pub const ARCHIVE_THUMB: f32 = 72.0;
pub const ARCHIVE_THUMB_GAP: f32 = 12.0;
pub const ARCHIVE_RESULT_W: f32 = 128.0;
pub const ARCHIVE_DATE_W: f32 = 92.0;
pub const ARCHIVE_CHECK_W: f32 = 28.0;
pub const ARCHIVE_PLAYER_SIZE: f32 = 13.0;
pub const ARCHIVE_META_SIZE: f32 = 11.5;
pub const ARCHIVE_SMALL_SIZE: f32 = 10.5;
pub const ARCHIVE_LINE_H: f32 = 18.0;
pub const ARCHIVE_LINE_GAP: f32 = 2.0;
pub const ARCHIVE_FILTER_H: f32 = 36.0;
pub const ARCHIVE_FILTER_GAP: f32 = 8.0;
pub const ARCHIVE_ACTION_BAR_H: f32 = 48.0;
pub const ARCHIVE_PROGRESS_H: f32 = 4.0;
pub const ARCHIVE_SQ: f32 = 14.0;
pub const ARCHIVE_SQ_GAP: f32 = 6.0;
pub const ARCHIVE_TOP_ROW_H: f32 = 44.0;
pub const ARCHIVE_RESULT_ICON: f32 = 18.0;
pub const ARCHIVE_SORT_W: f32 = 150.0;
pub const ARCHIVE_SEARCH_W: f32 = 220.0;
pub const ARCHIVE_SOURCE_W: f32 = 136.0;
pub const ARCHIVE_TIME_W: f32 = 112.0;
pub const ARCHIVE_BUFFER_ROWS: usize = 4;
pub const ARCHIVE_REPLAY_BATCH: usize = 12;
pub const ARCHIVE_CARD_GAP: f32 = 12.0;

/// Side panel width: 28% of the window clamped to 320–460 px.
pub fn live_panel_width(window_w: f32) -> f32 {
    (window_w * LIVE_PANEL_PCT / 100.0).clamp(LIVE_PANEL_MIN, LIVE_PANEL_MAX)
}

/// The single board-size function for every full-size board in the app.
///
/// Sized from the window height first (two 48 px player strips, two 12 px
/// gaps and two 12 px margins), rounded down to an 8 px step. If the full
/// side panel would make the board smaller than that, the panel collapses to
/// icons so the board keeps its full size; only when even an icon panel
/// cannot fit does the board shrink.
pub fn board_side(window_w: f32, window_h: f32) -> f32 {
    let vertical =
        (window_h - 2.0 * LIVE_STRIP_H - 2.0 * LIVE_STRIP_GAP - 2.0 * LIVE_MARGIN_Y).max(0.0);
    let target = (vertical / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP;
    let panel = live_panel_width(window_w);
    let room_full = window_w - RAIL_SLOT_W - panel - 2.0 * LIVE_GAP;
    if room_full >= target {
        return target;
    }
    let room_collapsed = window_w - RAIL_SLOT_W - LIVE_PANEL_COLLAPSED - 2.0 * LIVE_GAP;
    let board = room_collapsed.min(target).max(0.0);
    (board / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP
}

/// The same shared [`board_side`], capped to the room a card layout gives it.
///
/// Screens with their own multi-column card layout call this rather than
/// inventing a fourth clamp; the result stays on the same 8 px step.
pub fn fit_board_side(window_w: f32, window_h: f32, max_w: f32, max_h: f32) -> f32 {
    let target = board_side(window_w, window_h);
    let cap = max_w.min(max_h).max(0.0);
    let side = target.min(cap);
    (side / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP
}

/// Resolve the full-bleed game geometry for a window: the shared
/// [`board_side`] plus the side-panel width and whether it collapses.
/// Returns `(board_side, panel_width, panel_collapsed)`.
pub fn live_layout(window_w: f32, window_h: f32) -> (f32, f32, bool) {
    let board = board_side(window_w, window_h);
    let panel = live_panel_width(window_w);
    let vertical =
        (window_h - 2.0 * LIVE_STRIP_H - 2.0 * LIVE_STRIP_GAP - 2.0 * LIVE_MARGIN_Y).max(0.0);
    let target = (vertical / LIVE_BOARD_STEP).floor() * LIVE_BOARD_STEP;
    let room_full = window_w - RAIL_SLOT_W - panel - 2.0 * LIVE_GAP;
    if room_full >= target {
        (board, panel, false)
    } else {
        (board, LIVE_PANEL_COLLAPSED, true)
    }
}

/// The two shipped interface themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ThemeKind {
    #[default]
    Graphite,
    Walnut,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 2] = [ThemeKind::Graphite, ThemeKind::Walnut];

    pub fn key(self) -> &'static str {
        match self {
            Self::Graphite => "graphite",
            Self::Walnut => "walnut",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Walnut => "Walnut",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "graphite" => Some(Self::Graphite),
            "walnut" => Some(Self::Walnut),
            _ => None,
        }
    }

    pub fn theme(self) -> Theme {
        match self {
            Self::Graphite => Theme::graphite(),
            Self::Walnut => Theme::walnut(),
        }
    }
}

/// Semantic design tokens for one shipped theme.
///
/// Every colour the application paints comes from [`Theme`]. The two shipped
/// themes are Graphite (default) and Walnut: both use the same green primary,
/// semantic status colours, silver rail ring and neutral classification
/// shades, over their own static background gradient and surface steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub kind: ThemeKind,
    pub name: String,
    /// Static diagonal background gradient (top-left to bottom-right).
    pub bg: Rgba,
    pub bg_to: Rgba,
    /// Surface, raised surface and raised hover.
    pub surface: Rgba,
    pub surface_2: Rgba,
    pub surface_3: Rgba,
    /// Floating rail surface.
    pub rail_surface: Rgba,
    /// Hairline borders on surfaces and controls.
    pub border: Rgba,
    /// Secondary button fill and its 1 px outline (normal and hover).
    pub secondary: Rgba,
    pub secondary_border: Rgba,
    pub secondary_border_hover: Rgba,
    /// 1 px top-edge highlight allowed on raised surfaces and the rail.
    pub top_highlight: Rgba,
    /// Primary (green) action tokens.
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_deep: Rgba,
    /// Darker 2 px bottom border under the green primary button.
    pub accent_edge: Rgba,
    pub accent_highlight: Rgba,
    pub text: Rgba,
    pub text_dim: Rgba,
    /// Board square tokens (the selected Lichess board overrides these).
    pub board_light: Rgba,
    pub board_dark: Rgba,
    pub highlight: Rgba,
    pub highlight_selected: Rgba,
    /// Polished-silver chrome ring around the active rail tile.
    pub ring_bright: Rgba,
    pub ring_dim: Rgba,
    /// Semantic status colours: success, neutral/draw, danger.
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
    /// Neutral classification shades for the ten review classes.
    pub class: [Rgba; 10],
    /// Card corner radius in points (12 px).
    pub radius: f32,
    /// Rail container and active-tile corner radii.
    pub rail_radius: f32,
    pub tile_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self::graphite()
    }
}

impl Theme {
    fn build(kind: ThemeKind) -> Self {
        let grey = |v: u8| Rgba::rgb(v, v, v);
        let shared_accent = Rgba::rgb(0x78, 0xA8, 0x44);
        let shared_accent_hover = Rgba::rgb(0x88, 0xB9, 0x54);
        let shared_accent_pressed = Rgba::rgb(0x66, 0x94, 0x37);
        let shared_accent_edge = Rgba::rgb(0x4A, 0x6B, 0x28);
        let shared_focus = Rgba::rgb(0xA9, 0xD0, 0x7A);
        let shared_success = Rgba::rgb(0x78, 0xA8, 0x44);
        let shared_neutral = Rgba::rgb(0x9C, 0x9A, 0x94);
        // Silver stays silver in both themes so the active rail ring reads the
        // same on graphite and walnut.
        let ring_bright = grey(0xF2);
        let ring_dim = Rgba::rgb(0xB0, 0xB3, 0xB8);
        let class = std::array::from_fn(|i| grey(CLASS_SHADES[i]));
        match kind {
            ThemeKind::Graphite => Self {
                kind,
                name: "Graphite".into(),
                bg: Rgba::rgb(0x0A, 0x0A, 0x0B),
                bg_to: Rgba::rgb(0x1C, 0x1D, 0x20),
                surface: Rgba::rgb(0x14, 0x15, 0x17),
                surface_2: Rgba::rgb(0x1A, 0x1B, 0x1E),
                surface_3: Rgba::rgb(0x22, 0x24, 0x29),
                rail_surface: Rgba::rgb(0x0F, 0x10, 0x12),
                border: Rgba::rgb(0x2C, 0x2D, 0x31),
                secondary: Rgba::rgb(0x1A, 0x1B, 0x1E),
                secondary_border: Rgba::rgb(0x2C, 0x2D, 0x31),
                secondary_border_hover: Rgba::rgb(0x4A, 0x4C, 0x52),
                top_highlight: Rgba::from_rgba(255, 255, 255, 14),
                accent: shared_accent,
                accent_hover: shared_accent_hover,
                accent_deep: shared_accent_pressed,
                accent_edge: shared_accent_edge,
                accent_highlight: shared_focus,
                text: Rgba::rgb(0xE6, 0xE6, 0xE6),
                text_dim: Rgba::rgb(0x8A, 0x8B, 0x90),
                board_light: Rgba::rgb(0xB9, 0xBB, 0xC0),
                board_dark: Rgba::rgb(0x5B, 0x5D, 0x63),
                highlight: Rgba::from_rgba(0xE6, 0xE6, 0xE6, 42),
                highlight_selected: Rgba::from_rgba(0xE6, 0xE6, 0xE6, 78),
                ring_bright,
                ring_dim,
                good: shared_success,
                warn: shared_neutral,
                // Adjusted from #C75A4A for 4.5:1 text contrast on raised
                // graphite surfaces.
                bad: Rgba::rgb(0xD4, 0x66, 0x5A),
                class,
                radius: 12.0,
                rail_radius: 22.0,
                tile_radius: 13.0,
            },
            ThemeKind::Walnut => Self {
                kind,
                name: "Walnut".into(),
                bg: Rgba::rgb(0x2A, 0x1D, 0x15),
                bg_to: Rgba::rgb(0x3E, 0x2D, 0x22),
                surface: Rgba::rgb(0x33, 0x25, 0x1B),
                surface_2: Rgba::rgb(0x3C, 0x2C, 0x20),
                surface_3: Rgba::rgb(0x47, 0x34, 0x27),
                rail_surface: Rgba::rgb(0x2A, 0x1E, 0x16),
                border: Rgba::rgb(0x52, 0x40, 0x2F),
                secondary: Rgba::rgb(0x3C, 0x2C, 0x20),
                secondary_border: Rgba::rgb(0x52, 0x40, 0x2F),
                secondary_border_hover: Rgba::rgb(0x6E, 0x58, 0x41),
                top_highlight: Rgba::from_rgba(255, 240, 225, 12),
                accent: shared_accent,
                accent_hover: shared_accent_hover,
                accent_deep: shared_accent_pressed,
                accent_edge: shared_accent_edge,
                accent_highlight: shared_focus,
                text: Rgba::rgb(0xF1, 0xEA, 0xE2),
                text_dim: Rgba::rgb(0xB7, 0xA8, 0x96),
                board_light: Rgba::rgb(0xB9, 0xBB, 0xC0),
                board_dark: Rgba::rgb(0x5B, 0x5D, 0x63),
                highlight: Rgba::from_rgba(0xF1, 0xEA, 0xE2, 42),
                highlight_selected: Rgba::from_rgba(0xF1, 0xEA, 0xE2, 78),
                ring_bright,
                ring_dim,
                good: shared_success,
                warn: shared_neutral,
                // Lighter than Graphite's danger so it clears 4.5:1 on the
                // warmer walnut raised surfaces.
                bad: Rgba::rgb(0xE5, 0x8A, 0x7C),
                class,
                radius: 12.0,
                rail_radius: 22.0,
                tile_radius: 13.0,
            },
        }
    }

    pub fn graphite() -> Self {
        Self::build(ThemeKind::Graphite)
    }

    pub fn walnut() -> Self {
        Self::build(ThemeKind::Walnut)
    }

    /// Compatibility alias: the default theme is Graphite.
    pub fn mono() -> Self {
        Self::graphite()
    }

    /// Dark text/icons on the green primary button.
    pub fn on_accent(&self) -> Color32 {
        Color32::from_rgb(0x0F, 0x1A, 0x08)
    }

    /// Paint the static diagonal background gradient. No cursor influence,
    /// no animation, no texture: four vertices and two triangles.
    pub fn paint_background(&self, _ctx: &egui::Context, painter: &egui::Painter, rect: egui::Rect) {
        let mid = self.bg.mix(self.bg_to, 0.5);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(rect.left_top(), self.bg.c());
        mesh.colored_vertex(rect.right_top(), mid.c());
        mesh.colored_vertex(rect.left_bottom(), mid.c());
        mesh.colored_vertex(rect.right_bottom(), self.bg_to.c());
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(mesh));
    }

    /// Push the theme into egui so stock widgets respect the flat tokens.
    pub fn apply(&self, ctx: &egui::Context) {
        ctx.set_theme(egui::ThemePreference::Dark);

        let mut visuals = egui::Visuals::dark();
        visuals.override_text_color = Some(self.text.c());
        visuals.panel_fill = self.bg.c();
        visuals.window_fill = self.surface_2.c();
        visuals.extreme_bg_color = self.bg.c();
        visuals.faint_bg_color = self.surface_2.c();
        visuals.selection.bg_fill = self.accent.with_alpha(64);
        visuals.selection.stroke = egui::Stroke::new(1.0, self.accent.c());
        visuals.hyperlink_color = self.accent_highlight.c();
        visuals.widgets.noninteractive.bg_fill = self.surface.c();
        visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, self.border.c());
        visuals.widgets.inactive.bg_fill = self.surface.c();
        visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, self.border.c());
        visuals.widgets.hovered.bg_fill = self.surface_3.c();
        visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, self.secondary_border_hover.c());
        visuals.widgets.active.bg_fill = self.accent.with_alpha(32);
        visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, self.accent.c());
        visuals.window_corner_radius = egui::CornerRadius::same(self.radius as u8);
        visuals.window_stroke = egui::Stroke::new(1.0, self.border.c());
        visuals.window_shadow = egui::epaint::Shadow::NONE;
        visuals.popup_shadow = egui::epaint::Shadow::NONE;
        let control_radius = egui::CornerRadius::same(CONTROL_RADIUS as u8);
        visuals.widgets.noninteractive.corner_radius = control_radius;
        visuals.widgets.inactive.corner_radius = control_radius;
        visuals.widgets.hovered.corner_radius = control_radius;
        visuals.widgets.active.corner_radius = control_radius;
        visuals.widgets.open.corner_radius = control_radius;

        ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Light, visuals);

        ctx.all_styles_mut(|style| {
            style.spacing.item_spacing = egui::vec2(8.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 8.0);
            style.animation_time = 0.0;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Rgba, Theme, ThemeKind};

    fn channel(v: u8) -> f32 {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Rgba) -> f32 {
        0.2126 * channel(c.0[0]) + 0.7152 * channel(c.0[1]) + 0.0722 * channel(c.0[2])
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    fn assert_pairs(theme: &Theme) {
        let pairs: Vec<(&str, Rgba, Rgba)> = vec![
            ("text on bg", theme.text, theme.bg),
            ("text on bg_to", theme.text, theme.bg_to),
            ("text on surface", theme.text, theme.surface),
            ("text on raised", theme.text, theme.surface_2),
            ("text on raised hover", theme.text, theme.surface_3),
            ("muted on bg", theme.text_dim, theme.bg),
            ("muted on bg_to", theme.text_dim, theme.bg_to),
            ("muted on surface", theme.text_dim, theme.surface),
            ("muted on raised", theme.text_dim, theme.surface_2),
            ("muted on raised hover", theme.text_dim, theme.surface_3),
            ("primary label on primary", Rgba::rgb(0x0F, 0x1A, 0x08), theme.accent),
            ("primary label on hover", Rgba::rgb(0x0F, 0x1A, 0x08), theme.accent_hover),
            ("primary label on pressed", Rgba::rgb(0x0F, 0x1A, 0x08), theme.accent_deep),
            ("success on raised", theme.good, theme.surface_2),
            ("neutral on raised", theme.warn, theme.surface_2),
            ("danger on raised", theme.bad, theme.surface_2),
        ];
        for (label, fg, bg) in pairs {
            let ratio = contrast(fg, bg);
            assert!(
                ratio >= 4.5,
                "{} [{}]: {} on {} contrast {:.2} < 4.5",
                theme.name,
                label,
                fg.to_hex(),
                bg.to_hex(),
                ratio
            );
        }
    }

    #[test]
    fn both_themes_meet_text_contrast_requirements() {
        for kind in ThemeKind::ALL {
            let theme = kind.theme();
            assert_eq!(theme.kind, kind);
            assert_eq!(theme.name, kind.label());
            assert_pairs(&theme);
        }
    }

    #[test]
    fn theme_tokens_match_the_shared_palette() {
        let graphite = Theme::graphite();
        assert_eq!(graphite.bg, Rgba::rgb(0x0A, 0x0A, 0x0B));
        assert_eq!(graphite.bg_to, Rgba::rgb(0x1C, 0x1D, 0x20));
        assert_eq!(graphite.surface, Rgba::rgb(0x14, 0x15, 0x17));
        assert_eq!(graphite.surface_2, Rgba::rgb(0x1A, 0x1B, 0x1E));
        assert_eq!(graphite.border, Rgba::rgb(0x2C, 0x2D, 0x31));
        assert_eq!(graphite.text, Rgba::rgb(0xE6, 0xE6, 0xE6));
        assert_eq!(graphite.text_dim, Rgba::rgb(0x8A, 0x8B, 0x90));
        assert_eq!(graphite.accent, Rgba::rgb(0x78, 0xA8, 0x44));
        assert_eq!(graphite.accent_hover, Rgba::rgb(0x88, 0xB9, 0x54));
        assert_eq!(graphite.accent_deep, Rgba::rgb(0x66, 0x94, 0x37));
        assert_eq!(graphite.accent_highlight, Rgba::rgb(0xA9, 0xD0, 0x7A));
        assert_eq!(graphite.on_accent(), egui::Color32::from_rgb(0x0F, 0x1A, 0x08));

        let walnut = Theme::walnut();
        assert_eq!(walnut.bg, Rgba::rgb(0x2A, 0x1D, 0x15));
        assert_eq!(walnut.bg_to, Rgba::rgb(0x3E, 0x2D, 0x22));
        assert_eq!(walnut.surface, Rgba::rgb(0x33, 0x25, 0x1B));
        assert_eq!(walnut.surface_2, Rgba::rgb(0x3C, 0x2C, 0x20));
        assert_eq!(walnut.border, Rgba::rgb(0x52, 0x40, 0x2F));
        assert_eq!(walnut.text, Rgba::rgb(0xF1, 0xEA, 0xE2));
        assert_eq!(walnut.text_dim, Rgba::rgb(0xB7, 0xA8, 0x96));
        assert_eq!(walnut.rail_surface, Rgba::rgb(0x2A, 0x1E, 0x16));
        assert_eq!(graphite.radius, 12.0);
        assert_eq!(walnut.radius, 12.0);
        assert_eq!(graphite.ring_bright, walnut.ring_bright);
        assert_eq!(graphite.ring_dim, walnut.ring_dim);
    }

    #[test]
    fn default_theme_is_graphite_and_keys_round_trip() {
        assert_eq!(ThemeKind::default(), ThemeKind::Graphite);
        assert_eq!(Theme::default(), Theme::graphite());
        for kind in ThemeKind::ALL {
            assert_eq!(ThemeKind::from_key(kind.key()), Some(kind));
        }
        assert_eq!(ThemeKind::from_key("unknown"), None);
    }

    #[test]
    fn live_layout_keeps_boards_large_at_reference_sizes() {
        let (board, panel, collapsed) = super::live_layout(1818.0, 1075.0);
        assert_eq!(board % 8.0, 0.0);
        assert!(board >= 880.0, "board {board} must be at least 880 px");
        assert_eq!(panel, super::LIVE_PANEL_MAX);
        assert!(!collapsed);

        let (board, panel, collapsed) = super::live_layout(1366.0, 768.0);
        assert_eq!(board % 8.0, 0.0);
        assert!(board >= 600.0, "board {board} must be at least 600 px");
        assert!((320.0..=460.0).contains(&panel));
        assert!(!collapsed);
    }

    #[test]
    fn board_side_is_identical_for_live_and_review_at_three_window_sizes() {
        for (w, h) in [(1366.0, 768.0), (1818.0, 1075.0), (1859.0, 1128.0)] {
            let (live_board, _, _) = super::live_layout(w, h);
            let review_board = super::board_side(w, h);
            assert_eq!(live_board, review_board, "live and review must share board size");
            assert_eq!(review_board % 8.0, 0.0, "board must be a multiple of 8 px");
        }
        assert!(super::board_side(1818.0, 1075.0) >= 880.0);
        assert!(super::board_side(1859.0, 1128.0) >= 880.0);
        assert!(super::board_side(1366.0, 768.0) >= 600.0);
    }

    #[test]
    fn live_layout_collapses_panel_before_shrinking_the_board() {
        let (board, panel, collapsed) = super::live_layout(1350.0, 1075.0);
        assert_eq!(board, 928.0);
        assert_eq!(panel, super::LIVE_PANEL_COLLAPSED);
        assert!(collapsed);

        let (board, panel, collapsed) = super::live_layout(1000.0, 1075.0);
        assert!(board < 928.0);
        assert_eq!(board % 8.0, 0.0);
        assert_eq!(panel, super::LIVE_PANEL_COLLAPSED);
        assert!(collapsed);
    }

    #[test]
    fn theme_apply_disables_egui_animations() {
        let ctx = egui::Context::default();
        Theme::graphite().apply(&ctx);
        assert_eq!(ctx.style_of(egui::Theme::Dark).animation_time, 0.0);
        assert_eq!(ctx.style_of(egui::Theme::Light).animation_time, 0.0);
    }
}
