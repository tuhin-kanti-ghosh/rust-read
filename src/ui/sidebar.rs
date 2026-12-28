use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::icons::{Icon, paint_icon};
use crate::theme::{Palette, ThemeMode};
use crate::ui::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarAction {
    None,
    ShowAll,
    ShowRecent,
    SetTheme(ThemeMode),
}

pub struct SidebarProps {
    pub total: usize,
    pub recent: usize,
    pub recent_only: bool,
    pub theme: ThemeMode,
    pub scanning: bool,
}

fn theme_icon(theme: ThemeMode) -> Icon {
    match theme {
        ThemeMode::Light => Icon::Sun,
        ThemeMode::Dark => Icon::Moon,
        ThemeMode::Sepia => Icon::Leaf,
        ThemeMode::System => Icon::Monitor,
    }
}

pub fn show(ui: &mut Ui, pal: &Palette, props: &SidebarProps) -> SidebarAction {
    let outer = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(outer, CornerRadius::ZERO, pal.sidebar);
    painter.line_segment(
        [
            pos2(outer.right() - 0.5, outer.top()),
            pos2(outer.right() - 0.5, outer.bottom()),
        ],
        Stroke::new(1.0, pal.separator),
    );

    let inner = Rect::from_min_max(outer.min + vec2(14.0, 14.0), outer.max - vec2(14.0, 12.0));
    let mut content = widgets::child_ui(ui, inner, Layout::top_down(eframe::egui::Align::Min));
    let mut action = SidebarAction::None;

    // Brand header.
    let (brand_rect, _) = content.allocate_exact_size(vec2(inner.width(), 46.0), Sense::hover());
    let brand_painter = content.painter();
    let mark_rect = Rect::from_min_size(brand_rect.min, vec2(34.0, 34.0));
    brand_painter.rect_filled(mark_rect, CornerRadius::same(9), pal.brand);
    paint_icon(
        brand_painter,
        Rect::from_center_size(mark_rect.center(), vec2(20.0, 20.0)),
        Icon::Book,
        Color32::from_rgb(0xFF, 0xF8, 0xF2),
        1.7,
    );
    brand_painter.text(
        pos2(brand_rect.left() + 44.0, brand_rect.top() + 11.0),
        Align2::LEFT_CENTER,
        "Rust-Read",
        widgets::bold(16.0),
        pal.text,
    );
    brand_painter.text(
        pos2(brand_rect.left() + 44.0, brand_rect.top() + 28.0),
        Align2::LEFT_CENTER,
        "Local PDF library",
        widgets::regular(11.0),
        pal.muted,
    );

    content.add_space(20.0);
    let (heading_rect, _) = content.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
    content.painter().text(
        pos2(heading_rect.left() + 8.0, heading_rect.center().y),
        Align2::LEFT_CENTER,
        "Library",
        widgets::regular(11.5),
        pal.muted,
    );

    if nav_row(
        &mut content,
        pal,
        Icon::Grid,
        "All PDFs",
        &props.total.to_string(),
        !props.recent_only,
        0,
    ) {
        action = SidebarAction::ShowAll;
    }
    content.add_space(2.0);
    if nav_row(
        &mut content,
        pal,
        Icon::Clock,
        "Recently opened",
        &props.recent.to_string(),
        props.recent_only,
        1,
    ) {
        action = SidebarAction::ShowRecent;
    }

    content.add_space(20.0);
    let (label_rect, _) = content.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
    content.painter().text(
        pos2(label_rect.left() + 8.0, label_rect.center().y),
        Align2::LEFT_CENTER,
        "Appearance",
        widgets::regular(11.5),
        pal.muted,
    );
    content.add_space(4.0);

    let gap = 8.0;
    let cell_w = ((inner.width() - gap) / 2.0).floor();
    let grid_h = 34.0 * 2.0 + gap;
    let (grid_rect, _) = content.allocate_exact_size(vec2(inner.width(), grid_h), Sense::hover());
    for (i, mode) in ThemeMode::ALL.into_iter().enumerate() {
        let col = i % 2;
        let row = i / 2;
        let cell = Rect::from_min_size(
            pos2(
                grid_rect.left() + col as f32 * (cell_w + gap),
                grid_rect.top() + row as f32 * (34.0 + gap),
            ),
            vec2(cell_w, 34.0),
        );
        if theme_cell(&mut content, pal, cell, mode, props.theme == mode) {
            action = SidebarAction::SetTheme(mode);
        }
    }

    // Footer hint pinned to the bottom of the sidebar.
    let footer_y = inner.bottom();
    content.painter().line_segment(
        [
            pos2(inner.left(), footer_y - 38.0),
            pos2(inner.right(), footer_y - 38.0),
        ],
        Stroke::new(1.0, pal.separator),
    );
    let dot = pos2(inner.left() + 5.0, footer_y - 18.0);
    content
        .painter()
        .circle_filled(dot, 3.0, if props.scanning { pal.brand } else { pal.green });
    content.painter().text(
        pos2(inner.left() + 15.0, footer_y - 18.0),
        Align2::LEFT_CENTER,
        if props.scanning {
            "Scanning ~ and mounted drives…"
        } else {
            "Looking in ~ and mounted drives"
        },
        widgets::regular(10.8),
        pal.muted,
    );

    action
}

fn nav_row(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    label: &str,
    count: &str,
    selected: bool,
    key: usize,
) -> bool {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(8), pal.selected);
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), pal.hover);
    }
    let fg = if selected || hovered {
        pal.text
    } else {
        pal.text.gamma_multiply(0.9)
    };
    paint_icon(
        painter,
        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0)),
        icon,
        if selected { pal.accent } else { pal.muted },
        1.6,
    );
    painter.text(
        pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected {
            widgets::bold(13.0)
        } else {
            widgets::regular(13.0)
        },
        fg,
    );
    painter.text(
        pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        count,
        widgets::regular(11.5),
        pal.muted,
    );
    let clicked = response.clicked();
    let _ = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{label} ({key})"));
    clicked
}

fn theme_cell(ui: &mut Ui, pal: &Palette, rect: Rect, mode: ThemeMode, selected: bool) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("theme_cell", mode.label())),
        Sense::click(),
    );
    let hovered = response.hovered();
    let painter = ui.painter();
    if selected {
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
    paint_icon(
        painter,
        Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(14.0, 14.0)),
        theme_icon(mode),
        if selected { pal.accent } else { pal.muted },
        1.5,
    );
    painter.text(
        pos2(rect.left() + 31.0, rect.center().y),
        Align2::LEFT_CENTER,
        mode.label(),
        if selected {
            widgets::bold(12.5)
        } else {
            widgets::regular(12.5)
        },
        pal.text,
    );
    let clicked = response.clicked();
    let _ = response.on_hover_cursor(CursorIcon::PointingHand);
    clicked
}
