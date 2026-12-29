//! Cloud Hub (`rclone`-backed native WinRust integration):
//! sidebar `CLOUD HUB` section, direct in-Explorer folder browsing, and account management dialog.

mod dialog;
mod layout;
mod path;
mod rclone;

use crate::Row;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::HWND;

pub(crate) use path::{REMOTE_PREFIX, cloud_address, cloud_label, cloud_parent, is_cloud, split_cloud};

/// Folder Tools menu id (disjoint from `selmenu` 67..=69, `organize` 70, `cleaner_ui` 72, `viewmode`, `ownstyle`).
pub(super) const MENU_ID: usize = 71;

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
    let conf = PathBuf::from(appdata).join("rclone").join("rclone.conf");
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

/// Lists entries inside a cloud remote folder as Explorer `Row`s (runs on listing worker thread).
pub(crate) fn list_rows(remote: &str, subpath: &str) -> Result<Vec<Row>, String> {
    let exe = rclone::find_rclone().ok_or_else(|| "rclone.exe not found".to_string())?;
    let entries = rclone::list_files(&exe, remote, subpath)?;
    Ok(entries
        .into_iter()
        .map(|e| Row {
            display_date: None,
            name: e.name,
            dir: e.is_dir,
            size: if e.is_dir { crate::SIZE_UNKNOWN } else { e.size },
            time: 0,
            icon: -1,
            thumb: -2,
            hdr: false,
            grp: -1,
        })
        .collect())
}

fn downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

/// Downloads a cloud file/folder to `Downloads` on a background thread (optionally opening it).
pub(crate) fn download_item(h: HWND, remote: String, subpath: String, name: String, is_dir: bool, open_after: bool) {
    let Some(exe) = rclone::find_rclone() else {
        crate::warn(h, "rclone.exe not found. Open Tools → Cloud Hub… to install it.");
        return;
    };
    let (parent, leaf) = match subpath.rsplit_once('/') {
        Some((p, l)) => (p.to_string(), l.to_string()),
        None if !name.is_empty() => (subpath, name),
        None => (String::new(), subpath),
    };
    let entry = rclone::RemoteEntry { name: leaf.clone(), is_dir, size: 0 };
    let dest = downloads_dir();
    std::thread::spawn(move || {
        if rclone::download_entry(&exe, &remote, &parent, &entry, &dest).is_ok() && open_after {
            let local = dest.join(&leaf);
            let _ = std::process::Command::new("cmd")
                .args(["/C", "start", "", &local.to_string_lossy()])
                .spawn();
        }
    });
}

pub(super) fn label() -> &'static str {
    winrust_common::t!("Облако (Cloud Hub)…", "Cloud Hub…", id: "Cloud Hub…")
}

/// Opens the native WinRust Cloud Hub dialog (manage/connect accounts & install `rclone`).
pub(super) fn start_remote(h: HWND, initial_remote: Option<String>) {
    dialog::open(h, initial_remote);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rclone_conf_sections() {
        assert_eq!(parse_rclone_conf("[gdrive]\ntype = drive\n\n[Gdrive Personal]\ntype = drive\n"), vec!["gdrive", "Gdrive Personal"]);
    }
}
