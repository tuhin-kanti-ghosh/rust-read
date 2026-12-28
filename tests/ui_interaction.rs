//! Headless egui interaction tests for widget wiring that pure unit tests cannot reach.
//! Real pointer and keyboard events are fed through `Context::run_ui`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eframe::egui::{
    self, Color32, ColorImage, Context, Event, FontId, Key, Layout, Modifiers, PointerButton, Pos2,
    RawInput, Rect, Sense, TextureHandle, TextureOptions, Theme, Ui, UiBuilder, pos2, vec2,
};
use rust_read::annotations::{Tool, load_annotations};
use rust_read::config::LayoutMode;
use rust_read::library::{LibraryEntry, SortBy};
use rust_read::pdf::RenderedPage;
use rust_read::theme::{Palette, ThemeMode, resolve_palette};
use rust_read::ui::gallery::{self, GalleryAction, GalleryParams, GalleryUi};
use rust_read::ui::reader::{self, ReaderOutcome, ReaderState};
use rust_read::ui::sidebar::{self, SidebarAction, SidebarProps};
use rust_read::ui::title_bar::{self, TitleBarAction, TitleBarProps};
use rust_read::ui::widgets;
use rust_read::workers::{PdfInfo, Workers};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("rust-read-ui-{}-{name}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const SCREEN: [f32; 2] = [1280.0, 820.0];

fn light_palette() -> Palette {
    resolve_palette(ThemeMode::Light, false)
}

struct Harness {
    ctx: Context,
    time: f64,
}

impl Harness {
    fn new() -> Self {
        Self {
            ctx: Context::default(),
            time: 0.0,
        }
    }

    fn run(&mut self, events: Vec<Event>, mut run: impl FnMut(&mut Ui)) {
        self.time += 1.0 / 60.0;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(SCREEN[0], SCREEN[1]))),
            time: Some(self.time),
            events,
            system_theme: Some(Theme::Light),
            ..Default::default()
        };
        let ctx = self.ctx.clone();
        let mut output = ctx.run_ui(input, |ui| run(ui));
        // No renderer consumes GPU texture updates in headless tests.
        output.textures_delta.clear();
    }
}

fn text_w(ctx: &Context, text: &str, font: FontId) -> f32 {
    ctx.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_string(), font, Color32::WHITE)
            .size()
            .x
    })
}

fn key(k: Key) -> Event {
    key_mod(k, Modifiers::NONE)
}

fn key_mod(k: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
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

fn toolbar_rect() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(SCREEN[0], 48.0))
}

fn canvas_rect() -> Rect {
    Rect::from_min_max(pos2(0.0, 48.0), pos2(SCREEN[0], SCREEN[1]))
}

fn white_page(width: u32, height: u32) -> RenderedPage {
    RenderedPage {
        width,
        height,
        rgba: vec![0xFF; (width as usize) * (height as usize) * 4],
    }
}

fn reader_frame(
    harness: &mut Harness,
    state: &mut ReaderState,
    outcome: &mut ReaderOutcome,
    data_dir: &Path,
    workers: &Workers,
    events: Vec<Event>,
) {
    let pal = light_palette();
    let ctx = harness.ctx.clone();
    harness.run(events, |ui| {
        *outcome = reader::show(
            ui,
            &ctx,
            &pal,
            state,
            data_dir,
            workers,
            toolbar_rect(),
            canvas_rect(),
        );
    });
}

struct ReaderRig {
    harness: Harness,
    data: PathBuf,
    pdf: PathBuf,
    workers: Workers,
    state: ReaderState,
    outcome: ReaderOutcome,
    _dir: TempDir,
}

impl ReaderRig {
    fn new(name: &str, layout: LayoutMode) -> Self {
        let dir = TempDir::new(name);
        let data = dir.path().join("data");
        fs::create_dir_all(&data).unwrap();
        let pdf = dir.path().join("paper.pdf");
        fs::write(&pdf, b"%PDF-1.4\n").unwrap();
        let harness = Harness::new();
        let workers = Workers::new(harness.ctx.clone(), false);
        let mut state = ReaderState::open(pdf.clone(), layout, 1.0, &data);
        state.apply_info(PdfInfo {
            path: pdf.clone(),
            page_count: 2,
            page_sizes: vec![[600.0, 800.0]; 2],
        });
        let mut rig = Self {
            harness,
            data,
            pdf,
            workers,
            state,
            outcome: ReaderOutcome::default(),
            _dir: dir,
        };
        rig.frame(vec![]);
        rig.inject_pages();
        rig.frame(vec![]);
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        reader_frame(
            &mut self.harness,
            &mut self.state,
            &mut self.outcome,
            &self.data,
            &self.workers,
            events,
        );
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(press(pos));
        self.frame(release(pos));
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.frame(press(from));
        for step in 1..=4 {
            let t = step as f32 / 4.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.frame(release(to));
    }

    fn inject_pages(&mut self) {
        for page in 0..self.state.page_count() {
            let width = self.state.required_widths[page];
            let height = ((width as f32) * 800.0 / 600.0).round().max(1.0) as u32;
            self.state.handle_page_rendered(
                &self.harness.ctx,
                self.pdf.clone(),
                page,
                width,
                Ok(white_page(width, height)),
            );
        }
    }

    fn horizontal_page_rect() -> Rect {
        let canvas = canvas_rect();
        let view_w = (canvas.width() - 124.0).max(120.0);
        let view_h = (canvas.height() - 112.0).max(120.0);
        let scale = (view_w / 600.0_f32).min(view_h / 800.0_f32);
        Rect::from_center_size(canvas.center(), vec2(600.0 * scale, 800.0 * scale))
    }
}

#[test]
fn reader_pointer_drawing_persists_and_undoes() {
    let mut rig = ReaderRig::new("draw", LayoutMode::Horizontal);
    assert!(rig.outcome.ready, "injected page should be ready");
    assert_eq!(rig.state.textures.len(), 2);

    let page = ReaderRig::horizontal_page_rect();
    let start = pos2(page.center().x - 40.0, page.top() + 140.0);
    let end = pos2(page.center().x + 60.0, page.top() + 220.0);
    let norm = |p: Pos2| {
        [
            (p.x - page.left()) / page.width(),
            (p.y - page.top()) / page.height(),
        ]
    };

    // No tool: dragging on a page does nothing.
    rig.drag(start, end);
    assert!(rig.state.draft.is_none());
    assert!(rig.state.annotations.strokes.is_empty());

    // P toggles Pencil on; drag commits one stroke and writes the sidecar.
    rig.frame(vec![key(Key::P)]);
    assert_eq!(rig.state.tool, Some(Tool::Pencil));
    rig.drag(start, end);
    assert!(
        rig.outcome.save_error.is_none(),
        "unexpected save failure: {:?}",
        rig.outcome.save_error
    );
    assert!(rig.state.draft.is_none());
    assert_eq!(rig.state.annotations.strokes.len(), 1);
    let stroke = rig.state.annotations.strokes[0].clone();
    assert_eq!(stroke.page, 0);
    assert_eq!(stroke.tool, Tool::Pencil);
    assert_eq!(stroke.color, [196, 85, 45]);
    assert!(stroke.points.len() >= 3);
    let first = stroke.points.first().unwrap();
    let last = stroke.points.last().unwrap();
    let expected_first = norm(start);
    let expected_last = norm(end);
    assert!((first[0] - expected_first[0]).abs() < 1e-3);
    assert!((first[1] - expected_first[1]).abs() < 1e-3);
    assert!((last[0] - expected_last[0]).abs() < 1e-3);
    assert!((last[1] - expected_last[1]).abs() < 1e-3);
    let saved = load_annotations(&rig.data, &rig.pdf);
    assert_eq!(saved.strokes, vec![stroke]);

    // Ctrl+Z undoes and saves the empty sidecar.
    rig.frame(vec![
        Event::ModifiersChanged(Modifiers::COMMAND),
        key_mod(Key::Z, Modifiers::COMMAND),
    ]);
    rig.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    assert!(rig.state.annotations.strokes.is_empty());
    assert!(load_annotations(&rig.data, &rig.pdf).strokes.is_empty());

    // U switches to Underline; the drag keeps start and latest point.
    rig.frame(vec![key(Key::U)]);
    assert_eq!(rig.state.tool, Some(Tool::Underline));
    let line_end = pos2(page.center().x + 110.0, page.top() + 90.0);
    let line_start = pos2(page.center().x - 110.0, page.top() + 80.0);
    rig.drag(line_start, line_end);
    assert_eq!(rig.state.annotations.strokes.len(), 1);
    let underline = rig.state.annotations.strokes[0].clone();
    assert_eq!(underline.tool, Tool::Underline);
    assert_eq!(underline.points.len(), 2);
    let expected = norm(line_start);
    assert!((underline.points[0][0] - expected[0]).abs() < 1e-3);
    assert!((underline.points[0][1] - expected[1]).abs() < 1e-3);
    let expected_end = norm(line_end);
    assert!((underline.points[1][0] - expected_end[0]).abs() < 1e-3);
    assert!((underline.points[1][1] - expected_end[1]).abs() < 1e-3);

    // Escape cancels an in-progress draft before it leaves the reader.
    rig.frame(press(start));
    assert!(rig.state.draft.is_some());
    rig.frame(vec![key(Key::Escape)]);
    assert!(rig.state.draft.is_none());
    assert!(!rig.outcome.back);
    assert_eq!(rig.state.annotations.strokes.len(), 1);
    let mut events = release(start);
    events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    rig.frame(events);
    rig.frame(vec![key(Key::Escape)]);
    assert!(rig.outcome.back);
}

#[test]
fn reader_save_failure_is_reported_not_panicked() {
    let tmp = TempDir::new("save-fail");
    let blocked = tmp.path().join("blocked");
    fs::write(&blocked, b"a file, not a directory").unwrap();
    let pdf = tmp.path().join("paper.pdf");
    fs::write(&pdf, b"%PDF-1.4\n").unwrap();

    let mut harness = Harness::new();
    let workers = Workers::new(harness.ctx.clone(), false);
    let mut state = ReaderState::open(pdf.clone(), LayoutMode::Horizontal, 1.0, &blocked);
    state.apply_info(PdfInfo {
        path: pdf.clone(),
        page_count: 1,
        page_sizes: vec![[600.0, 800.0]],
    });
    state.tool = Some(Tool::Pencil);
    let mut outcome = ReaderOutcome::default();
    reader_frame(
        &mut harness,
        &mut state,
        &mut outcome,
        &blocked,
        &workers,
        vec![],
    );
    let width = state.required_widths[0];
    let height = (width as f32 * 800.0 / 600.0) as u32;
    state.handle_page_rendered(
        &harness.ctx,
        pdf.clone(),
        0,
        width,
        Ok(white_page(width, height)),
    );
    reader_frame(
        &mut harness,
        &mut state,
        &mut outcome,
        &blocked,
        &workers,
        vec![],
    );
    let page = ReaderRig::horizontal_page_rect();
    let start = page.center() - vec2(30.0, 30.0);
    let end = page.center() + vec2(30.0, 30.0);
    reader_frame(
        &mut harness,
        &mut state,
        &mut outcome,
        &blocked,
        &workers,
        press(start),
    );
    reader_frame(
        &mut harness,
        &mut state,
        &mut outcome,
        &blocked,
        &workers,
        vec![Event::PointerMoved(end)],
    );
    reader_frame(
        &mut harness,
        &mut state,
        &mut outcome,
        &blocked,
        &workers,
        release(end),
    );
    // The stroke stays in memory, but the write failure is surfaced to the app.
    assert_eq!(state.annotations.strokes.len(), 1);
    assert!(outcome.save_error.is_some());
}

#[test]
fn reader_keyboard_zoom_layout_and_page_navigation() {
    let mut rig = ReaderRig::new("keys", LayoutMode::Horizontal);
    assert!(rig.outcome.ready);

    // + / - / 0 zoom relative to fit.
    rig.frame(vec![key(Key::Plus)]);
    assert!((rig.state.zoom - 1.25).abs() < 1e-4);
    rig.frame(vec![key(Key::Minus)]);
    assert!((rig.state.zoom - 1.0).abs() < 1e-4);
    rig.frame(vec![key(Key::Plus)]);
    rig.frame(vec![key(Key::Plus)]);
    assert!((rig.state.zoom - 1.5625).abs() < 1e-4);
    rig.frame(vec![key(Key::Num0)]);
    assert!((rig.state.zoom - 1.0).abs() < 1e-4);

    // Right / Left arrows step pages in horizontal layout.
    assert_eq!(rig.state.page, 0);
    rig.frame(vec![key(Key::ArrowRight)]);
    rig.frame(vec![]);
    assert_eq!(rig.state.page, 1);
    rig.frame(vec![key(Key::ArrowRight)]);
    rig.frame(vec![]);
    assert_eq!(rig.state.page, 1, "clamped at the last page");
    rig.frame(vec![key(Key::ArrowLeft)]);
    rig.frame(vec![]);
    assert_eq!(rig.state.page, 0);

    // Pager prev/next buttons and the floating page arrows also step pages.
    // Pager pill: 196x38 centered at canvas bottom, 16px margin. Next button is
    // 28x28 inset 5px from its top-right; arrows sit 34px from the canvas sides.
    let canvas = canvas_rect();
    let pager_next = pos2(
        canvas.center().x + 98.0 - 5.0 - 14.0,
        canvas.bottom() - 16.0 - 5.0 - 14.0,
    );
    let pager_prev = pos2(
        canvas.center().x - 98.0 + 5.0 + 14.0,
        canvas.bottom() - 16.0 - 5.0 - 14.0,
    );
    let arrow_y = canvas.top() + (canvas.height() - 18.0) * 0.5;
    let right_arrow = pos2(canvas.right() - 34.0, arrow_y);
    let left_arrow = pos2(canvas.left() + 34.0, arrow_y);
    rig.click(pager_next);
    assert_eq!(rig.state.page, 1);
    rig.frame(vec![]);
    rig.click(pager_prev);
    assert_eq!(rig.state.page, 0);
    rig.frame(vec![]);
    rig.click(right_arrow);
    assert_eq!(rig.state.page, 1);
    rig.frame(vec![]);
    rig.click(left_arrow);
    assert_eq!(rig.state.page, 0);
    rig.frame(vec![]);

    // Clicking "Vertical" in the segmented control switches layout and keeps zoom.
    let seg_y = toolbar_rect().center().y;
    let horizontal_point = pos2(SCREEN[0] - 16.0 - 41.0, seg_y);
    let vertical_point = pos2(SCREEN[0] - 16.0 - 167.0 + 41.0, seg_y);
    rig.frame(vec![key(Key::Plus)]);
    assert!((rig.state.zoom - 1.25).abs() < 1e-4);
    rig.click(vertical_point);
    assert_eq!(rig.state.layout, LayoutMode::Vertical);
    assert!((rig.state.zoom - 1.25).abs() < 1e-4);

    // Vertical layout asks for new widths; after injecting them it is ready.
    rig.frame(vec![]);
    assert!(!rig.state.required_widths.is_empty());
    rig.inject_pages();
    rig.frame(vec![]);
    assert!(rig.outcome.ready);

    // In vertical layout, Right steps to the next page and scrolls to it.
    rig.frame(vec![key(Key::ArrowRight)]);
    assert_eq!(rig.state.page, 1);
    rig.frame(vec![]);
    assert!(rig.state.last_scroll_y > 10.0);
    assert_eq!(rig.state.page, 1);

    // Switch back to Horizontal via the segment.
    rig.click(horizontal_point);
    assert_eq!(rig.state.layout, LayoutMode::Horizontal);
    rig.frame(vec![]);
    rig.inject_pages();
    rig.frame(vec![]);
    assert!(rig.outcome.ready);
    assert_eq!(rig.state.page, 1);

    // Jump box: click the field, type a page number, press Enter.
    let count_w = text_w(&rig.harness.ctx, "/ 2", widgets::mono(12.5));
    let pill_center_x = canvas_rect().center().x;
    let field_center = pos2(
        pill_center_x - (40.0 + 5.0 + count_w) * 0.5 + 20.0,
        canvas_rect().bottom() - 38.0 - 16.0 + 19.0,
    );
    rig.click(field_center);
    rig.frame(vec![]);
    assert!(
        rig.harness.ctx.text_edit_focused(),
        "jump field should focus"
    );
    rig.frame(vec![Event::Text("1".to_string())]);
    rig.frame(vec![key(Key::Enter)]);
    rig.frame(vec![]);
    assert_eq!(rig.state.page, 0, "jump entry moved to page 1");
}

/// Toolbar geometry in the test viewport, mirroring `reader.rs` layout math.
struct ToolbarLayout {
    plus: Pos2,
    minus: Pos2,
    fit: Pos2,
    pencil: Pos2,
    underline: Pos2,
    cobalt: Pos2,
    undo: Pos2,
}

impl ToolbarLayout {
    fn measure(ctx: &Context) -> Self {
        let rect = toolbar_rect();
        let cy = rect.center().y;
        let fit_w = (text_w(ctx, "Fit", widgets::bold(12.5)) + 24.0).max(38.0);
        let cluster_w = 2.0 + 28.0 + 46.0 + 28.0 + 9.0 + fit_w + 2.0;
        let cluster_left = rect.left() + 16.0;
        let cluster_right = cluster_left + cluster_w;
        let minus_rect_left = cluster_left + 3.0;
        let plus_rect_left = minus_rect_left + 28.0 + 46.0;
        let icon_text_w =
            |label: &str| 10.0 + 16.0 + 6.0 + text_w(ctx, label, widgets::regular(13.0)) + 11.0;
        let pencil_w = icon_text_w("Pencil");
        let pencil_left = cluster_right + 21.0;
        let underline_w = icon_text_w("Underline");
        let underline_left = pencil_left + pencil_w + 4.0;
        let swatch_left = underline_left + underline_w + 10.0;
        let undo_left = swatch_left + 4.0 * 24.0 + 10.0 + 10.0;
        let undo_w = icon_text_w("Undo");
        Self {
            minus: pos2(minus_rect_left + 14.0, cy),
            plus: pos2(plus_rect_left + 14.0, cy),
            fit: pos2(plus_rect_left + 28.0 + 9.0 + fit_w * 0.5, cy),
            pencil: pos2(pencil_left + pencil_w * 0.5, cy),
            underline: pos2(underline_left + underline_w * 0.5, cy),
            cobalt: pos2(swatch_left + 24.0 + 12.0, cy),
            undo: pos2(undo_left + undo_w * 0.5, cy),
        }
    }
}

#[test]
fn reader_supports_precise_zoom_and_trackpad_gestures() {
    let mut rig = ReaderRig::new("adjustable_zoom", LayoutMode::Vertical);
    let percentage = pos2(70.0, toolbar_rect().center().y);
    rig.click(percentage);
    rig.frame(vec![]);
    rig.frame(vec![Event::Text("137.5%".into())]);
    rig.frame(vec![key(Key::Enter)]);
    rig.frame(vec![]);
    assert!((rig.state.zoom - 1.375).abs() < 1e-4);

    let viewport = canvas_rect().center();
    rig.frame(vec![Event::PointerMoved(viewport), Event::Zoom(1.1)]);
    assert!((rig.state.zoom - 1.5125).abs() < 1e-4);
    rig.frame(vec![Event::Zoom(1.0 / 1.1)]);
    assert!((rig.state.zoom - 1.375).abs() < 1e-4);

    let scroll = |modifiers| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -20.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers,
    };
    rig.frame(vec![scroll(Modifiers::NONE)]);
    assert!((rig.state.zoom - 1.375).abs() < 1e-4);
    rig.frame(vec![scroll(Modifiers::COMMAND)]);
    assert!(rig.state.zoom < 1.375);

    // A pinch over the toolbar should leave the page zoom alone.
    let zoom = rig.state.zoom;
    rig.frame(vec![Event::PointerMoved(percentage), Event::Zoom(1.2)]);
    assert_eq!(rig.state.zoom, zoom);
}

#[test]
fn reader_toolbar_drives_zoom_tool_ink_and_undo() {
    let mut rig = ReaderRig::new("toolbar", LayoutMode::Horizontal);
    assert!(rig.outcome.ready);
    let layout = ToolbarLayout::measure(&rig.harness.ctx);
    let page = ReaderRig::horizontal_page_rect();
    let start = pos2(page.center().x - 30.0, page.top() + 120.0);
    let end = pos2(page.center().x + 40.0, page.top() + 180.0);

    // Zoom cluster buttons.
    rig.click(layout.plus);
    assert!((rig.state.zoom - 1.25).abs() < 1e-4);
    rig.click(layout.minus);
    assert!((rig.state.zoom - 1.0).abs() < 1e-4);
    rig.click(layout.plus);
    assert!((rig.state.zoom - 1.25).abs() < 1e-4);
    rig.click(layout.fit);
    assert!((rig.state.zoom - 1.0).abs() < 1e-4);

    // Tool + swatch clicks, then draw with the chosen ink.
    rig.click(layout.pencil);
    assert_eq!(rig.state.tool, Some(Tool::Pencil));
    rig.click(layout.cobalt);
    assert_eq!(rig.state.color, [10, 132, 255]);
    rig.inject_pages();
    rig.frame(vec![]);
    rig.drag(start, end);
    assert_eq!(rig.state.annotations.strokes.len(), 1);
    assert_eq!(rig.state.annotations.strokes[0].color, [10, 132, 255]);
    assert_eq!(load_annotations(&rig.data, &rig.pdf).strokes.len(), 1);

    // Toolbar Undo removes the stroke and persists the empty sidecar.
    rig.click(layout.undo);
    rig.frame(vec![]);
    assert!(rig.state.annotations.strokes.is_empty());
    assert!(load_annotations(&rig.data, &rig.pdf).strokes.is_empty());

    // Underline replaces Pencil; clicking the active tool turns it off.
    rig.click(layout.underline);
    assert_eq!(rig.state.tool, Some(Tool::Underline));
    rig.click(layout.pencil);
    assert_eq!(rig.state.tool, Some(Tool::Pencil));
    rig.click(layout.pencil);
    assert_eq!(rig.state.tool, None);
}

struct GalleryRects {
    sort_rect: Rect,
    search_point: Pos2,
    clear_point: Pos2,
    card0_center: Pos2,
}

fn gallery_rect() -> Rect {
    Rect::from_min_max(pos2(232.0, 0.0), pos2(SCREEN[0], SCREEN[1]))
}

struct GalleryRig {
    harness: Harness,
    dir: PathBuf,
    entries: Vec<LibraryEntry>,
    search: String,
    sort: SortBy,
    recent: Vec<PathBuf>,
    thumbnails: HashMap<PathBuf, TextureHandle>,
    thumb_requested: HashSet<PathBuf>,
    thumb_failed: HashSet<PathBuf>,
    ui_state: GalleryUi,
    workers: Workers,
    action: GalleryAction,
    rects: Rc<RefCell<Option<GalleryRects>>>,
    _tmp: TempDir,
}

impl GalleryRig {
    fn new() -> Self {
        let tmp = TempDir::new("gallery");
        let dir = tmp.path().to_path_buf();
        let harness = Harness::new();
        let workers = Workers::new(harness.ctx.clone(), false);
        let sizes = [
            ("Alpha.pdf", 100usize),
            ("Beta.pdf", 300),
            ("Gamma.pdf", 200),
        ];
        let mut entries = Vec::new();
        for (name, size) in sizes {
            let path = dir.join(name);
            fs::write(&path, vec![b'x'; size]).unwrap();
            entries.push(LibraryEntry::from_path(&path).unwrap());
            std::thread::sleep(Duration::from_millis(15));
        }
        let mut thumbnails = HashMap::new();
        for entry in &entries {
            let image = ColorImage::new([60, 80], vec![Color32::WHITE; 60 * 80]);
            let tex = harness.ctx.load_texture(
                format!("thumb:{}", entry.name),
                image,
                TextureOptions::LINEAR,
            );
            thumbnails.insert(entry.path.clone(), tex);
        }
        let mut rig = Self {
            harness,
            dir,
            entries,
            search: String::new(),
            sort: SortBy::Recent,
            recent: Vec::new(),
            thumbnails,
            thumb_requested: HashSet::new(),
            thumb_failed: HashSet::new(),
            ui_state: GalleryUi::default(),
            workers,
            action: GalleryAction::default(),
            rects: Rc::new(RefCell::new(None)),
            _tmp: tmp,
        };
        rig.frame(vec![]);
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        let pal = light_palette();
        let area = gallery_rect();
        let Self {
            harness,
            entries,
            search,
            sort,
            recent,
            thumbnails,
            thumb_requested,
            thumb_failed,
            ui_state,
            workers,
            action,
            rects,
            ..
        } = self;
        let rects_c = rects.clone();
        harness.run(events, move |ui| {
            let painter = ui.painter().clone();
            let inner = Rect::from_min_max(
                pos2(area.left() + 24.0, area.top() + 18.0),
                pos2(area.right() - 24.0, area.bottom()),
            );
            let header = Rect::from_min_size(inner.min, vec2(inner.width(), 46.0));
            let rescan_w = widgets::icon_text_button_width(&painter, "Rescan");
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
            *rects_c.borrow_mut() = Some(GalleryRects {
                sort_rect,
                search_point: pos2(sort_rect.left() - 150.0, sort_rect.center().y),
                clear_point: pos2(sort_rect.left() - 25.0, sort_rect.center().y),
                card0_center: pos2(256.0 + 92.5, 82.0 + 140.0),
            });
            let mut child = widgets::child_ui(ui, area, Layout::top_down(egui::Align::Min));
            let params = GalleryParams {
                entries,
                search,
                sort,
                recent_only: false,
                recent,
                scanning: false,
                thumbnails,
                thumb_requested,
                thumb_failed,
                workers,
            };
            *action = gallery::show(&mut child, &pal, params, ui_state);
        });
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(press(pos));
        self.frame(release(pos));
    }

    fn rects(&self) -> GalleryRects {
        let borrowed = self.rects.borrow();
        let r = borrowed.as_ref().unwrap();
        GalleryRects {
            sort_rect: r.sort_rect,
            search_point: r.search_point,
            clear_point: r.clear_point,
            card0_center: r.card0_center,
        }
    }
}

#[test]
fn gallery_filters_sorts_and_opens() {
    let mut rig = GalleryRig::new();
    assert!(rig.action.ready);
    assert_eq!(rig.action.shown, 3);

    // Clicking the first card opens the most recently modified PDF.
    let r = rig.rects();
    rig.click(r.card0_center);
    assert_eq!(
        rig.action.open.as_deref(),
        Some(rig.dir.join("Gamma.pdf").as_path())
    );

    // Search field filters as the user types.
    let r = rig.rects();
    rig.click(r.search_point);
    rig.frame(vec![Event::Text("beta".to_string())]);
    rig.frame(vec![]);
    assert_eq!(rig.search, "beta");
    assert_eq!(rig.action.shown, 1);
    // Clear button empties the search.
    let r = rig.rects();
    rig.click(r.clear_point);
    rig.frame(vec![]);
    assert!(rig.search.is_empty());
    assert_eq!(rig.action.shown, 3);

    // Sort menu: open, choose "Name", then card 0 is Alpha.pdf.
    let r = rig.rects();
    rig.click(r.sort_rect.center());
    assert!(rig.ui_state.sort_open, "sort menu should open");
    rig.frame(vec![]);
    let menu_x = (r.sort_rect.right() - 210.0).max(8.0) + 6.0 + 99.0;
    let menu_item_y = r.sort_rect.bottom() + 6.0 + 6.0 + (32.0 + 2.0) + 16.0;
    rig.click(pos2(menu_x, menu_item_y));
    assert!(!rig.ui_state.sort_open);
    assert_eq!(rig.sort, SortBy::Name);
    rig.frame(vec![]);
    let r = rig.rects();
    rig.click(r.card0_center);
    assert_eq!(
        rig.action.open.as_deref(),
        Some(rig.dir.join("Alpha.pdf").as_path())
    );

    // Sort by Size: Beta (300 B) comes first.
    let r = rig.rects();
    rig.click(r.sort_rect.center());
    rig.frame(vec![]);
    rig.click(pos2(menu_x, menu_item_y + 34.0));
    assert_eq!(rig.sort, SortBy::Size);
    rig.frame(vec![]);
    let r = rig.rects();
    rig.click(r.card0_center);
    assert_eq!(
        rig.action.open.as_deref(),
        Some(rig.dir.join("Beta.pdf").as_path())
    );
}

#[test]
fn gallery_empty_state_offers_clear_search() {
    let mut rig = GalleryRig::new();
    rig.search = "zzz-no-such-pdf".to_string();
    rig.frame(vec![]);
    assert_eq!(rig.action.shown, 0);
    let area = gallery_rect();
    let inner = Rect::from_min_max(
        pos2(area.left() + 24.0, area.top() + 18.0),
        pos2(area.right() - 24.0, area.bottom()),
    );
    let grid_rect = Rect::from_min_max(
        pos2(inner.left(), inner.top() + 46.0 + 10.0),
        pos2(inner.right(), inner.bottom()),
    );
    let start_y = (grid_rect.center().y - 110.0).max(grid_rect.top() + 16.0);
    rig.click(pos2(grid_rect.center().x, start_y + 172.0));
    assert!(rig.action.clear_filters);
}

fn sidebar_targets(ui: &mut Ui, area: Rect) -> (Pos2, Pos2, [Pos2; 4]) {
    let inner = Rect::from_min_max(area.min + vec2(14.0, 14.0), area.max - vec2(14.0, 12.0));
    let mut probe = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(eframe::egui::Align::Min))
            .id_salt("sidebar_probe"),
    );
    probe.allocate_exact_size(vec2(inner.width(), 46.0), Sense::hover());
    probe.add_space(20.0);
    probe.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
    let (all_rect, _) = probe.allocate_exact_size(vec2(inner.width(), 34.0), Sense::hover());
    probe.add_space(2.0);
    let (recent_rect, _) = probe.allocate_exact_size(vec2(inner.width(), 34.0), Sense::hover());
    probe.add_space(20.0);
    probe.allocate_exact_size(vec2(inner.width(), 22.0), Sense::hover());
    probe.add_space(4.0);
    let (grid_rect, _) = probe.allocate_exact_size(vec2(inner.width(), 76.0), Sense::hover());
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
    (all_rect.center(), recent_rect.center(), cells)
}

fn sidebar_frame(
    harness: &mut Harness,
    events: Vec<Event>,
    props: &SidebarProps,
) -> (SidebarAction, (Pos2, Pos2, [Pos2; 4])) {
    let pal = light_palette();
    let sidebar_area = Rect::from_min_max(pos2(0.0, 40.0), pos2(232.0, SCREEN[1]));
    let mut action = SidebarAction::None;
    let mut targets = (Pos2::ZERO, Pos2::ZERO, [Pos2::ZERO; 4]);
    harness.run(events, |ui| {
        let mut probe = widgets::child_ui(ui, sidebar_area, Layout::top_down(egui::Align::Min));
        targets = sidebar_targets(&mut probe, sidebar_area);
        let mut real = widgets::child_ui(ui, sidebar_area, Layout::top_down(egui::Align::Min));
        action = sidebar::show(&mut real, &pal, props);
    });
    (action, targets)
}

#[test]
fn sidebar_actions_report_navigation_and_theme_choices() {
    let mut harness = Harness::new();
    let props = SidebarProps {
        total: 3,
        recent: 1,
        recent_only: false,
        theme: ThemeMode::Light,
        scanning: false,
    };
    let (_, (all_c, recent_c, cells)) = sidebar_frame(&mut harness, vec![], &props);
    for (pos, expected) in [
        (recent_c, SidebarAction::ShowRecent),
        (all_c, SidebarAction::ShowAll),
        (cells[0], SidebarAction::SetTheme(ThemeMode::Light)),
        (cells[1], SidebarAction::SetTheme(ThemeMode::Dark)),
        (cells[2], SidebarAction::SetTheme(ThemeMode::Sepia)),
        (cells[3], SidebarAction::SetTheme(ThemeMode::System)),
    ] {
        let (press_action, _) = sidebar_frame(&mut harness, press(pos), &props);
        assert_eq!(press_action, SidebarAction::None);
        let (action, _) = sidebar_frame(&mut harness, release(pos), &props);
        assert_eq!(action, expected, "click at {pos:?}");
    }
}

fn title_bar_frame(
    harness: &mut Harness,
    events: Vec<Event>,
    props: &TitleBarProps<'_>,
) -> TitleBarAction {
    let pal = light_palette();
    let title_area = Rect::from_min_size(Pos2::ZERO, vec2(SCREEN[0], 40.0));
    let mut action = TitleBarAction::None;
    harness.run(events, |ui| {
        let mut child = widgets::child_ui(ui, title_area, Layout::top_down(egui::Align::Min));
        action = title_bar::show(&mut child, &pal, props);
    });
    action
}

#[test]
fn title_bar_reports_theme_cycle_back_and_ignores_title_click() {
    let mut harness = Harness::new();
    let pill_w = 10.0 + 14.0 + 6.0 + text_w(&harness.ctx, "Light", widgets::regular(12.5)) + 10.0;
    let pill_center = pos2(SCREEN[0] - 110.0 - pill_w * 0.5, 20.0);
    let light_props = TitleBarProps {
        title: "Rust-Read",
        reader: false,
        theme: ThemeMode::Light,
    };
    // egui hit-tests against the previous frame's widget layout, so register the
    // bar once before sending clicks.
    assert_eq!(
        title_bar_frame(&mut harness, vec![], &light_props),
        TitleBarAction::None
    );
    assert_eq!(
        title_bar_frame(&mut harness, press(pill_center), &light_props),
        TitleBarAction::None
    );
    assert_eq!(
        title_bar_frame(&mut harness, release(pill_center), &light_props),
        TitleBarAction::CycleTheme
    );

    let reader_props = TitleBarProps {
        title: "paper.pdf",
        reader: true,
        theme: ThemeMode::Light,
    };
    // The Back affordance first exists in reader mode; register it one frame.
    assert_eq!(
        title_bar_frame(&mut harness, vec![], &reader_props),
        TitleBarAction::None
    );
    for (x, action) in [
        (140., TitleBarAction::Chapters),
        (245., TitleBarAction::Fullscreen),
    ] {
        let point = pos2(x, 20.);
        title_bar_frame(&mut harness, press(point), &reader_props);
        assert_eq!(
            title_bar_frame(&mut harness, release(point), &reader_props),
            action
        );
    }
    let back = pos2(48.0, 20.0);
    assert_eq!(
        title_bar_frame(&mut harness, press(back), &reader_props),
        TitleBarAction::None
    );
    assert_eq!(
        title_bar_frame(&mut harness, release(back), &reader_props),
        TitleBarAction::Back
    );
    let title_click = pos2(640.0, 20.0);
    assert_eq!(
        title_bar_frame(&mut harness, press(title_click), &reader_props),
        TitleBarAction::None
    );
    assert_eq!(
        title_bar_frame(&mut harness, release(title_click), &reader_props),
        TitleBarAction::None
    );
}
