# Rust-Read

Rust-Read is a fast, native PDF gallery/reader for Linux (Rust + `egui`/`eframe` + Poppler). It scans local folders for PDFs, shows a thumbnail gallery, and opens documents in a lightweight reader with pencil/underline annotations.

## Features

- Library gallery with search, sort (Recently modified / Name / Size), and a Recently opened filter.
- First-page thumbnails rendered in the background (never on the UI thread).
- Reader with **Vertical** (continuous) and **Horizontal** (paged) layouts.
- Zoom controls (`-`, `%`, `+`, `Fit`) with zoom kept when switching layouts.
- Pencil and Underline annotation tools, color swatches, and repeatable undo.
- Annotations are stored as sidecar JSON (overlay only; the source PDF is not modified).
- Light, Dark, Sepia, and System themes.
- Open a PDF from the gallery, by dragging a `.pdf` onto the window, or by passing a path on the command line.

## Controls

- **Library:** click a card to open. Search by name/folder/path. `Rescan` refreshes the scan.
- **Reader navigation:** `←` / `→` or `PgUp` / `PgDn` change pages (horizontal) or step/scroll (vertical). Use the bottom page box to jump to a page.
- **Zoom:** `+` / `-` to zoom, `0` for Fit.
- **Layout:** switch Vertical / Horizontal from the toolbar.
- **Annotations:** `P` pencil, `U` underline, `Ctrl+Z` undo. Pick a color swatch, then draw on the page. Drawing is disabled until a tool is selected.
- **Back:** `Esc` or the Library button (Esc cancels an in-progress stroke first).

## Build and run

### System dependencies

Rust toolchain plus Poppler GLib/Cairo development packages and `pkg-config`.

Examples:

```sh
# Debian / Ubuntu
sudo apt install pkg-config libpoppler-glib-dev libcairo2-dev

# Fedora
sudo dnf install pkgconf-pkg-config poppler-glib-devel cairo-devel

# Arch / CachyOS
sudo pacman -S pkgconf poppler-glib cairo
```

### Build

```sh
cargo build --release
./target/release/rust-read            # open the library
./target/release/rust-read file.pdf   # open a PDF directly
```

## Data locations

- Config: `$XDG_CONFIG_HOME/rust-read/config.json` (theme, layout, zoom, recent files).
- Annotations: `$XDG_DATA_HOME/rust-read/annotations/<sha256-of-canonical-pdf-path>.json`.

The app looks for PDFs under your home directory (common document locations) and mounted drives under `/run/media`, `/media`, and `/mnt`.

## Notes / limitations

- Annotations are overlays saved separately; they are not written into the PDF.
- Rendering uses Poppler/Cairo via FFI; very large pages are rendered at a capped pixel width for safety.
- The UI is custom-drawn with `egui` (no system web view).
