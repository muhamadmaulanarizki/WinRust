//! Smart File Organizer (Phase 1 from FileOrganizer): preview-first sorting + Undo Journal.

mod dialog;
mod exec;
mod journal;
mod layout;
mod plan;
mod rules;
mod watch;

use std::path::Path;
use windows_sys::Win32::Foundation::HWND;

/// Folder background menu id (disjoint from `selmenu` 67..=69, `viewmode`, and `ownstyle`).
pub(super) const MENU_ID: usize = 70;

pub(super) fn label() -> &'static str {
    winrust_common::t!(
        "Упорядочить папку…",
        "Organize folder…",
        id: "Rapihkan folder…",
        ja: "フォルダーを整理…",
        pt: "Organizar pasta…",
        zh: "整理文件夹…",
        es: "Organizar carpeta…",
        de: "Ordner aufräumen…",
        fr: "Organiser le dossier…",
        tr: "Klasörü düzenle…",
        tw: "整理資料夾…",
        ko: "폴더 정리…",
        uk: "Упорядкувати теку…",
        pl: "Uporządkuj folder…",
        ar: "تنظيم المجلد…"
    )
}

/// Opens the native WinRust Smart File Organizer dialog for `dir`.
pub(super) fn start(h: HWND, dir: &Path) {
    dialog::open(h, dir);
}

/// Starts the optional Auto Radar background watcher if any folder is enabled.
pub(super) fn start_radar() {
    watch::start_if_enabled();
}
