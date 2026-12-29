//! Native WinRust modal dialog for Junk Cleaner & Safe HKCU Registry Cleaner.

use super::layout::{Hot, Lay, ROW, lay};
use super::runner;
use crate::*;
use std::cell::Cell;
use std::sync::mpsc::{self, Receiver};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Input::KeyboardAndMouse::{EnableWindow, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE},
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLEAN_DONE: u32 = WM_APP + 72;

#[derive(Clone, Copy, PartialEq)]
enum Tab { Junk, Registry }

enum Outcome {
    Report { summary: String, lines: Vec<String>, has_items: bool },
    Error(String),
}

struct Dlg {
    win: HWND,
    exe: Option<PathBuf>,
    target_dir: PathBuf,
    tab: Tab,
    lines: Vec<String>,
    first: usize,
    status: String,
    can_apply: bool,
    busy: bool,
    rx: Option<Receiver<Outcome>>,
    done: bool,
    hot: Hot,
    tracking: bool,
}

thread_local! {
    static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) };
    static WHEEL: Cell<i32> = const { Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Dlg) -> T) -> Option<T> {
    DLG.with_borrow_mut(|d| d.as_mut().map(f))
}

fn spawn(hw: HWND, status: &str, f: impl FnOnce() -> Outcome + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    with(|d| { d.busy = true; d.status = status.into(); d.rx = Some(rx); });
    let h = hw as isize;
    std::thread::spawn(move || {
        let _ = tx.send(f());
        unsafe { PostMessageW(h as HWND, WM_CLEAN_DONE, 0, 0); }
    });
    unsafe { InvalidateRect(hw, ptr::null(), 0); }
}

unsafe fn lay_of(hw: HWND) -> Lay {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hw, &mut rc);
        ui::at_dpi_of(hw, || lay(rc.right, rc.bottom))
    }
}

unsafe fn draw(dc: HDC, rc: RECT, d: &Dlg) {
    use winrust_common::style::{mix, on_accent};
    let p = ui::pal();
    let l = lay(rc.right, rc.bottom);
    unsafe {
        ui::fill(dc, rc, p.bg, 0);
        let [small, font] = [13, 14].map(|px| ui::kept_font(px, 400, ui::ui_face()));
        let bold = ui::kept_font(14, 600, ui::ui_face());
        let old = SelectObject(dc, bold as _);
        let hdr = if d.tab == Tab::Junk {
            tf!("Junk Cleaner — {}", "Junk Cleaner — {}", id: "Junk Cleaner — {}", d.target_dir.display())
        } else {
            t!("Safe Registry Cleaner (HKCU)", "Safe Registry Cleaner (HKCU)", id: "Registry Cleaner Aman (HKCU)").into()
        };
        ui::text(dc, &hdr, RECT { left: l.tab_junk.left, top: ui::sc(12), right: rc.right - ui::sc(18), bottom: ui::sc(36) }, p.text, DT_LEFT);

        SelectObject(dc, small as _);
        for (r, tab, hot, lbl) in [
            (l.tab_junk, Tab::Junk, d.hot == Hot::TabJunk, t!("Очистка мусора", "Junk Cleaner", id: "Junk Cleaner")),
            (l.tab_reg, Tab::Registry, d.hot == Hot::TabReg, t!("Реестр (HKCU)", "Registry (HKCU)", id: "Registry (HKCU)")),
        ] {
            let on = d.tab == tab;
            let bg = if on { mix(p.bg, p.accent, 0.25) } else { mix(p.bg, p.text, if hot { 0.12 } else { 0.05 }) };
            ui::fill(dc, r, bg, ui::sc(8));
            ui::text(dc, lbl, r, if on { p.text } else { p.dim }, DT_CENTER);
        }

        ui::fill(dc, l.list, mix(p.bg, p.text, 0.03), ui::sc(8));
        if d.exe.is_none() {
            ui::text(dc, t!("debloat.exe не найден", "debloat.exe not found", id: "debloat.exe tidak ditemukan"), l.list, p.dim, DT_CENTER);
        } else if d.lines.is_empty() {
            let empty = if d.busy { t!("Сканирование…", "Scanning…", id: "Memindai…") } else { t!("Нажмите «Сканировать»", "Click Scan to preview items", id: "Klik Scan untuk melihat daftar") };
            ui::text(dc, empty, l.list, p.dim, DT_CENTER);
        } else {
            let (row, pad, lines) = (ui::sc(ROW), ui::sc(10), l.lines());
            let first = d.first.min(d.lines.len().saturating_sub(lines));
            let shown = (d.lines.len() - first).min(lines);
            for (i, line) in d.lines[first..first + shown].iter().enumerate() {
                let top = l.list.top + i as i32 * row;
                ui::text(dc, line, RECT { left: l.list.left + pad, top, right: l.list.right - pad, bottom: top + row }, p.text, DT_LEFT);
            }
        }

        ui::text(dc, &d.status, RECT { left: l.list.left, top: l.list.bottom + ui::sc(4), right: l.list.right, bottom: l.scan.top - ui::sc(4) }, p.dim, DT_LEFT);
        SelectObject(dc, font as _);
        ui::fill(dc, l.scan, mix(p.bg, p.text, if !d.busy && d.hot == Hot::Scan { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Сканировать", "Scan", id: "Scan"), l.scan, if d.exe.is_some() && !d.busy { p.text } else { p.dim }, DT_CENTER);

        if d.tab == Tab::Registry {
            ui::fill(dc, l.restore, mix(p.bg, p.text, if !d.busy && d.hot == Hot::Restore { 0.14 } else { 0.07 }), ui::sc(8));
            ui::text(dc, t!("Откат бэкапа", "Restore backup", id: "Restore backup"), l.restore, if !d.busy { p.text } else { p.dim }, DT_CENTER);
        }

        ui::fill(dc, l.close, mix(p.bg, p.text, if d.hot == Hot::Close { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Закрыть", "Close", id: "Tutup"), l.close, p.text, DT_CENTER);

        let apply_on = d.can_apply && !d.busy && d.exe.is_some();
        let apply_bg = if !apply_on { mix(p.bg, p.text, 0.04) } else if d.hot == Hot::Apply { mix(p.accent, p.text, 0.12) } else { p.accent };
        let apply_lbl = if d.tab == Tab::Junk { t!("В корзину", "Move to Recycle Bin", id: "Pindah ke Recycle Bin") } else { t!("Очистить (с бэкапом)", "Clean (backup first)", id: "Bersihkan (+backup)") };
        ui::fill(dc, l.apply, apply_bg, ui::sc(8));
        ui::text(dc, apply_lbl, l.apply, if apply_on { on_accent() } else { p.dim }, DT_CENTER);
        SelectObject(dc, old);
    }
}

fn do_scan(hw: HWND) {
    let Some((exe, tab, dir)) = with(|d| d.exe.clone().map(|e| (e, d.tab, d.target_dir.to_string_lossy().into_owned()))).flatten() else { return };
    spawn(hw, t!("Сканирование…", "Scanning…", id: "Memindai…"), move || {
        let res = if tab == Tab::Junk {
            runner::run_debloat(&exe, &["clean", &dir])
        } else {
            runner::run_debloat(&exe, &["regclean"])
        };
        match res {
            Ok((summary, lines)) => Outcome::Report { has_items: !lines.is_empty(), summary, lines },
            Err(e) => Outcome::Error(e),
        }
    });
}

fn do_apply(hw: HWND) {
    let Some((exe, tab, dir)) = with(|d| d.exe.clone().map(|e| (e, d.tab, d.target_dir.to_string_lossy().into_owned()))).flatten() else { return };
    spawn(hw, t!("Очистка…", "Cleaning…", id: "Membersihkan…"), move || {
        let res = if tab == Tab::Junk {
            runner::run_debloat(&exe, &["clean", &dir, "--execute"])
        } else {
            runner::run_debloat(&exe, &["regclean", "--apply"])
        };
        match res {
            Ok((summary, lines)) => Outcome::Report { summary, lines, has_items: false },
            Err(e) => Outcome::Error(e),
        }
    });
}

fn do_restore(hw: HWND) {
    let Some(exe) = with(|d| d.exe.clone()).flatten() else { return };
    spawn(hw, t!("Восстановление…", "Restoring latest backup…", id: "Mengembalikan backup terakhir…"), move || {
        let Ok((_, backups)) = runner::run_debloat(&exe, &["regclean", "--backups"]) else {
            return Outcome::Error("No backups found".into());
        };
        let Some(latest) = backups.first() else { return Outcome::Error("No .reg backups found".into()); };
        match runner::run_debloat(&exe, &["regclean", "--restore", latest]) {
            Ok((summary, lines)) => Outcome::Report { summary, lines, has_items: false },
            Err(e) => Outcome::Error(e),
        }
    });
}

unsafe fn on_paint(hw: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let wdc = BeginPaint(hw, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hw, &mut rc);
        let dc = CreateCompatibleDC(wdc);
        let bmp = CreateCompatibleBitmap(wdc, rc.right, rc.bottom);
        let old = SelectObject(dc, bmp as _);
        SetBkMode(dc, TRANSPARENT as i32);
        with(|d| draw(dc, rc, d));
        BitBlt(wdc, 0, 0, rc.right, rc.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp as _);
        DeleteDC(dc);
        EndPaint(hw, &ps);
    }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        let hit = || {
            let l = lay_of(hw);
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            with(|d| l.hit(x, y, d.busy, d.tab == Tab::Registry, d.can_apply)).unwrap_or(Hot::None)
        };
        match msg {
            WM_PAINT => on_paint(hw),
            WM_ERASEBKGND => return 1,
            WM_CLEAN_DONE => {
                let out = with(|d| { d.busy = false; d.rx.take().and_then(|rx| rx.try_recv().ok()) }).flatten();
                if let Some(out) = out {
                    match out {
                        Outcome::Report { summary, lines, has_items } => with(|d| { d.status = summary; d.lines = lines; d.first = 0; d.can_apply = has_items; }),
                        Outcome::Error(e) => with(|d| { d.status = format!("Error: {e}"); d.can_apply = false; }),
                    };
                }
                InvalidateRect(hw, ptr::null(), 0);
            }
            WM_MOUSEMOVE => {
                let h = hit();
                let changed = with(|d| {
                    let c = d.hot != h;
                    d.hot = h;
                    if !d.tracking {
                        d.tracking = true;
                        TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 });
                    }
                    c
                }).unwrap_or(false);
                if changed { InvalidateRect(hw, ptr::null(), 0); }
            }
            WM_MOUSELEAVE => { with(|d| (d.hot, d.tracking) = (Hot::None, false)); InvalidateRect(hw, ptr::null(), 0); }
            WM_MOUSEWHEEL => {
                let total = WHEEL.get() + ((wp >> 16) as i16 as i32);
                let steps = total / 120;
                WHEEL.set(total - steps * 120);
                if steps != 0 {
                    let lines = lay_of(hw).lines();
                    with(|d| { let max = d.lines.len().saturating_sub(lines) as isize; d.first = (d.first as isize - steps as isize * 3).clamp(0, max) as usize; });
                    InvalidateRect(hw, ptr::null(), 0);
                }
            }
            WM_LBUTTONUP => match hit() {
                Hot::TabJunk if with(|d| !d.busy).unwrap_or(false) => { with(|d| { d.tab = Tab::Junk; d.lines.clear(); d.can_apply = false; d.status.clear(); }); do_scan(hw); }
                Hot::TabReg if with(|d| !d.busy).unwrap_or(false) => { with(|d| { d.tab = Tab::Registry; d.lines.clear(); d.can_apply = false; d.status.clear(); }); do_scan(hw); }
                Hot::Scan => do_scan(hw),
                Hot::Apply => do_apply(hw),
                Hot::Restore => do_restore(hw),
                Hot::Close => { with(|d| d.done = true); }
                _ => {}
            },
            WM_KEYDOWN if wp as u16 == VK_ESCAPE => { with(|d| d.done = true); }
            WM_CLOSE => { with(|d| d.done = true); }
            _ => return DefWindowProcW(hw, msg, wp, lp),
        }
        0
    }
}

/// Opens the native Junk & Registry Cleaner dialog.
pub(super) fn open(h: HWND, dir: &Path) {
    unsafe {
        if let Some(win) = with(|d| d.win) { SetForegroundWindow(win); return; }
        let (inst, class) = (GetModuleHandleW(ptr::null()), w("RxCleanerUi"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), ..std::mem::zeroed() });
        let owner = if desk() { ptr::null_mut() } else { GetAncestor(h, GA_ROOT) };
        let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
        let mut r = RECT { left: 0, top: 0, right: ui::sc(620), bottom: ui::sc(460) };
        AdjustWindowRectEx(&mut r, style, 0, ex);
        let (x, y) = appchooser::centred(owner, r.right - r.left, r.bottom - r.top);
        let title = t!("Очистка мусора и реестра", "Junk & Registry Cleaner", id: "Junk & Registry Cleaner");
        let win = CreateWindowExW(ex, class.as_ptr(), w(title).as_ptr(), style, x, y, r.right - r.left, r.bottom - r.top, owner, ptr::null_mut(), inst, ptr::null());
        if win.is_null() { return; }
        let target_dir = if dir.is_dir() { dir.to_path_buf() } else { std::env::temp_dir() };
        let exe = runner::find_debloat();
        DLG.set(Some(Dlg { win, exe: exe.clone(), target_dir, tab: Tab::Junk, lines: Vec::new(), first: 0, status: String::new(), can_apply: false, busy: false, rx: None, done: false, hot: Hot::None, tracking: false }));
        ui::dark_title(win);
        if !owner.is_null() { EnableWindow(owner, 0); }
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
        if exe.is_some() { do_scan(win); }
        let mut msg: MSG = std::mem::zeroed();
        while with(|d| !d.done).unwrap_or(false) {
            if !winrust_common::msg::next(&mut msg) { PostQuitMessage(msg.wParam as i32); break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !owner.is_null() { EnableWindow(owner, 1); }
        DestroyWindow(win);
        if !owner.is_null() { SetForegroundWindow(owner); }
        DLG.take();
    }
}
