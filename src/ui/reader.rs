use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use eframe::egui::{
    Align, Align2, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin,
    Order, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2,
    vec2,
};
use eframe::egui::{ColorImage, epaint::PathStroke};

use crate::annotations::{
    AnnotationDoc, Stroke as AnnotationStroke, Tool, load_annotations, normalize_point,
    save_annotations,
};
use crate::config::LayoutMode;
use crate::icons::{Icon, paint_icon};
use crate::pdf::RenderedPage;
use crate::theme::Palette;
use crate::ui::widgets;
use crate::workers::{PdfInfo, Workers};

pub const MIN_ZOOM: f32 = 0.4;
pub const MAX_ZOOM: f32 = 3.0;
pub const ZOOM_STEP: f32 = 1.25;
pub const MAX_CACHED_PAGES: usize = 12;
const PAGE_CACHE_BYTES: usize = 12 * 1024 * 1024;
pub const DEFAULT_ANNOTATION_COLOR: [u8; 3] = [196, 85, 45];

const SWATCHES: [([u8; 3], &str); 4] = [
    ([196, 85, 45], "Rust"),
    ([10, 132, 255], "Cobalt"),
    ([60, 60, 67], "Graphite"),
    ([230, 160, 40], "Amber"),
];

const VERTICAL_SIDE_MARGIN: f32 = 56.0;
const PAGE_GAP: f32 = 20.0;
const TOP_PAD: f32 = 28.0;
const BOTTOM_PAD: f32 = 96.0;
const MIN_POINT_STEP: f32 = 0.0015;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PageKey {
    pub path: PathBuf,
    pub page: usize,
    pub target_width: u32,
}

struct PageTile {
    texture: TextureHandle,
    page_rect: Rect,
    texture_uv: Rect,
}

pub struct CachedPage {
    tiles: Vec<PageTile>,
    pub width: u32,
    pub height: u32,
    pub last_used: u64,
}

impl CachedPage {
    fn upload(ctx: &Context, name: &str, rendered: RenderedPage, last_used: u64) -> Self {
        let width = rendered.width as usize;
        let height = rendered.height as usize;
        let max_side = ctx.input(|input| input.max_texture_side);
        let bleed = usize::from(max_side > 2);
        let step = max_side - 2 * bleed;
        let tile_width = if width <= max_side { width } else { step };
        let tile_height = if height <= max_side { height } else { step };
        let mut tiles = Vec::new();
        for y in (0..height).step_by(tile_height) {
            for x in (0..width).step_by(tile_width) {
                let right = (x + tile_width).min(width);
                let bottom = (y + tile_height).min(height);
                // Include the neighboring pixels so linear filtering continues across tile edges.
                let left_px = x.saturating_sub(bleed);
                let top_px = y.saturating_sub(bleed);
                let right_px = (right + bleed).min(width);
                let bottom_px = (bottom + bleed).min(height);
                let image_width = right_px - left_px;
                let image_height = bottom_px - top_px;
                let size = [image_width, image_height];
                let image =
                    if image_width == width {
                        ColorImage::from_rgba_unmultiplied(
                            size,
                            &rendered.rgba[top_px * width * 4..bottom_px * width * 4],
                        )
                    } else {
                        let mut colors = Vec::with_capacity(image_width * image_height);
                        for row in top_px..bottom_px {
                            let start = (row * width + left_px) * 4;
                            let end = start + image_width * 4;
                            colors.extend(
                                rendered.rgba[start..end].as_chunks::<4>().0.iter().map(
                                    |&[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a),
                                ),
                            );
                        }
                        ColorImage::new(size, colors)
                    };
                let page_rect = Rect::from_min_max(
                    pos2(x as f32 / width as f32, y as f32 / height as f32),
                    pos2(right as f32 / width as f32, bottom as f32 / height as f32),
                );
                let texture_uv = Rect::from_min_max(
                    pos2(
                        (x - left_px) as f32 / image_width as f32,
                        (y - top_px) as f32 / image_height as f32,
                    ),
                    pos2(
                        (right - left_px) as f32 / image_width as f32,
                        (bottom - top_px) as f32 / image_height as f32,
                    ),
                );
                let texture =
                    ctx.load_texture(format!("{name}:{x}:{y}"), image, TextureOptions::LINEAR);
                tiles.push(PageTile {
                    texture,
                    page_rect,
                    texture_uv,
                });
            }
        }
        Self {
            tiles,
            width: rendered.width,
            height: rendered.height,
            last_used,
        }
    }

    fn byte_size(&self) -> usize {
        self.tiles.iter().map(|tile| tile.texture.byte_size()).sum()
    }

    fn paint(&self, painter: &eframe::egui::Painter, rect: Rect) {
        for tile in &self.tiles {
            let tile_rect = Rect::from_min_max(
                rect.lerp_inside(tile.page_rect.min.to_vec2()),
                rect.lerp_inside(tile.page_rect.max.to_vec2()),
            );
            if painter.clip_rect().intersects(tile_rect) {
                painter.image(
                    tile.texture.id(),
                    tile_rect,
                    tile.texture_uv,
                    Color32::WHITE,
                );
            }
        }
    }
}

pub struct ReaderState {
    pub fullscreen: bool,
    fullscreen_exit_visible: bool,
    pub(crate) chapters: super::chapters::Chapters,
    pub path: PathBuf,
    pub title: String,
    pub info: Option<PdfInfo>,
    pub error: Option<String>,
    pub page: usize,
    pub layout: LayoutMode,
    pub zoom: f32,
    zoom_before_change: Option<f32>,
    pub textures: HashMap<PageKey, CachedPage>,
    pub pending: HashSet<PageKey>,
    pub render_errors: HashMap<PageKey, String>,
    pub annotations: AnnotationDoc,
    pub tool: Option<Tool>,
    pub color: [u8; 3],
    pub draft: Option<AnnotationStroke>,
    pub show_jump: bool,
    pub jump_text: String,
    pub scroll_to_page: Option<usize>,
    pub scroll_by: Option<f32>,
    pub last_scroll_y: f32,
    pub h_reset_scroll: bool,
    pub use_counter: u64,
    pub required_widths: Vec<u32>,
    pub page_offsets: Vec<f32>,
    pub visible_pages: HashSet<usize>,
}

#[derive(Default)]
pub struct ReaderOutcome {
    pub back: bool,
    pub save_error: Option<String>,
    pub ready: bool,
}

pub fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

pub fn fit_scale(page_size: [f32; 2], viewport: [f32; 2], layout: LayoutMode) -> f32 {
    let page_w = page_size[0].max(1.0);
    let page_h = page_size[1].max(1.0);
    let view_w = viewport[0].max(1.0);
    let view_h = viewport[1].max(1.0);
    match layout {
        LayoutMode::Vertical => view_w / page_w,
        LayoutMode::Horizontal => (view_w / page_w).min(view_h / page_h),
    }
}

pub fn display_size(page_size: [f32; 2], scale: f32, zoom: f32, _layout: LayoutMode) -> Vec2 {
    let zoom = clamp_zoom(zoom);
    vec2(
        page_size[0].max(1.0) * scale.max(0.0) * zoom,
        page_size[1].max(1.0) * scale.max(0.0) * zoom,
    )
}

pub fn target_width_px(display_width: f32, pixels_per_point: f32) -> u32 {
    if !display_width.is_finite() || !pixels_per_point.is_finite() {
        return 32;
    }
    (display_width * pixels_per_point)
        .round()
        .clamp(32.0, 2400.0) as u32
}

pub fn current_page_from_scroll(page_offsets: &[f32], scroll_y: f32, viewport_h: f32) -> usize {
    if page_offsets.is_empty() {
        return 0;
    }
    let center = scroll_y.max(0.0) + viewport_h.max(0.0) * 0.5;
    let mut current = 0;
    for (index, &offset) in page_offsets.iter().enumerate() {
        if offset <= center {
            current = index;
        } else {
            break;
        }
    }
    current
}

impl ReaderState {
    pub fn open(path: PathBuf, layout: LayoutMode, zoom: f32, data_dir: &Path) -> Self {
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "Document".to_string());
        let annotations = load_annotations(data_dir, &path);
        Self {
            fullscreen: false,
            fullscreen_exit_visible: false,
            chapters: Default::default(),
            path,
            title,
            info: None,
            error: None,
            page: 0,
            layout,
            zoom: clamp_zoom(zoom),
            zoom_before_change: None,
            textures: HashMap::new(),
            pending: HashSet::new(),
            render_errors: HashMap::new(),
            annotations,
            tool: None,
            color: DEFAULT_ANNOTATION_COLOR,
            draft: None,
            show_jump: false,
            jump_text: String::new(),
            scroll_to_page: Some(0),
            scroll_by: None,
            last_scroll_y: 0.0,
            h_reset_scroll: true,
            use_counter: 0,
            required_widths: Vec::new(),
            page_offsets: Vec::new(),
            visible_pages: HashSet::new(),
        }
    }

    pub fn toggle_fullscreen(&mut self, ctx: &Context) {
        self.fullscreen = !self.fullscreen;
        self.fullscreen_exit_visible = false;
        self.show_jump = false;
        self.scroll_to_page = Some(self.page);
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Fullscreen(self.fullscreen));
        ctx.request_repaint();
    }
    pub fn toggle_chapters(&mut self, ctx: &Context) {
        self.chapters.visible = !self.chapters.visible;
        self.scroll_to_page = Some(self.page);
        ctx.request_repaint();
    }

    pub fn page_count(&self) -> usize {
        self.info.as_ref().map(|i| i.page_count).unwrap_or(0)
    }

    pub fn apply_info(&mut self, info: PdfInfo) {
        let page = self.page.min(info.page_count.saturating_sub(1));
        self.page = page;
        self.info = Some(info);
        self.error = None;
        self.textures.clear();
        self.pending.clear();
        self.render_errors.clear();
        self.required_widths.clear();
        self.page_offsets.clear();
        self.scroll_to_page = Some(page);
        self.scroll_by = None;
        self.last_scroll_y = 0.0;
        self.h_reset_scroll = true;
    }

    pub fn set_open_error(&mut self, error: String) {
        self.error = Some(error);
    }

    pub fn begin_stroke(&mut self, page: usize, rel_pos: [f32; 2]) {
        let Some(tool) = self.tool else {
            return;
        };
        let width = match tool {
            Tool::Pencil => 0.0038,
            Tool::Underline => 0.0032,
        };
        self.draft = Some(AnnotationStroke {
            page,
            tool,
            color: self.color,
            width,
            points: vec![normalize_point(rel_pos)],
        });
    }

    pub fn extend_stroke(&mut self, rel_pos: [f32; 2]) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let point = normalize_point(rel_pos);
        match draft.tool {
            Tool::Underline => {
                if draft.points.len() < 2 {
                    draft.points.push(point);
                } else {
                    draft.points[1] = point;
                }
            }
            Tool::Pencil => {
                let needs_push = draft.points.last().is_none_or(|last| {
                    let dx = point[0] - last[0];
                    let dy = point[1] - last[1];
                    dx * dx + dy * dy >= MIN_POINT_STEP * MIN_POINT_STEP
                });
                if needs_push {
                    draft.points.push(point);
                }
            }
        }
    }

    pub fn finish_stroke(&mut self, data_dir: &Path) -> Result<(), String> {
        let Some(mut stroke) = self.draft.take() else {
            return Ok(());
        };
        if stroke.tool == Tool::Underline && stroke.points.len() == 1 {
            stroke.points.push(stroke.points[0]);
        }
        if stroke.points.is_empty() {
            return Ok(());
        }
        self.annotations.strokes.push(stroke);
        save_annotations(data_dir, &self.path, &self.annotations)
    }

    pub fn undo_stroke(&mut self, data_dir: &Path) -> Result<(), String> {
        if self.draft.take().is_some() {
            return Ok(());
        }
        if self.annotations.undo().is_none() {
            return Ok(());
        }
        save_annotations(data_dir, &self.path, &self.annotations)
    }

    pub fn handle_page_rendered(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        page: usize,
        target_width: u32,
        result: Result<RenderedPage, String>,
    ) {
        let key = PageKey {
            path,
            page,
            target_width,
        };
        if key.path != self.path {
            return;
        }
        self.pending.remove(&key);
        if self.required_widths.get(page).copied() != Some(target_width) {
            // Stale render (old zoom/layout). Never show it on the current page.
            return;
        }
        match result {
            Ok(rendered) => {
                self.use_counter = self.use_counter.wrapping_add(1);
                let name = format!("page:{}:{}:{}", self.path.display(), page, target_width);
                let cached = CachedPage::upload(ctx, &name, rendered, self.use_counter);
                self.textures.insert(key.clone(), cached);
                self.render_errors.remove(&key);
                self.evict();
            }
            Err(error) => {
                self.render_errors.insert(key, error);
            }
        }
    }

    pub fn handle_page_dropped(&mut self, path: &Path, page: usize, target_width: u32) {
        if path != self.path {
            return;
        }
        self.pending.remove(&PageKey {
            path: path.to_path_buf(),
            page,
            target_width,
        });
    }

    fn evict(&mut self) {
        let mut bytes: usize = self.textures.values().map(CachedPage::byte_size).sum();
        while bytes > PAGE_CACHE_BYTES || self.textures.len() > MAX_CACHED_PAGES {
            let Some(key) = self
                .textures
                .iter()
                .filter(|(key, _)| !self.is_protected(key))
                .min_by_key(|(_, cached)| cached.last_used)
                .map(|(key, _)| key.clone())
            else {
                // Visible pages still need their textures at the current zoom.
                break;
            };
            if let Some(cached) = self.textures.remove(&key) {
                bytes -= cached.byte_size();
            }
        }
    }

    fn is_protected(&self, key: &PageKey) -> bool {
        key.path == self.path
            && self.visible_pages.contains(&key.page)
            && self.required_widths.get(key.page) == Some(&key.target_width)
    }

    fn prune_pending(&mut self) {
        let path = self.path.clone();
        let required = &self.required_widths;
        self.pending.retain(|key| {
            key.path == path && required.get(key.page).copied() == Some(key.target_width)
        });
    }

    fn touch(&mut self, key: &PageKey) {
        if let Some(cached) = self.textures.get_mut(key) {
            self.use_counter = self.use_counter.wrapping_add(1);
            cached.last_used = self.use_counter;
        }
    }

    fn target_key(&self, page: usize) -> Option<PageKey> {
        self.required_widths.get(page).map(|&target_width| PageKey {
            path: self.path.clone(),
            page,
            target_width,
        })
    }
}

fn go_to_page(state: &mut ReaderState, target: usize) {
    let count = state.page_count();
    if count == 0 {
        return;
    }
    let target = target.min(count - 1);
    state.page = target;
    match state.layout {
        LayoutMode::Vertical => state.scroll_to_page = Some(target),
        LayoutMode::Horizontal => state.h_reset_scroll = true,
    }
}

fn step_page(state: &mut ReaderState, delta: isize) {
    let count = state.page_count();
    if count == 0 {
        return;
    }
    let target = (state.page as isize + delta).clamp(0, count as isize - 1) as usize;
    if target != state.page {
        go_to_page(state, target);
    }
}

fn set_zoom(state: &mut ReaderState, zoom: f32) {
    if !zoom.is_finite() {
        return;
    }
    let next = clamp_zoom(zoom);
    if (next - state.zoom).abs() > f32::EPSILON {
        if state.layout == LayoutMode::Vertical {
            state.zoom_before_change.get_or_insert(state.zoom);
        }
        state.zoom = next;
    }
}

fn multiply_zoom(state: &mut ReaderState, factor: f32) {
    set_zoom(state, state.zoom * factor);
}

fn reset_zoom(state: &mut ReaderState) {
    set_zoom(state, 1.0);
}

fn set_layout(state: &mut ReaderState, layout: LayoutMode) {
    if state.layout == layout {
        return;
    }
    state.zoom_before_change = None;
    state.layout = layout;
    state.draft = None;
    state.h_reset_scroll = true;
    if layout == LayoutMode::Vertical {
        state.scroll_to_page = Some(state.page);
    }
}

fn finish_draft(state: &mut ReaderState, data_dir: &Path, outcome: &mut ReaderOutcome) {
    if let Err(error) = state.finish_stroke(data_dir) {
        outcome.save_error = Some(error);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    data_dir: &Path,
    workers: &Workers,
    toolbar_rect: Rect,
    canvas_rect: Rect,
) -> ReaderOutcome {
    let mut outcome = ReaderOutcome::default();
    let editing_text = ctx.text_edit_focused();
    let mut canvas_rect = canvas_rect;
    if !state.fullscreen {
        show_toolbar(ui, ctx, pal, state, data_dir, toolbar_rect, &mut outcome);
        if state.chapters.visible && state.info.is_some() {
            let mut side = canvas_rect;
            side.min.x = side.max.x - (side.width() * 0.29).clamp(265., 380.);
            canvas_rect.max.x = side.min.x;
            if let Some(page) = state.chapters.show(ui, side, pal, &state.path, state.page) {
                go_to_page(state, page);
            }
            if !state.chapters.visible {
                state.scroll_to_page = Some(state.page);
                canvas_rect.max.x = side.max.x;
            }
        }
    }
    handle_shortcuts(
        ctx,
        state,
        canvas_rect,
        data_dir,
        &mut outcome,
        editing_text || ctx.text_edit_focused(),
    );
    if state.info.is_some() && !ctx.text_edit_focused() {
        let factor = ctx.input(|input| {
            if input
                .pointer
                .hover_pos()
                .is_some_and(|pos| canvas_rect.contains(pos))
            {
                input.zoom_delta()
            } else {
                1.0
            }
        });
        if factor.is_finite() && factor > 0.0 {
            multiply_zoom(state, factor);
        }
    }
    let clip = ui.clip_rect().intersect(canvas_rect);
    let mut canvas_ui = widgets::child_ui(ui, canvas_rect, Layout::top_down(Align::Min));
    canvas_ui.set_clip_rect(clip);
    show_canvas(
        &mut canvas_ui,
        ctx,
        pal,
        state,
        data_dir,
        workers,
        canvas_rect,
        &mut outcome,
    );
    if state.fullscreen {
        show_fullscreen_exit(ctx, pal, state, canvas_rect, ui.painter());
    }
    outcome
}

fn show_fullscreen_exit(
    ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    rect: Rect,
    painter: &eframe::egui::Painter,
) {
    let label = "Exit full screen";
    let width = widgets::pill_button_width(painter, label);
    let button = Rect::from_min_size(
        pos2(rect.center().x - width * 0.5, rect.top() + 8.0),
        vec2(width, 28.0),
    );
    let top_edge = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 12.0));
    let keep_open = Rect::from_min_max(
        pos2(button.left() - 8.0, rect.top()),
        button.right_bottom() + vec2(8.0, 8.0),
    );
    state.fullscreen_exit_visible = ctx.input(|input| {
        input.pointer.hover_pos().is_some_and(|pos| {
            top_edge.contains(pos) || (state.fullscreen_exit_visible && keep_open.contains(pos))
        })
    });
    if state.fullscreen_exit_visible
        && eframe::egui::Area::new(Id::unique("reader_fullscreen_exit"))
            .order(Order::Foreground)
            .fixed_pos(button.min)
            .fade_in(false)
            .show(ctx, |ui| {
                widgets::pill_button(
                    ui,
                    pal,
                    Icon::Maximize,
                    label,
                    "Exit full screen (Esc)",
                    false,
                )
            })
            .inner
    {
        state.toggle_fullscreen(ctx);
    }
}

pub(crate) fn key_pressed_once(input: &eframe::egui::InputState, key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(event,
            eframe::egui::Event::Key { key: event_key, pressed: true, repeat: false, .. }
            if *event_key == key
        )
    })
}

fn handle_shortcuts(
    ctx: &Context,
    state: &mut ReaderState,
    canvas_rect: Rect,
    data_dir: &Path,
    outcome: &mut ReaderOutcome,
    text_focused: bool,
) {
    let (
        escape,
        left,
        right,
        page_up,
        page_down,
        plus,
        minus,
        zero,
        pencil,
        underline,
        undo,
        plain,
    ) = ctx.input(|i| {
        (
            key_pressed_once(i, Key::Escape),
            i.key_pressed(Key::ArrowLeft),
            i.key_pressed(Key::ArrowRight),
            i.key_pressed(Key::PageUp),
            i.key_pressed(Key::PageDown),
            i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals),
            i.key_pressed(Key::Minus),
            i.key_pressed(Key::Num0),
            i.key_pressed(Key::P),
            i.key_pressed(Key::U),
            i.modifiers.command && i.key_pressed(Key::Z),
            !i.modifiers.command && !i.modifiers.alt,
        )
    });

    if escape && state.fullscreen {
        state.toggle_fullscreen(ctx);
        return;
    }
    if escape {
        if state.draft.take().is_some() {
            return;
        }
        if !text_focused {
            outcome.back = true;
            return;
        }
    }
    if text_focused || state.info.is_none() {
        return;
    }

    if undo && let Err(error) = state.undo_stroke(data_dir) {
        outcome.save_error = Some(error);
    }
    if plain {
        if pencil {
            toggle_tool(state, Tool::Pencil);
        }
        if underline {
            toggle_tool(state, Tool::Underline);
        }
        if plus {
            multiply_zoom(state, ZOOM_STEP);
        }
        if minus {
            multiply_zoom(state, 1.0 / ZOOM_STEP);
        }
        if zero {
            reset_zoom(state);
        }
    }

    let horizontal = state.layout == LayoutMode::Horizontal;
    if left || page_up {
        if horizontal || left {
            step_page(state, -1);
        } else {
            state.scroll_by = Some(-canvas_rect.height() * 0.86);
        }
    }
    if right || page_down {
        if horizontal || right {
            step_page(state, 1);
        } else {
            state.scroll_by = Some(canvas_rect.height() * 0.86);
        }
    }
}

fn toggle_tool(state: &mut ReaderState, tool: Tool) {
    if state.tool == Some(tool) {
        state.tool = None;
        state.draft = None;
    } else {
        state.tool = Some(tool);
        state.draft = None;
    }
}

fn toolbar_icon_button(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    icon: Icon,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("tb_icon", tooltip)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), pal.accent_soft);
    } else if hovered {
        painter.rect_filled(rect, CornerRadius::same(8), pal.hover);
    }
    let fg = if !enabled {
        pal.muted.gamma_multiply(0.55)
    } else if active {
        pal.accent
    } else {
        pal.text
    };
    paint_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(16.0, 16.0)),
        icon,
        fg,
        1.6,
    );
    let clicked = enabled && response.clicked();
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let _ = response.on_hover_text(tooltip);
    clicked
}

#[allow(clippy::too_many_arguments)]
fn toolbar_labeled_button(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    icon: Icon,
    label: &str,
    tooltip: &str,
    active: bool,
    enabled: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("tb_labeled", label)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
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
        pal.muted.gamma_multiply(0.55)
    } else if active {
        pal.accent
    } else {
        pal.text
    };
    paint_icon(
        painter,
        Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(16.0, 16.0)),
        icon,
        fg,
        1.6,
    );
    painter.text(
        pos2(rect.left() + 31.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        widgets::regular(13.0),
        fg,
    );
    let clicked = enabled && response.clicked();
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn toolbar_text_button(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    label: &str,
    tooltip: &str,
    enabled: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("tb_text", tooltip)),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, CornerRadius::same(7), pal.hover);
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        widgets::bold(12.5),
        if enabled { pal.text } else { pal.muted },
    );
    let clicked = enabled && response.clicked();
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    let _ = response.on_hover_text(tooltip);
    clicked
}

fn swatch_button(
    ui: &mut Ui,
    pal: &Palette,
    rect: Rect,
    color: [u8; 3],
    name: &str,
    active: bool,
) -> bool {
    let response = ui.interact(
        rect,
        ui.make_persistent_id(("tb_swatch", name)),
        Sense::click(),
    );
    let hovered = response.hovered();
    let painter = ui.painter();
    let center = rect.center();
    if hovered {
        painter.circle_filled(center, 12.0, pal.hover);
    }
    painter.circle_filled(center, 7.5, Color32::from_rgb(color[0], color[1], color[2]));
    if active {
        painter.circle_stroke(center, 10.5, Stroke::new(2.0, pal.text));
    } else if hovered {
        painter.circle_stroke(center, 10.0, Stroke::new(1.2, pal.muted));
    }
    let clicked = response.clicked();
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let _ = response.on_hover_text(format!("{name} ink"));
    clicked
}

fn show_toolbar(
    ui: &mut Ui,
    _ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    data_dir: &Path,
    rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    let painter = ui.painter().clone().with_clip_rect(rect);
    painter.rect_filled(rect, CornerRadius::ZERO, pal.content);
    let sep = Stroke::new(1.0, pal.separator);
    painter.line_segment(
        [
            pos2(rect.left(), rect.bottom() - 0.5),
            pos2(rect.right(), rect.bottom() - 0.5),
        ],
        sep,
    );
    let cy = rect.center().y;
    let top = cy - 16.0;
    let has_doc = state.info.is_some();

    let mut x = rect.left() + 16.0;

    // Zoom cluster: − 100% + Fit.
    let fit_w = widgets::text_button_width(&painter, "Fit").max(38.0);
    let cluster_w = 2.0 + 28.0 + 46.0 + 28.0 + 9.0 + fit_w + 2.0;
    let cluster = Rect::from_min_size(pos2(x, top), vec2(cluster_w, 32.0));
    painter.rect_filled(cluster, CornerRadius::same(9), pal.surface);
    painter.rect_stroke(
        cluster,
        CornerRadius::same(9),
        Stroke::new(1.0, pal.separator),
        StrokeKind::Inside,
    );
    let minus_rect = Rect::from_min_size(pos2(cluster.left() + 3.0, top + 2.0), vec2(28.0, 28.0));
    let pct_center = pos2(minus_rect.right() + 23.0, cy);
    let plus_rect =
        Rect::from_min_size(pos2(minus_rect.right() + 46.0, top + 2.0), vec2(28.0, 28.0));
    if toolbar_icon_button(
        ui,
        pal,
        minus_rect,
        Icon::Minus,
        "Zoom out (-)",
        false,
        has_doc,
    ) {
        multiply_zoom(state, 1.0 / ZOOM_STEP);
    }
    let mut percent = f64::from(state.zoom) * 100.0;
    let percent_rect = Rect::from_center_size(pct_center, vec2(44.0, 26.0));
    let mut percent_ui = widgets::child_ui(ui, percent_rect, Layout::top_down(Align::Center));
    percent_ui.add_enabled_ui(has_doc, |ui| {
        let response = ui
            .put(
                percent_rect,
                eframe::egui::DragValue::new(&mut percent)
                    .range(f64::from(MIN_ZOOM * 100.0)..=f64::from(MAX_ZOOM * 100.0))
                    .max_decimals(1)
                    .speed(0.5)
                    .suffix("%")
                    .update_while_editing(false)
                    .custom_parser(|text| text.trim().trim_end_matches('%').trim().parse().ok()),
            )
            .on_hover_text("Zoom. Click to type a percentage or drag to adjust.");
        if response.changed() {
            set_zoom(state, (percent / 100.0) as f32);
        }
    });
    if toolbar_icon_button(
        ui,
        pal,
        plus_rect,
        Icon::Plus,
        "Zoom in (+)",
        false,
        has_doc,
    ) {
        multiply_zoom(state, ZOOM_STEP);
    }
    painter.line_segment(
        [
            pos2(plus_rect.right() + 4.5, top + 8.0),
            pos2(plus_rect.right() + 4.5, top + 24.0),
        ],
        Stroke::new(1.0, pal.separator),
    );
    let fit_rect = Rect::from_min_size(pos2(plus_rect.right() + 9.0, top), vec2(fit_w, 32.0));
    let fit_tip = if state.layout == LayoutMode::Vertical {
        "Fit width (0)"
    } else {
        "Fit page (0)"
    };
    if toolbar_text_button(ui, pal, fit_rect, "Fit", fit_tip, has_doc) {
        reset_zoom(state);
    }
    x = cluster.right() + 10.0;

    painter.line_segment(
        [pos2(x + 4.0, top + 6.0), pos2(x + 4.0, top + 26.0)],
        Stroke::new(1.0, pal.separator),
    );
    x += 11.0;

    // Annotation tools.
    let pencil_w = widgets::icon_text_button_width(&painter, "Pencil");
    let pencil_rect = Rect::from_min_size(pos2(x, top), vec2(pencil_w, 32.0));
    if toolbar_labeled_button(
        ui,
        pal,
        pencil_rect,
        Icon::Pencil,
        "Pencil",
        "Pencil (P)",
        state.tool == Some(Tool::Pencil),
        has_doc,
    ) {
        toggle_tool(state, Tool::Pencil);
    }
    x += pencil_w + 4.0;
    let underline_w = widgets::icon_text_button_width(&painter, "Underline");
    let underline_rect = Rect::from_min_size(pos2(x, top), vec2(underline_w, 32.0));
    if toolbar_labeled_button(
        ui,
        pal,
        underline_rect,
        Icon::Underline,
        "Underline",
        "Underline (U)",
        state.tool == Some(Tool::Underline),
        has_doc,
    ) {
        toggle_tool(state, Tool::Underline);
    }
    x += underline_w + 10.0;

    // Ink swatches.
    for (color, name) in SWATCHES {
        let rect = Rect::from_min_size(pos2(x, top), vec2(24.0, 32.0));
        if swatch_button(ui, pal, rect, color, name, state.color == color) && has_doc {
            state.color = color;
        }
        x += 24.0;
    }
    x += 10.0;

    painter.line_segment(
        [pos2(x + 4.0, top + 6.0), pos2(x + 4.0, top + 26.0)],
        Stroke::new(1.0, pal.separator),
    );
    x += 10.0;

    // Undo is a repeatable LIFO over all strokes, including sidecar-loaded ones.
    let undo_w = widgets::icon_text_button_width(&painter, "Undo");
    let undo_rect = Rect::from_min_size(pos2(x, top), vec2(undo_w, 32.0));
    let can_undo = !state.annotations.strokes.is_empty() || state.draft.is_some();
    if toolbar_labeled_button(
        ui,
        pal,
        undo_rect,
        Icon::Undo,
        "Undo",
        "Undo last stroke (Ctrl+Z)",
        false,
        can_undo,
    ) && state.draft.take().is_none()
        && let Err(error) = state.undo_stroke(data_dir)
    {
        outcome.save_error = Some(error);
    }

    // Layout segmented control, right aligned.
    let seg_w = 168.0;
    let seg_rect = Rect::from_min_size(
        pos2(rect.right() - 16.0 - seg_w, cy - 15.0),
        vec2(seg_w, 30.0),
    );
    let mut seg_ui = widgets::child_ui(ui, seg_rect, Layout::left_to_right(Align::Center));
    let selected = if state.layout == LayoutMode::Vertical {
        0
    } else {
        1
    };
    if let Some(index) = widgets::segment_pair(
        &mut seg_ui,
        pal,
        ["Vertical", "Horizontal"],
        selected,
        "Page layout",
    ) {
        set_layout(
            state,
            if index == 0 {
                LayoutMode::Vertical
            } else {
                LayoutMode::Horizontal
            },
        );
    }
}

fn show_loading(_ui: &mut Ui, pal: &Palette, state: &ReaderState, rect: Rect) {
    let painter = _ui.painter().with_clip_rect(rect);
    let cx = rect.center().x;
    let start_y = rect.center().y - 70.0;
    let tile = Rect::from_center_size(pos2(cx, start_y), vec2(64.0, 64.0));
    painter.rect_filled(tile, CornerRadius::same(18), pal.surface);
    painter.rect_stroke(
        tile,
        CornerRadius::same(18),
        Stroke::new(1.0, pal.separator),
        StrokeKind::Inside,
    );
    paint_icon(
        &painter,
        Rect::from_center_size(tile.center(), vec2(30.0, 30.0)),
        Icon::Book,
        pal.brand,
        1.8,
    );
    painter.text(
        pos2(cx, start_y + 56.0),
        Align2::CENTER_CENTER,
        "Opening document…",
        widgets::bold(17.0),
        pal.text,
    );
    painter.text(
        pos2(cx, start_y + 82.0),
        Align2::CENTER_CENTER,
        widgets::ellipsize(
            &painter,
            &state.title,
            &widgets::regular(12.5),
            (rect.width() - 80.0).max(120.0),
        ),
        widgets::regular(12.5),
        pal.muted,
    );
}

fn show_error(
    ui: &mut Ui,
    pal: &Palette,
    state: &ReaderState,
    rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    let painter = ui.painter().with_clip_rect(rect);
    let cx = rect.center().x;
    let start_y = (rect.center().y - 150.0).max(rect.top() + 28.0);
    let tile = Rect::from_center_size(pos2(cx, start_y + 26.0), vec2(64.0, 64.0));
    painter.rect_filled(tile, CornerRadius::same(18), pal.surface);
    painter.rect_stroke(
        tile,
        CornerRadius::same(18),
        Stroke::new(1.0, pal.separator),
        StrokeKind::Inside,
    );
    paint_icon(
        &painter,
        Rect::from_center_size(tile.center(), vec2(30.0, 30.0)),
        Icon::Warning,
        pal.brand,
        1.7,
    );
    painter.text(
        pos2(cx, start_y + 86.0),
        Align2::CENTER_CENTER,
        "Couldn't open this PDF",
        widgets::bold(21.0),
        pal.text,
    );
    let title_font = widgets::regular(13.0);
    painter.text(
        pos2(cx, start_y + 114.0),
        Align2::CENTER_CENTER,
        widgets::ellipsize(
            &painter,
            &state.title,
            &title_font,
            (rect.width() - 96.0).max(160.0),
        ),
        title_font,
        pal.muted,
    );

    let error_text = state.error.as_deref().unwrap_or("Unknown error");
    let wrap_w = (rect.width() - 120.0).clamp(220.0, 520.0);
    let galley = painter.layout(
        error_text.to_string(),
        widgets::regular(12.5),
        pal.muted,
        wrap_w,
    );
    let galley_pos = pos2(cx - galley.size().x * 0.5, start_y + 138.0);
    let galley_bottom = galley_pos.y + galley.size().y;
    painter.galley(galley_pos, galley, pal.muted);

    let bw = widgets::text_button_width(&painter, "Back to Library");
    let btn_rect = Rect::from_center_size(pos2(cx, galley_bottom + 38.0), vec2(bw, 34.0));
    let mut child = ui.new_child(
        eframe::egui::UiBuilder::new()
            .max_rect(btn_rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect);
    if widgets::text_button(&mut child, pal, "Back to Library", "Esc", true, true) {
        outcome.back = true;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_canvas(
    ui: &mut Ui,
    ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    data_dir: &Path,
    workers: &Workers,
    rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, pal.canvas);
    if state.error.is_some() {
        show_error(ui, pal, state, rect, outcome);
        outcome.ready = true;
        return;
    }
    let Some(info) = state.info.clone() else {
        show_loading(ui, pal, state, rect);
        return;
    };
    match state.layout {
        LayoutMode::Vertical => {
            show_vertical(ui, ctx, pal, state, data_dir, workers, &info, rect, outcome)
        }
        LayoutMode::Horizontal => {
            show_horizontal(ui, ctx, pal, state, data_dir, workers, &info, rect, outcome)
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn show_vertical(
    ui: &mut Ui,
    ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    data_dir: &Path,
    workers: &Workers,
    info: &PdfInfo,
    rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    let n = info.page_count.max(1);
    let fit_w = (rect.width() - 2.0 * VERTICAL_SIDE_MARGIN - 10.0).max(120.0);
    let ppp = ctx.pixels_per_point();

    let mut offsets = Vec::with_capacity(n);
    let mut disps = Vec::with_capacity(n);
    let mut widths = Vec::with_capacity(n);
    let mut y = TOP_PAD;
    for page in 0..n {
        let size = info.page_sizes.get(page).copied().unwrap_or([612.0, 792.0]);
        let scale = fit_scale(size, [fit_w, rect.height()], LayoutMode::Vertical);
        let disp = display_size(size, scale, state.zoom, LayoutMode::Vertical);
        let disp = vec2(disp.x.max(32.0), disp.y.max(32.0));
        offsets.push(y);
        widths.push(target_width_px(disp.x, ppp));
        disps.push(disp);
        y += disp.y + PAGE_GAP;
    }
    let total_h = y - PAGE_GAP + BOTTOM_PAD;
    state.required_widths = widths.clone();
    let previous_page_top = state.page_offsets.get(state.page).copied();
    let old_zoom = state.zoom_before_change.take();
    state.page_offsets = offsets.clone();
    state.prune_pending();
    state.visible_pages.clear();

    let requested_offset = if let Some(target) = state.scroll_to_page.take() {
        Some(
            offsets
                .get(target.min(n.saturating_sub(1)))
                .map(|o| (o - 10.0).max(0.0))
                .unwrap_or(0.0),
        )
    } else if let (Some(old_zoom), Some(old_top), Some(&new_top)) =
        (old_zoom, previous_page_top, offsets.get(state.page))
    {
        // Keep the same part of the page in the middle of the viewport.
        let middle = rect.height() * 0.5;
        let local_y = state.last_scroll_y + middle - old_top;
        let offset = new_top + local_y * (state.zoom / old_zoom) - middle;
        Some(offset.clamp(0.0, (total_h - rect.height()).max(0.0)))
    } else if let Some(delta) = state.scroll_by.take() {
        let max_scroll = (total_h - rect.height()).max(0.0);
        Some((state.last_scroll_y + delta).clamp(0.0, max_scroll))
    } else {
        None
    };

    let mut scroll = eframe::egui::ScrollArea::vertical()
        .id_salt("reader_vertical")
        .auto_shrink([false, false])
        .scroll_bar_visibility(if state.fullscreen {
            eframe::egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        } else {
            eframe::egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        });
    if let Some(offset) = requested_offset {
        scroll = scroll.vertical_scroll_offset(offset);
    }

    let output = scroll.show_viewport(ui, |ui, viewport| {
        let width = ui.available_width();
        let (content_rect, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
        let origin = content_rect.min;
        let painter = ui.painter().clone();

        let mut visible = Vec::new();
        for (page, disp) in disps.iter().enumerate() {
            let top = offsets[page];
            if top + disp.y + PAGE_GAP <= viewport.min.y || top - PAGE_GAP >= viewport.max.y {
                continue;
            }
            visible.push(page);
        }
        state.visible_pages.extend(visible.iter().copied());
        state.evict();

        for &page in &visible {
            if let Some(key) = state.target_key(page) {
                if state.textures.contains_key(&key) {
                    state.touch(&key);
                } else if !state.render_errors.contains_key(&key)
                    && state.pending.insert(key.clone())
                {
                    workers.render_page(state.path.clone(), page, key.target_width);
                }
            }
        }

        let mut all_ready = true;
        for &page in &visible {
            let top = offsets[page];
            let disp = disps[page];
            let page_rect = Rect::from_min_size(
                pos2(origin.x + (width - disp.x) * 0.5, origin.y + top),
                disp,
            );
            let Some(key) = state.target_key(page) else {
                continue;
            };
            let tex = state.textures.get(&key);
            let error = state.render_errors.get(&key).map(String::as_str);
            if tex.is_none() && error.is_none() {
                all_ready = false;
            }
            paint_page(&painter, page_rect, pal, tex, error, page, state);
            handle_page_pointer(ui, state, data_dir, page, page_rect, outcome);
        }

        if state.draft.is_some() && ui.input(|i| i.pointer.primary_released()) {
            finish_draft(state, data_dir, outcome);
        }
        all_ready && !visible.is_empty()
    });

    state.last_scroll_y = output.state.clamped_offset().y;
    if n > 0 {
        state.page = current_page_from_scroll(
            &state.page_offsets,
            output.state.clamped_offset().y,
            rect.height(),
        )
        .min(n - 1);
    }
    outcome.ready = output.inner;
    if !state.fullscreen {
        show_pager(ctx, pal, rect, state);
    }
}

#[allow(clippy::too_many_arguments)]
fn show_horizontal(
    ui: &mut Ui,
    ctx: &Context,
    pal: &Palette,
    state: &mut ReaderState,
    data_dir: &Path,
    workers: &Workers,
    info: &PdfInfo,
    rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    let n = info.page_count.max(1);
    let page = state.page.min(n - 1);
    state.page = page;
    let view_w = (rect.width() - 124.0).max(120.0);
    let view_h = (rect.height() - 112.0).max(120.0);
    let ppp = ctx.pixels_per_point();

    let mut widths = Vec::with_capacity(n);
    let mut disps = Vec::with_capacity(n);
    for index in 0..n {
        let size = info
            .page_sizes
            .get(index)
            .copied()
            .unwrap_or([612.0, 792.0]);
        let scale = fit_scale(size, [view_w, view_h], LayoutMode::Horizontal);
        let disp = display_size(size, scale, state.zoom, LayoutMode::Horizontal);
        let disp = vec2(disp.x.max(32.0), disp.y.max(32.0));
        widths.push(target_width_px(disp.x, ppp));
        disps.push(disp);
    }
    state.required_widths = widths.clone();
    state.page_offsets.clear();
    state.prune_pending();
    state.visible_pages.clear();
    state.visible_pages.insert(page);
    state.evict();

    if let Some(key) = state.target_key(page) {
        if state.textures.contains_key(&key) {
            state.touch(&key);
        } else if !state.render_errors.contains_key(&key) && state.pending.insert(key.clone()) {
            workers.render_page(state.path.clone(), page, key.target_width);
        }
    }

    let disp = disps[page];
    let reset_scroll = std::mem::take(&mut state.h_reset_scroll);
    let mut scroll = eframe::egui::ScrollArea::both()
        .id_salt("reader_horizontal")
        .auto_shrink([false, false])
        .scroll_bar_visibility(if state.fullscreen {
            eframe::egui::scroll_area::ScrollBarVisibility::AlwaysHidden
        } else {
            eframe::egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
        });
    if reset_scroll {
        scroll = scroll.scroll_offset(Vec2::ZERO);
    }

    let output = scroll.show_viewport(ui, |ui, _viewport| {
        let available = ui.available_size();
        let content = vec2(
            available.x.max(disp.x + 96.0),
            available.y.max(disp.y + 96.0),
        );
        let (content_rect, _) = ui.allocate_exact_size(content, Sense::hover());
        let painter = ui.painter().clone();
        let page_rect = Rect::from_center_size(content_rect.center(), disp);
        let Some(key) = state.target_key(page) else {
            return false;
        };
        let tex = state.textures.get(&key);
        let error = state.render_errors.get(&key).map(String::as_str);
        let ready = tex.is_some() || error.is_some();
        paint_page(&painter, page_rect, pal, tex, error, page, state);
        handle_page_pointer(ui, state, data_dir, page, page_rect, outcome);
        ready
    });
    outcome.ready = output.inner;

    if state.fullscreen {
        return;
    }
    // Floating previous/next affordances for horizontal paging.
    let arrow_y = rect.top() + (rect.height() - 18.0) * 0.5;
    let left_center = pos2(rect.left() + 34.0, arrow_y);
    let right_center = pos2(rect.right() - 34.0, arrow_y);
    if floating_arrow(
        ctx,
        pal,
        left_center,
        Icon::ChevronLeft,
        "Previous page (←)",
        page > 0,
        "reader_prev_arrow",
    ) {
        step_page(state, -1);
    }
    if floating_arrow(
        ctx,
        pal,
        right_center,
        Icon::ChevronRight,
        "Next page (→)",
        page + 1 < n,
        "reader_next_arrow",
    ) {
        step_page(state, 1);
    }

    show_pager(ctx, pal, rect, state);
}

fn floating_arrow(
    ctx: &Context,
    pal: &Palette,
    center: Pos2,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
    id_salt: &'static str,
) -> bool {
    let size = 40.0;
    let pos = center - vec2(size * 0.5, size * 0.5);
    eframe::egui::Area::new(Id::unique(("reader_arrow", id_salt)))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (_, response) = ui.allocate_exact_size(
                vec2(size, size),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            let hovered = enabled && response.hovered();
            let painter = ui.painter();
            painter.circle_filled(
                center + vec2(0.0, 2.0),
                21.0,
                Color32::from_black_alpha(if pal.dark_mode { 70 } else { 24 }),
            );
            painter.circle_filled(
                center,
                20.0,
                if hovered {
                    pal.surface.gamma_multiply(1.08)
                } else {
                    pal.surface
                },
            );
            painter.circle_stroke(center, 20.0, Stroke::new(1.0, pal.separator));
            paint_icon(
                painter,
                Rect::from_center_size(center, vec2(18.0, 18.0)),
                icon,
                if enabled {
                    pal.text
                } else {
                    pal.muted.gamma_multiply(0.45)
                },
                1.8,
            );
            let clicked = enabled && response.clicked();
            let response = if enabled {
                response.on_hover_cursor(CursorIcon::PointingHand)
            } else {
                response
            };
            let _ = response.on_hover_text(tooltip);
            clicked
        })
        .inner
}

fn show_pager(ctx: &Context, pal: &Palette, canvas_rect: Rect, state: &mut ReaderState) {
    let total = state.page_count();
    if total == 0 {
        return;
    }
    let pill_w = 196.0;
    let pill_h = 38.0;
    let pos = pos2(
        canvas_rect.center().x - pill_w * 0.5,
        canvas_rect.bottom() - pill_h - 16.0,
    );
    let mut jump_to: Option<usize> = None;
    let mut prev = false;
    let mut next = false;

    eframe::egui::Area::new(Id::unique("reader_pager"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            let (pill, _) = ui.allocate_exact_size(vec2(pill_w, pill_h), Sense::hover());
            let painter = ui.painter().clone();
            painter.rect_filled(
                pill.translate(vec2(0.0, 3.0)).expand(1.0),
                CornerRadius::same(20),
                Color32::from_black_alpha(if pal.dark_mode { 80 } else { 26 }),
            );
            painter.rect_filled(pill, CornerRadius::same(19), pal.surface);
            painter.rect_stroke(
                pill,
                CornerRadius::same(19),
                Stroke::new(1.0, pal.separator),
                StrokeKind::Inside,
            );

            let can_prev = state.page > 0;
            let can_next = state.page + 1 < total;
            let prev_rect = Rect::from_min_size(pill.min + vec2(5.0, 5.0), vec2(28.0, 28.0));
            let next_rect = Rect::from_min_size(
                pos2(pill.right() - 33.0, pill.top() + 5.0),
                vec2(28.0, 28.0),
            );
            for (rect, icon, tip, enabled) in [
                (prev_rect, Icon::ChevronLeft, "Previous page", can_prev),
                (next_rect, Icon::ChevronRight, "Next page", can_next),
            ] {
                let response = ui.interact(
                    rect,
                    ui.make_persistent_id(("pager_arrow", tip)),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let hovered = enabled && response.hovered();
                if hovered {
                    let p = ui.painter();
                    p.circle_filled(rect.center(), 13.0, pal.hover);
                }
                paint_icon(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), vec2(15.0, 15.0)),
                    icon,
                    if enabled {
                        pal.text
                    } else {
                        pal.muted.gamma_multiply(0.45)
                    },
                    1.8,
                );
                let clicked = enabled && response.clicked();
                let response = if enabled {
                    response.on_hover_cursor(CursorIcon::PointingHand)
                } else {
                    response
                };
                let _ = response.on_hover_text(tip);
                if clicked {
                    if tip.starts_with("Previous") {
                        prev = true;
                    } else {
                        next = true;
                    }
                }
            }

            let count_label = format!("/ {total}");
            let count_font = widgets::mono(12.5);
            let count_w = widgets::text_width(ui.painter(), &count_label, &count_font);
            let field_w = 40.0;
            let group_w = field_w + 5.0 + count_w;
            let field_rect = Rect::from_min_size(
                pos2(pill.center().x - group_w * 0.5, pill.top() + 6.0),
                vec2(field_w, 26.0),
            );
            let field_id = Id::unique("reader_page_jump");
            let was_focused = ui.memory(|m| m.has_focus(field_id));
            if !was_focused {
                state.show_jump = false;
                state.jump_text = (state.page + 1).to_string();
            }
            let p = ui.painter();
            p.rect_filled(field_rect, CornerRadius::same(7), pal.content);
            p.rect_stroke(
                field_rect,
                CornerRadius::same(7),
                Stroke::new(
                    1.0,
                    if was_focused {
                        pal.accent
                    } else {
                        pal.separator
                    },
                ),
                StrokeKind::Inside,
            );
            let edit_rect = field_rect.shrink2(vec2(1.0, 1.0));
            let hint = (state.page + 1).to_string();
            let response = ui.put(
                edit_rect,
                eframe::egui::TextEdit::singleline(&mut state.jump_text)
                    .id(field_id)
                    .frame(Frame::NONE)
                    .margin(Margin::symmetric(0, 3))
                    .font(widgets::mono(13.0))
                    .text_color(pal.text)
                    .hint_text(hint)
                    .align(Align2::CENTER_CENTER)
                    .char_limit(4)
                    .desired_width(edit_rect.width()),
            );
            if response.changed() {
                state.jump_text.retain(|c| c.is_ascii_digit());
                state.jump_text.truncate(4);
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if was_focused && escape {
                state.show_jump = false;
                state.jump_text.clear();
                response.surrender_focus();
            } else if was_focused && enter {
                if state.show_jump
                    && let Ok(number) = state.jump_text.trim().parse::<usize>()
                    && (1..=total).contains(&number)
                {
                    jump_to = Some(number - 1);
                }
                state.show_jump = false;
                state.jump_text.clear();
                response.surrender_focus();
            } else if response.has_focus() && !state.show_jump {
                state.show_jump = true;
                state.jump_text.clear();
            } else if response.lost_focus() && state.show_jump {
                state.show_jump = false;
                state.jump_text.clear();
            }
            let _ = response.on_hover_text("Jump to page");

            ui.painter().text(
                pos2(field_rect.right() + 5.0, pill.center().y),
                Align2::LEFT_CENTER,
                count_label,
                count_font,
                pal.muted,
            );
        });

    if let Some(target) = jump_to {
        go_to_page(state, target);
    } else if prev {
        step_page(state, -1);
    } else if next {
        step_page(state, 1);
    }
}

fn paint_page(
    painter: &eframe::egui::Painter,
    rect: Rect,
    pal: &Palette,
    texture: Option<&CachedPage>,
    error: Option<&str>,
    page: usize,
    state: &ReaderState,
) {
    widgets::paint_page_shadow(painter, rect, 4);
    painter.rect_filled(rect, CornerRadius::same(3), Color32::WHITE);
    let content = painter.with_clip_rect(rect);

    // Scale the previous image of this page while its new zoom level renders.
    let texture = texture.or_else(|| {
        if error.is_some() {
            return None;
        }
        state
            .textures
            .iter()
            .filter(|(key, _)| key.page == page && key.path == state.path)
            .max_by_key(|(key, _)| key.target_width)
            .map(|(_, cached)| cached)
    });
    if let Some(texture) = texture {
        texture.paint(&content, rect);
    } else if let Some(error) = error {
        let bg = if pal.dark_mode {
            Color32::from_rgb(0x2B, 0x23, 0x23)
        } else {
            Color32::from_rgb(0xFB, 0xF2, 0xF0)
        };
        content.rect_filled(rect, CornerRadius::same(3), bg);
        let margin = (rect.width() * 0.06).clamp(18.0, 36.0);
        paint_icon(
            &content,
            Rect::from_min_size(
                pos2(rect.left() + margin, rect.top() + margin),
                vec2(22.0, 22.0),
            ),
            Icon::Warning,
            pal.brand,
            1.6,
        );
        content.text(
            pos2(rect.left() + margin + 30.0, rect.top() + margin + 11.0),
            Align2::LEFT_CENTER,
            format!("Could not render page {}", page + 1),
            widgets::bold(14.0),
            pal.text,
        );
        let wrap_w = (rect.width() - 2.0 * margin).max(80.0);
        let galley = content.layout(error.to_string(), widgets::regular(12.0), pal.muted, wrap_w);
        content.galley(
            pos2(rect.left() + margin, rect.top() + margin + 36.0),
            galley,
            pal.muted,
        );
    } else {
        // Pending render: a paper placeholder with a hint near the top of the page.
        let hint_color = Color32::from_rgb(0x86, 0x86, 0x8B);
        let font_size = if rect.width() < 240.0 { 10.5 } else { 12.0 };
        content.text(
            pos2(rect.center().x, rect.top() + 24.0),
            Align2::CENTER_CENTER,
            format!("Rendering page {}…", page + 1),
            widgets::regular(font_size),
            hint_color,
        );
        let margin_x = (rect.width() * 0.12).clamp(16.0, 72.0);
        let mut line_y = rect.top() + 52.0;
        let line_h = (rect.height() * 0.007).clamp(2.0, 6.0);
        let step = (rect.height() * 0.035).clamp(12.0, 26.0);
        for frac in [0.92, 0.76, 0.86, 0.62, 0.9, 0.7, 0.84, 0.5] {
            if line_y + line_h > rect.bottom() - 12.0 {
                break;
            }
            let w = (rect.width() - 2.0 * margin_x) * frac;
            content.rect_filled(
                Rect::from_min_size(pos2(rect.left() + margin_x, line_y), vec2(w, line_h)),
                CornerRadius::same(2),
                Color32::from_gray(230),
            );
            line_y += step;
        }
    }

    // Annotations and the live draft are overlays clipped to the page.
    let overlay = painter.with_clip_rect(rect);
    for stroke in &state.annotations.strokes {
        if stroke.page == page {
            paint_stroke(&overlay, rect, stroke);
        }
    }
    if let Some(draft) = &state.draft
        && draft.page == page
    {
        paint_stroke(&overlay, rect, draft);
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, Color32::from_black_alpha(24)),
        StrokeKind::Inside,
    );
}

fn paint_stroke(painter: &eframe::egui::Painter, page_rect: Rect, stroke: &AnnotationStroke) {
    if stroke.points.is_empty() {
        return;
    }
    let color = Color32::from_rgb(stroke.color[0], stroke.color[1], stroke.color[2]);
    let width = (stroke.width * page_rect.width()).max(1.25);
    let to_screen = |point: &[f32; 2]| -> Pos2 {
        pos2(
            page_rect.left() + point[0] * page_rect.width(),
            page_rect.top() + point[1] * page_rect.height(),
        )
    };
    let points: Vec<Pos2> = stroke.points.iter().map(to_screen).collect();
    let first = points[0];
    let last = *points.last().unwrap_or(&first);

    match stroke.tool {
        Tool::Underline => {
            if (last - first).length_sq() > 0.01 {
                painter.line_segment([first, last], Stroke::new(width, color));
            }
            painter.circle_filled(first, width * 0.5, color);
            painter.circle_filled(last, width * 0.5, color);
        }
        Tool::Pencil => {
            if points.len() >= 2 {
                painter.line(points, PathStroke::new(width, color));
            }
            painter.circle_filled(first, width * 0.5, color);
            if (last - first).length_sq() > 0.01 {
                painter.circle_filled(last, width * 0.5, color);
            }
        }
    }
}

fn rel_pos(page_rect: Rect, pos: Pos2) -> [f32; 2] {
    let w = page_rect.width().max(1.0);
    let h = page_rect.height().max(1.0);
    [
        (pos.x - page_rect.left()) / w,
        (pos.y - page_rect.top()) / h,
    ]
}

fn handle_page_pointer(
    ui: &mut Ui,
    state: &mut ReaderState,
    data_dir: &Path,
    page: usize,
    page_rect: Rect,
    outcome: &mut ReaderOutcome,
) {
    if state.tool.is_none() {
        return;
    }
    let response = ui.interact(
        page_rect,
        ui.make_persistent_id(("reader_page", page)),
        Sense::click_and_drag(),
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    let pressed = ui.input(|i| i.pointer.primary_pressed());
    let released = ui.input(|i| i.pointer.primary_released());
    if pressed
        && response.hovered()
        && state.draft.is_none()
        && let Some(pos) = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.latest_pos()))
    {
        state.begin_stroke(page, rel_pos(page_rect, pos));
    }
    if state.draft.as_ref().is_some_and(|draft| draft.page == page) {
        if let Some(pos) = response.interact_pointer_pos() {
            state.extend_stroke(rel_pos(page_rect, pos));
        }
        if released {
            finish_draft(state, data_dir, outcome);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::load_annotations;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "rust-read-reader-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn large_page_upload_splits_at_the_texture_limit_without_downsampling() {
        let ctx = Context::default();
        ctx.begin_pass(eframe::egui::RawInput {
            max_texture_side: Some(1024),
            ..Default::default()
        });
        let page = CachedPage::upload(
            &ctx,
            "large-page",
            RenderedPage {
                width: 1100,
                height: 1100,
                rgba: vec![255; 1100 * 1100 * 4],
            },
            0,
        );

        assert_eq!([page.width, page.height], [1100, 1100]);
        assert_eq!(page.tiles.len(), 4);
        assert_eq!(page.tiles[0].texture.resolution(), [1023, 1023]);
        assert_eq!(page.tiles[3].texture.resolution(), [79, 79]);
        assert_eq!(page.tiles[0].page_rect.min, Pos2::ZERO);
        assert_eq!(page.tiles[3].page_rect.max, pos2(1.0, 1.0));
        assert_eq!(
            page.tiles[0].page_rect.right(),
            page.tiles[1].page_rect.left()
        );
        assert_eq!(
            page.tiles[0].page_rect.bottom(),
            page.tiles[2].page_rect.top()
        );
        let mut output = ctx.end_pass();
        output.textures_delta.clear();
    }

    #[test]
    fn page_cache_evicts_offscreen_textures_by_bytes_before_count() {
        let dir = temp_dir("texture-cache");
        let path = dir.join("sample.pdf");
        let mut reader = ReaderState::open(path.clone(), LayoutMode::Vertical, 1.0, &dir);
        reader.required_widths = vec![1200; 3];
        reader.visible_pages.insert(0);
        let ctx = Context::default();

        for page in 0..3 {
            reader.handle_page_rendered(
                &ctx,
                path.clone(),
                page,
                1200,
                Ok(RenderedPage {
                    width: 1200,
                    height: 1200,
                    rgba: vec![255; 1200 * 1200 * 4],
                }),
            );
        }

        assert!(reader.textures.contains_key(&reader.target_key(0).unwrap()));
        assert!(!reader.textures.contains_key(&reader.target_key(1).unwrap()));
        assert!(reader.textures.contains_key(&reader.target_key(2).unwrap()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn fit_scale_uses_fit_width_or_fit_page() {
        let page = [600.0, 800.0];
        let vertical = fit_scale(page, [300.0, 500.0], LayoutMode::Vertical);
        assert!((vertical - 0.5).abs() < 1e-6);
        let horizontal = fit_scale(page, [300.0, 500.0], LayoutMode::Horizontal);
        assert!((horizontal - 0.5).abs() < 1e-6);
        let page_bound = fit_scale(page, [600.0, 400.0], LayoutMode::Horizontal);
        assert!((page_bound - 0.5).abs() < 1e-6);
        let width_bound = fit_scale(page, [300.0, 800.0], LayoutMode::Horizontal);
        assert!((width_bound - 0.5).abs() < 1e-6);
    }

    #[test]
    fn display_size_and_zoom_clamp() {
        let page = [600.0, 800.0];
        let size = display_size(page, 0.5, 2.0, LayoutMode::Vertical);
        assert!((size.x - 600.0).abs() < 1e-4);
        assert!((size.y - 800.0).abs() < 1e-4);
        assert_eq!(clamp_zoom(0.1), MIN_ZOOM);
        assert_eq!(clamp_zoom(9.0), MAX_ZOOM);
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
        assert_eq!(clamp_zoom(1.5), 1.5);
        let huge = display_size(page, 1.0, 50.0, LayoutMode::Horizontal);
        assert!((huge.x - 1800.0).abs() < 1e-4);
    }

    #[test]
    fn target_width_is_bounded() {
        assert_eq!(target_width_px(800.0, 1.5), 1200);
        assert_eq!(target_width_px(5000.0, 2.0), 2400);
        assert_eq!(target_width_px(1.0, 1.0), 32);
        assert_eq!(target_width_px(f32::NAN, 1.0), 32);
        assert_eq!(target_width_px(300.0, 0.0), 32);
    }

    #[test]
    fn current_page_tracks_viewport_center() {
        let offsets = [28.0, 648.0, 1268.0];
        assert_eq!(current_page_from_scroll(&offsets, 0.0, 800.0), 0);
        assert_eq!(current_page_from_scroll(&offsets, 200.0, 800.0), 0);
        assert_eq!(current_page_from_scroll(&offsets, 450.0, 800.0), 1);
        assert_eq!(current_page_from_scroll(&offsets, 500.0, 800.0), 1);
        assert_eq!(current_page_from_scroll(&offsets, 2000.0, 800.0), 2);
        assert_eq!(current_page_from_scroll(&[], 100.0, 800.0), 0);
    }

    #[test]
    fn stroke_lifecycle_saves_and_undoes() {
        let data = temp_dir("annotations");
        let pdf = data.join("paper.pdf");
        fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let mut state = ReaderState::open(pdf.clone(), LayoutMode::Vertical, 1.0, &data);
        state.tool = Some(Tool::Pencil);
        state.color = [10, 132, 255];
        state.begin_stroke(0, [0.1, 0.2]);
        state.extend_stroke([0.2, 0.3]);
        state.extend_stroke([0.3, 0.25]);
        state.finish_stroke(&data).unwrap();

        let saved = load_annotations(&data, &pdf);
        assert_eq!(saved.strokes.len(), 1);
        assert_eq!(saved.strokes[0].tool, Tool::Pencil);
        assert_eq!(saved.strokes[0].color, [10, 132, 255]);
        assert_eq!(saved.strokes[0].points[0], [0.1, 0.2]);
        assert!(saved.strokes[0].points.len() >= 2);

        state.undo_stroke(&data).unwrap();
        assert!(load_annotations(&data, &pdf).strokes.is_empty());
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn underline_keeps_start_and_latest_point() {
        let data = temp_dir("underline");
        let pdf = data.join("paper.pdf");
        fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let mut state = ReaderState::open(pdf.clone(), LayoutMode::Vertical, 1.0, &data);
        state.tool = Some(Tool::Underline);
        state.begin_stroke(1, [0.1, 0.5]);
        state.extend_stroke([0.4, 0.55]);
        state.extend_stroke([0.7, 0.5]);
        state.finish_stroke(&data).unwrap();
        let saved = load_annotations(&data, &pdf);
        assert_eq!(saved.strokes[0].page, 1);
        assert_eq!(saved.strokes[0].points, vec![[0.1, 0.5], [0.7, 0.5]]);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn tools_ignore_input_when_none_and_undo_walks_loaded_sidecar() {
        let data = temp_dir("tools");
        let pdf = data.join("paper.pdf");
        fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let mut state = ReaderState::open(pdf.clone(), LayoutMode::Vertical, 1.0, &data);
        state.begin_stroke(0, [0.5, 0.5]);
        state.extend_stroke([0.6, 0.6]);
        assert!(state.draft.is_none());
        assert!(load_annotations(&data, &pdf).strokes.is_empty());

        // Two pre-existing strokes in the sidecar are undoable LIFO.
        let mut doc = AnnotationDoc::new(&pdf);
        for x in [0.2, 0.4] {
            doc.strokes.push(AnnotationStroke {
                page: 0,
                tool: Tool::Underline,
                color: DEFAULT_ANNOTATION_COLOR,
                width: 0.003,
                points: vec![[x, 0.5], [x + 0.1, 0.5]],
            });
        }
        save_annotations(&data, &pdf, &doc).unwrap();
        let mut state = ReaderState::open(pdf.clone(), LayoutMode::Vertical, 1.0, &data);
        state.undo_stroke(&data).unwrap();
        assert_eq!(load_annotations(&data, &pdf).strokes.len(), 1);
        state.undo_stroke(&data).unwrap();
        assert!(load_annotations(&data, &pdf).strokes.is_empty());
        state.undo_stroke(&data).unwrap();
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn stale_render_results_are_ignored() {
        // Without a UI context we can still exercise the guard around required widths via a fake key.
        let data = temp_dir("stale");
        let pdf = data.join("paper.pdf");
        fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let mut state = ReaderState::open(pdf, LayoutMode::Vertical, 1.0, &data);
        state.required_widths = vec![800];
        state.pending.insert(PageKey {
            path: state.path.clone(),
            page: 0,
            target_width: 400,
        });
        state.handle_page_dropped(&state.path.clone(), 0, 400);
        assert!(state.pending.is_empty());
        let _ = fs::remove_dir_all(&data);
    }
}
