//! Native WinRust UI wrapper for `debloat.exe clean` and `debloat.exe regclean` (no CMD needed).

mod dialog;
mod layout;
mod runner;

use std::path::Path;
use windows_sys::Win32::Foundation::HWND;

/// Folder Tools menu id (disjoint from `selmenu` 67..=69, `organize` 70, `cloud` 71, `viewmode`, `ownstyle`).
pub(super) const MENU_ID: usize = 72;

pub(super) fn label() -> &'static str {
    winrust_common::t!(
        "Очистка мусора и реестра…",
        "Junk & Registry Cleaner…",
        id: "Junk & Registry Cleaner…"
    )
}

/// Opens the native WinRust Junk & Registry Cleaner dialog targeting `dir`.
pub(super) fn start(h: HWND, dir: &Path) {
    dialog::open(h, dir);
}
