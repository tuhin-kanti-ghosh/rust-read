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

## Reading without distractions

Open a PDF and select **Full screen** or press **F11**. The page fills the window without the title bar, toolbar, scrollbars, chapter list or floating navigation controls. Keyboard navigation and zoom still work. Move the pointer to the top edge and select **Exit full screen**, or press **Esc** or **F11** to return to the same document in the normal reader.

Select **Chapters** or press **F8** to open the right panel. Select a title to jump to its starting page. The panel highlights the current section and shows page numbers.

Rust-Read reads bookmarks in the background when the panel first opens. For documents without bookmarks, it looks for English headings near page tops, then offers page groups if no headings are found. It uses local text extraction to choose a representative sentence from the beginning, middle and end of each section. These short summaries can miss details. Image-only pages need OCR before text can be summarized. Document content stays on the device.

## Controls

- **Library:** click a card to open. Search by name/folder/path. `Rescan` refreshes the scan.
- **Reader navigation:** `←` / `→` or `PgUp` / `PgDn` change pages (horizontal) or step/scroll (vertical). Use the bottom page box to jump to a page.
- **Zoom** — Click the percentage to type a value from 40% to 300%, or drag it to adjust. Over the PDF, pinch where supported or hold `Ctrl` (`Cmd` on macOS) and scroll with two fingers. Use `+` / `-` for steps and `0` for Fit.
- **Layout:** switch Vertical / Horizontal from the toolbar.
- **Annotations:** `P` pencil, `U` underline, `Ctrl+Z` undo. Pick a color swatch, then draw on the page. Drawing is disabled until a tool is selected.
- **Back:** `Esc` or the Library button (Esc cancels an in-progress stroke first).

## Build and run

### System dependencies

Rust toolchain, a C compiler, Poppler GLib/Cairo development packages and `pkg-config`.

Examples:

```sh
# Debian / Ubuntu
sudo apt install build-essential pkg-config libpoppler-glib-dev libcairo2-dev

# Fedora
sudo dnf install gcc pkgconf-pkg-config poppler-glib-devel cairo-devel

# Arch / CachyOS
sudo pacman -S gcc pkgconf poppler-glib cairo
```

### Build

```sh
cargo build --release
./target/release/rust-read            # open the library
./target/release/rust-read file.pdf   # open a PDF directly
```

## Desktop downloads

The manual [native builds workflow](.github/workflows/native-builds.yml) provides a Linux archive with a per-user installer, a macOS app bundle, and a Windows executable. Each uses the supplied document-and-gear icon. The artifacts are unsigned and require the native libraries for their platform.

### Linux

From the downloaded Linux archive, run `./install.sh` in the extracted folder. The installer requires the Poppler GLib and Cairo runtime libraries from your distribution. To install from a source checkout after building the release binary, run:

```sh
./packaging/linux/install.sh target/release/rust-read packaging/icons/rust-read.png
```

Open **Rust Read** from your application menu.

### macOS

Install the native libraries with `brew install poppler cairo glib`, extract the downloaded archive, and move **Rust Read.app** to Applications. To build the app bundle from source, use a Mac with Rust, Xcode command line tools, and Homebrew.

```sh
brew install poppler cairo glib pkgconf
cargo build --release --locked
./packaging/macos/bundle.sh target/release/rust-read "target/release/Rust Read.app"
```

The [Homebrew Poppler formula](https://formulae.brew.sh/formula/poppler) provides the PDF backend. Use a Mac with matching architecture and libraries.

### Windows x64

The downloaded `rust-read.exe` has the icon embedded. Use the MSYS2 UCRT64 terminal with the [UCRT64 Poppler package](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-poppler) and [Rust toolchain](https://packages.msys2.org/packages/mingw-w64-ucrt-x86_64-rust).

```sh
pacman -S --needed mingw-w64-ucrt-x86_64-{rust,gcc,pkgconf,poppler,cairo,glib2}
cargo build --release --locked
./target/release/rust-read.exe
```

Run from UCRT64 so the loader can find the required DLLs.

## Data locations

- Config: `$XDG_CONFIG_HOME/rust-read/config.json` (theme, layout, zoom, recent files).
- Annotations: `$XDG_DATA_HOME/rust-read/annotations/<sha256-of-canonical-pdf-path>.json`.

The app looks for PDFs under your home directory (common document locations) and mounted drives under `/run/media`, `/media`, and `/mnt`.

## Notes / limitations

- Annotations are overlays saved separately; they are not written into the PDF.
- Rendering uses Poppler/Cairo via FFI; very large pages are rendered at a capped pixel width for safety.
- The UI is custom-drawn with `egui` (no system web view).
