use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Layout, Painter, Rect, Response,
    Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::icons::{Icon, paint_icon};
use crate::theme::{Palette, bold_family};

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn text_width(painter: &Painter, text: &str, font: &FontId) -> f32 {
    painter
        .layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
}

pub fn ellipsize(painter: &Painter, text: &str, font: &FontId, max_width: f32) -> String {
    if text_width(painter, text, font) <= max_width {
        return text.to_string();
    }
    let mut out = String::new();
    for ch in text.chars() {
        let mut candidate = out.clone();
        candidate.push(ch);
        candidate.push('…');
        if text_width(painter, &candidate, font) > max_width {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

pub fn child_ui(ui: &mut Ui, rect: Rect, layout: Layout) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect).layout(layout))
}

pub fn paint_page_shadow(painter: &Painter, rect: Rect, radius: u8) {
    painter.rect_filled(
        rect.translate(vec2(0.0, 2.0)).expand(1.0),
        CornerRadius::same(radius.saturating_add(1)),
        Color32::from_black_alpha(28),
    );
    painter.rect_filled(
        rect.translate(vec2(0.0, 6.0)).expand(5.0),
        CornerRadius::same(radius.saturating_add(5)),
        Color32::from_black_alpha(14),
    );
}

fn button_feedback(response: Response, tooltip: &str, enabled: bool, cursor: CursorIcon) -> bool {
    let clicked = enabled && response.clicked();
    let response = if enabled {
        response.on_hover_cursor(cursor)
    } else {
        response
    };
    let _ = response.on_hover_text(tooltip);
    clicked
}

pub fn icon_button(
    ui: &mut Ui,
    pal: &Palette,
    size: f32,
    icon: Icon,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), pal.accent_soft);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, pal.accent),
            StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), pal.hover);
    }
    let fg = if !enabled {
        pal.muted.gamma_multiply(0.6)
    } else if active {
        pal.accent
    } else {
        pal.text
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat((size * 0.5).min(18.0)));
    paint_icon(painter, icon_rect, icon, fg, 1.6);
    button_feedback(response, tooltip, enabled, CursorIcon::PointingHand)
}

pub fn icon_text_button_width(painter: &Painter, label: &str) -> f32 {
    10.0 + 16.0 + 6.0 + text_width(painter, label, &regular(13.0)) + 11.0
}

pub fn icon_text_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let font = regular(13.0);
    let width = icon_text_button_width(ui.painter(), label);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 30.0), sense);
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), pal.accent_soft);
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, pal.accent),
            StrokeKind::Inside,
        );
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), pal.hover);
    }
    let fg = if !enabled {
        pal.muted.gamma_multiply(0.6)
    } else if active {
        pal.accent
    } else {
        pal.text
    };
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(16.0));
    paint_icon(painter, icon_rect, icon, fg, 1.6);
    painter.text(
        pos2(rect.left() + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    button_feedback(response, tooltip, enabled, CursorIcon::PointingHand)
}

pub fn text_button_width(painter: &Painter, label: &str) -> f32 {
    (text_width(painter, label, &bold(12.5)) + 24.0).max(36.0)
}

pub fn text_button(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    tooltip: &str,
    primary: bool,
    enabled: bool,
) -> bool {
    let font = bold(12.5);
    let width = text_button_width(ui.painter(), label);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), sense);
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    let (fill, text_color) = if primary {
        if !enabled {
            (
                pal.muted.gamma_multiply(0.5),
                Color32::from_white_alpha(160),
            )
        } else if hovered {
            (pal.accent.gamma_multiply(1.12), Color32::WHITE)
        } else {
            (pal.accent, Color32::WHITE)
        }
    } else {
        (
            if hovered {
                pal.hover
            } else {
                Color32::TRANSPARENT
            },
            if enabled { pal.text } else { pal.muted },
        )
    };
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(8), fill);
    }
    if !primary && hovered {
        painter.rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, pal.separator),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        text_color,
    );
    button_feedback(response, tooltip, enabled, CursorIcon::PointingHand)
}

pub fn pill_button_width(painter: &Painter, label: &str) -> f32 {
    10.0 + 14.0 + 6.0 + text_width(painter, label, &regular(12.5)) + 10.0
}

pub fn pill_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    tooltip: &str,
    active: bool,
) -> bool {
    let font = regular(12.5);
    let width = pill_button_width(ui.painter(), label);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        CornerRadius::same(8),
        if hovered { pal.selected } else { pal.surface },
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, pal.separator),
        StrokeKind::Inside,
    );
    let fg = if active { pal.accent } else { pal.text };
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), Vec2::splat(14.0));
    paint_icon(painter, icon_rect, icon, fg, 1.5);
    painter.text(
        pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    button_feedback(response, tooltip, true, CursorIcon::PointingHand)
}

/// A two-option segmented control. Returns `Some(index)` when an option is clicked.
pub fn segment_pair(
    ui: &mut Ui,
    pal: &Palette,
    labels: [&str; 2],
    selected: usize,
    tooltip: &str,
) -> Option<usize> {
    let seg_w = 82.0;
    let height = 30.0;
    let width = seg_w * 2.0 + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    let track = if pal.dark_mode {
        Color32::from_rgb(0x1C, 0x1C, 0x1E)
    } else {
        Color32::from_rgb(0xEC, 0xEA, 0xE5)
    };
    painter.rect_filled(rect, CornerRadius::same(9), track);
    let mut clicked = None;
    for (i, label) in labels.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            pos2(rect.left() + 2.0 + i as f32 * seg_w, rect.top() + 2.0),
            vec2(seg_w, height - 4.0),
        );
        let response = ui.interact(
            seg_rect,
            ui.scope_id().with((
                "segment",
                labels[i],
                rect.left().to_bits(),
                rect.top().to_bits(),
            )),
            Sense::click(),
        );
        let active = i == selected;
        let hovered = response.hovered() && !active;
        let painter = ui.painter();
        if active {
            let fill = if pal.dark_mode {
                Color32::from_rgb(0x48, 0x48, 0x4C)
            } else {
                Color32::WHITE
            };
            painter.rect_filled(seg_rect, CornerRadius::same(7), fill);
            if !pal.dark_mode {
                painter.rect_stroke(
                    seg_rect,
                    CornerRadius::same(7),
                    Stroke::new(1.0, Color32::from_black_alpha(18)),
                    StrokeKind::Inside,
                );
            }
        } else if hovered {
            painter.rect_filled(seg_rect, CornerRadius::same(7), pal.hover);
        }
        let fg = if active { pal.text } else { pal.muted };
        painter.text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            label,
            if active { bold(12.5) } else { regular(12.5) },
            fg,
        );
        let was_clicked = response.clicked();
        let _ = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tooltip);
        if was_clicked {
            clicked = Some(i);
        }
    }
    clicked
}

pub fn divider(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
    let x = rect.center().x.round() + 0.5;
    ui.painter().line_segment(
        [pos2(x, rect.top() + 2.0), pos2(x, rect.bottom() - 2.0)],
        Stroke::new(1.0, pal.separator),
    );
}

pub fn rounded_input(ui: &mut Ui, pal: &Palette, rect: Rect, focused: bool, fill: Color32) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(9), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(1.0, if focused { pal.accent } else { pal.separator }),
        StrokeKind::Inside,
    );
}
