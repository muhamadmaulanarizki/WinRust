//! Cloud Hub (`rclone`-backed native WinRust dialog for Google Drive, OneDrive, Dropbox).

mod dialog;
mod layout;
mod rclone;

use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::HWND;

/// Folder Tools menu id (disjoint from `selmenu` 67..=69, `organize` 70, `cleaner_ui` 72, `viewmode`, `ownstyle`).
pub(super) const MENU_ID: usize = 71;

/// Prefix for sidebar entries representing connected cloud remotes (`::winrust-cloud:<name>`).
pub(crate) const REMOTE_PREFIX: &str = "::winrust-cloud:";

/// Parses remote section names (`[gdrive]`) directly from `rclone.conf` (zero subprocess).
pub(crate) fn parse_rclone_conf(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix('[').and_then(|r| r.strip_suffix(']')))
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .collect()
}

fn load_conf_remotes() -> Vec<String> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let conf = std::path::PathBuf::from(appdata).join("rclone").join("rclone.conf");
    std::fs::read_to_string(conf).map(|t| parse_rclone_conf(&t)).unwrap_or_default()
}

fn cache() -> &'static Mutex<Option<Vec<String>>> {
    static CACHE: OnceLock<Mutex<Option<Vec<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Returns connected `rclone` remotes without blocking the UI thread (reads `rclone.conf` once).
pub(crate) fn cached_remotes() -> Vec<String> {
    if let Ok(mut g) = cache().lock() {
        return g.get_or_insert_with(load_conf_remotes).clone();
    }
    Vec::new()
}

/// Replaces the cached remote list (called after `rclone listremotes` finishes off-thread).
pub(super) fn set_cached_remotes(remotes: Vec<String>) {
    if let Ok(mut g) = cache().lock() {
        *g = Some(remotes);
    }
}

/// Extracts the remote name from a sidebar virtual path created with `REMOTE_PREFIX`.
pub(crate) fn remote_from_nav(path: &std::ffi::OsStr) -> Option<String> {
    let s = path.to_str()?;
    s.strip_prefix(REMOTE_PREFIX).filter(|n| !n.is_empty()).map(str::to_string)
}

pub(super) fn label() -> &'static str {
    winrust_common::t!("Облако (Cloud Hub)…", "Cloud Hub…", id: "Cloud Hub…")
}

/// Opens the native WinRust Cloud Hub dialog, optionally preselecting `initial_remote`.
pub(super) fn start_remote(h: HWND, initial_remote: Option<String>) {
    dialog::open(h, initial_remote);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cloud_remote_nav_path() {
        assert_eq!(remote_from_nav(std::ffi::OsStr::new("::winrust-cloud:gdrive")), Some("gdrive".into()));
        assert_eq!(remote_from_nav(std::ffi::OsStr::new("::winrust-cloud:")), None);
        assert_eq!(remote_from_nav(std::ffi::OsStr::new(r"C:\")), None);
        assert_eq!(parse_rclone_conf("[gdrive]\ntype = drive\n\n[onedrive]\ntype = onedrive\n"), vec!["gdrive", "onedrive"]);
    }
}
