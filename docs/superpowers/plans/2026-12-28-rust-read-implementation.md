# Rust-Read Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build Rust-Read, a fast native Rust PDF gallery and reader for Linux with four themes, vertical/horizontal layouts, and persisted pencil/underline annotations.

**Architecture:** One `eframe`/`egui` binary with a library crate for testable logic. Poppler (`poppler-glib`) and Cairo render pages through a small FFI wrapper on background worker threads. The UI is a custom-chrome window: title bar, library sidebar, gallery grid, and reader canvas with a stroke overlay.

**Tech Stack:** Rust 1.100, `eframe`/`egui` 0.38 (wgpu), system `poppler-glib`/Cairo via `pkg-config` link flags, `serde`/`serde_json`, `walkdir`, `sha2`, `directories`.

**Spec:** `docs/superpowers/specs/2026-12-28-rust-read-design.md`

## Global Constraints

- Linux desktop only; Wayland and X11 through eframe defaults.
- No PDF parsing or rendering on the UI thread; all slow work uses worker threads.
- Annotations are overlay-only, stored normalized to the page in separate JSON sidecars; never modify source PDFs.
- Theme modes are exactly Light, Dark, Sepia, System.
- Layout modes are exactly Vertical and Horizontal.
- Tools are exactly Pencil and Underline; Undo removes the last stroke in the open document.
- Config: `$XDG_CONFIG_HOME/rust-read/config.json`; annotations: `$XDG_DATA_HOME/rust-read/annotations/`.
- No telemetry, no network, no telemetry dependencies.

## Review Focus

- Corrupt, encrypted, or permission-denied PDFs: show an error state, never panic or leave a blank window.
- Huge page counts or very tall/wide pages: cap rendered bitmap width at 2400 px, keep the UI responsive, and do not allocate unbounded textures.
- Non-ASCII and spaces in file paths: Poppler must open them through a valid file URI; annotation sidecars must remain stable.
- Fast page flipping or zoom changes while renders are in flight: stale results must be discarded and never shown on the wrong page/document.
- Drawing on pages in vertical mode: annotation drags must not scroll the page, and strokes must stay aligned after zoom or layout changes.

---

### Task 1: Scaffold, theme system, vector icons, and app shell

**Files:**
- Create: `Cargo.toml`, `build.rs`, `.gitignore`, `src/lib.rs`, `src/main.rs`
- Create: `src/theme.rs`, `src/icons.rs`, `src/app.rs`, `src/ui/mod.rs`, `src/ui/title_bar.rs`, `src/ui/sidebar.rs`, `src/ui/widgets.rs`
- Test: inline `#[cfg(test)]` in `src/theme.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `ThemeMode { Light, Dark, Sepia, System }` with serde derives and `label()/next()`; `Palette` struct; `resolve_palette(mode, system_dark) -> (Palette, bool)`; `apply_theme(ctx, mode)`; `install_fonts(ctx)`; `RustReadApp::new(cc, initial_pdf: Option<PathBuf>)`.

- [ ] **Step 1: Write failing theme tests**
  - `resolve_palette(Light, true)` returns Paper palette with `dark_mode=false`.
  - `resolve_palette(Dark, false)` returns Ink palette with `dark_mode=true`.
  - `resolve_palette(Sepia, true)` returns Sand palette with `dark_mode=false`.
  - `resolve_palette(System, true)` matches Ink; `resolve_palette(System, false)` matches Paper.
  - `ThemeMode::next()` cycles Light → Dark → Sepia → System → Light.
- [ ] **Step 2: Create project files and run `cargo test` to see theme tests fail.**
- [ ] **Step 3: Implement theme palettes, font loading, icons, and minimal window shell.**
  - `Cargo.toml` package `rust-read`, lib `rust_read`, bin `rust-read`; release profile `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`.
  - `build.rs` probes `poppler-glib`, `cairo`, `glib-2.0`, `gobject-2.0` with `pkg-config` and emits `cargo:rustc-link-lib`.
  - Undecorated viewport (1280×820, min 900×600), custom 40 px title bar with traffic lights and drag/maximize/close/minimize, sidebar, empty central panel.
- [ ] **Step 4: Run `cargo test`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.**
- [ ] **Step 5: Commit.**

### Task 2: Poppler/Cairo PDF backend

**Files:**
- Create: `src/pdf.rs`
- Test: `tests/pdf_backend.rs`

**Interfaces:**
- Produces:
  - `pub struct PdfDocument { /* opaque */ }`
  - `PdfDocument::open(path: &Path) -> Result<Self, String>`
  - `PdfDocument::page_count(&self) -> usize`
  - `PdfDocument::page_size(&self, page: usize) -> Result<[f32; 2], String>`
  - `PdfDocument::page_sizes(&self) -> Vec<[f32; 2]>`
  - `PdfDocument::render_page(&self, page: usize, target_width_px: u32) -> Result<RenderedPage, String>`
  - `pub struct RenderedPage { pub width: u32, pub height: u32, pub rgba: Vec<u8> }`
  - `pub fn render_file_page(path: &Path, page: usize, target_width_px: u32) -> Result<RenderedPage, String>` (opens, renders, drops; used by workers).
- [ ] **Step 1: Write failing integration tests with an in-test generated one-page PDF fixture** (200×300 pt, black text/line) plus corrupt-file and missing-file cases. Assert page count, size, RGBA buffer length, non-white pixels, and error on bad input.
- [ ] **Step 2: Run `cargo test --test pdf_backend` and confirm failure.**
- [ ] **Step 3: Implement bounded FFI wrapper with RAII guards.** Use `g_filename_to_uri`, `poppler_document_new_from_file`, `poppler_page_render`, Cairo ARGB32 surface on white; BGRA→RGBA conversion; target width clamped to 32..=2400 px and aspect ratio preserved; errors include Poppler/GError messages.
- [ ] **Step 4: Run all tests; verify pass.**
- [ ] **Step 5: Commit.**

### Task 3: Library scanning, annotations, and settings models

**Files:**
- Create: `src/library.rs`, `src/annotations.rs`, `src/config.rs`
- Test: inline unit tests plus `tests/models.rs`

**Interfaces:**
- `library.rs`:
  - `pub fn default_scan_roots() -> Vec<PathBuf>`
  - `pub fn collect_pdfs(root: &Path) -> Vec<PathBuf>` (skips hidden entries, `node_modules`, `target`, `.git`, `.cache`, `.local`, symlinks; case-insensitive `.pdf`; sorted).
  - `pub struct LibraryEntry { pub path: PathBuf, pub name: String, pub folder: String, pub size: u64, pub modified: SystemTime, pub pages: Option<usize> }`
  - `pub enum SortBy { Recent, Name, Size }`
  - `pub fn sort_entries(entries: &mut [LibraryEntry], sort: SortBy)`
  - `pub fn matches_query(entry: &LibraryEntry, query: &str) -> bool`
  - `pub fn format_size(bytes: u64) -> String`
- `annotations.rs`:
  - `pub enum Tool { Pencil, Underline }` (serde lowercase)
  - `pub struct Stroke { pub page: usize, pub tool: Tool, pub color: [u8; 3], pub width: f32, pub points: Vec<[f32; 2]> }`
  - `pub struct AnnotationDoc { pub version: u32, pub path: String, pub strokes: Vec<Stroke> }`
  - `pub fn sidecar_path(data_dir: &Path, pdf_path: &Path) -> PathBuf` (sha256 of canonical path, `.json`)
  - `pub fn load_annotations(data_dir: &Path, pdf_path: &Path) -> AnnotationDoc`
  - `pub fn save_annotations(data_dir: &Path, pdf_path: &Path, doc: &AnnotationDoc) -> Result<(), String>`
  - `pub fn normalize_point(rel: Pos2) -> [f32; 2]` clamped 0..1 (take raw x/y floats, no egui dependency in model; use `[f32; 2]`).
- `config.rs`:
  - `pub struct Settings { pub theme: ThemeMode, pub layout: LayoutMode, pub zoom: f32, pub recent: Vec<PathBuf> }` with defaults `(System, Vertical, 1.0, [])`.
  - `LayoutMode { Vertical, Horizontal }` serde lowercase; `pub fn config_dir() -> PathBuf`, `pub fn data_dir() -> PathBuf`, `pub fn load_settings(path: &Path) -> Settings` (missing/corrupt → defaults), `pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), String>`, `pub fn remember_recent(recent: &mut Vec<PathBuf>, path: &Path)` (dedupe, newest first, max 12).
- [ ] **Step 1: Write failing tests** for scanner filtering and case-insensitive PDF extension, sort/search, size formatting, annotation roundtrip and stable sidecar path for spaces/non-ASCII paths, undo/truncate behavior, corrupt settings fallback, recent dedupe/limit.
- [ ] **Step 2: Run tests; confirm failure.**
- [ ] **Step 3: Implement modules to pass.**
- [ ] **Step 4: Run full tests and commit.**

### Task 4: Background workers

**Files:**
- Create: `src/workers.rs`

**Interfaces:**
- `pub struct OpenResult { pub path: PathBuf, pub result: Result<PdfInfo, String> }`, `pub struct PdfInfo { pub path: PathBuf, pub page_count: usize, pub page_sizes: Vec<[f32; 2]> }`
- `pub enum WorkerEvent { Scanned(Vec<PathBuf>), Opened(OpenResult), PageRendered { path: PathBuf, page: usize, target_width: u32, result: Result<RenderedPage, String> }, ThumbRendered { path: PathBuf, pages: Option<usize>, result: Result<RenderedPage, String> } }`
- `pub struct Workers { pub events_tx: Sender<WorkerEvent>, pub events_rx: Receiver<WorkerEvent>, /* request senders */ }`
- `Workers::new(ctx: egui::Context, initial_scan: bool) -> Self`; methods `rescan()`, `open(path)`, `render_page(path, page, target_width)`, `render_thumb(path)`.
- Worker threads: scan, open, page render (single), thumbnail render (single); every completion calls `ctx.request_repaint()`. Page/thumb workers open per request via `render_file_page` and skip superseded queued requests by draining channels to the latest batch.
- [ ] **Step 1: Implement workers; verify compile with `cargo check`.**
- [ ] **Step 2: Add a small test that `Workers` can open a generated PDF fixture and emit `Opened` with 1 page (or test worker helper functions directly).**
- [ ] **Step 3: Commit.**

### Task 5: Library UI and app flow

**Files:**
- Modify: `src/app.rs`, `src/ui/sidebar.rs`, `src/ui/widgets.rs`, `src/ui/title_bar.rs`
- Create: `src/ui/gallery.rs`

**Interfaces:**
- `RustReadApp` fields: `workers`, `settings`, `view: View`, `entries: Vec<LibraryEntry>`, `thumbnails: HashMap<PathBuf, TextureHandle>`, `thumb_requested: HashSet<PathBuf>`, `search: String`, `sort: SortBy`, `recent_only: bool`, `scanning: bool`, `theme_mode: ThemeMode`, `status_message: Option<(String, Instant)>`.
- `View::Library` / `View::Reader(ReaderState)`; reader state lives in `src/ui/reader.rs` (added Task 6).
- Gallery layout: top header (Library title, result count, search field, sort dropdown, Rescan), responsive grid with 3:4 thumbnail wells, card hover/shadow, title/folder/size/pages, empty state, loading indicator.
- Thumbnail requests only for visible cards; thumbnails cached by path in memory (`TextureOptions::LINEAR`, limit not needed for v1).
- Sidebar: brand mark + name, All PDFs (count), Recently opened (count), scan roots hint, Appearance segmented/rows for Light/Dark/Sepia/System, clickable; theme persists on change.
- Title bar: traffic lights (red close, yellow minimize, green maximize), centered app title or document title, drag region, theme quick button on right; double-click title bar toggles maximize; edge resize interactions.
- Settings saved on theme/layout/zoom/recent changes. Env `RUST_READ_SCREENSHOT` handled in app update: after ~45 frames (and once page renders/textures settle), request screenshot via `ctx.request_screenshot`, write binary PPM to that path, and close. (Test/verification hook; no UI.)
- [ ] **Step 1: Implement library flow and UI.**
- [ ] **Step 2: `cargo test`, `cargo clippy`, manual screenshot of library with temporary HOME containing sample PDFs.**
- [ ] **Step 3: Commit.**

### Task 6: Reader UI, layouts, zoom, navigation, and shortcut handling

**Files:**
- Create: `src/ui/reader.rs`
- Modify: `src/app.rs`, `src/ui/gallery.rs`, `src/ui/widgets.rs`

**Interfaces:**
- `pub struct ReaderState { pub path: PathBuf, pub title: String, pub info: Option<PdfInfo>, pub error: Option<String>, pub page: usize, pub layout: LayoutMode, pub zoom: f32, pub textures: HashMap<PageKey, CachedPage>, pub pending: HashSet<PageKey>, pub annotations: AnnotationDoc, pub tool: Option<Tool>, pub color: [u8; 3], pub draft: Option<Stroke>, pub show_jump: bool, pub jump_text: String, pub page_input: String, pub scroll_to_page: Option<usize>, ... }`
- `PageKey { path: PathBuf, page: usize, target_width: u32 }`; `CachedPage { texture: TextureHandle, width: u32, height: u32, last_used: u64 }`; LRU limit 12.
- Pure helpers tested: `fit_scale(page_size, viewport, layout) -> f32`; `display_size(page_size, scale, zoom, layout) -> Vec2`; `target_width_px(display_width, pixels_per_point) -> u32`; `clamp_zoom(f32) -> f32` (0.4..=3.0); `current_page_from_scroll(page_offsets: &[f32], scroll_y: f32, viewport_h: f32) -> usize`.
- Toolbar: Back (chevron + Library), filename, Vertical/Horizontal segmented toggle, zoom − / % / + / Fit, Pencil/Underline toggles, 4 color swatches, Undo, theme button.
- Vertical: ScrollArea with pages stacked, 20 px gap, 56 px side margin, page shadows, centered; page width = fit-width × zoom; scroll-to-page on jump/navigation; current page computed from scroll offset.
- Horizontal: centered single page fit-page × zoom; previous/next floating pill + bottom page indicator/jump box; slides/fades optional, simple immediate flip with smooth hover.
- Keyboard: Left/Right/PageUp/PageDown navigate (vertical PgUp/PgDn scroll by viewport, horizontal flip page); `+`/`-`/`0` zoom/reset; `Esc` back to library (cancel active draft first); `Ctrl+Z` undo; `P`/`U` tool toggles. Ignore shortcuts while text fields have focus.
- Opening: spawn read-doc worker; show loading; error state with message and Back button.
- Render results: ignore if doc path mismatch or target width no longer needed; insert texture (create via `ctx.load_texture`), evict least-recently-used above 12.
- [ ] **Step 1: Write failing unit tests for fit/display/clamp/scroll-page helpers.**
- [ ] **Step 2: Implement helpers and reader UI.**
- [ ] **Step 3: Run tests, clippy, and capture reader screenshots (vertical/light and horizontal/dark).**
- [ ] **Step 4: Commit.**

### Task 7: Annotation interaction and persistence

**Files:**
- Modify: `src/ui/reader.rs`, `src/app.rs`, `src/annotations.rs` (if needed)
- Tests: inline in `src/annotations.rs` / `reader.rs`

**Interfaces:**
- `ReaderState` methods: `begin_stroke(page, rel_pos)`, `extend_stroke(rel_pos)`, `finish_stroke(app_data_dir) -> Result<(), String>`, `undo_stroke(app_data_dir) -> Result<(), String>`; active tool required to start.
- Pointer mapping: page rect → normalized `[0,1]` coordinates; clamp; preview in `draft`; commit on pointer release; save sidecar immediately; show status message on save failure.
- Drawing: clip overlay to page rect; Pencil draws polyline with round joins/caps; Underline draws straight line from first to latest point with round caps; stroke px width scales with page width (`width * page_rect.width()`), color from active swatch.
- While a tool is active, dragging on page draws instead of scrolling; wheel scrolling remains. Show pencil cursor/active button state clearly.
- [ ] **Step 1: Write failing test: begin/extend/finish produces a saved stroke in sidecar, undo removes last stroke, tool=None ignores input.**
- [ ] **Step 2: Implement interaction and overlay.**
- [ ] **Step 3: Verify annotations survive zoom change and app restart via screenshot/logic tests.**
- [ ] **Step 4: Commit.**

### Task 8: Verification, polish, README, and release build

**Files:**
- Create: `README.md`
- Modify: UI files for polish found in screenshots.
- Tests: full suite.

- [ ] **Step 1: Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.**
- [ ] **Step 2: Build release `cargo build --release`; measure startup + launch with temporary HOME containing multiple PDFs; capture and inspect screenshots for library (light + dark), reader vertical, reader horizontal, annotations, sepia, error state.**
- [ ] **Step 3: Fix visual or behavior issues found (spacing, overflow, contrast, unreadable text, flicker).**
- [ ] **Step 4: Write README with features, controls/shortcuts, dependencies (`poppler-glib`, `cairo`, `pkg-config`, Rust), build/run instructions, annotation sidecar location, limitations.**
- [ ] **Step 5: Re-run all checks and commit.**

## Self-Review

- Spec coverage: gallery scan, thumbnails, themes, layouts, zoom, page jump, pencil/underline, undo, persistence, errors, performance all map to Tasks 2–8.
- Type consistency: `PdfInfo` is produced by `workers.rs` and consumed by reader; `RenderedPage` produced by `pdf.rs` and consumed by workers; `ThemeMode`/`LayoutMode` shared with config.
- Review focus tests: corrupt/missing PDFs (Task 2/6), width cap/zoom clamp (Task 2/6), non-ASCII path URI and sidecar (Task 2/3), stale render keys (Task 6), annotation mapping/no-scroll (Task 7).
