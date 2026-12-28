use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Order, Rect,
    Sense, Shadow, Stroke, StrokeKind, TextEdit, TextureHandle, Ui, UiBuilder, pos2, vec2,
};

use crate::icons::{Icon, paint_icon};
use crate::library::{LibraryEntry, SortBy, format_size, matches_query};
use crate::theme::Palette;
use crate::ui::widgets;
use crate::workers::Workers;

const CARD_MIN: f32 = 174.0;
const CARD_GAP: f32 = 16.0;
const GRID_TOP_PAD: f32 = 8.0;
const GRID_BOTTOM_PAD: f32 = 28.0;

#[derive(Default)]
pub struct GalleryUi {
    pub sort_open: bool,
}

pub struct GalleryParams<'a> {
    pub entries: &'a [LibraryEntry],
    pub search: &'a mut String,
    pub sort: &'a mut SortBy,
    pub recent_only: bool,
    pub recent: &'a [PathBuf],
    pub scanning: bool,
    pub thumbnails: &'a HashMap<PathBuf, TextureHandle>,
    pub thumb_requested: &'a mut HashSet<PathBuf>,
    pub thumb_failed: &'a HashSet<PathBuf>,
    pub workers: &'a Workers,
}

#[derive(Default)]
pub struct GalleryAction {
    pub open: Option<PathBuf>,
    pub rescan: bool,
    pub clear_filters: bool,
    pub ready: bool,
    pub shown: usize,
    pub(crate) nearby_thumbnails: HashSet<PathBuf>,
}

pub fn show(
    ui: &mut Ui,
    pal: &Palette,
    params: GalleryParams<'_>,
    state: &mut GalleryUi,
) -> GalleryAction {
    let GalleryParams {
        entries,
        search,
        sort,
        recent_only,
        recent,
        scanning,
        thumbnails,
        thumb_requested,
        thumb_failed,
        workers,
    } = params;

    let area = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(area, CornerRadius::ZERO, pal.content);

    let inner = Rect::from_min_max(
        pos2(area.left() + 24.0, area.top() + 18.0),
        pos2(area.right() - 24.0, area.bottom()),
    );
    let header = Rect::from_min_size(inner.min, vec2(inner.width(), 46.0));

    // Filter + sort a borrowed view of the library.
    let query = search.trim().to_lowercase();
    let mut filtered: Vec<&LibraryEntry> = entries
        .iter()
        .filter(|entry| matches_query(entry, &query))
        .filter(|entry| !recent_only || recent.iter().any(|p| p == &entry.path))
        .collect();
    sort_refs(&mut filtered, *sort);

    let was_open = state.sort_open;
    let mut action = GalleryAction {
        shown: filtered.len(),
        ..Default::default()
    };

    // Header controls, laid out right-to-left so the title never collides with them.
    let rescan_label = if scanning { "Scanning" } else { "Rescan" };
    let rescan_w = widgets::icon_text_button_width(&painter, rescan_label);
    let sort_w = widgets::pill_button_width(&painter, sort.label());
    let control_y = header.top() + 8.0;
    let rescan_rect = Rect::from_min_size(
        pos2(inner.right() - rescan_w, control_y),
        vec2(rescan_w, 30.0),
    );
    let sort_rect = Rect::from_min_size(
        pos2(rescan_rect.left() - 8.0 - sort_w, control_y),
        vec2(sort_w, 30.0),
    );

    let title_font = widgets::bold(24.0);
    let title_text = "Library";
    let title_w = widgets::text_width(&painter, title_text, &title_font);
    let count_text = if scanning && entries.is_empty() {
        "Scanning…".to_string()
    } else if filtered.len() == entries.len() {
        plural(filtered.len())
    } else {
        format!("{} of {}", filtered.len(), plural(entries.len()))
    };
    let count_font = widgets::regular(13.0);
    let count_w = widgets::text_width(&painter, &count_text, &count_font);
    let title_cluster_w = title_w + 12.0 + count_w;
    let gap = 8.0;
    let max_search = inner.width() - title_cluster_w - 20.0 - gap - sort_w - gap - rescan_w;
    let search_w = max_search.clamp(130.0, 300.0).min(max_search.max(70.0));
    let search_rect = Rect::from_min_size(
        pos2(sort_rect.left() - gap - search_w, control_y),
        vec2(search_w, 30.0),
    );

    // Title + result count.
    painter.text(
        pos2(inner.left(), header.top() + 23.0),
        Align2::LEFT_CENTER,
        title_text,
        title_font,
        pal.text,
    );
    let count_x = inner.left() + title_w + 12.0;
    if count_x + count_w < search_rect.left() - 8.0 {
        painter.text(
            pos2(count_x, header.top() + 25.0),
            Align2::LEFT_CENTER,
            &count_text,
            count_font,
            pal.muted,
        );
    }

    // Search field.
    let search_id = ui.make_persistent_id("library_search");
    let search_focused = ui.memory(|m| m.has_focus(search_id));
    widgets::rounded_input(ui, pal, search_rect, search_focused, pal.surface);
    paint_icon(
        &painter,
        Rect::from_center_size(
            pos2(search_rect.left() + 17.0, search_rect.center().y),
            vec2(15.0, 15.0),
        ),
        Icon::Search,
        pal.muted,
        1.6,
    );
    let clear_w = if search.is_empty() { 0.0 } else { 28.0 };
    let edit_rect = Rect::from_min_max(
        pos2(search_rect.left() + 32.0, search_rect.top() + 4.0),
        pos2(
            search_rect.right() - clear_w - 4.0,
            search_rect.bottom() - 4.0,
        ),
    );
    let search_resp = ui.put(
        edit_rect,
        TextEdit::singleline(search)
            .id(search_id)
            .frame(Frame::NONE)
            .margin(Margin::symmetric(0, 0))
            .font(widgets::regular(13.0))
            .text_color(pal.text)
            .hint_text("Search PDFs")
            .desired_width(edit_rect.width())
            .align(Align2::LEFT_CENTER),
    );
    if !search.is_empty() {
        let clear_rect = Rect::from_center_size(
            pos2(search_rect.right() - 17.0, search_rect.center().y),
            vec2(22.0, 22.0),
        );
        let clear_resp = ui.interact(
            clear_rect,
            ui.make_persistent_id("search_clear"),
            Sense::click(),
        );
        let hovered = clear_resp.hovered();
        if hovered {
            painter.circle_filled(clear_rect.center(), 10.0, pal.hover);
        }
        paint_icon(
            &painter,
            Rect::from_center_size(clear_rect.center(), vec2(10.0, 10.0)),
            Icon::Close,
            if hovered { pal.text } else { pal.muted },
            1.6,
        );
        let clicked = clear_resp.clicked();
        let _ = clear_resp.on_hover_cursor(CursorIcon::PointingHand);
        if clicked {
            search.clear();
            let _ = search_resp.on_hover_text("Search by filename, folder, or path");
        }
    } else {
        let _ = search_resp.on_hover_text("Search by filename, folder, or path");
    }

    // Sort pill + popup.
    {
        let mut child = widgets::child_ui(ui, sort_rect, Layout::left_to_right(Align::Center));
        if widgets::pill_button(
            &mut child,
            pal,
            Icon::Sort,
            sort.label(),
            "Sort PDFs",
            state.sort_open,
        ) {
            state.sort_open = !state.sort_open;
        }
    }
    if state.sort_open {
        sort_menu(
            ui.ctx(),
            pal,
            sort_rect,
            sort,
            &mut state.sort_open,
            was_open,
        );
    }

    // Rescan button.
    {
        let mut child = widgets::child_ui(ui, rescan_rect, Layout::left_to_right(Align::Center));
        if widgets::icon_text_button(
            &mut child,
            pal,
            Icon::Refresh,
            rescan_label,
            "Scan for PDFs again",
            false,
            !scanning,
        ) {
            action.rescan = true;
        }
    }

    // Content region below the header.
    let grid_rect = Rect::from_min_max(
        pos2(inner.left(), header.bottom() + 10.0),
        pos2(inner.right(), inner.bottom()),
    );
    let mut grid_ui = widgets::child_ui(ui, grid_rect, Layout::top_down(Align::Min));
    let mut visible_ready = true;

    if filtered.is_empty() {
        let size = grid_ui.available_size();
        if entries.is_empty() && scanning {
            skeleton_grid(&mut grid_ui, pal);
            visible_ready = false;
        } else {
            let (title, body, button, clear) = if entries.is_empty() {
                (
                    "No PDFs found yet",
                    "Rust-Read looks through ~ and mounted drives.\nDrop a PDF here or save one and rescan.",
                    "Rescan library",
                    false,
                )
            } else if recent_only && !recent.is_empty() && query.is_empty() {
                (
                    "No matching recent PDFs",
                    "Recently opened files may have moved or been deleted.",
                    "Show all PDFs",
                    true,
                )
            } else if recent_only {
                (
                    "No recently opened PDFs",
                    "Open a PDF from All PDFs and it will show up here.",
                    "Show all PDFs",
                    true,
                )
            } else {
                (
                    "No matching PDFs",
                    "Try a shorter search or clear the filters.",
                    "Clear search",
                    true,
                )
            };
            let resp = empty_state(&mut grid_ui, pal, size, title, body, button);
            if resp {
                if clear {
                    action.clear_filters = true;
                } else {
                    action.rescan = true;
                }
            }
        }
    } else {
        visible_ready = grid(
            &mut grid_ui,
            pal,
            &filtered,
            thumbnails,
            thumb_requested,
            thumb_failed,
            workers,
            &mut action,
        );
    }

    action.ready = visible_ready && !scanning;
    action
}

fn plural(count: usize) -> String {
    if count == 1 {
        "1 PDF".to_string()
    } else {
        format!("{count} PDFs")
    }
}

fn sort_refs(entries: &mut [&LibraryEntry], sort: SortBy) {
    entries.sort_by(|a, b| {
        let primary = match sort {
            SortBy::Recent => b.modified.cmp(&a.modified),
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Size => b.size.cmp(&a.size),
        };
        primary.then_with(|| a.path.cmp(&b.path))
    });
}

fn sort_menu(
    ctx: &eframe::egui::Context,
    pal: &Palette,
    sort_rect: Rect,
    sort: &mut SortBy,
    open: &mut bool,
    was_open: bool,
) {
    let menu_w = 210.0;
    let pos = pos2(
        (sort_rect.right() - menu_w).max(8.0),
        sort_rect.bottom() + 6.0,
    );
    let area = eframe::egui::Area::new(Id::unique("gallery_sort_menu"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0, pal.separator))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(6))
                .shadow(Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: Color32::from_black_alpha(if pal.dark_mode { 90 } else { 42 }),
                })
                .show(ui, |ui| {
                    ui.set_width(menu_w - 12.0);
                    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                    for option in SortBy::ALL {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(menu_w - 12.0, 32.0), Sense::click());
                        let selected = option == *sort;
                        let hovered = response.hovered();
                        let painter = ui.painter();
                        if hovered || selected {
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(7),
                                if selected { pal.accent_soft } else { pal.hover },
                            );
                        }
                        painter.text(
                            pos2(rect.left() + 10.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            option.label(),
                            if selected {
                                widgets::bold(12.8)
                            } else {
                                widgets::regular(12.8)
                            },
                            if selected { pal.accent } else { pal.text },
                        );
                        if selected {
                            paint_icon(
                                painter,
                                Rect::from_center_size(
                                    pos2(rect.right() - 16.0, rect.center().y),
                                    vec2(14.0, 14.0),
                                ),
                                Icon::Check,
                                pal.accent,
                                1.8,
                            );
                        }
                        let clicked = response.clicked();
                        let _ = response.on_hover_cursor(CursorIcon::PointingHand);
                        if clicked {
                            *sort = option;
                            *open = false;
                            ctx.request_repaint();
                        }
                    }
                });
        });

    if was_open && *open {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            *open = false;
        } else if ctx.input(|i| i.pointer.any_pressed()) {
            let inside = ctx
                .input(|i| i.pointer.latest_pos())
                .is_some_and(|p| area.response.rect.contains(p));
            if !inside {
                *open = false;
            }
        }
    }
}

fn card_metrics(available_w: f32) -> (usize, f32, f32, f32) {
    let usable = (available_w - 10.0).max(60.0);
    let cols = (((usable + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor() as usize).max(1);
    let card_w = ((usable - CARD_GAP * (cols.saturating_sub(1)) as f32) / cols as f32).max(40.0);
    let well_w = card_w - 20.0;
    let well_h = well_w * 4.0 / 3.0;
    let card_h = 10.0 + well_h + 12.0 + 60.0 + 8.0;
    (cols, card_w, well_h, card_h)
}

#[allow(clippy::too_many_arguments)]
fn grid(
    ui: &mut Ui,
    pal: &Palette,
    entries: &[&LibraryEntry],
    thumbnails: &HashMap<PathBuf, TextureHandle>,
    thumb_requested: &mut HashSet<PathBuf>,
    thumb_failed: &HashSet<PathBuf>,
    workers: &Workers,
    action: &mut GalleryAction,
) -> bool {
    let width = ui.available_width();
    let (cols, card_w, well_h, card_h) = card_metrics(width);
    let rows = entries.len().div_ceil(cols);
    let total_h = GRID_TOP_PAD
        + rows as f32 * card_h
        + (rows.saturating_sub(1)) as f32 * CARD_GAP
        + GRID_BOTTOM_PAD;

    let mut input_open: Option<PathBuf> = None;
    let mut visible_ready = true;

    eframe::egui::ScrollArea::vertical()
        .id_salt("gallery_scroll")
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let (content_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), total_h), Sense::hover());
            let origin = pos2(content_rect.left(), content_rect.top());

            for (row, row_entries) in entries.chunks(cols).enumerate() {
                let row_top = GRID_TOP_PAD + row as f32 * (card_h + CARD_GAP);
                let row_bottom = row_top + card_h;
                let overscan = card_h + CARD_GAP;
                if row_bottom > viewport.min.y - overscan && row_top < viewport.max.y + overscan {
                    action
                        .nearby_thumbnails
                        .extend(row_entries.iter().map(|entry| entry.path.clone()));
                }
                if row_bottom <= viewport.min.y || row_top >= viewport.max.y {
                    continue;
                }
                for (col, entry) in row_entries.iter().enumerate() {
                    let card_rect = Rect::from_min_size(
                        pos2(
                            origin.x + col as f32 * (card_w + CARD_GAP),
                            origin.y + row_top,
                        ),
                        vec2(card_w, card_h),
                    );
                    let thumb = thumbnails.get(&entry.path);
                    let failed = thumb_failed.contains(&entry.path);
                    if thumb.is_none() && !failed && !thumb_requested.contains(&entry.path) {
                        thumb_requested.insert(entry.path.clone());
                        workers.render_thumb(entry.path.clone());
                    }
                    if thumb.is_none() && !failed {
                        visible_ready = false;
                    }
                    let clicked = card(ui, pal, card_rect, card_w, well_h, entry, thumb, failed);
                    if clicked {
                        input_open = Some(entry.path.clone());
                    }
                }
            }
        });

    if action.open.is_none() {
        action.open = input_open;
    }
    visible_ready
}

#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    card_w: f32,
    well_h: f32,
    entry: &LibraryEntry,
    thumb: Option<&TextureHandle>,
    failed: bool,
) -> bool {
    let id = ui.make_persistent_id(("pdf_card", &entry.path));
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered();
    let focused = response.has_focus();
    let painter = ui.painter().clone();

    if hovered {
        painter.rect_filled(
            rect.translate(vec2(0.0, 5.0)).expand(2.0),
            CornerRadius::same(16),
            Color32::from_black_alpha(if pal.dark_mode { 48 } else { 20 }),
        );
    }
    painter.rect_filled(rect, CornerRadius::same(14), pal.surface);
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(
            if focused { 2.0 } else { 1.0 },
            if focused {
                pal.accent
            } else if hovered {
                pal.muted.gamma_multiply(0.7)
            } else {
                pal.separator
            },
        ),
        StrokeKind::Inside,
    );

    let well_rect = Rect::from_min_size(
        pos2(rect.left() + 10.0, rect.top() + 10.0),
        vec2((card_w - 20.0).max(10.0), well_h),
    );
    let well_fill = if pal.dark_mode {
        Color32::from_rgb(0x20, 0x20, 0x22)
    } else {
        pal.sidebar
    };
    painter.rect_filled(well_rect, CornerRadius::same(10), well_fill);

    let fit_rect = well_rect.shrink(9.0);
    if let Some(tex) = thumb {
        let size = tex.resolution_vec2();
        if size.x > 0.0 && size.y > 0.0 {
            let scale = (fit_rect.width() / size.x).min(fit_rect.height() / size.y);
            let page_size = size * scale;
            let page_rect = Rect::from_center_size(fit_rect.center(), page_size);
            widgets::paint_page_shadow(&painter, page_rect, 3);
            painter.rect_filled(page_rect, CornerRadius::same(3), Color32::WHITE);
            painter.image(
                tex.id(),
                page_rect,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            // Mask the painted corners with the surface-tinted well behind them.
            painter.rect_stroke(
                page_rect,
                CornerRadius::same(3),
                Stroke::new(1.0, Color32::from_black_alpha(24)),
                StrokeKind::Inside,
            );
        }
    } else if failed {
        let center = well_rect.center();
        paint_icon(
            &painter,
            Rect::from_center_size(center - vec2(0.0, 10.0), vec2(26.0, 26.0)),
            Icon::Warning,
            pal.muted,
            1.5,
        );
        painter.text(
            center + vec2(0.0, 18.0),
            Align2::CENTER_CENTER,
            "Preview unavailable",
            widgets::regular(11.0),
            pal.muted,
        );
    } else {
        paint_placeholder_page(&painter, fit_rect, pal, true);
    }

    // Text block under the thumbnail.
    let text_left = rect.left() + 14.0;
    let text_w = (card_w - 28.0).max(20.0);
    let title_y = well_rect.bottom() + 24.0;
    let title_font = widgets::bold(14.2);
    let title = widgets::ellipsize(&painter, &entry.name, &title_font, text_w);
    painter.text(
        pos2(text_left, title_y),
        Align2::LEFT_CENTER,
        title,
        title_font,
        pal.text,
    );
    let folder_font = widgets::regular(11.8);
    let folder = widgets::ellipsize(&painter, &entry.folder, &folder_font, text_w);
    painter.text(
        pos2(text_left, title_y + 20.0),
        Align2::LEFT_CENTER,
        folder,
        folder_font,
        pal.muted,
    );
    let meta_font = widgets::regular(11.2);
    let pages = entry
        .pages
        .map(|n| {
            if n == 1 {
                "1 page".to_string()
            } else {
                format!("{n} pages")
            }
        })
        .unwrap_or_else(|| "PDF".to_string());
    let meta = format!("{}  ·  {}", format_size(entry.size), pages);
    painter.text(
        pos2(text_left, title_y + 39.0),
        Align2::LEFT_CENTER,
        widgets::ellipsize(&painter, &meta, &meta_font, text_w),
        meta_font,
        pal.muted,
    );

    let clicked = response.clicked();
    let keyboard_open =
        focused && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
    let response = response
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(entry.path.display().to_string());
    let _ = response;
    clicked || keyboard_open
}

fn paint_placeholder_page(
    painter: &eframe::egui::Painter,
    fit: Rect,
    pal: &Palette,
    loading: bool,
) {
    let page_h = (fit.height() * 0.88).min(fit.height());
    let page_w = (page_h * 0.707).min(fit.width());
    let page_rect = Rect::from_center_size(fit.center(), vec2(page_w, page_h));
    widgets::paint_page_shadow(painter, page_rect, 3);
    painter.rect_filled(page_rect, CornerRadius::same(3), Color32::WHITE);
    painter.rect_stroke(
        page_rect,
        CornerRadius::same(3),
        Stroke::new(1.0, Color32::from_black_alpha(20)),
        StrokeKind::Inside,
    );
    let inner = page_rect.shrink2(vec2(page_w * 0.14, page_h * 0.12));
    let mark = Rect::from_center_size(
        pos2(inner.center().x, inner.top() + page_h * 0.1),
        vec2(
            (page_w * 0.22).clamp(14.0, 30.0),
            (page_w * 0.22).clamp(14.0, 30.0),
        ),
    );
    paint_icon(
        painter,
        mark,
        Icon::Book,
        if loading {
            pal.brand.gamma_multiply(0.75)
        } else {
            pal.brand
        },
        1.5,
    );
    let line = Color32::from_gray(226);
    let start_y = inner.top() + page_h * 0.25;
    let spacing = (page_h * 0.055).clamp(6.0, 13.0);
    for i in 0..6 {
        let frac = [0.92, 0.78, 0.86, 0.64, 0.88, 0.52][i];
        let y = start_y + i as f32 * spacing;
        if y > inner.bottom() - 2.0 {
            break;
        }
        let r = Rect::from_min_size(
            pos2(inner.left(), y),
            vec2(
                (inner.width() * frac).max(4.0),
                (spacing * 0.34).clamp(2.0, 4.0),
            ),
        );
        painter.rect_filled(r, CornerRadius::same(2), line);
    }
}

fn skeleton_grid(ui: &mut Ui, pal: &Palette) {
    let width = ui.available_width();
    let (cols, card_w, well_h, card_h) = card_metrics(width);
    let rows = 2usize;
    let total_h =
        GRID_TOP_PAD + rows as f32 * card_h + (rows - 1) as f32 * CARD_GAP + GRID_BOTTOM_PAD;
    let (content_rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
    let origin = content_rect.min;
    let painter = ui.painter().clone();
    let well_fill = if pal.dark_mode {
        Color32::from_rgb(0x20, 0x20, 0x22)
    } else {
        pal.sidebar
    };
    for row in 0..rows {
        for col in 0..cols {
            let rect = Rect::from_min_size(
                pos2(
                    origin.x + col as f32 * (card_w + CARD_GAP),
                    origin.y + GRID_TOP_PAD + row as f32 * (card_h + CARD_GAP),
                ),
                vec2(card_w, card_h),
            );
            painter.rect_filled(rect, CornerRadius::same(14), pal.surface);
            painter.rect_stroke(
                rect,
                CornerRadius::same(14),
                Stroke::new(1.0, pal.separator),
                StrokeKind::Inside,
            );
            let well = Rect::from_min_size(
                pos2(rect.left() + 10.0, rect.top() + 10.0),
                vec2((card_w - 20.0).max(10.0), well_h),
            );
            painter.rect_filled(well, CornerRadius::same(10), well_fill);
            paint_placeholder_page(&painter, well.shrink(9.0), pal, true);
            let text_left = rect.left() + 14.0;
            let bar_w = (card_w - 28.0).max(20.0);
            let title_y = well.bottom() + 24.0;
            painter.rect_filled(
                Rect::from_min_size(pos2(text_left, title_y - 6.0), vec2(bar_w * 0.62, 9.0)),
                CornerRadius::same(4),
                pal.hover,
            );
            painter.rect_filled(
                Rect::from_min_size(pos2(text_left, title_y + 14.0), vec2(bar_w * 0.42, 7.0)),
                CornerRadius::same(3),
                pal.hover,
            );
            painter.rect_filled(
                Rect::from_min_size(pos2(text_left, title_y + 34.0), vec2(bar_w * 0.54, 7.0)),
                CornerRadius::same(3),
                pal.hover,
            );
        }
    }
}

fn empty_state(
    ui: &mut Ui,
    pal: &Palette,
    size: eframe::egui::Vec2,
    title: &str,
    body: &str,
    button: &str,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().clone();
    let center_x = rect.center().x;
    let start_y = (rect.center().y - 110.0).max(rect.top() + 16.0);

    let tile = Rect::from_center_size(pos2(center_x, start_y + 32.0), vec2(68.0, 68.0));
    painter.rect_filled(tile, CornerRadius::same(18), pal.surface);
    painter.rect_stroke(
        tile,
        CornerRadius::same(18),
        Stroke::new(1.0, pal.separator),
        StrokeKind::Inside,
    );
    paint_icon(
        &painter,
        Rect::from_center_size(tile.center(), vec2(34.0, 34.0)),
        Icon::Book,
        pal.brand,
        1.8,
    );
    painter.text(
        pos2(center_x, start_y + 92.0),
        Align2::CENTER_CENTER,
        title,
        widgets::bold(20.0),
        pal.text,
    );
    painter.text(
        pos2(center_x, start_y + 124.0),
        Align2::CENTER_CENTER,
        body,
        widgets::regular(13.0),
        pal.muted,
    );

    let bw = widgets::text_button_width(&painter, button);
    let btn_rect = Rect::from_center_size(pos2(center_x, start_y + 172.0), vec2(bw, 32.0));
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(btn_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    widgets::text_button(&mut child, pal, button, "", true, true)
}
