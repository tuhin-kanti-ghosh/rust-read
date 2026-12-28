use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::config::write_atomic;

pub const ANNOTATION_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Pencil,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub page: usize,
    pub tool: Tool,
    pub color: [u8; 3],
    pub width: f32,
    pub points: Vec<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationDoc {
    pub version: u32,
    pub path: String,
    pub strokes: Vec<Stroke>,
}

impl AnnotationDoc {
    pub fn new(pdf_path: &Path) -> Self {
        Self {
            version: ANNOTATION_VERSION,
            path: canonical_path(pdf_path).display().to_string(),
            strokes: Vec::new(),
        }
    }

    pub fn undo(&mut self) -> Option<Stroke> {
        self.strokes.pop()
    }
}

pub fn normalize_point(point: [f32; 2]) -> [f32; 2] {
    [
        if point[0].is_finite() {
            point[0].clamp(0.0, 1.0)
        } else {
            0.0
        },
        if point[1].is_finite() {
            point[1].clamp(0.0, 1.0)
        } else {
            0.0
        },
    ]
}

fn canonical_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `data_dir` is the Rust-Read data root (`$XDG_DATA_HOME/rust-read`).
pub fn sidecar_path(data_dir: &Path, pdf_path: &Path) -> PathBuf {
    let canonical = canonical_path(pdf_path);
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    data_dir.join("annotations").join(format!("{hex}.json"))
}

pub fn load_annotations(data_dir: &Path, pdf_path: &Path) -> AnnotationDoc {
    let path = sidecar_path(data_dir, pdf_path);
    let Ok(text) = fs::read_to_string(path) else {
        return AnnotationDoc::new(pdf_path);
    };
    match serde_json::from_str::<AnnotationDoc>(&text) {
        Ok(doc) if doc.version == ANNOTATION_VERSION => doc,
        _ => AnnotationDoc::new(pdf_path),
    }
}

pub fn save_annotations(
    data_dir: &Path,
    pdf_path: &Path,
    doc: &AnnotationDoc,
) -> Result<(), String> {
    let path = sidecar_path(data_dir, pdf_path);
    let json = serde_json::to_string_pretty(doc)
        .map_err(|e| format!("could not encode annotations: {e}"))?;
    write_atomic(&path, json.as_bytes()).map_err(|e| format!("could not save annotations: {e}"))
}
