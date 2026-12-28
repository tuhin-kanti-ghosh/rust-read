use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::viewport::ResizeDirection;
use eframe::egui::{
    self, Align2, Color32, ColorImage, Context, CornerRadius, Id, Label, Layout, Margin, Order,
    Rect, RichText, Sense, Shadow, Stroke, StrokeKind, TextureHandle, TextureOptions, Theme, Ui,
    ViewportCommand, pos2, vec2,
};

use crate::config::{self, Settings};
use crate::icons::{Icon, paint_icon};
use crate::library::{LibraryEntry, SortBy};
use crate::pdf::RenderedPage;
use crate::theme::{
    Palette, ThemeMode, apply_visuals, install_fonts, resolve_palette, set_theme_preference,
    setup_styles,
};
use crate::ui::gallery::{self, GalleryParams, GalleryUi};
use crate::ui::reader::{self, ReaderState};
use crate::ui::sidebar::{self, SidebarAction, SidebarProps};
use crate::ui::title_bar::{self, TitleBarAction, TitleBarProps};
use crate::ui::widgets;
use crate::workers::{WorkerEvent, Workers};

const TITLEBAR_H: f32 = 40.0;
const TOOLBAR_H: f32 = 48.0;
const SIDEBAR_W: f32 = 232.0;
const STATUS_TTL: Duration = Duration::from_secs(5);
const SCREENSHOT_MIN_FRAMES: u32 = 45;
const SCREENSHOT_SETTLED_FRAMES: u32 = 3;

enum View {
    Library,
    Reader(Box<ReaderState>),
}

struct ScreenshotHook {
    path: PathBuf,
    frame_count: u32,
    ready_frames: u32,
    requested: bool,
}

pub struct RustReadApp {
    workers: Workers,
    settings: Settings,
    view: View,
    entries: Vec<LibraryEntry>,
    thumbnails: HashMap<PathBuf, TextureHandle>,
    thumb_requested: HashSet<PathBuf>,
    thumb_failed: HashSet<PathBuf>,
    search: String,
    sort: SortBy,
    recent_only: bool,
    scanning: bool,
    palette: Palette,
    status_message: Option<(String, Instant)>,
    gallery_ui: GalleryUi,
    screenshot: Option<ScreenshotHook>,
    config_path: PathBuf,
    data_dir: PathBuf,
}

impl RustReadApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_pdf: Option<PathBuf>) -> Self {
        let ctx = &cc.egui_ctx;
        install_fonts(ctx);
        setup_styles(ctx);

        let config_path = config::config_file();
        let data_dir = config::data_dir();
        let settings = config::load_settings(&config_path);
        set_theme_preference(ctx, settings.theme);
        let system_dark = ctx.theme() == Theme::Dark;
        let palette = resolve_palette(settings.theme, system_dark);
        apply_visuals(ctx, &palette);

        let screenshot = std::env::var_os("RUST_READ_SCREENSHOT")
            .filter(|value| !value.is_empty())
            .map(|path| ScreenshotHook {
                path: PathBuf::from(path),
                frame_count: 0,
                ready_frames: 0,
                requested: false,
            });

        let mut app = Self {
            workers: Workers::new(ctx.clone(), true),
            settings,
            view: View::Library,
            entries: Vec::new(),
            thumbnails: HashMap::new(),
            thumb_requested: HashSet::new(),
            thumb_failed: HashSet::new(),
            search: String::new(),
            sort: SortBy::Recent,
            recent_only: false,
            scanning: true,
            palette,
            status_message: None,
            gallery_ui: GalleryUi::default(),
            screenshot,
            config_path,
            data_dir,
        };
        if let Some(path) = initial_pdf {
            app.open_pdf(ctx, path);
            if app.screenshot.is_some()
                && let View::Reader(state) = &mut app.view
            {
                match std::env::var("RUST_READ_SCREENSHOT_VIEW").as_deref() {
                    Ok("chapters") => state.toggle_chapters(ctx),
                    Ok("fullscreen") => state.toggle_fullscreen(ctx),
                    _ => {}
                }
            }
        }
        app
    }

    fn sync_palette(&mut self, ctx: &Context) {
        let system_dark = ctx.theme() == Theme::Dark;
        let wanted = resolve_palette(self.settings.theme, system_dark);
        if wanted != self.palette {
            apply_visuals(ctx, &wanted);
            self.palette = wanted;
        }
    }

    fn set_theme(&mut self, ctx: &Context, mode: ThemeMode) {
        if self.settings.theme == mode {
            return;
        }
        self.settings.theme = mode;
        set_theme_preference(ctx, mode);
        self.sync_palette(ctx);
        self.persist_settings();
        ctx.request_repaint();
    }

    fn persist_settings(&mut self) {
        if let Err(error) = config::save_settings(&self.config_path, &self.settings) {
            self.set_status(error);
        }
    }

    fn set_status(&mut self, message: impl Into<String>) {
        self.status_message = Some((message.into(), Instant::now()));
    }

    fn open_pdf(&mut self, ctx: &Context, path: PathBuf) {
        if matches!(&self.view,View::Reader(s) if s.fullscreen) {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        let state = ReaderState::open(
            path.clone(),
            self.settings.layout,
            self.settings.zoom,
            &self.data_dir,
        );
        if !self.entries.iter().any(|entry| entry.path == path)
            && let Some(entry) = LibraryEntry::from_path(&path)
        {
            self.entries.push(entry);
        }
        config::remember_recent(&mut self.settings.recent, &path);
        self.persist_settings();
        self.workers.open(path);
        self.gallery_ui.sort_open = false;
        self.thumbnails.clear();
        self.view = View::Reader(Box::new(state));
        ctx.request_repaint();
    }

    fn drain_workers(&mut self, ctx: &Context) {
        while let Ok(event) = self.workers.try_recv() {
            match event {
                WorkerEvent::Scanned(paths) => self.apply_scan(paths),
                WorkerEvent::Opened(open) => {
                    if let View::Reader(state) = &mut self.view
                        && state.path == open.path
                    {
                        match open.result {
                            Ok(info) => state.apply_info(info),
                            Err(error) => state.set_open_error(error),
                        }
                    }
                }
                WorkerEvent::PageRendered {
                    path,
                    page,
                    target_width,
                    result,
                } => {
                    if let View::Reader(state) = &mut self.view {
                        state.handle_page_rendered(ctx, path, page, target_width, result);
                    }
                }
                WorkerEvent::PageDropped {
                    path,
                    page,
                    target_width,
                } => {
                    if let View::Reader(state) = &mut self.view {
                        state.handle_page_dropped(&path, page, target_width);
                    }
                }
                WorkerEvent::ThumbRendered {
                    path,
                    pages,
                    result,
                } => self.handle_thumb(ctx, path, pages, result),
                WorkerEvent::ThumbDropped { path } => {
                    self.thumb_requested.remove(&path);
                }
            }
        }
    }

    fn apply_scan(&mut self, paths: Vec<PathBuf>) {
        self.scanning = false;
        let mut old_pages: HashMap<PathBuf, Option<usize>> = self
            .entries
            .drain(..)
            .map(|entry| (entry.path, entry.pages))
            .collect();
        let scanned: HashSet<PathBuf> = paths.iter().cloned().collect();
        let mut all = paths;
        for recent in &self.settings.recent {
            if !scanned.contains(recent) && recent.is_file() {
                all.push(recent.clone());
            }
        }
        all.sort();
        all.dedup();
        let valid: HashSet<PathBuf> = all.iter().cloned().collect();
        self.entries = all
            .into_iter()
            .filter_map(|path| {
                let mut entry = LibraryEntry::from_path(&path)?;
                entry.pages = old_pages.remove(&path).flatten();
                Some(entry)
            })
            .collect();
        self.thumbnails.retain(|path, _| valid.contains(path));
        self.thumb_requested.retain(|path| valid.contains(path));
        self.thumb_failed.retain(|path| valid.contains(path));
    }

    fn handle_thumb(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        pages: Option<usize>,
        result: Result<RenderedPage, String>,
    ) {
        self.thumb_requested.remove(&path);
        let known = self.entries.iter().any(|entry| entry.path == path);
        match result {
            Ok(rendered) => {
                if !known {
                    return;
                }
                if matches!(self.view, View::Library) {
                    let image = ColorImage::from_rgba_unmultiplied(
                        [rendered.width as usize, rendered.height as usize],
                        &rendered.rgba,
                    );
                    let texture = ctx.load_texture(
                        format!("thumb:{}", path.display()),
                        image,
                        TextureOptions::LINEAR,
                    );
                    self.thumbnails.insert(path.clone(), texture);
                }
                self.thumb_failed.remove(&path);
                if let Some(count) = pages
                    && let Some(entry) = self.entries.iter_mut().find(|entry| entry.path == path)
                {
                    entry.pages = Some(count);
                }
            }
            Err(_) => {
                if known {
                    self.thumb_failed.insert(path);
                }
            }
        }
    }

    fn show_library(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        body: Rect,
        content_ready: &mut Option<bool>,
    ) -> Rect {
        let palette = self.palette;
        let recent_count = self
            .settings
            .recent
            .iter()
            .filter(|path| self.entries.iter().any(|entry| &entry.path == *path))
            .count();
        let side_w = SIDEBAR_W.min(body.width() * 0.4);
        let sidebar_rect = Rect::from_min_size(body.min, vec2(side_w, body.height()));
        let gallery_rect = Rect::from_min_max(pos2(sidebar_rect.right(), body.top()), body.max);

        let mut sidebar_ui =
            widgets::child_ui(ui, sidebar_rect, Layout::top_down(egui::Align::Min));
        let side_action = sidebar::show(
            &mut sidebar_ui,
            &palette,
            &SidebarProps {
                total: self.entries.len(),
                recent: recent_count,
                recent_only: self.recent_only,
                theme: self.settings.theme,
                scanning: self.scanning,
            },
        );
        match side_action {
            SidebarAction::ShowAll => self.recent_only = false,
            SidebarAction::ShowRecent => self.recent_only = true,
            SidebarAction::SetTheme(mode) => self.set_theme(ctx, mode),
            SidebarAction::None => {}
        }

        let palette = self.palette;
        let mut gallery_ui =
            widgets::child_ui(ui, gallery_rect, Layout::top_down(egui::Align::Min));
        let action = gallery::show(
            &mut gallery_ui,
            &palette,
            GalleryParams {
                entries: &self.entries,
                search: &mut self.search,
                sort: &mut self.sort,
                recent_only: self.recent_only,
                recent: &self.settings.recent,
                scanning: self.scanning,
                thumbnails: &self.thumbnails,
                thumb_requested: &mut self.thumb_requested,
                thumb_failed: &self.thumb_failed,
                workers: &self.workers,
            },
            &mut self.gallery_ui,
        );
        self.thumbnails
            .retain(|path, _| action.nearby_thumbnails.contains(path));
        if let Some(path) = action.open {
            self.open_pdf(ctx, path);
        }
        if action.rescan {
            self.scanning = true;
            self.workers.rescan();
        }
        if action.clear_filters {
            self.search.clear();
            self.recent_only = false;
        }
        *content_ready = Some(action.ready);
        gallery_rect
    }

    fn reader_keys(&mut self, ctx: &Context) {
        if let View::Reader(state) = &mut self.view {
            if ctx.input(|input| {
                reader::key_pressed_once(input, egui::Key::F11)
                    && !reader::key_pressed_once(input, egui::Key::Escape)
            }) {
                state.toggle_fullscreen(ctx);
            }
            if !state.fullscreen && ctx.input(|i| i.key_pressed(egui::Key::F8)) {
                state.toggle_chapters(ctx);
            }
        }
    }
    fn show_reader(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        body: Rect,
        content_ready: &mut Option<bool>,
    ) -> Rect {
        let toolbar_rect = Rect::from_min_size(
            body.min,
            vec2(
                body.width(),
                if matches!(&self.view,View::Reader(s) if s.fullscreen) {
                    0.
                } else {
                    TOOLBAR_H
                },
            ),
        );
        let canvas_rect = Rect::from_min_max(pos2(body.left(), toolbar_rect.bottom()), body.max);
        let outcome = {
            let state = match &mut self.view {
                View::Reader(state) => state,
                View::Library => return body,
            };
            reader::show(
                ui,
                ctx,
                &self.palette,
                state,
                &self.data_dir,
                &self.workers,
                toolbar_rect,
                canvas_rect,
            )
        };
        let (layout, zoom) = match &self.view {
            View::Reader(state) => (state.layout, state.zoom),
            View::Library => return canvas_rect,
        };
        if layout != self.settings.layout || (zoom - self.settings.zoom).abs() > f32::EPSILON {
            self.settings.layout = layout;
            self.settings.zoom = zoom;
            self.persist_settings();
        }
        if let Some(error) = outcome.save_error {
            self.set_status(error);
        }
        if outcome.back {
            if matches!(&self.view, View::Reader(state) if state.fullscreen) {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            }
            self.view = View::Library;
            ctx.request_repaint();
        }
        *content_ready = Some(outcome.ready);
        canvas_rect
    }

    fn edge_resize(&self, ui: &mut Ui, rect: Rect) {
        if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        const EDGE: f32 = 5.0;
        const CORNER: f32 = 12.0;
        let zones: [(Rect, ResizeDirection, egui::CursorIcon); 8] = [
            (
                Rect::from_min_max(rect.left_top(), rect.left_top() + vec2(CORNER, CORNER)),
                ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNwSe,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.right() - CORNER, rect.top()),
                    pos2(rect.right(), rect.top() + CORNER),
                ),
                ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.left(), rect.bottom() - CORNER),
                    pos2(rect.left() + CORNER, rect.bottom()),
                ),
                ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.right() - CORNER, rect.bottom() - CORNER),
                    pos2(rect.right(), rect.bottom()),
                ),
                ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeNwSe,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.left() + CORNER, rect.top()),
                    pos2(rect.right() - CORNER, rect.top() + EDGE),
                ),
                ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.left() + CORNER, rect.bottom() - EDGE),
                    pos2(rect.right() - CORNER, rect.bottom()),
                ),
                ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.left(), rect.top() + CORNER),
                    pos2(rect.left() + EDGE, rect.bottom() - CORNER),
                ),
                ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_max(
                    pos2(rect.right() - EDGE, rect.top() + CORNER),
                    pos2(rect.right(), rect.bottom() - CORNER),
                ),
                ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ),
        ];
        let pressed = ui.input(|i| i.pointer.primary_pressed());
        for (index, (zone, direction, cursor)) in zones.into_iter().enumerate() {
            let response = ui.interact(
                zone,
                ui.make_persistent_id(("window_edge", index)),
                Sense::click_and_drag(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(cursor);
            }
            if pressed && response.hovered() {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        }
    }

    fn screenshot_tick(&mut self, ctx: &Context, ready: Option<bool>) {
        let Some(hook) = &mut self.screenshot else {
            return;
        };
        if hook.requested {
            return;
        }
        ctx.request_repaint();
        hook.frame_count += 1;
        if ready == Some(true) {
            hook.ready_frames += 1;
        } else {
            hook.ready_frames = 0;
        }
        if hook.frame_count >= SCREENSHOT_MIN_FRAMES
            && hook.ready_frames >= SCREENSHOT_SETTLED_FRAMES
        {
            hook.requested = true;
            let path = hook.path.clone();
            let callback_ctx = ctx.clone();
            ctx.request_screenshot(move |image| {
                if let Err(error) = write_ppm(&path, &image) {
                    eprintln!(
                        "rust-read: could not write screenshot {}: {error}",
                        path.display()
                    );
                }
                callback_ctx.send_viewport_cmd(ViewportCommand::Close);
                callback_ctx.request_repaint();
            });
        }
    }
}

impl eframe::App for RustReadApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.sync_palette(&ctx);
        self.drain_workers(&ctx);

        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|file| {
                    let path = file.path().to_path_buf();
                    (is_pdf_path(&path) && path.is_file()).then_some(path)
                })
                .next_back()
        });
        let hovering_files = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if let Some(path) = dropped {
            self.open_pdf(&ctx, path);
        }
        if let Some((_, at)) = &self.status_message
            && at.elapsed() >= STATUS_TTL
        {
            self.status_message = None;
        }

        let rect = ui.max_rect();
        let background = self.palette.content;
        ui.painter()
            .rect_filled(rect, CornerRadius::ZERO, background);

        self.reader_keys(&ctx);
        let fullscreen = matches!(&self.view,View::Reader(s) if s.fullscreen);
        let title_rect = Rect::from_min_size(
            rect.min,
            vec2(rect.width(), if fullscreen { 0. } else { TITLEBAR_H }),
        );
        let title_action = if fullscreen {
            TitleBarAction::None
        } else {
            let mut title_ui =
                widgets::child_ui(ui, title_rect, Layout::top_down(egui::Align::Min));
            let reader_mode = matches!(self.view, View::Reader(_));
            let title_text = match &self.view {
                View::Library => "Rust-Read",
                View::Reader(state) => state.title.as_str(),
            };
            title_bar::show(
                &mut title_ui,
                &self.palette,
                &TitleBarProps {
                    title: title_text,
                    reader: reader_mode,
                    theme: self.settings.theme,
                },
            )
        };
        match title_action {
            TitleBarAction::Back => {
                self.view = View::Library;
                ctx.request_repaint();
            }
            TitleBarAction::Chapters => {
                if let View::Reader(s) = &mut self.view {
                    s.toggle_chapters(&ctx);
                }
            }
            TitleBarAction::Fullscreen => {
                if let View::Reader(s) = &mut self.view {
                    s.toggle_fullscreen(&ctx);
                }
            }
            TitleBarAction::CycleTheme => self.set_theme(&ctx, self.settings.theme.next()),
            TitleBarAction::None => {}
        }

        let body_rect = Rect::from_min_max(pos2(rect.left(), title_rect.bottom()), rect.max);
        let mut content_ready = None;
        let content_rect = if matches!(self.view, View::Reader(_)) {
            self.show_reader(ui, &ctx, body_rect, &mut content_ready)
        } else {
            self.show_library(ui, &ctx, body_rect, &mut content_ready)
        };

        if let Some((message, _)) = &self.status_message {
            show_status(&ctx, &self.palette, rect, content_rect, message);
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if hovering_files {
            paint_drop_overlay(&ctx, &self.palette, rect);
        }
        if !fullscreen {
            self.edge_resize(ui, rect);
        }
        self.screenshot_tick(&ctx, content_ready);
    }
}

fn is_pdf_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

fn show_status(ctx: &Context, pal: &Palette, root: Rect, content: Rect, message: &str) {
    let offset = vec2(
        content.left() - root.left() + 18.0,
        content.bottom() - root.bottom() - 18.0,
    );
    egui::Area::new(Id::unique("rust_read_status"))
        .order(Order::Foreground)
        .interactable(false)
        .anchor(Align2::LEFT_BOTTOM, offset)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(pal.surface)
                .stroke(Stroke::new(1.0, pal.separator))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(14, 8))
                .shadow(Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 0,
                    color: Color32::from_black_alpha(if pal.dark_mode { 90 } else { 34 }),
                })
                .show(ui, |ui| {
                    ui.set_max_width((content.width() - 64.0).clamp(160.0, 520.0));
                    ui.add(
                        Label::new(
                            RichText::new(message)
                                .font(widgets::regular(12.5))
                                .color(pal.text),
                        )
                        .selectable(false)
                        .wrap(),
                    );
                });
        });
}

fn paint_drop_overlay(ctx: &Context, pal: &Palette, rect: Rect) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::unique("rust_read_drop_overlay"),
    ));
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_black_alpha(if pal.dark_mode { 120 } else { 70 }),
    );
    let card = Rect::from_center_size(
        rect.center(),
        vec2((rect.width() - 80.0).clamp(240.0, 340.0), 128.0),
    );
    painter.rect_filled(card, CornerRadius::same(16), pal.surface);
    painter.rect_stroke(
        card,
        CornerRadius::same(16),
        Stroke::new(1.5, pal.accent),
        StrokeKind::Inside,
    );
    paint_icon(
        &painter,
        Rect::from_center_size(pos2(card.center().x, card.top() + 42.0), vec2(30.0, 30.0)),
        Icon::Book,
        pal.brand,
        1.8,
    );
    painter.text(
        pos2(card.center().x, card.top() + 82.0),
        Align2::CENTER_CENTER,
        "Drop a PDF to open",
        widgets::bold(16.0),
        pal.text,
    );
    painter.text(
        pos2(card.center().x, card.top() + 106.0),
        Align2::CENTER_CENTER,
        "Released files open in the reader",
        widgets::regular(11.8),
        pal.muted,
    );
}

fn write_ppm(path: &Path, image: &ColorImage) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let [width, height] = image.resolution();
    let mut bytes = Vec::with_capacity(width * height * 3 + 32);
    bytes.extend_from_slice(format!("P6\n{width} {height}\n255\n").as_bytes());
    for pixel in image.pixels() {
        let [r, g, b, _] = pixel.to_srgba_unmultiplied();
        bytes.extend_from_slice(&[r, g, b]);
    }
    fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LayoutMode;
    use eframe::egui::{
        Color32, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Theme, UiBuilder, pos2, vec2,
    };

    #[test]
    fn write_ppm_encodes_header_and_rgb_pixels() {
        let image = ColorImage::new(
            [2, 1],
            vec![Color32::from_rgb(10, 20, 30), Color32::from_rgb(40, 50, 60)],
        );
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("rust-read-ppm-{}-{nanos}.ppm", std::process::id()));
        write_ppm(&path, &image).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(&bytes, b"P6\n2 1\n255\n\x0a\x14\x1e\x28\x32\x3c");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn pdf_extension_check_is_case_insensitive() {
        assert!(is_pdf_path(Path::new("/tmp/Paper.PDF")));
        assert!(is_pdf_path(Path::new("notes.pdf")));
        assert!(!is_pdf_path(Path::new("notes.txt")));
        assert!(!is_pdf_path(Path::new("pdf")));
    }

    /// Build a tiny valid one-page PDF with text and a line, 200x300 pt.
    fn sample_pdf() -> Vec<u8> {
        let content =
            "BT /F1 24 Tf 40 150 Td (Rust-Read) Tj ET\n0 0 0 RG 4 w 30 100 m 170 100 l S\n";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut pdf = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
        }
        let xref_at = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in &offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    struct AppHarness {
        ctx: Context,
        time: f64,
    }

    impl AppHarness {
        fn new() -> Self {
            Self {
                ctx: Context::default(),
                time: 0.0,
            }
        }

        fn frame(&mut self, app: &mut RustReadApp, events: Vec<Event>) -> Option<bool> {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 820.0))),
                time: Some(self.time),
                events,
                system_theme: Some(Theme::Light),
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let mut content_ready = None;
            let mut output = ctx.run_ui(input, |ui| {
                app.reader_keys(&ctx);
                let body_top = if matches!(&app.view, View::Reader(state) if state.fullscreen) {
                    0.0
                } else {
                    TITLEBAR_H
                };
                let body = Rect::from_min_max(pos2(0.0, body_top), pos2(1280.0, 820.0));
                if matches!(app.view, View::Library) {
                    app.show_library(ui, &ctx, body, &mut content_ready);
                } else {
                    app.show_reader(ui, &ctx, body, &mut content_ready);
                }
            });
            output.textures_delta.clear();
            content_ready
        }

        fn sidebar_targets(&mut self) -> (Pos2, Pos2, [Pos2; 4]) {
            self.time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 820.0))),
                time: Some(self.time),
                ..Default::default()
            };
            let ctx = self.ctx.clone();
            let mut targets = (Pos2::ZERO, Pos2::ZERO, [Pos2::ZERO; 4]);
            let mut output = ctx.run_ui(input, |ui| {
                let area = Rect::from_min_max(pos2(0.0, TITLEBAR_H), pos2(232.0, 820.0));
                let inner =
                    Rect::from_min_max(area.min + vec2(14.0, 14.0), area.max - vec2(14.0, 12.0));
                let mut probe = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::top_down(egui::Align::Min))
                        .id_salt("sidebar_probe"),
                );
                probe.allocate_exact_size(vec2(inner.width(), 46.0), Sense::hover());
                probe.add_space(20.0);
                probe.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
                let (all_rect, _) =
                    probe.allocate_exact_size(vec2(inner.width(), 34.0), Sense::hover());
                probe.add_space(2.0);
                let (recent_rect, _) =
                    probe.allocate_exact_size(vec2(inner.width(), 34.0), Sense::hover());
                probe.add_space(20.0);
                probe.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
                probe.add_space(4.0);
                let (grid_rect, _) =
                    probe.allocate_exact_size(vec2(inner.width(), 76.0), Sense::hover());
                let gap = 8.0;
                let cell_w = ((inner.width() - gap) / 2.0).floor();
                let mut cells = [Pos2::ZERO; 4];
                for (index, cell) in cells.iter_mut().enumerate() {
                    let col = index % 2;
                    let row = index / 2;
                    *cell = pos2(
                        grid_rect.left() + col as f32 * (cell_w + gap) + cell_w * 0.5,
                        grid_rect.top() + row as f32 * (34.0 + gap) + 17.0,
                    );
                }
                targets = (all_rect.center(), recent_rect.center(), cells);
            });
            output.textures_delta.clear();
            targets
        }
    }

    fn key_event(k: Key) -> Event {
        Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn press(pos: Pos2) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    fn release(pos: Pos2) -> Vec<Event> {
        vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]
    }

    fn click(harness: &mut AppHarness, app: &mut RustReadApp, pos: Pos2) {
        harness.frame(app, press(pos));
        harness.frame(app, release(pos));
    }

    #[test]
    fn app_opens_pdf_remembers_recent_persists_settings_and_returns() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("rust-read-app-{}-{nanos}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join("config").join("config.json");
        let data_dir = dir.join("data");

        let alpha = dir.join("alpha.pdf");
        fs::write(&alpha, sample_pdf()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let beta = dir.join("beta.pdf");
        fs::write(&beta, sample_pdf()).unwrap();

        let mut harness = AppHarness::new();
        let ctx = harness.ctx.clone();
        let settings = Settings::default();
        let palette = resolve_palette(settings.theme, false);
        let mut app = RustReadApp {
            workers: Workers::new(ctx.clone(), false),
            settings,
            view: View::Library,
            entries: Vec::new(),
            thumbnails: HashMap::new(),
            thumb_requested: HashSet::new(),
            thumb_failed: HashSet::new(),
            search: String::new(),
            sort: SortBy::Recent,
            recent_only: false,
            scanning: false,
            palette,
            status_message: None,
            gallery_ui: GalleryUi::default(),
            screenshot: None,
            config_path: config_path.clone(),
            data_dir,
        };
        app.apply_scan(vec![alpha.clone(), beta.clone()]);
        assert_eq!(app.entries.len(), 2);
        let (all_c, recent_c, cells) = harness.sidebar_targets();

        // One warmup frame registers the gallery widgets for hit-testing.
        harness.frame(&mut app, vec![]);
        // Card 0 is the most recently modified PDF (beta.pdf).
        let card = pos2(348.6, 262.0);
        harness.frame(&mut app, press(card));
        harness.frame(&mut app, release(card));
        match &app.view {
            View::Reader(state) => assert_eq!(state.path, beta),
            View::Library => panic!("clicking a card should open the reader"),
        }
        assert_eq!(app.settings.recent.first(), Some(&beta));
        assert_eq!(
            config::load_settings(&config_path).recent.first(),
            Some(&beta)
        );

        // Wait for the worker to report the document geometry.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            app.drain_workers(&ctx);
            if matches!(&app.view, View::Reader(state) if state.info.is_some()) {
                break;
            }
            assert!(Instant::now() < deadline, "reader did not open in time");
            std::thread::sleep(Duration::from_millis(5));
            harness.frame(&mut app, vec![]);
        }

        // Zoom and layout changes persist to the config file.
        harness.frame(&mut app, vec![key_event(Key::Plus)]);
        assert!(matches!(&app.view, View::Reader(s) if (s.zoom - 1.25).abs() < 1e-4));
        assert!((app.settings.zoom - 1.25).abs() < 1e-4);
        let vertical_segment = pos2(1139.0, TITLEBAR_H + TOOLBAR_H * 0.5);
        harness.frame(&mut app, press(vertical_segment));
        harness.frame(&mut app, release(vertical_segment));
        assert!(matches!(&app.view, View::Reader(s) if s.layout == LayoutMode::Vertical));
        assert_eq!(app.settings.layout, LayoutMode::Vertical);
        let saved = config::load_settings(&config_path);
        assert!((saved.zoom - 1.25).abs() < 1e-4);
        assert_eq!(saved.layout, LayoutMode::Vertical);

        harness.frame(&mut app, vec![key_event(Key::F8)]);
        assert!(matches!(&app.view,View::Reader(s) if s.chapters.visible));
        harness.frame(&mut app, vec![key_event(Key::F11)]);
        assert!(matches!(&app.view,View::Reader(s) if s.fullscreen));
        harness.frame(&mut app, vec![key_event(Key::Escape)]);
        assert!(matches!(&app.view,View::Reader(s) if !s.fullscreen && s.chapters.visible));

        // Holding Escape through the transition leaves the document open.
        harness.frame(&mut app, vec![key_event(Key::Escape)]);
        assert!(matches!(&app.view, View::Reader(s) if !s.fullscreen));
        harness.frame(
            &mut app,
            vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );

        // Only F11's initial press enters fullscreen, and the top-edge overlay exits it.
        let f11 = || Event::Key {
            key: Key::F11,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        harness.frame(&mut app, vec![f11(), key_event(Key::F11)]);
        harness.frame(&mut app, vec![key_event(Key::F11), f11()]);
        assert!(matches!(&app.view, View::Reader(s) if s.fullscreen));
        let exit = pos2(640.0, 22.0);
        let overlay = egui::LayerId::new(Order::Foreground, Id::unique("reader_fullscreen_exit"));
        harness.frame(&mut app, vec![Event::PointerMoved(pos2(640.0, 60.0))]);
        assert_ne!(ctx.layer_id_at(exit), Some(overlay));
        for y in [2.0, 22.0, 22.0] {
            harness.frame(&mut app, vec![Event::PointerMoved(pos2(640.0, y))]);
        }
        assert_eq!(ctx.layer_id_at(exit), Some(overlay));
        click(&mut harness, &mut app, exit);
        assert!(matches!(&app.view, View::Reader(s) if !s.fullscreen && s.chapters.visible));

        // A fresh Escape in the normal reader returns to the library.
        harness.frame(&mut app, vec![key_event(Key::Escape)]);
        assert!(matches!(app.view, View::Library));
        harness.frame(&mut app, vec![]);

        // Sidebar navigation filters to recents; theme cells switch and persist.
        click(&mut harness, &mut app, recent_c);
        assert!(app.recent_only);
        click(&mut harness, &mut app, cells[1]);
        assert_eq!(app.settings.theme, ThemeMode::Dark);
        assert!(app.palette.dark_mode);
        assert_eq!(config::load_settings(&config_path).theme, ThemeMode::Dark);
        // Sidebar "All PDFs" clears the recent filter.
        harness.frame(&mut app, vec![]);
        click(&mut harness, &mut app, all_c);
        assert!(!app.recent_only);

        drop(app);
        let _ = fs::remove_dir_all(&dir);
    }
}
