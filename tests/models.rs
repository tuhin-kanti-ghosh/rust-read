use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use rust_read::annotations::{
    AnnotationDoc, Stroke, Tool, load_annotations, normalize_point, save_annotations, sidecar_path,
};
use rust_read::config::{LayoutMode, Settings, load_settings, remember_recent, save_settings};
use rust_read::library::{
    LibraryEntry, SortBy, collect_pdfs, format_size, matches_query, sort_entries,
};
use rust_read::theme::ThemeMode;

static NEXT_ID: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rust-read-models-{}-{name}-{id}",
            std::process::id()
        ));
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

fn touch(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn sample_entry(name: &str, folder: &str, size: u64, secs: u64) -> LibraryEntry {
    LibraryEntry {
        path: PathBuf::from(format!("/tmp/{folder}/{name}.pdf")),
        name: name.to_string(),
        folder: folder.to_string(),
        size,
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(secs),
        pages: None,
    }
}

#[test]
fn collect_pdfs_skips_noise_and_is_case_insensitive() {
    let tmp = TempDir::new("scan");
    let root = tmp.path();
    for rel in [
        "a.pdf",
        "B.PDF",
        "notes.txt",
        "sub/c.pdf",
        ".hidden/h.pdf",
        "node_modules/n.pdf",
        "target/t.pdf",
        "sub/.secret/s.pdf",
    ] {
        touch(&root.join(rel), b"%PDF-1.4\n");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("a.pdf"), root.join("link.pdf")).unwrap();
        std::os::unix::fs::symlink(root.join("sub"), root.join("linked-dir")).unwrap();
    }

    let found = collect_pdfs(root);
    let names: Vec<String> = found
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "results should be sorted");
    assert_eq!(sorted, vec!["B.PDF", "a.pdf", "c.pdf"]);
}

#[test]
fn sorting_and_searching_cover_expected_fields() {
    let mut entries = vec![
        sample_entry("zeta", "docs", 100, 10),
        sample_entry("Alpha", "papers", 300, 30),
        sample_entry("mid", "docs/archive", 200, 20),
    ];

    sort_entries(&mut entries, SortBy::Recent);
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "mid", "zeta"]);

    sort_entries(&mut entries, SortBy::Name);
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "mid", "zeta"]);

    sort_entries(&mut entries, SortBy::Size);
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "mid", "zeta"]);

    assert!(matches_query(&entries[0], ""));
    assert!(matches_query(&entries[0], "  "));
    assert!(matches_query(&entries[0], "alpha"));
    assert!(matches_query(&entries[1], "ARCHIVE"));
    assert!(!matches_query(&entries[0], "zeta"));
}

#[test]
fn sizes_format_with_sensible_units() {
    assert_eq!(format_size(0), "0 B");
    assert_eq!(format_size(512), "512 B");
    assert_eq!(format_size(1536), "1.5 KB");
    assert_eq!(format_size(1024 * 1024), "1.0 MB");
    assert_eq!(format_size(1024 * 1024 * 1024), "1.0 GB");
}

#[test]
fn annotations_roundtrip_with_stable_sidecar_for_unicode_path() {
    let tmp = TempDir::new("annotations");
    let pdf = tmp.path().join("café notes — draft.pdf");
    touch(&pdf, b"%PDF-1.4\n");
    let data_dir = tmp.path().join("data");

    let first = sidecar_path(&data_dir, &pdf);
    let second = sidecar_path(&data_dir, &pdf);
    assert_eq!(first, second);
    assert_eq!(first.parent().unwrap(), data_dir.join("annotations"));
    assert_eq!(first.extension().unwrap(), "json");
    let stem = first.file_stem().unwrap().to_string_lossy();
    assert_eq!(stem.len(), 64, "sha256 hex filename");

    let doc = AnnotationDoc {
        version: 1,
        path: pdf.display().to_string(),
        strokes: vec![
            Stroke {
                page: 0,
                tool: Tool::Underline,
                color: [196, 85, 45],
                width: 0.004,
                points: vec![[0.1, 0.5], [0.9, 0.5]],
            },
            Stroke {
                page: 2,
                tool: Tool::Pencil,
                color: [10, 132, 255],
                width: 0.003,
                points: vec![[0.2, 0.2], [0.3, 0.25], [0.4, 0.2]],
            },
        ],
    };
    save_annotations(&data_dir, &pdf, &doc).unwrap();
    assert!(first.exists());
    let loaded = load_annotations(&data_dir, &pdf);
    assert_eq!(loaded, doc);
}

#[test]
fn corrupt_annotations_fall_back_to_empty() {
    let tmp = TempDir::new("corrupt-annotations");
    let pdf = tmp.path().join("paper.pdf");
    touch(&pdf, b"%PDF-1.4\n");
    let data_dir = tmp.path().join("data");
    let sidecar = sidecar_path(&data_dir, &pdf);
    fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
    fs::write(&sidecar, b"not json").unwrap();

    let loaded = load_annotations(&data_dir, &pdf);
    assert_eq!(loaded.version, 1);
    assert!(loaded.strokes.is_empty());
    assert_eq!(
        loaded.path,
        pdf.canonicalize().unwrap().display().to_string()
    );
}

#[test]
fn normalization_clamps_and_undo_is_lifo() {
    assert_eq!(normalize_point([-0.5, 1.5]), [0.0, 1.0]);
    assert_eq!(normalize_point([0.25, 0.75]), [0.25, 0.75]);
    let nan = normalize_point([f32::NAN, f32::INFINITY]);
    assert!(nan[0].is_finite() && nan[1].is_finite());

    let mut doc = AnnotationDoc::new(Path::new("/tmp/x.pdf"));
    doc.strokes.push(Stroke {
        page: 0,
        tool: Tool::Pencil,
        color: [0, 0, 0],
        width: 0.003,
        points: vec![[0.0, 0.0]],
    });
    doc.strokes.push(Stroke {
        page: 1,
        tool: Tool::Underline,
        color: [0, 0, 0],
        width: 0.003,
        points: vec![[0.0, 0.0], [1.0, 0.0]],
    });
    assert_eq!(doc.undo().unwrap().page, 1);
    assert_eq!(doc.undo().unwrap().page, 0);
    assert!(doc.undo().is_none());
}

#[test]
fn settings_default_and_corrupt_fallback() {
    let tmp = TempDir::new("settings");
    let missing = tmp.path().join("nested/config.json");
    let defaults = load_settings(&missing);
    assert_eq!(defaults.theme, ThemeMode::System);
    assert_eq!(defaults.layout, LayoutMode::Vertical);
    assert_eq!(defaults.zoom, 1.0);
    assert!(defaults.recent.is_empty());

    let corrupt = tmp.path().join("corrupt.json");
    fs::write(&corrupt, "{ not valid").unwrap();
    assert_eq!(load_settings(&corrupt), defaults);
}

#[test]
fn settings_roundtrip_and_recent_dedupe_limit() {
    let tmp = TempDir::new("settings-roundtrip");
    let path = tmp.path().join("a/b/config.json");
    let settings = Settings {
        theme: ThemeMode::Light,
        layout: LayoutMode::Horizontal,
        zoom: 1.5,
        recent: vec![PathBuf::from("/tmp/one.pdf")],
    };
    save_settings(&path, &settings).unwrap();
    assert_eq!(load_settings(&path), settings);

    let raw = fs::read_to_string(&path).unwrap();
    assert!(
        raw.contains("\"light\""),
        "theme should serialize lowercase: {raw}"
    );
    assert!(
        raw.contains("\"horizontal\""),
        "layout should serialize lowercase: {raw}"
    );

    let mut recent = vec![PathBuf::from("/a.pdf"), PathBuf::from("/b.pdf")];
    remember_recent(&mut recent, Path::new("/b.pdf"));
    assert_eq!(
        recent,
        vec![PathBuf::from("/b.pdf"), PathBuf::from("/a.pdf")]
    );

    for i in 0..15 {
        remember_recent(&mut recent, Path::new(&format!("/file-{i}.pdf")));
    }
    assert_eq!(recent.len(), 12);
    assert_eq!(recent[0], PathBuf::from("/file-14.pdf"));
    assert_eq!(recent[11], PathBuf::from("/file-3.pdf"));
}
