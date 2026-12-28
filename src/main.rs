use std::path::PathBuf;

use eframe::egui;
use rust_read::app::RustReadApp;

fn main() -> eframe::Result {
    let initial_pdf = std::env::args_os().nth(1).map(PathBuf::from);
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../packaging/icons/rust-read.png"))
            .expect("the bundled Rust Read icon must be a valid PNG");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rust-Read")
            .with_app_id("rust-read")
            .with_icon(icon)
            .with_decorations(false)
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Rust-Read",
        options,
        Box::new(move |cc| Ok(Box::new(RustReadApp::new(cc, initial_pdf)))),
    )
}
