use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use rust_read::pdf::{PdfDocument, render_file_page};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn temp_dir(name: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "rust-read-test-{}-{}-{id}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Build a tiny valid one-page PDF with text and a line, 200x300 pt.
fn sample_pdf() -> Vec<u8> {
    sample_pdf_with_height(300)
}

fn sample_pdf_with_height(height: u32) -> Vec<u8> {
    let content =
        "BT /F1 24 Tf 40 150 Td (Rust-Read) Tj ET\n0.8 0.1 0.2 RG 4 w 30 100 m 170 100 l S\n";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R /Outlines 6 0 R /Dests << /start [3 0 R /Fit] >> >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 {height}] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        "<< /Type /Outlines /First 7 0 R /Last 7 0 R /Count 2 >>".to_string(),
        "<< /Title (Chapter One) /Parent 6 0 R /Dest [3 0 R /Fit] /First 8 0 R /Last 8 0 R /Count 1 >>".to_string(),
        "<< /Title (Section A) /Parent 7 0 R /Dest /start >>".to_string(),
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

fn write_sample(dir: &std::path::Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, sample_pdf()).unwrap();
    path
}

#[test]
fn opens_generated_pdf_and_reports_geometry() {
    let dir = temp_dir("geometry");
    let path = write_sample(&dir, "sample.pdf");
    let doc = PdfDocument::open(&path).expect("sample PDF should open");
    assert_eq!(doc.page_count(), 1);
    let size = doc.page_size(0).unwrap();
    assert!((size[0] - 200.0).abs() < 0.5, "width was {}", size[0]);
    assert!((size[1] - 300.0).abs() < 0.5, "height was {}", size[1]);
    assert_eq!(doc.page_sizes().len(), 1);
    assert!(doc.page_size(1).is_err());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn renders_page_with_requested_width_and_visible_ink() {
    let dir = temp_dir("render");
    let path = write_sample(&dir, "sample.pdf");
    let doc = PdfDocument::open(&path).unwrap();
    let page = doc.render_page(0, 200).unwrap();
    assert_eq!(page.width, 200);
    assert!(
        (page.height as i32 - 300).abs() <= 1,
        "height {}",
        page.height
    );
    assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);
    let (pixels, _) = page.rgba.as_chunks::<4>();
    let opaque = pixels.iter().all(|px| px[3] == 255);
    assert!(opaque, "white background should make every pixel opaque");
    assert!(
        pixels
            .iter()
            .any(|[r, g, b, _]| *r > 175 && *g < 50 && *b < 70),
        "the colored line should survive the conversion from Cairo to RGBA"
    );
    let dark_pixels = pixels
        .iter()
        .filter(|px| px[0] < 100 && px[1] < 100 && px[2] < 100)
        .count();
    assert!(
        dark_pixels > 100,
        "expected text/line ink, got {dark_pixels} dark pixels"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn caps_rendered_width_and_keeps_aspect_ratio() {
    let dir = temp_dir("cap");
    let path = write_sample(&dir, "sample.pdf");
    let page = render_file_page(&path, 0, 10_000).unwrap();
    assert_eq!(page.width, 2400);
    assert!(
        (page.height as i32 - 3600).abs() <= 1,
        "height {}",
        page.height
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tall_pages_keep_the_requested_resolution_without_cropping() {
    let dir = temp_dir("tall");
    let path = dir.join("tall.pdf");
    fs::write(&path, sample_pdf_with_height(4000)).unwrap();
    let page = render_file_page(&path, 0, 900).unwrap();
    assert_eq!((page.width, page.height), (900, 18_000));
    let line_start = (17_500 * page.width * 4) as usize;
    assert!(
        page.rgba[line_start..]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|[r, g, b, _]| *r > 175 && *g < 50 && *b < 70),
        "the line near the bottom of the page should remain visible"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn rejects_missing_and_corrupt_files() {
    let dir = temp_dir("errors");
    let missing = dir.join("missing.pdf");
    assert!(PdfDocument::open(&missing).is_err());

    let corrupt = dir.join("broken.pdf");
    fs::write(&corrupt, b"this is not a PDF").unwrap();
    let err = PdfDocument::open(&corrupt)
        .err()
        .expect("corrupt PDF must fail");
    assert!(!err.is_empty());
    assert!(render_file_page(&corrupt, 0, 200).is_err());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn handles_non_ascii_and_spaces_in_path() {
    let dir = temp_dir("unicode");
    let path = write_sample(&dir, "café notes — draft.pdf");
    let doc = PdfDocument::open(&path).expect("non-ASCII file path should open");
    assert_eq!(doc.page_count(), 1);
    assert!(doc.render_page(0, 100).is_ok());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn extracts_nested_and_named_bookmarks_and_text() {
    let dir = temp_dir("chapters");
    let path = write_sample(&dir, "book.pdf");
    let doc = PdfDocument::open(&path).unwrap();
    let entries = doc.outline();
    assert_eq!(
        entries
            .iter()
            .map(|e| (e.title.as_str(), e.page, e.depth))
            .collect::<Vec<_>>(),
        vec![("Chapter One", 0, 0), ("Section A", 0, 1)]
    );
    assert!(doc.text(0).unwrap().contains("Rust-Read"));
    assert!(doc.text(1).is_err());
}
