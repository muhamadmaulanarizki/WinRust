//! rust-explorer: the subclassed edit boxes.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;
use winrust_common::edits::{CTRL_BACKSPACE, delete_word};

/// F4 / Ctrl+L / Alt+D: the address box, its text selected.
pub(super) fn address_focus() {
    let (edit, bar) = ST.with_borrow(|st| (st.edit, st.tab));
    if ui::asking() || ui::searching() {
        ui::set_asking(false);
        unsafe {
            SendMessageW(edit, 0x1501, 0, w("").as_ptr() as isize); // clear the search cue even if focus stays
            SetWindowTextW(edit, w(&address_text(&cur_dir())).as_ptr());
            InvalidateRect(bar, ptr::null(), 0);
        }
        ui::place_edit(bar);
    }
    unsafe {
        ShowWindow(edit, SW_SHOW);
        SetFocus(edit);
    }
    put(edit, EM_SETSEL, 0, -1);
}

/// A path being edited needs the whole address field even when results are visible.
pub(crate) fn show_search_scope() -> bool {
    if ui::asking() { return true; }
    if !ui::searching() || ui::recent() { return false; }
    let focus = unsafe { GetFocus() };
    focus.is_null() || !ST.with(|s| s.try_borrow().is_ok_and(|st| st.edit == focus))
}

/// Updates the address box's search cue text and width for the active search scope.
pub(super) fn update_search_hint() {
    let (edit, tab) = ST.with_borrow(|st| (st.edit, st.tab));
    let hint = w(&search_hint(ui::search_scope(), &cur_dir()));
    unsafe { SendMessageW(edit, 0x1501, 1, hint.as_ptr() as isize) }; // EM_SETCUEBANNER, shown while focused too
    ui::place_edit(tab);
    unsafe { InvalidateRect(tab, ptr::null(), 0) };
}

/// Reopen the current query for editing. Recent is a virtual page, not a query.
fn search_edit_text(query: Option<&str>) -> &str {
    query.filter(|q| *q != ui::RECENT).unwrap_or_default()
}

pub(super) fn search_focus() {
    let edit = ST.with_borrow(|st| st.edit);
    if !ui::asking() {
        let query = ui::search_query();
        ui::set_asking(true);
        unsafe { SetWindowTextW(edit, w(search_edit_text(query.as_deref())).as_ptr()); }
    }
    unsafe { SetFocus(edit); }
    ui::set_asking(true); // SetFocus ran the focus handlers; the box is still taking a search
    update_search_hint();
    put(edit, EM_SETSEL, 0, -1);
}

#[test]
fn search_reentry_preserves_results_but_never_exposes_recent_marker() {
    assert_eq!(search_edit_text(Some("report 2026")), "report 2026");
    assert_eq!(search_edit_text(Some(ui::RECENT)), "");
    assert_eq!(search_edit_text(None), "");
}

#[test]
fn shared_edit_switches_between_query_and_address() {
    unsafe {
        let inst = GetModuleHandleW(ptr::null());
        let bar = CreateWindowExW(0, w("STATIC").as_ptr(), ptr::null(), WS_POPUP,
            0, 0, 900, 150, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
        let edit = CreateWindowExW(0, w("EDIT").as_ptr(), ptr::null(), WS_CHILD,
            0, 0, 100, 24, bar, ptr::null_mut(), inst, ptr::null());
        assert!(!bar.is_null() && !edit.is_null());
        let read = || {
            let mut buf = [0u16; 128];
            let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..n as usize])
        };
        let dir = r"C:\Example";
        ST.with_borrow_mut(|st| { st.edit = edit; st.tab = bar; st.dir = dir.into(); });
        ui::set_search(Some("report".into()));
        search_focus();
        assert_eq!(read(), "report");
        SetWindowTextW(edit, w("draft").as_ptr());
        search_focus();
        assert_eq!(read(), "draft");
        address_focus();
        assert!(!ui::asking());
        assert_eq!(read(), dir);
        search_focus();
        assert_eq!(read(), "report");
        DestroyWindow(bar);
    }
}

/// Trace of the icon drags (%TEMP%\rx-drag.log), to find out where one stops working. Cheap: a few lines per drag.
pub(super) fn drag_log(s: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("rx-drag.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) { let _ = writeln!(f, "{s}"); }
}

/// Rename box subclass: Ctrl+Backspace plus layered-desktop refresh while typing.
pub(super) unsafe extern "system" fn label_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_WINDOWPOSCHANGING {
            ui::clamp_rename_pos(lp);
        }
        if m == WM_CHAR && wp == CTRL_BACKSPACE {
            delete_word(h);
            if desk() { desk_alpha::request_render(ST.with_borrow(|st| st.list)); }
            return 0;
        }
        if m == WM_LABEL_FULL {
            // the thumbnail view shows a shortened label: replace what the list put in the box with the whole name
            let (name, sel) = wm::LABEL_FULL.take(wp);
            SetWindowTextW(h, name.as_ptr());
            SendMessageW(h, EM_SETSEL, 0, sel as isize);
            return 1;
        }
        let r = CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(LABEL_OLD.load(std::sync::atomic::Ordering::Relaxed)), h, m, wp, lp);
        if desk() && (matches!(m, WM_CHAR | WM_KEYDOWN | WM_KEYUP | WM_PASTE | WM_CUT | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_MOUSEMOVE) || m == 0x00B1 /* EM_SETSEL */) {
            HideCaret(h);
            desk_alpha::reset_blink();
            desk_alpha::request_render(ST.with_borrow(|st| st.list));
        }
        r
    }
}

/// Address bar subclass: Enter / Esc go to the main window, everything else is the normal edit control.
pub(super) unsafe extern "system" fn edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if matches!(wp, 13 | 27) && matches!(m, WM_KEYDOWN | WM_CHAR) {
            if m == WM_KEYDOWN { PostMessageW(GetAncestor(h, GA_ROOT), WM_GO, wp, 0); }
            return 0; // WM_CHAR swallowed so there is no beep
        }
        if m == WM_CHAR && wp == CTRL_BACKSPACE { delete_word(h); return 0; }
        CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(EDIT_OLD.load(std::sync::atomic::Ordering::Relaxed)), h, m, wp, lp)
    }
}
