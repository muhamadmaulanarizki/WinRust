//! Auto Radar: optional background folder watcher with stability backoff (never moves half-downloaded files).

use super::exec::apply_plan;
use super::plan::{FileEntry, build_plan, read_entries};
use super::rules::RuleOptions;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

const POLL_SECS: u64 = 5;
const STABLE_TICKS_REQUIRED: u8 = 2;

static RUNNING: AtomicBool = AtomicBool::new(false);

fn config_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("WinRust").join("organize-radar.txt"))
}

/// Returns `true` for temporary or in-progress download filenames that Auto Radar must ignore.
pub fn is_temp_download(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("~$") || lower.starts_with(".~") {
        return true;
    }
    matches!(
        Path::new(&lower).extension().and_then(|e| e.to_str()),
        Some("crdownload" | "part" | "partial" | "tmp" | "temp" | "opdownload" | "aria2" | "download" | "downloading")
    )
}

/// Parses watched folders from newline-separated text, deduplicating case-insensitively.
pub fn decode_dirs(text: &str) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if seen.insert(key) {
            out.push(PathBuf::from(trimmed));
        }
    }
    out
}

pub fn encode_dirs(dirs: &[PathBuf]) -> String {
    let mut out = String::new();
    for d in dirs {
        out.push_str(&d.to_string_lossy());
        out.push('\n');
    }
    out
}

pub fn watched_dirs() -> Vec<PathBuf> {
    let Some(path) = config_path() else { return Vec::new() };
    fs::read_to_string(path).map(|t| decode_dirs(&t)).unwrap_or_default()
}

fn save_dirs(dirs: &[PathBuf]) -> std::io::Result<()> {
    let Some(path) = config_path() else { return Ok(()) };
    if dirs.is_empty() {
        let _ = fs::remove_file(path);
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, encode_dirs(dirs))
}

pub fn is_watched(dir: &Path) -> bool {
    let key = dir.to_string_lossy().to_ascii_lowercase();
    watched_dirs().iter().any(|d| d.to_string_lossy().to_ascii_lowercase() == key)
}

/// Toggles Auto Radar for `dir`. Returns `true` if now enabled.
pub fn toggle(dir: &Path) -> bool {
    let key = dir.to_string_lossy().to_ascii_lowercase();
    let mut dirs = watched_dirs();
    let enabled = if let Some(pos) = dirs.iter().position(|d| d.to_string_lossy().to_ascii_lowercase() == key) {
        dirs.remove(pos);
        false
    } else {
        dirs.push(dir.to_path_buf());
        true
    };
    let _ = save_dirs(&dirs);
    if enabled {
        spawn_worker();
    }
    enabled
}

/// Tracks per-file `(size, consecutive_stable_ticks)` across polls.
#[derive(Default)]
pub struct StabilityTracker {
    seen: HashMap<PathBuf, (u64, u8)>,
}

impl StabilityTracker {
    /// Filters `entries` down to files that are non-temp and unchanged for `STABLE_TICKS_REQUIRED` polls.
    pub fn ready_files(&mut self, entries: Vec<FileEntry>) -> Vec<FileEntry> {
        let mut alive = HashSet::with_capacity(entries.len());
        let mut ready = Vec::new();
        for entry in entries {
            if entry.hidden || is_temp_download(&entry.name) {
                continue;
            }
            alive.insert(entry.path.clone());
            let slot = self.seen.entry(entry.path.clone()).or_insert((entry.size, 0));
            if slot.0 == entry.size {
                slot.1 = slot.1.saturating_add(1);
                if slot.1 >= STABLE_TICKS_REQUIRED {
                    ready.push(entry);
                }
            } else {
                *slot = (entry.size, 0);
            }
        }
        self.seen.retain(|path, _| alive.contains(path));
        ready
    }
}

fn can_open_for_read(path: &Path) -> bool {
    OpenOptions::new().read(true).open(path).is_ok()
}

fn spawn_worker() {
    if RUNNING.swap(true, Relaxed) {
        return;
    }
    let _ = std::thread::Builder::new().name("rx-organize-radar".into()).spawn(|| {
        let mut tracker = StabilityTracker::default();
        let cur_exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        loop {
            std::thread::sleep(Duration::from_secs(POLL_SECS));
            let dirs = watched_dirs();
            if dirs.is_empty() {
                RUNNING.store(false, Relaxed);
                break;
            }
            for dir in dirs {
                if !dir.is_dir() {
                    continue;
                }
                let Ok(entries) = read_entries(&dir) else { continue };
                let ready: Vec<FileEntry> = tracker
                    .ready_files(entries)
                    .into_iter()
                    .filter(|e| can_open_for_read(&e.path))
                    .collect();
                if ready.is_empty() {
                    continue;
                }
                let plan = build_plan(&dir, &ready, RuleOptions::default(), cur_exe.as_deref(), |p| p.exists());
                if !plan.is_empty() {
                    let _ = apply_plan(&dir, &plan);
                }
            }
        }
    });
}

/// Starts the Auto Radar background thread only if at least one folder is currently enabled.
pub fn start_if_enabled() {
    if !watched_dirs().is_empty() {
        spawn_worker();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_partial_download_and_office_lock_files() {
        assert!(is_temp_download("setup.crdownload"));
        assert!(is_temp_download("video.mp4.part"));
        assert!(is_temp_download("~$report.docx"));
        assert!(is_temp_download("cache.tmp"));
        assert!(!is_temp_download("photo.png"));
        assert!(!is_temp_download("report.docx"));
    }

    #[test]
    fn encodes_and_deduplicates_watched_dirs() {
        let text = "C:\\Users\\me\\Downloads\n\nc:\\users\\me\\downloads\nD:\\Inbox\n";
        let decoded = decode_dirs(text);
        assert_eq!(decoded, vec![PathBuf::from(r"C:\Users\me\Downloads"), PathBuf::from(r"D:\Inbox")]);
        assert_eq!(decode_dirs(&encode_dirs(&decoded)), decoded);
    }

    #[test]
    fn waits_for_stable_file_size_before_organizing() {
        let mut tracker = StabilityTracker::default();
        let make = |size| vec![FileEntry {
            path: PathBuf::from(r"C:\D\file.zip"),
            name: "file.zip".into(),
            size,
            modified: None,
            hidden: false,
        }];
        assert!(tracker.ready_files(make(100)).is_empty(), "first sight waits");
        assert!(tracker.ready_files(make(250)).is_empty(), "growing file resets counter");
        assert!(tracker.ready_files(make(250)).is_empty(), "first stable tick waits");
        assert_eq!(tracker.ready_files(make(250)).len(), 1, "second stable tick is ready");
    }
}
