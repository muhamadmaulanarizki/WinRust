//! Junk scanner: identifies temp files, logs, caches, empty dirs, and dev build artifacts.

use super::{JunkCategory, JunkFinding};
use std::fs;
use std::path::Path;

const MAX_DEPTH: usize = 6;
const MAX_FINDINGS: usize = 500;

/// Refuses to scan drive roots and critical Windows directories.
pub fn is_forbidden_root(path: &Path) -> bool {
    let norm = path.to_string_lossy().to_ascii_lowercase().replace('/', "\\");
    let trimmed = norm.trim_end_matches('\\');
    if trimmed.len() <= 2 && trimmed.ends_with(':') {
        return true;
    }
    matches!(
        trimmed,
        "c:\\windows" | "c:\\program files" | "c:\\program files (x86)" | "c:\\programdata" | "c:\\system volume information"
    ) || trimmed.starts_with("c:\\windows\\")
}

fn classify_file(path: &Path) -> Option<JunkCategory> {
    let name = path.file_name()?.to_string_lossy().to_ascii_lowercase();
    if matches!(name.as_str(), "thumbs.db" | "desktop.ini") {
        return None;
    }
    let ext = path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "tmp" | "temp" | "bak" | "old" | "dmp" => Some(JunkCategory::Temp),
        "log" => Some(JunkCategory::Logs),
        "cache" => Some(JunkCategory::Cache),
        _ => None,
    }
}

fn is_build_artifact_dir(name: &str) -> bool {
    matches!(name.to_ascii_lowercase().as_str(), "node_modules" | "__pycache__" | ".pytest_cache" | ".mypy_cache")
}

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(path) else { return 0 };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() {
            total = total.saturating_add(dir_size(&entry.path()));
        }
    }
    total
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<JunkFinding>) {
    if depth > MAX_DEPTH || out.len() >= MAX_FINDINGS {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        if out.len() >= MAX_FINDINGS {
            break;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_build_artifact_dir(&name) {
                out.push(JunkFinding { path: path.clone(), category: JunkCategory::BuildArtifacts, size: dir_size(&path), is_dir: true });
                continue;
            }
            if fs::read_dir(&path).ok().is_some_and(|mut r| r.next().is_none()) {
                out.push(JunkFinding { path, category: JunkCategory::EmptyDir, size: 0, is_dir: true });
                continue;
            }
            walk(&path, depth + 1, out);
        } else if ft.is_file() {
            if let Some(category) = classify_file(&path) {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push(JunkFinding { path, category, size, is_dir: false });
            }
        }
    }
}

pub fn scan_dir(root: &Path) -> Vec<JunkFinding> {
    let mut out = Vec::new();
    walk(root, 0, &mut out);
    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}
