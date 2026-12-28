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
    let content = "BT /F1 24 Tf 40 150 Td (Rust-Read) Tj ET\n0 0 0 RG 4 w 30 100 m 170 100 l S\n";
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
