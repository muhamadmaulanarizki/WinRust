//! Native WinRust modal dialog for Smart File Organizer (preview, toggles, Apply, Undo).

use super::exec::{apply_plan, undo_last_batch};
use super::journal;
use super::layout::{Hot, Lay, ROW, lay};
use super::plan::{FileEntry, MoveItem, build_plan, read_entries};
use super::rules::RuleOptions;
use super::watch;
use crate::*;
use std::cell::Cell;
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Input::KeyboardAndMouse::{EnableWindow, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN},
};

const WM_MOUSELEAVE: u32 = 0x02A3;

struct Dlg {
    win: HWND,
    dir: PathBuf,
    entries: Vec<FileEntry>,
    opts: RuleOptions,
    plan: Vec<MoveItem>,
    first: usize,
    can_undo: bool,
    radar_on: bool,
    status: String,
    changed: bool,
    done: bool,
    hot: Hot,
    tracking: bool,
}

impl Dlg {
    fn rebuild(&mut self) {
        let cur_exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        self.plan = build_plan(&self.dir, &self.entries, self.opts, cur_exe.as_deref(), |p| p.exists());
        self.first = 0;
        self.can_undo = journal::has_batch_for(&self.dir);
        self.radar_on = watch::is_watched(&self.dir);
    }
}

thread_local! {
    static DLG: RefCell<Option<Dlg>> = const { RefCell::new(None) };
    static WHEEL: Cell<i32> = const { Cell::new(0) };
}

fn with<T>(f: impl FnOnce(&mut Dlg) -> T) -> Option<T> {
    DLG.with_borrow_mut(|d| d.as_mut().map(f))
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

        let folder_name = d.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.dir.to_string_lossy().into_owned());
        ui::text(dc, &folder_name, RECT { left: l.date_toggle.left, top: ui::sc(12), right: rc.right - ui::sc(18), bottom: ui::sc(36) }, p.text, DT_LEFT);

        SelectObject(dc, small as _);
        let toggles = [
            (l.date_toggle, d.opts.date_subfolders, d.hot == Hot::DateToggle, t!("Дата (YYYY-MM)", "Date (YYYY-MM)", id: "Tanggal (YYYY-MM)")),
            (l.large_toggle, d.opts.isolate_large, d.hot == Hot::LargeToggle, t!("Крупные (>100 МБ)", "Large (>100 MB)", id: "Besar (>100 MB)")),
            (l.radar_toggle, d.radar_on, d.hot == Hot::RadarToggle, t!("Авто-радар", "Auto Radar", id: "Auto Radar")),
        ];
        for (r, on, hot, lbl) in toggles {
            let bg = if on { mix(p.bg, p.accent, 0.25) } else { mix(p.bg, p.text, if hot { 0.11 } else { 0.05 }) };
            ui::fill(dc, r, bg, ui::sc(8));
            let mark = if on { "✓ " } else { "○ " };
            ui::text(dc, &format!("{mark}{lbl}"), r, if on { p.text } else { p.dim }, DT_CENTER);
        }

        ui::fill(dc, l.preview, mix(p.bg, p.text, 0.03), ui::sc(8));
        let row = ui::sc(ROW);
        let lines = l.lines();
        if d.plan.is_empty() {
            ui::text(dc, t!("Нет файлов для сортировки", "No files to organize", id: "Tidak ada file untuk dirapihkan"), l.preview, p.dim, DT_CENTER);
        } else {
            let pad = ui::sc(10);
            let mid = l.preview.left + (l.preview.right - l.preview.left) * 45 / 100;
            let first = d.first.min(d.plan.len().saturating_sub(lines));
            let shown = (d.plan.len() - first).min(lines);
            for (i, it) in d.plan[first..first + shown].iter().enumerate() {
                let top = l.preview.top + i as i32 * row;
                ui::text(dc, &it.file_name, RECT { left: l.preview.left + pad, top, right: mid - ui::sc(10), bottom: top + row }, p.dim, DT_LEFT);
                ui::text(dc, "→", RECT { left: mid - ui::sc(10), top, right: mid + ui::sc(10), bottom: top + row }, p.dim, DT_CENTER);
                ui::text(dc, &it.rel_dest, RECT { left: mid + ui::sc(10), top, right: l.preview.right - pad, bottom: top + row }, p.text, DT_LEFT);
            }
        }

        let status_rc = RECT { left: l.preview.left, top: l.preview.bottom + ui::sc(4), right: l.preview.right, bottom: l.apply.top - ui::sc(4) };
        let status = if !d.status.is_empty() {
            d.status.clone()
        } else {
            tf!("Файлов к перемещению: {}", "{} files to move", id: "{} file siap dipindahkan", d.plan.len())
        };
        ui::text(dc, &status, status_rc, p.dim, DT_LEFT);

        SelectObject(dc, font as _);
        let undo_bg = if !d.can_undo { mix(p.bg, p.text, 0.03) } else { mix(p.bg, p.text, if d.hot == Hot::Undo { 0.14 } else { 0.07 }) };
        ui::fill(dc, l.undo, undo_bg, ui::sc(8));
        ui::text(dc, t!("Отменить", "Undo last", id: "Undo terakhir"), l.undo, if d.can_undo { p.text } else { p.dim }, DT_CENTER);

        ui::fill(dc, l.cancel, mix(p.bg, p.text, if d.hot == Hot::Cancel { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Закрыть", "Close", id: "Tutup"), l.cancel, p.text, DT_CENTER);

        let can_apply = !d.plan.is_empty();
        let apply_bg = if !can_apply { mix(p.bg, p.text, 0.04) } else if d.hot == Hot::Apply { mix(p.accent, p.text, 0.12) } else { p.accent };
        ui::fill(dc, l.apply, apply_bg, ui::sc(8));
        ui::text(dc, t!("Упорядочить", "Organize", id: "Rapihkan"), l.apply, if can_apply { on_accent() } else { p.dim }, DT_CENTER);
        SelectObject(dc, old);
    }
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

unsafe fn do_apply(hw: HWND) {
    with(|d| {
        if d.plan.is_empty() { return; }
        let res = apply_plan(&d.dir, &d.plan);
        d.changed = d.changed || res.moved > 0;
        d.entries = read_entries(&d.dir).unwrap_or_default();
        d.rebuild();
        d.status = tf!("Перемещено: {}, ошибок: {}", "Moved: {}, failed: {}", id: "Dipindahkan: {}, gagal: {}", res.moved, res.failed);
    });
    unsafe { InvalidateRect(hw, ptr::null(), 0); }
}

unsafe fn do_undo(hw: HWND) {
    with(|d| {
        if !d.can_undo { return; }
        let res = undo_last_batch(&d.dir);
        d.changed = d.changed || res.restored > 0;
        d.entries = read_entries(&d.dir).unwrap_or_default();
        d.rebuild();
        d.status = tf!("Восстановлено: {}, не найдено: {}, ошибок: {}", "Restored: {}, missing: {}, failed: {}", id: "Dikembalikan: {}, hilang: {}, gagal: {}", res.restored, res.missing, res.failed);
    });
    unsafe { InvalidateRect(hw, ptr::null(), 0); }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        let hit = || {
            let l = lay_of(hw);
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            with(|d| l.hit(x, y, d.can_undo, !d.plan.is_empty())).unwrap_or(Hot::None)
        };
        match msg {
            WM_PAINT => on_paint(hw),
            WM_ERASEBKGND => return 1,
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
            WM_MOUSELEAVE => {
                with(|d| (d.hot, d.tracking) = (Hot::None, false));
                InvalidateRect(hw, ptr::null(), 0);
            }
            WM_MOUSEWHEEL => {
                let total = WHEEL.get() + ((wp >> 16) as i16 as i32);
                let steps = total / 120;
                WHEEL.set(total - steps * 120);
                if steps != 0 {
                    let lines = lay_of(hw).lines();
                    with(|d| {
                        let max = d.plan.len().saturating_sub(lines) as isize;
                        d.first = (d.first as isize - steps as isize * 3).clamp(0, max) as usize;
                    });
                    InvalidateRect(hw, ptr::null(), 0);
                }
            }
            WM_LBUTTONUP => match hit() {
                Hot::DateToggle => {
                    with(|d| { d.opts.date_subfolders = !d.opts.date_subfolders; d.status.clear(); d.rebuild(); });
                    InvalidateRect(hw, ptr::null(), 0);
                }
                Hot::LargeToggle => {
                    with(|d| { d.opts.isolate_large = !d.opts.isolate_large; d.status.clear(); d.rebuild(); });
                    InvalidateRect(hw, ptr::null(), 0);
                }
                Hot::RadarToggle => {
                    with(|d| {
                        let on = watch::toggle(&d.dir);
                        d.radar_on = on;
                        d.status = if on {
                            t!("Авто-радар включён для этой папки", "Auto Radar enabled for this folder", id: "Auto Radar aktif untuk folder ini").to_string()
                        } else {
                            t!("Авто-радар выключен для этой папки", "Auto Radar disabled for this folder", id: "Auto Radar dimatikan untuk folder ini").to_string()
                        };
                    });
                    InvalidateRect(hw, ptr::null(), 0);
                }
                Hot::Apply => do_apply(hw),
                Hot::Undo => do_undo(hw),
                Hot::Cancel => { with(|d| d.done = true); }
                Hot::None => {}
            },
            WM_KEYDOWN => match wp as u16 {
                VK_ESCAPE => { with(|d| d.done = true); }
                VK_RETURN => do_apply(hw),
                _ => {}
            },
            WM_CLOSE => { with(|d| d.done = true); }
            _ => return DefWindowProcW(hw, msg, wp, lp),
        }
        0
    }
}

/// Opens the modal organizer dialog for `dir` and reloads the explorer window if anything moved.
pub(super) fn open(h: HWND, dir: &Path) {
    unsafe {
        if let Some(win) = with(|d| d.win) { SetForegroundWindow(win); return; }
        let entries = read_entries(dir).unwrap_or_default();
        let (inst, class) = (GetModuleHandleW(ptr::null()), w("RxFileOrganizer"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), ..std::mem::zeroed() });
        let owner = if desk() { ptr::null_mut() } else { GetAncestor(h, GA_ROOT) };
        let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
        let mut r = RECT { left: 0, top: 0, right: ui::sc(580), bottom: ui::sc(460) };
        AdjustWindowRectEx(&mut r, style, 0, ex);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let (x, y) = appchooser::centred(owner, ww, wh);
        let title = t!("Упорядочить папку", "Organize folder", id: "Rapihkan folder");
        let win = CreateWindowExW(ex, class.as_ptr(), w(title).as_ptr(), style, x, y, ww, wh, owner, ptr::null_mut(), inst, ptr::null());
        if win.is_null() { return; }
        let mut dlg = Dlg {
            win,
            dir: dir.to_path_buf(),
            entries,
            opts: RuleOptions::default(),
            plan: Vec::new(),
            first: 0,
            can_undo: false,
            radar_on: false,
            status: String::new(),
            changed: false,
            done: false,
            hot: Hot::None,
            tracking: false,
        };
        dlg.rebuild();
        DLG.set(Some(dlg));
        ui::dark_title(win);
        if !owner.is_null() { EnableWindow(owner, 0); }
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
        let mut msg: MSG = std::mem::zeroed();
        while with(|d| !d.done).unwrap_or(false) {
            if !winrust_common::msg::next(&mut msg) { PostQuitMessage(msg.wParam as i32); break; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !owner.is_null() { EnableWindow(owner, 1); }
        DestroyWindow(win);
        if !owner.is_null() { SetForegroundWindow(owner); }
        let changed = DLG.take().is_some_and(|d| d.changed);
        if changed { reload_kept(h); }
    }
}
