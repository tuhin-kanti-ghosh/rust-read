# Rust-Read — Fast Local PDF Library and Reader for Linux

**Date:** 2026-12-28
**Status:** Approved for planning by the user's request to plan and build.
**Name:** Rust-Read

## 1. Intent

Rust-Read is a native Rust desktop PDF library and reader for Linux. It should feel quick on ordinary laptop hardware: open straight into a gallery of PDFs found on the machine, render pages with Poppler in the background, and keep reading controls out of the way.

The visual direction is macOS-inspired: a quiet custom title bar with traffic-light window controls, a translucent-feeling sidebar, rounded white cards, cool neutral surfaces, compact segmented controls, and one blue accent. The distinctive mark is a small rust-orange book/underline glyph and a rust accent for annotations. It should read as a crafted Linux app inspired by macOS, not a pixel copy of macOS.

## 2. Goals

- Find PDF documents under the user's home directory (and removable media mounts if present) and show them in a responsive gallery grid.
- Show a thumbnail, filename, folder, file size, and page count for each PDF; thumbnails load lazily in the background.
- Open a PDF into a fast reader with:
  - Vertical continuous scrolling and horizontal single-page layouts.
  - Page navigation (previous/next, jump to page, keyboard shortcuts).
  - Zoom in/out, reset, and fit-to-width/fit-to-page behavior.
  - Four appearance modes: Light, Dark, Sepia, and System.
- Annotate pages with a Pencil (freehand) tool and an Underline tool. Annotations are overlays saved separately from the PDF, persisted per file, zoom-independent, and undoable.
- Keep the UI responsive: scanning, metadata/thumbnail loading, opening PDFs, and page rendering run off the UI thread; rendered pages are cached.
- Configure via a small JSON file under the XDG config directory; annotations live under the XDG data directory.
- Start in under a second on the development laptop and render pages without blocking input.

## 3. Non-goals for this version

- Editing PDF text or writing annotations into the PDF file itself.
- OCR, full-text search inside page content, or text selection/copy.
- DOCX/EPUB/Markdown readers. “Documents” here means PDF files.
- Cloud sync, accounts, telemetry, printing, or CLI conversion tools.
- Windows/macOS builds. Linux desktop is the target.
- Bookmarks panel, tabs, split view, or a plugin system.
- A general-purpose theming engine beyond the four modes above.

## 4. Constraints and environment

- Linux, Wayland/X11, Rust 1.100.1.
- GUI: `eframe`/`egui` 0.38 (cached locally), default wgpu renderer.
- PDF: system Poppler via `poppler-glib` (26.12.0 installed) and Cairo through a small, bounded FFI module. Link flags from `pkg-config` in `build.rs`.
- Fonts: load system `Noto Sans` regular/bold if available, fall back to egui defaults. Monospace from `Adwaita Mono` if available.
- No paid services, no network at runtime.
- Project lives at `/home/tuhin/Projects/Rust-Read`.

## 5. Visual system

### Palettes

| Token | Light “Paper” | Dark “Ink” | Sepia “Sand” |
|---|---|---|---|
| Title bar / sidebar | `#E9E7E2` | `#161618` | `#E9DFCE` |
| Content background | `#F5F4F0` | `#1C1C1E` | `#F3EBDD` |
| Card / surface | `#FFFFFF` | `#2C2C2E` | `#FBF6ED` |
| Reader canvas | `#E7E5DF` | `#111113` | `#E5DAC6` |
| Primary text | `#1D1D1F` | `#F5F5F7` | `#3B2F24` |
| Secondary text | `#6E6E73` | `#A1A1A6` | `#7A6A58` |
| Separator | `#D8D5CE` | `#3A3A3C` | `#D5C6AF` |
| Accent | `#0A84FF` | `#0A84FF` | `#B4532A` |
| Brand rust | `#C4552D` | `#E07A52` | `#A34925` |
| Destructive red | `#FF5F57` | `#FF6259` | `#D64F45` |
| Caution yellow | `#FEBC2E` | `#FEBC2E` | `#D9A43A` |
| Success green | `#28C840` | `#28C840` | `#4E9A51` |

System mode follows `ctx.theme()`: dark maps to Ink, light maps to Paper.

### Typography

- UI family: Noto Sans (fallback egui proportional) at 14 px body, 12 px captions, 20–28 px titles.
- Semibold family: Noto Sans Bold for headings and active controls.
- Page labels and counters: tabular-looking monospace (Adwaita Mono fallback).
- No all-caps eyebrows; labels use sentence case.

### Layout

```
┌────────────────────────────────────────────────────────────────────┐
│ ● ● ●              Rust-Read                         [theme]       │ 40 px title bar
├────────────────┬───────────────────────────────────────────────────┤
│  Rust-Read     │  Library                  [search] [sort] [scan]   │
│  Library       │                                                   │
│  All PDFs  12  │  ┌──────┐  ┌──────┐  ┌──────┐  ┌──────┐          │
│  Recent     3  │  │ page │  │ page │  │ page │  │ page │          │
│                │  │thumb │  │thumb │  │thumb │  │thumb │          │
│  Appearance    │  └──────┘  └──────┘  └──────┘  └──────┘          │
│  Light Dark    │  Paper.pdf  Notes.pdf ...                         │
│  Sepia System  │                                                   │
└────────────────┴───────────────────────────────────────────────────┘
```

Reader mode hides the sidebar so the page has room:

```
┌────────────────────────────────────────────────────────────────────┐
│ ● ● ●     ‹ Library   paper.pdf            [Vertical|Horizontal]   │
│ [− 100% + Fit] [Pencil][Underline] ● ● ● ● [Undo] [theme]         │
├────────────────────────────────────────────────────────────────────┤
│                          page canvas                               │
│                       ┌────────────┐                              │
│                       │    page    │                              │
│                       └────────────┘                              │
│                         [‹] 3 / 24 [›]                             │
└────────────────────────────────────────────────────────────────────┘
```

Grid cards use a 3:4 thumbnail well, 14 px rounded corners, thin borders, and a soft shadow on hover. Cards are keyboard/click activatable; the whole card is the hit target.

## 6. Architecture

`eframe` app with a custom undecorated window and hand-drawn title bar. Modules:

- `main.rs`: viewport setup, CLI argument (optional PDF path), font loading, run.
- `app.rs`: `RustReadApp` state, view routing (Library/Reader), event channels, background workers, keyboard shortcuts, screenshot test hook.
- `theme.rs`: `ThemeMode`, `Palette`, visual style application, font setup.
- `icons.rs`: small vector-painted icons (search, grid, sun/moon, pencil, underline, chevrons, close/minimize/maximize, palette, library, clock).
- `pdf.rs`: Poppler/Cairo FFI and safe wrapper: `PdfDocument::{open, page_count, page_size}`, `render_page`, `render_rgba`; returns `RenderedPage { width, height, pixels }`.
- `library.rs`: background scanner, `LibraryEntry`, sorting/filtering, thumbnail worker and page worker helpers.
- `annotations.rs`: `Stroke`, `Tool`, normalized coordinate model, sidecar load/save, undo storage.
- `config.rs`: persisted `Settings { theme, layout, zoom, recent, last_dir? }`; XDG paths.
- `ui/`: `title_bar`, `sidebar`, `gallery`, `reader`, shared `widgets`.

Data flow:

1. On launch, spawn a scan thread over `$HOME` plus removable mount roots (skip hidden directories and heavy/system folders like `node_modules`, `target`, `.cache`, `.local`, `.git`). Send `Vec<PathBuf>` results back; UI sorts/filter and shows raw entries immediately.
2. Visible gallery cards request first-page thumbnails (width ~360 px) and page counts from a single thumbnail worker thread. Results arrive as `ThumbResult`; UI creates textures lazily and caches them in memory.
3. Opening a PDF spawns an open worker that returns `PdfInfo { path, page_count, page_sizes }`.
4. The reader requests page bitmaps from a single page-render worker, keyed by `(path, page, target_width_px)`. `target_width_px` is the displayed page width × pixels-per-point, capped at 2400 px. Results from stale documents or old zoom levels are dropped. Textures are held in an LRU cache (max 12 pages).
5. Annotations load when a document opens. Drawing appends normalized points; pointer release commits the stroke and writes the sidecar JSON.

### PDF rendering FFI

- `g_filename_to_uri` + `poppler_document_new_from_file` to open; read `GError` message on failure.
- `poppler_document_get_n_pages`, `poppler_document_get_page`, `poppler_page_get_size`.
- Cairo `CAIRO_FORMAT_ARGB32`/`RGB24` surface painted white, `cairo_scale`, `poppler_page_render`, copy BGRA to RGBA.
- RAII guards for document, page, surface, cairo context; no panics across FFI; all null checks handled.

### Annotation model

```json
{
  "version": 1,
  "path": "/home/user/Documents/paper.pdf",
  "strokes": [
    { "page": 0, "tool": "underline", "color": [196, 85, 45], "width": 0.003,
      "points": [[0.12, 0.42], [0.61, 0.42]] }
  ]
}
```

- Coordinates are normalized to the page rectangle (origin top-left), so zoom and layout changes do not move marks.
- `width` is normalized to page width.
- Pencil stores sampled freehand points; Underline stores the drag start/end points and renders as a straight round-capped line.
- Sidecar filename is `sha256(canonical_path).json` under `$XDG_DATA_HOME/rust-read/annotations/`.
- Undo removes the most recent stroke in the open document. Saving happens after every committed change.

## 7. Behavior details

### Library

- Default view: All PDFs. Sidebar also has Recently opened (paths remembered in settings and still present in the scan or on disk).
- Toolbar: search field, sort selector (Recent modified / Name / Size), Rescan button.
- Cards: first-page thumbnail on a white page tile; title (file stem, truncated), folder path relative to home, size, page count when known.
- Loading state: skeleton cards or subtle “Scanning…” indicator while the scan runs; empty state says where it looked and offers Rescan.
- Click card → open reader. Opening errors show an inline error view with a Back to Library button.
- Drag-and-drop a PDF anywhere opens it in the reader (if dropped path exists).

### Reader

- Top toolbar: Back to Library, filename, layout switch (Vertical / Horizontal), zoom − / percentage / + / Fit, annotation tools, color swatches, Undo, theme button.
- Vertical: continuous scroll, pages stacked with 20 px gaps, page width = fit-width × zoom (clamped to 40%–300%).
- Horizontal: one page centered and fit within viewport × zoom; previous/next buttons and Left/Right arrows flip pages.
- Page indicator (current / total) and jump-to-page entry in the bottom floating pill.
- Keyboard: Left/Right or PageUp/PageDown navigate; `+`/`-` zoom; `0` fit; `Esc` back to library; `P` pencil; `U` underline; `Ctrl+Z` undo.
- While a page bitmap is pending, draw a paper-colored placeholder with a small progress hint; never block the UI thread.
- Rendering failure shows an error placeholder for that page with the Poppler message.

### Annotations

- Toolbar pencil/underline toggles annotation mode. When neither is active, dragging on a page scrolls/does not annotate. When one is active, pointer drag on the page draws that stroke; mouse wheel still scrolls in vertical mode.
- Color swatches: Rust, Cobalt, Graphite, Amber. Clicking a swatch sets the active color for both tools.
- Underline drag creates a straight line; Pencil samples points ≥ 2 px apart. Preview follows the pointer and commits on release.
- Overlay is clipped to the page rect and scales with the rendered page.
- Right-click not used; no eraser in v1 (Undo only).

### Persistence and paths

- Config: `$XDG_CONFIG_HOME/rust-read/config.json` (fallback `~/.config`). Stores theme, layout, zoom, recent paths (max 12).
- Annotations: `$XDG_DATA_HOME/rust-read/annotations/`.
- Config/annotation write failures are shown in a small non-blocking status message, never crash the app.

## 8. Performance and quality rules

- Release profile: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`.
- No PDF parsing or rendering on the UI thread.
- Gallery only requests thumbnails for cards intersecting the viewport; the worker coalesces consecutive requests and caches results in memory.
- Page render requests are coalesced per document/page/scale; duplicate keys are ignored client-side.
- Texture LRU limit 12 pages; drop old textures when evicting.
- UI must not busy-poll; workers wake the egui context via `ctx.request_repaint()` when sending results.
- Tests cover scanner filtering, annotation round-trip/stability, PDF open/render on a generated fixture, and zoom/fit math helpers.
- Verification: `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`, plus real launch and screenshots under a temporary HOME with sample PDFs.

## 9. Decisions left to the builder

- Exact icon strokes and spacing polish.
- Whether the title bar close/minimize/maximize buttons call viewport commands directly with edge resize zones; implement minimal working resize handles.
- Thumbnail cache eviction policy (keep current session thumbnails in memory; simple cap if needed).
- Whether to show file size in MB/KB with one decimal.
- Wording of empty/error states.

## 10. Builder calls after review

- Zoom percentage is relative to the active layout's fit size. `Fit` and the `0` shortcut reset zoom to 100% (fit). Switching layout keeps the zoom factor; window resizing recomputes the fit base.
- There is no file picker in v1. PDFs open from the scanned library, a CLI path argument, or drag-and-drop. No `last_dir` setting is kept.
- Undo is a repeatable last-in-first-out stack over all strokes in the open document, including strokes loaded from a saved sidecar. Each undo saves the updated sidecar.

## 11. Success check

- Launching shows a macOS-inspired library window with detected PDFs.
- A PDF opens; pages render; vertical and horizontal modes both work with page navigation and zoom.
- Theme switching works across Light, Dark, Sepia, and System.
- Pencil and Underline strokes appear on pages, survive zoom changes, reopen after restart, and can be undone.
- The UI stays responsive while scanning/rendering, and release build is fast to start and navigate.
