use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use rust_read::workers::{WorkerEvent, Workers};

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

fn sample_pdf_path() -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("rust-read-workers-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let content = "BT /F1 18 Tf 30 150 Td (Workers) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref_at = pdf.len();
    pdf.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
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
    let path = dir.join("workers sample.pdf");
    fs::write(&path, pdf).unwrap();
    path
}

#[test]
fn workers_open_render_page_and_thumbnail() {
    let path = sample_pdf_path();
    let workers = Workers::new(egui::Context::default(), false);
    workers.open(path.clone());
    workers.render_page(path.clone(), 0, 200);
    workers.render_thumb(path.clone());

    let deadline = Instant::now() + Duration::from_secs(10);
    let (mut opened, mut page, mut thumb) = (false, false, false);
    while Instant::now() < deadline && !(opened && page && thumb) {
        match workers.recv_timeout(Duration::from_millis(100)) {
            Ok(WorkerEvent::Opened(result)) => {
                assert_eq!(result.path, path);
                let info = result.result.expect("open should succeed");
                assert_eq!(info.page_count, 1);
                assert_eq!(info.page_sizes.len(), 1);
                opened = true;
            }
            Ok(WorkerEvent::PageRendered {
                path: p,
                page: index,
                target_width,
                result,
            }) => {
                assert_eq!(p, path);
                assert_eq!(index, 0);
                assert_eq!(target_width, 200);
                let rendered = result.expect("page render should succeed");
                assert_eq!(rendered.width, 200);
                assert!(!rendered.rgba.is_empty());
                page = true;
            }
            Ok(WorkerEvent::ThumbRendered {
                path: p,
                pages,
                result,
            }) => {
                assert_eq!(p, path);
                assert_eq!(pages, Some(1));
                let rendered = result.expect("thumbnail render should succeed");
                assert!(rendered.height > rendered.width);
                thumb = true;
            }
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    assert!(
        opened && page && thumb,
        "opened={opened} page={page} thumb={thumb}"
    );
    let _ = fs::remove_dir_all(path.parent().unwrap());
}
