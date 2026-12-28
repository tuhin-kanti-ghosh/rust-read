use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use directories::BaseDirs;
use walkdir::WalkDir;

const SKIP_DIRS: &[&str] = &["node_modules", "target", "venv"];

#[derive(Debug, Clone)]
pub struct LibraryEntry {
    pub path: PathBuf,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub modified: SystemTime,
    pub pages: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Recent,
    Name,
    Size,
}

impl SortBy {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Name, Self::Size];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recently modified",
            Self::Name => "Name",
            Self::Size => "Size",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Size,
            Self::Size => Self::Recent,
        }
    }
}

pub fn default_scan_roots() -> Vec<PathBuf> {
    let Some(base) = BaseDirs::new() else {
        return Vec::new();
    };
    let home = base.home_dir().to_path_buf();
    let mut roots = vec![home.clone()];
    if let Some(user) = home.file_name() {
        for prefix in ["/run/media", "/media"] {
            let mount = Path::new(prefix).join(user);
            if mount.is_dir() {
                roots.push(mount);
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

pub fn collect_pdfs(root: &Path) -> Vec<PathBuf> {
    let walker = WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let name = e.file_name().to_string_lossy();
            if name.starts_with('.') {
                return false;
            }
            if e.file_type().is_dir() && SKIP_DIRS.contains(&name.as_ref()) {
                return false;
            }
            true
        });

    let mut pdfs: Vec<PathBuf> = walker
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        })
        .map(|e| e.into_path())
        .collect();
    pdfs.sort();
    pdfs
}

impl LibraryEntry {
    pub fn from_path(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        if !metadata.is_file() {
            return None;
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let name = path
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or(file_name);
        let folder = path
            .parent()
            .map(folder_label)
            .unwrap_or_else(|| "~".to_string());
        Some(Self {
            path: path.to_path_buf(),
            name,
            folder,
            size: metadata.len(),
            modified: metadata.modified().unwrap_or(UNIX_EPOCH),
            pages: None,
        })
    }
}

fn folder_label(parent: &Path) -> String {
    let Some(home) = BaseDirs::new().map(|b| b.home_dir().to_path_buf()) else {
        return parent.display().to_string();
    };
    if parent == home {
        "~".to_string()
    } else if let Ok(rel) = parent.strip_prefix(&home) {
        if rel.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rel.display())
        }
    } else {
        parent.display().to_string()
    }
}

pub fn sort_entries(entries: &mut [LibraryEntry], sort: SortBy) {
    entries.sort_by(|a, b| {
        let primary = match sort {
            SortBy::Recent => b.modified.cmp(&a.modified),
            SortBy::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
            SortBy::Size => b.size.cmp(&a.size),
        };
        primary.then_with(|| a.path.cmp(&b.path))
    });
}

pub fn matches_query(entry: &LibraryEntry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    entry.name.to_lowercase().contains(&query)
        || entry.folder.to_lowercase().contains(&query)
        || entry
            .path
            .display()
            .to_string()
            .to_lowercase()
            .contains(&query)
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}
