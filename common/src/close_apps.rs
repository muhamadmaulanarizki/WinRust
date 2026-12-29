//! Gracefully closes visible user application windows (`WM_CLOSE`) while protecting
//! WinRust shell components and critical Windows processes.

use std::path::Path;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId,
    IsWindowVisible, PostMessageW, WM_CLOSE, WS_EX_TOOLWINDOW,
};

/// Returns `true` if `exe_name` is a shell or OS process that must never be sent `WM_CLOSE`.
pub fn is_protected_process(exe_name: &str) -> bool {
    matches!(
        exe_name.to_ascii_lowercase().as_str(),
        "topbar.exe"
            | "rs-shell.exe"
            | "rs-wallpaper.exe"
            | "rust-explorer.exe"
            | "explorer.exe"
            | "dwm.exe"
            | "winlogon.exe"
            | "csrss.exe"
            | "services.exe"
            | "lsass.exe"
            | "smss.exe"
            | "svchost.exe"
            | "sihost.exe"
            | "shellexperiencehost.exe"
            | "startmenuexperiencehost.exe"
            | "searchhost.exe"
            | "textinputhost.exe"
            | "applicationframehost.exe"
            | "lockapp.exe"
            | "plugin-launcher.exe"
    )
}

fn process_exe_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full).file_name().map(|n| n.to_string_lossy().into_owned())
    }
}

fn is_candidate_window(hwnd: HWND) -> bool {
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        if GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW) != 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        match process_exe_name(pid) {
            Some(name) => !is_protected_process(&name),
            None => false,
        }
    }
}

unsafe extern "system" fn collect_cb(hwnd: HWND, lp: LPARAM) -> i32 {
    if is_candidate_window(hwnd) {
        let list = unsafe { &mut *(lp as *mut Vec<HWND>) };
        list.push(hwnd);
    }
    1
}

/// Lists all visible top-level user application windows that are safe to close.
pub fn list_user_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    unsafe {
        EnumWindows(Some(collect_cb), &mut list as *mut _ as LPARAM);
    }
    list
}

/// Sends `WM_CLOSE` to every open user application window and returns how many were signaled.
pub fn close_all_user_apps() -> usize {
    let windows = list_user_windows();
    let count = windows.len();
    for hwnd in windows {
        unsafe {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
    }
    count
}

/// Sends `WM_CLOSE` to every open user application window and waits up to `max_wait`
/// for them to finish closing (returns remaining count if any stay open, e.g. Save prompts).
pub fn close_all_and_wait(max_wait: Duration) -> usize {
    let initial = close_all_user_apps();
    if initial == 0 {
        return 0;
    }
    let deadline = Instant::now() + max_wait;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let left = list_user_windows().len();
        if left == 0 || Instant::now() >= deadline {
            return left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_winrust_and_windows_shell_processes() {
        assert!(is_protected_process("topbar.exe"));
        assert!(is_protected_process("RUST-EXPLORER.EXE"));
        assert!(is_protected_process("explorer.exe"));
        assert!(is_protected_process("dwm.exe"));
        assert!(!is_protected_process("chrome.exe"));
        assert!(!is_protected_process("Code.exe"));
        assert!(!is_protected_process("notepad.exe"));
    }
}
