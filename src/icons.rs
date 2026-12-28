use eframe::egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, pos2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Book,
    Clock,
    Search,
    Sun,
    Moon,
    Leaf,
    Monitor,
    Pencil,
    Underline,
    Undo,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    Close,
    Minus,
    Plus,
    Maximize,
    Grid,
    Check,
    Warning,
    Sort,
    Refresh,
}

fn pt(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + x * rect.width(),
        rect.top() + y * rect.height(),
    )
}

fn polyline(painter: &Painter, rect: Rect, points: &[(f32, f32)], stroke: Stroke) {
    let mapped: Vec<Pos2> = points.iter().map(|&(x, y)| pt(rect, x, y)).collect();
    painter.line(mapped, stroke);
}

fn arc_points(
    cx: f32,
    cy: f32,
    radius: f32,
    start_deg: f32,
    end_deg: f32,
    steps: usize,
) -> Vec<(f32, f32)> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let angle = (start_deg + (end_deg - start_deg) * t).to_radians();
            (cx + radius * angle.cos(), cy + radius * angle.sin())
        })
        .collect()
}

/// Paints a line icon into `rect`. `width` is the icon stroke thickness in points.
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, width: f32) {
    let stroke = Stroke::new(width, color);
    let thin = Stroke::new((width * 0.8).max(1.0), color);
    let center = rect.center();

    match icon {
        Icon::Book => {
            polyline(
                painter,
                rect,
                &[
                    (0.5, 0.27),
                    (0.33, 0.2),
                    (0.1, 0.25),
                    (0.1, 0.75),
                    (0.33, 0.7),
                    (0.5, 0.77),
                    (0.67, 0.7),
                    (0.9, 0.75),
                    (0.9, 0.25),
                    (0.67, 0.2),
                    (0.5, 0.27),
                ],
                stroke,
            );
            polyline(painter, rect, &[(0.5, 0.27), (0.5, 0.77)], thin);
            polyline(painter, rect, &[(0.2, 0.36), (0.38, 0.34)], thin);
            polyline(painter, rect, &[(0.62, 0.34), (0.8, 0.36)], thin);
        }
        Icon::Clock => {
            let radius = rect.width().min(rect.height()) * 0.37;
            painter.circle_stroke(center, radius, stroke);
            polyline(
                painter,
                rect,
                &[(0.5, 0.27), (0.5, 0.52), (0.68, 0.62)],
                stroke,
            );
        }
        Icon::Search => {
            let c = pt(rect, 0.43, 0.43);
            let radius = rect.width().min(rect.height()) * 0.27;
            painter.circle_stroke(c, radius, stroke);
            polyline(painter, rect, &[(0.64, 0.64), (0.87, 0.87)], stroke);
        }
        Icon::Sun => {
            let radius = rect.width().min(rect.height()) * 0.19;
            painter.circle_stroke(center, radius, stroke);
            for i in 0..8 {
                let angle = (i as f32 * 45.0).to_radians();
                let (s, c) = angle.sin_cos();
                let inner = 0.33;
                let outer = 0.45;
                painter.line_segment(
                    [
                        pt(rect, 0.5 + s * inner, 0.5 - c * inner),
                        pt(rect, 0.5 + s * outer, 0.5 - c * outer),
                    ],
                    stroke,
                );
            }
        }
        Icon::Moon => {
            let pts = arc_points(0.52, 0.5, 0.32, 45.0, 315.0, 16);
            polyline(
                painter,
                rect,
                &pts,
                Stroke::new((width * 1.45).max(1.6), color),
            );
            polyline(painter, rect, &[(0.72, 0.24), (0.72, 0.38)], thin);
            polyline(painter, rect, &[(0.65, 0.31), (0.79, 0.31)], thin);
        }
        Icon::Leaf => {
            let outline = [
                (0.18, 0.82),
                (0.22, 0.6),
                (0.34, 0.38),
                (0.56, 0.22),
                (0.82, 0.17),
                (0.81, 0.42),
                (0.68, 0.66),
                (0.46, 0.79),
                (0.18, 0.82),
            ];
            polyline(painter, rect, &outline, stroke);
            polyline(painter, rect, &[(0.24, 0.76), (0.66, 0.34)], thin);
        }
        Icon::Monitor => {
            let screen = Rect::from_min_max(pt(rect, 0.12, 0.2), pt(rect, 0.88, 0.67));
            painter.rect_stroke(screen, CornerRadius::same(2), stroke, StrokeKind::Middle);
            polyline(painter, rect, &[(0.5, 0.67), (0.5, 0.82)], thin);
            polyline(painter, rect, &[(0.3, 0.83), (0.7, 0.83)], stroke);
        }
        Icon::Pencil => {
            polyline(
                painter,
                rect,
                &[
                    (0.18, 0.82),
                    (0.25, 0.6),
                    (0.65, 0.2),
                    (0.8, 0.35),
                    (0.4, 0.75),
                    (0.18, 0.82),
                ],
                stroke,
            );
            polyline(painter, rect, &[(0.58, 0.27), (0.73, 0.42)], thin);
            polyline(painter, rect, &[(0.25, 0.6), (0.4, 0.75)], thin);
        }
        Icon::Underline => {
            polyline(painter, rect, &[(0.2, 0.3), (0.8, 0.3)], stroke);
            polyline(
                painter,
                rect,
                &[(0.2, 0.69), (0.8, 0.69)],
                Stroke::new((width * 1.7).max(1.8), color),
            );
        }
        Icon::Undo => {
            polyline(
                painter,
                rect,
                &[
                    (0.82, 0.66),
                    (0.78, 0.47),
                    (0.62, 0.34),
                    (0.4, 0.33),
                    (0.24, 0.43),
                ],
                stroke,
            );
            polyline(painter, rect, &[(0.24, 0.43), (0.41, 0.28)], stroke);
            polyline(painter, rect, &[(0.24, 0.43), (0.4, 0.58)], stroke);
        }
        Icon::ChevronLeft => {
            polyline(
                painter,
                rect,
                &[(0.62, 0.22), (0.34, 0.5), (0.62, 0.78)],
                stroke,
            );
        }
        Icon::ChevronRight => {
            polyline(
                painter,
                rect,
                &[(0.38, 0.22), (0.66, 0.5), (0.38, 0.78)],
                stroke,
            );
        }
        Icon::ChevronDown => {
            polyline(
                painter,
                rect,
                &[(0.22, 0.38), (0.5, 0.66), (0.78, 0.38)],
                stroke,
            );
        }
        Icon::Close => {
            polyline(painter, rect, &[(0.24, 0.24), (0.76, 0.76)], stroke);
            polyline(painter, rect, &[(0.76, 0.24), (0.24, 0.76)], stroke);
        }
        Icon::Minus => {
            polyline(painter, rect, &[(0.2, 0.5), (0.8, 0.5)], stroke);
        }
        Icon::Plus => {
            polyline(painter, rect, &[(0.2, 0.5), (0.8, 0.5)], stroke);
            polyline(painter, rect, &[(0.5, 0.2), (0.5, 0.8)], stroke);
        }
        Icon::Maximize => {
            polyline(painter, rect, &[(0.26, 0.74), (0.74, 0.26)], stroke);
            polyline(painter, rect, &[(0.74, 0.26), (0.56, 0.26)], stroke);
            polyline(painter, rect, &[(0.74, 0.26), (0.74, 0.44)], stroke);
            polyline(painter, rect, &[(0.74, 0.74), (0.26, 0.26)], stroke);
            polyline(painter, rect, &[(0.26, 0.26), (0.44, 0.26)], stroke);
            polyline(painter, rect, &[(0.26, 0.26), (0.26, 0.44)], stroke);
        }
        Icon::Grid => {
            for (x, y) in [(0.14, 0.14), (0.55, 0.14), (0.14, 0.55), (0.55, 0.55)] {
                let r = Rect::from_min_max(pt(rect, x, y), pt(rect, x + 0.31, y + 0.31));
                painter.rect_stroke(r, CornerRadius::same(2), stroke, StrokeKind::Middle);
            }
        }
        Icon::Check => {
            polyline(
                painter,
                rect,
                &[(0.2, 0.52), (0.42, 0.72), (0.82, 0.28)],
                stroke,
            );
        }
        Icon::Warning => {
            polyline(
                painter,
                rect,
                &[(0.5, 0.14), (0.9, 0.84), (0.1, 0.84), (0.5, 0.14)],
                stroke,
            );
            polyline(painter, rect, &[(0.5, 0.38), (0.5, 0.6)], stroke);
            painter.circle_filled(pt(rect, 0.5, 0.71), (width * 0.65).max(1.2), color);
        }
        Icon::Sort => {
            polyline(painter, rect, &[(0.14, 0.27), (0.86, 0.27)], stroke);
            polyline(painter, rect, &[(0.14, 0.5), (0.64, 0.5)], stroke);
            polyline(painter, rect, &[(0.14, 0.73), (0.44, 0.73)], stroke);
        }
        Icon::Refresh => {
            let arc = arc_points(0.5, 0.5, 0.31, -55.0, 235.0, 18);
            polyline(painter, rect, &arc, stroke);
            // Arrowhead at the open end (upper-right).
            polyline(
                painter,
                rect,
                &[(0.68, 0.16), (0.82, 0.3), (0.62, 0.36)],
                stroke,
            );
        }
    }
}
