//! Cloud Hub (`rclone`-backed native WinRust dialog for Google Drive, OneDrive, Dropbox).

mod dialog;
mod layout;
mod rclone;

use windows_sys::Win32::Foundation::HWND;

/// Virtual sidebar path placed right under Drives in the left navigation pane.
pub(crate) const CLOUD_HUB: &str = "::winrust-cloud-hub";

/// Opens the native WinRust Cloud Hub dialog.
pub(super) fn start(h: HWND) {
    dialog::open(h);
}
