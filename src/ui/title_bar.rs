use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Layout, Rect, Sense, Ui, ViewportCommand, pos2, vec2,
};

use crate::icons::{Icon, paint_icon};
use crate::theme::{Palette, ThemeMode};
use crate::ui::widgets;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleBarAction {
    None,
    Back,
    CycleTheme,
    Fullscreen,
    Chapters,
}

pub struct TitleBarProps<'a> {
    pub title: &'a str,
    pub reader: bool,
    pub theme: ThemeMode,
}

fn theme_icon(theme: ThemeMode) -> Icon {
    match theme {
        ThemeMode::Light => Icon::Sun,
        ThemeMode::Dark => Icon::Moon,
        ThemeMode::Sepia => Icon::Leaf,
        ThemeMode::System => Icon::Monitor,
    }
}

pub fn show(ui: &mut Ui, pal: &Palette, props: &TitleBarProps<'_>) -> TitleBarAction {
    let rect = ui.max_rect();
    let ctx = ui.ctx().clone();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::ZERO, pal.titlebar);

    let mut action = TitleBarAction::None;
    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

    // Reserve the right pill's width so the drag region doesn't sit underneath it.
    let theme_font = widgets::regular(12.5);
    let theme_label = props.theme.label();
    let pill_w = 10.0 + 14.0 + 6.0 + widgets::text_width(&painter, theme_label, &theme_font) + 10.0;
    let pill_rect = Rect::from_min_size(
        pos2(rect.right() - 110.0 - pill_w, rect.center().y - 14.0),
        vec2(pill_w, 28.0),
    );

    let drag_left = if props.reader { 316.0 } else { 12.0 };
    let drag_rect = Rect::from_min_max(
        pos2(rect.left() + drag_left, rect.top()),
        pos2(
            (pill_rect.left() - 8.0).max(rect.left() + drag_left),
            rect.bottom(),
        ),
    );
    let drag_response = ui.interact(
        drag_rect,
        ui.scope_id().with("title_drag"),
        Sense::click_and_drag(),
    );
    if drag_response.drag_started() {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag_response.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
    }

    for (i, (icon, label, cmd)) in [
        (Icon::Minus, "Minimize", ViewportCommand::Minimized(true)),
        (
            Icon::Maximize,
            if is_maximized { "Restore" } else { "Maximize" },
            ViewportCommand::Maximized(!is_maximized),
        ),
        (Icon::Close, "Close", ViewportCommand::Close),
    ]
    .into_iter()
    .enumerate()
    {
        let center = pos2(rect.right() - 82.0 + i as f32 * 31.0, rect.center().y);
        let hit = Rect::from_center_size(center, vec2(29., 28.));
        let response = ui.interact(hit, ui.scope_id().with(("window", i)), Sense::click());
        if response.hovered() {
            painter.rect_filled(
                hit,
                CornerRadius::same(6),
                if i == 2 { pal.red } else { pal.hover },
            );
        }
        paint_icon(
            &painter,
            Rect::from_center_size(center, vec2(15., 15.)),
            icon,
            if i == 2 && response.hovered() {
                Color32::WHITE
            } else {
                pal.text
            },
            1.6,
        );
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label)
            .clicked()
        {
            ctx.send_viewport_cmd(cmd);
        }
    }

    // Back-to-library affordance in reader mode.
    if props.reader {
        let mut tools = widgets::child_ui(
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 96., rect.center().y - 14.),
                vec2(218., 28.),
            ),
            Layout::left_to_right(eframe::egui::Align::Center),
        );
        if widgets::pill_button(
            &mut tools,
            pal,
            Icon::Book,
            "Chapters",
            "Toggle chapters (F8)",
            false,
        ) {
            action = TitleBarAction::Chapters;
        }
        if widgets::pill_button(
            &mut tools,
            pal,
            Icon::Maximize,
            "Full screen",
            "Read without controls (F11). Esc to exit.",
            false,
        ) {
            action = TitleBarAction::Fullscreen;
        }
        let back_rect = Rect::from_min_size(
            pos2(rect.left() + 12.0, rect.center().y - 13.0),
            vec2(76.0, 26.0),
        );
        let back = ui.interact(back_rect, ui.scope_id().with("title_back"), Sense::click());
        if back.hovered() {
            painter.rect_filled(back_rect, CornerRadius::same(7), pal.hover);
        }
        let fg = pal.text;
        paint_icon(
            &painter,
            Rect::from_center_size(
                pos2(back_rect.left() + 12.0, back_rect.center().y),
                vec2(14.0, 14.0),
            ),
            Icon::ChevronLeft,
            fg,
            1.7,
        );
        painter.text(
            pos2(back_rect.left() + 22.0, back_rect.center().y),
            Align2::LEFT_CENTER,
            "Library",
            widgets::regular(13.0),
            fg,
        );
        let clicked = back.clicked();
        let _ = back
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Back to library (Esc)");
        if clicked {
            action = TitleBarAction::Back;
        }
    }

    // Centered document or app title.
    let title_font = widgets::bold(13.5);
    let title = widgets::ellipsize(
        &painter,
        props.title,
        &title_font,
        (drag_rect.width() - 24.0).max(60.0),
    );
    painter.text(
        pos2(drag_rect.center().x, rect.center().y),
        Align2::CENTER_CENTER,
        title,
        title_font,
        pal.text,
    );

    // Theme quick button on the right.
    let mut child = widgets::child_ui(
        ui,
        pill_rect,
        Layout::left_to_right(eframe::egui::Align::Center),
    );
    if widgets::pill_button(
        &mut child,
        pal,
        theme_icon(props.theme),
        theme_label,
        &format!("Appearance: {} — click to cycle", props.theme.label()),
        false,
    ) {
        action = TitleBarAction::CycleTheme;
    }

    action
}
