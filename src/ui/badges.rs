//! Vector classification badges shared by the board, move lists, key moments
//! and the live coach. Every mark is drawn with painter shapes, never font
//! glyphs, so it renders identically on every platform and scales with HiDPI.

use egui::{Color32, Painter, Pos2, Response, Sense, Stroke, Ui, pos2, vec2};

use crate::review::Classification;

pub const OUTLINE: Color32 = Color32::from_rgb(10, 10, 10);

pub fn colour(class: Classification) -> Color32 {
    // The theme is monochrome: every class gets a neutral shade, never a
    // saturated accent colour.
    let index = Classification::ALL
        .iter()
        .position(|c| *c == class)
        .unwrap_or(0);
    let shade = crate::theme::CLASS_SHADES[index.min(crate::theme::CLASS_SHADES.len() - 1)];
    Color32::from_rgb(shade, shade, shade)
}

pub fn with_alpha(colour: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), alpha)
}

fn ink_for(fill: Color32) -> Color32 {
    let luminance = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if luminance > 150.0 {
        Color32::from_rgb(12, 12, 12)
    } else {
        Color32::from_rgb(250, 250, 250)
    }
}

fn exclamation(painter: &Painter, c: Pos2, r: f32, dx: f32, ink: Color32) {
    let x = c.x + dx * r;
    painter.line_segment(
        [pos2(x, c.y - r * 0.62), pos2(x, c.y + r * 0.12)],
        Stroke::new(r * 0.30, ink),
    );
    painter.circle_filled(pos2(x, c.y + r * 0.48), r * 0.17, ink);
}

fn question(painter: &Painter, c: Pos2, r: f32, dx: f32, ink: Color32) {
    let x = c.x + dx * r;
    let pts = vec![
        pos2(x - r * 0.28, c.y - r * 0.32),
        pos2(x - r * 0.06, c.y - r * 0.56),
        pos2(x + r * 0.30, c.y - r * 0.42),
        pos2(x + r * 0.26, c.y - r * 0.12),
        pos2(x, c.y + r * 0.10),
        pos2(x, c.y + r * 0.24),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(r * 0.20, ink)));
    painter.circle_filled(pos2(x, c.y + r * 0.50), r * 0.16, ink);
}

fn check(painter: &Painter, c: Pos2, r: f32, ink: Color32, width_scale: f32) {
    let pts = vec![
        pos2(c.x - r * 0.48, c.y + r * 0.04),
        pos2(c.x - r * 0.12, c.y + r * 0.40),
        pos2(c.x + r * 0.50, c.y - r * 0.42),
    ];
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(r * 0.28 * width_scale, ink),
    ));
}

fn star(painter: &Painter, c: Pos2, r: f32, ink: Color32) {
    let outer = r * 0.68;
    let inner = r * 0.30;
    for k in 0..5 {
        let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::TAU / 5.0;
        let left = a - std::f32::consts::TAU / 10.0;
        let right = a + std::f32::consts::TAU / 10.0;
        let tip = c + vec2(a.cos(), a.sin()) * outer;
        let l = c + vec2(left.cos(), left.sin()) * inner;
        let rr = c + vec2(right.cos(), right.sin()) * inner;
        painter.add(egui::Shape::convex_polygon(
            vec![c, l, tip, rr],
            ink,
            Stroke::NONE,
        ));
    }
    // A small dark centre so the five spikes read as a star rather than a blob.
    painter.circle_filled(c, r * 0.11, OUTLINE);
}

fn book(painter: &Painter, c: Pos2, r: f32, ink: Color32, fill: Color32) {
    let left = vec![
        pos2(c.x - r * 0.52, c.y - r * 0.34),
        pos2(c.x - r * 0.08, c.y - r * 0.46),
        pos2(c.x - r * 0.08, c.y + r * 0.44),
        pos2(c.x - r * 0.52, c.y + r * 0.32),
    ];
    let right = vec![
        pos2(c.x + r * 0.52, c.y - r * 0.34),
        pos2(c.x + r * 0.08, c.y - r * 0.46),
        pos2(c.x + r * 0.08, c.y + r * 0.44),
        pos2(c.x + r * 0.52, c.y + r * 0.32),
    ];
    painter.add(egui::Shape::convex_polygon(left, ink, Stroke::NONE));
    painter.add(egui::Shape::convex_polygon(right, ink, Stroke::NONE));
    painter.line_segment(
        [pos2(c.x, c.y - r * 0.46), pos2(c.x, c.y + r * 0.44)],
        Stroke::new(r * 0.12, fill),
    );
}

/// Paint a classification badge centred on `centre` with the given diameter.
/// `scale` animates the pop-in (0.6 to 1.0); the outline stays 2 px.
pub fn paint_badge(
    painter: &Painter,
    centre: Pos2,
    diameter: f32,
    class: Classification,
    scale: f32,
) {
    let r = (diameter * 0.5 * scale).max(1.0);
    let fill = colour(class);
    painter.circle_filled(centre, r, fill);
    painter.circle_stroke(centre, r, Stroke::new(2.0, OUTLINE));
    let ink = ink_for(fill);
    match class {
        Classification::Brilliant => {
            exclamation(painter, centre, r, -0.20, ink);
            exclamation(painter, centre, r, 0.20, ink);
        }
        Classification::Great => exclamation(painter, centre, r, 0.0, ink),
        Classification::Best => star(painter, centre, r, ink),
        Classification::Excellent => check(painter, centre, r, ink, 1.0),
        Classification::Good => check(painter, centre, r, ink, 0.62),
        Classification::Book => book(painter, centre, r, ink, fill),
        Classification::Inaccuracy => {
            question(painter, centre, r, -0.18, ink);
            exclamation(painter, centre, r, 0.28, ink);
        }
        Classification::Mistake => question(painter, centre, r, 0.0, ink),
        Classification::Miss => {
            painter.line_segment(
                [
                    pos2(centre.x - r * 0.40, centre.y - r * 0.40),
                    pos2(centre.x + r * 0.40, centre.y + r * 0.40),
                ],
                Stroke::new(r * 0.28, ink),
            );
            painter.line_segment(
                [
                    pos2(centre.x + r * 0.40, centre.y - r * 0.40),
                    pos2(centre.x - r * 0.40, centre.y + r * 0.40),
                ],
                Stroke::new(r * 0.28, ink),
            );
        }
        Classification::Blunder => {
            question(painter, centre, r, -0.22, ink);
            question(painter, centre, r, 0.24, ink);
        }
    }
}

/// Allocate a standalone vector badge for move lists and cards.
pub fn badge(ui: &mut Ui, class: Classification, diameter: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    paint_badge(ui.painter(), rect.center(), diameter, class, 1.0);
    response
}

/// Badge diameter on the board: clamp(0.40 × square, 22, 44).
pub fn board_diameter(square: f32) -> f32 {
    (square * 0.40).clamp(22.0, 44.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Id, LayerId, Order, RawInput};

    fn shapes_for(class: Classification) -> Vec<egui::Shape> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_pass(RawInput::default(), |ctx| {
            let painter =
                ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("badge-test")));
            paint_badge(&painter, pos2(100.0, 100.0), 32.0, class, 1.0);
        });
        let shapes = std::mem::take(&mut output.shapes)
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect();
        output.drop_without_applying_deltas();
        shapes
    }

    #[test]
    fn badge_diameter_scales_with_square_and_clamps() {
        assert_eq!(board_diameter(40.0), 22.0);
        assert_eq!(board_diameter(55.0), 22.0);
        assert_eq!(board_diameter(70.0), 28.0);
        assert_eq!(board_diameter(100.0), 40.0);
        assert_eq!(board_diameter(110.0), 44.0);
        assert_eq!(board_diameter(160.0), 44.0);
    }

    #[test]
    fn badge_colours_are_monochrome_and_match_the_theme_shades() {
        let theme = crate::theme::Theme::mono();
        for (index, class) in Classification::ALL.iter().enumerate() {
            let c = colour(*class);
            assert_eq!(c.r(), c.g(), "classification badge must be neutral grey");
            assert_eq!(c.g(), c.b(), "classification badge must be neutral grey");
            let token = theme.class[index].c();
            assert_eq!((c.r(), c.g(), c.b()), (token.r(), token.g(), token.b()));
        }
        assert_eq!(with_alpha(colour(Classification::Brilliant), 140).a(), 140);
    }

    #[test]
    fn every_class_paints_vector_shapes_with_an_outlined_coloured_disc() {
        let mut counts = Vec::new();
        for class in Classification::ALL {
            let shapes = shapes_for(class);
            assert!(
                shapes
                    .iter()
                    .all(|shape| !matches!(shape, egui::Shape::Text(_))),
                "{} used a font glyph instead of vector shapes",
                class.label()
            );
            let mut fill_found = false;
            let mut outline_found = false;
            for shape in &shapes {
                if let egui::Shape::Circle(circle) = shape {
                    if circle.fill == colour(class) && (circle.radius - 16.0).abs() < 0.01 {
                        fill_found = true;
                    }
                    if circle.stroke.color == OUTLINE && (circle.stroke.width - 2.0).abs() < 0.01 {
                        outline_found = true;
                    }
                }
            }
            assert!(fill_found, "{} missing class-coloured disc", class.label());
            assert!(outline_found, "{} missing 2px dark outline", class.label());
            counts.push((class, shapes.len()));
        }
        // Distinct glyphs mean distinct shape counts for several classes.
        let count = |c: Classification| counts.iter().find(|(k, _)| *k == c).unwrap().1;
        assert!(count(Classification::Brilliant) > count(Classification::Great));
        assert!(count(Classification::Best) >= 7);
        assert_eq!(count(Classification::Miss), 4);
        assert_eq!(count(Classification::Book), 5);
    }
}
