//! Cloud Hub (`rclone`-backed native WinRust dialog for Google Drive, OneDrive, Dropbox).

mod dialog;
mod layout;
mod rclone;

use windows_sys::Win32::Foundation::HWND;

/// Folder background menu id (disjoint from `selmenu` 67..=69, `organize` 70, `viewmode`, and `ownstyle`).
pub(super) const MENU_ID: usize = 71;

pub(super) fn label() -> &'static str {
    winrust_common::t!(
        "Облако (Cloud Hub)…",
        "Cloud Hub…",
        id: "Cloud Hub…"
    )
}

/// Opens the native WinRust Cloud Hub dialog.
pub(super) fn start(h: HWND) {
    dialog::open(h);
}
