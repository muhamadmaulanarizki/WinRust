//! Native WinRust modal dialog for Cloud Hub (rclone 1-click install, connect, browse, download).

use super::layout::{Hot, Lay, ROW, lay};
use super::rclone::{self, PROVIDERS, RemoteEntry};
use crate::*;
use std::cell::Cell;
use std::sync::mpsc::{self, Receiver};
use windows_sys::Win32::{
    Graphics::Gdi::*,
    UI::Input::KeyboardAndMouse::{EnableWindow, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE},
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLOUD_DONE: u32 = WM_APP + 71;

enum TaskResult {
    Installed(Result<PathBuf, String>),
    Connected(Result<(), String>),
    Remotes(Result<Vec<String>, String>),
    Files(String, String, Result<Vec<RemoteEntry>, String>),
    Downloaded(Result<String, String>),
    Deleted(String, Result<(), String>),
}

struct Dlg {
    win: HWND,
    rclone: Option<PathBuf>,
    remotes: Vec<String>,
    active: Option<usize>,
    initial_remote: Option<String>,
    subpath: String,
    entries: Vec<RemoteEntry>,
    selected: Option<usize>,
    first: usize,
    busy: bool,
    status: String,
    rx: Option<Receiver<TaskResult>>,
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

fn downloads_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|u| PathBuf::from(u).join("Downloads"))
        .unwrap_or_else(std::env::temp_dir)
}

fn spawn_task(win: HWND, status: impl Into<String>, f: impl FnOnce() -> TaskResult + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    with(|d| {
        d.busy = true;
        d.status = status.into();
        d.rx = Some(rx);
    });
    let h = win as isize;
    std::thread::spawn(move || {
        let _ = tx.send(f());
        unsafe { PostMessageW(h as HWND, WM_CLOUD_DONE, 0, 0); }
    });
    unsafe { InvalidateRect(win, ptr::null(), 0); }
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
        ui::text(dc, t!("Cloud Hub (Google Drive / OneDrive / Dropbox)", "Cloud Hub (Google Drive / OneDrive / Dropbox)", id: "Cloud Hub (Google Drive / OneDrive / Dropbox)"), RECT { left: l.install.left, top: ui::sc(12), right: rc.right - ui::sc(18), bottom: ui::sc(36) }, p.text, DT_LEFT);

        SelectObject(dc, small as _);
        if d.rclone.is_none() {
            let bg = if d.hot == Hot::Install && !d.busy { mix(p.accent, p.text, 0.12) } else { p.accent };
            ui::fill(dc, l.install, bg, ui::sc(8));
            ui::text(dc, t!("Установить rclone (1 клик)", "Install rclone (1-click)", id: "Pasang Cloud Engine (rclone) 1-klik"), l.install, on_accent(), DT_CENTER);
        } else {
            for (i, prov) in PROVIDERS.iter().enumerate() {
                let r = l.providers[i];
                let bg = mix(p.bg, p.text, if d.hot == Hot::Provider(i) { 0.14 } else { 0.06 });
                ui::fill(dc, r, bg, ui::sc(8));
                ui::text(dc, &format!("+ {}", prov.label), r, p.text, DT_CENTER);
            }
            for (i, name) in d.remotes.iter().enumerate() {
                let r = l.remote_rect(i, d.remotes.len().min(6));
                if i >= 6 { break; }
                let on = d.active == Some(i);
                let bg = if on { mix(p.bg, p.accent, 0.25) } else { mix(p.bg, p.text, if d.hot == Hot::Remote(i) { 0.12 } else { 0.04 }) };
                ui::fill(dc, r, bg, ui::sc(6));
                ui::text(dc, name, r, if on { p.text } else { p.dim }, DT_CENTER);
            }
            let can_up = !d.subpath.is_empty();
            ui::fill(dc, l.up_btn, mix(p.bg, p.text, if can_up && d.hot == Hot::Up { 0.13 } else { 0.05 }), ui::sc(6));
            ui::text(dc, t!("↑ Наверх", "↑ Up", id: "↑ Atas"), l.up_btn, if can_up { p.text } else { p.dim }, DT_CENTER);
            let crumb = d.active.and_then(|i| d.remotes.get(i)).map(|r| rclone::remote_spec(r, &d.subpath)).unwrap_or_default();
            ui::text(dc, &crumb, RECT { left: l.up_btn.right + ui::sc(10), top: l.up_btn.top, right: rc.right - ui::sc(18), bottom: l.up_btn.bottom }, p.dim, DT_LEFT);
        }

        ui::fill(dc, l.list, mix(p.bg, p.text, 0.03), ui::sc(8));
        if d.rclone.is_none() {
            ui::text(dc, t!("rclone не найден. Нажмите кнопку выше для установки.", "rclone not found. Click the button above to install.", id: "rclone belum terpasang. Klik tombol di atas untuk pasang otomatis."), l.list, p.dim, DT_CENTER);
        } else if d.remotes.is_empty() {
            ui::text(dc, t!("Нет подключённых облаков. Нажмите + Google Drive / OneDrive / Dropbox.", "No cloud accounts connected yet. Click + Google Drive / OneDrive / Dropbox.", id: "Belum ada cloud terhubung. Klik + Google Drive / OneDrive / Dropbox."), l.list, p.dim, DT_CENTER);
        } else if d.entries.is_empty() {
            ui::text(dc, if d.busy { t!("Загрузка…", "Loading…", id: "Memuat…") } else { t!("Папка пуста", "Folder is empty", id: "Folder kosong") }, l.list, p.dim, DT_CENTER);
        } else {
            let (row, pad) = (ui::sc(ROW), ui::sc(10));
            let lines = l.lines();
            let first = d.first.min(d.entries.len().saturating_sub(lines));
            let shown = (d.entries.len() - first).min(lines);
            for (i, it) in d.entries[first..first + shown].iter().enumerate() {
                let idx = first + i;
                let top = l.list.top + i as i32 * row;
                let r = RECT { left: l.list.left + ui::sc(4), top, right: l.list.right - ui::sc(4), bottom: top + row };
                if d.selected == Some(idx) { ui::fill(dc, r, mix(p.bg, p.accent, 0.22), ui::sc(5)); }
                let prefix = if it.is_dir { "📁 " } else { "   " };
                ui::text(dc, &format!("{prefix}{}", it.name), RECT { left: l.list.left + pad, top, right: l.list.right - pad, bottom: top + row }, if it.is_dir { p.text } else { p.dim }, DT_LEFT);
            }
        }

        let status_rc = RECT { left: l.list.left, top: l.list.bottom + ui::sc(4), right: l.list.right, bottom: l.close.top - ui::sc(4) };
        ui::text(dc, &d.status, status_rc, p.dim, DT_LEFT);

        SelectObject(dc, font as _);
        let can_dl = d.rclone.is_some() && d.active.is_some() && d.selected.is_some() && !d.busy;
        let dl_bg = if !can_dl { mix(p.bg, p.text, 0.04) } else if d.hot == Hot::Download { mix(p.accent, p.text, 0.12) } else { p.accent };
        ui::fill(dc, l.download, dl_bg, ui::sc(8));
        ui::text(dc, t!("Скачать в Downloads", "Download to Downloads", id: "Unduh ke Downloads"), l.download, if can_dl { on_accent() } else { p.dim }, DT_CENTER);

        let can_del = d.rclone.is_some() && d.active.is_some();
        ui::fill(dc, l.disconnect, mix(p.bg, p.text, if can_del && d.hot == Hot::Disconnect { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Удалить аккаунт", "Remove account", id: "Hapus akun"), l.disconnect, if can_del { p.text } else { p.dim }, DT_CENTER);

        ui::fill(dc, l.refresh, mix(p.bg, p.text, if d.hot == Hot::Refresh && !d.busy { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Обновить", "Refresh", id: "Refresh"), l.refresh, if d.rclone.is_some() { p.text } else { p.dim }, DT_CENTER);

        ui::fill(dc, l.close, mix(p.bg, p.text, if d.hot == Hot::Close { 0.14 } else { 0.07 }), ui::sc(8));
        ui::text(dc, t!("Закрыть", "Close", id: "Tutup"), l.close, p.text, DT_CENTER);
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

fn load_remotes(hw: HWND) {
    let Some(rc) = with(|d| d.rclone.clone()).flatten() else { return };
    spawn_task(hw, t!("Загрузка аккаунтов…", "Loading remotes…", id: "Memuat akun cloud…"), move || TaskResult::Remotes(rclone::list_remotes(&rc)));
}

fn load_files(hw: HWND, remote: String, subpath: String) {
    let Some(rc) = with(|d| d.rclone.clone()).flatten() else { return };
    spawn_task(hw, t!("Загрузка файлов…", "Loading files…", id: "Memuat file…"), move || {
        let res = rclone::list_files(&rc, &remote, &subpath);
        TaskResult::Files(remote, subpath, res)
    });
}

unsafe fn handle_done(hw: HWND) {
    let res = with(|d| { d.busy = false; d.rx.take().and_then(|rx| rx.try_recv().ok()) }).flatten();
    let Some(res) = res else { return };
    match res {
        TaskResult::Installed(Ok(path)) => {
            with(|d| { d.rclone = Some(path); d.status = t!("rclone установлен", "rclone installed", id: "rclone berhasil dipasang").into(); });
            load_remotes(hw);
        }
        TaskResult::Installed(Err(e)) => { with(|d| d.status = format!("Install error: {e}")); }
        TaskResult::Connected(Ok(())) => load_remotes(hw),
        TaskResult::Connected(Err(e)) => { with(|d| d.status = format!("Connect error: {e}")); }
        TaskResult::Remotes(Ok(list)) => {
            super::set_cached_remotes(list.clone());
            let preferred = with(|d| d.initial_remote.take()).flatten();
            let chosen_idx = preferred
                .as_deref()
                .and_then(|name| list.iter().position(|r| r.eq_ignore_ascii_case(name)))
                .or_else(|| (!list.is_empty()).then_some(0));
            let chosen_name = chosen_idx.and_then(|i| list.get(i).cloned());
            with(|d| {
                d.remotes = list;
                d.active = chosen_idx;
                d.subpath.clear();
                d.entries.clear();
                d.selected = None;
                d.status = if d.remotes.is_empty() { t!("Нет подключённых аккаунтов", "No remotes connected", id: "Belum ada akun terhubung").into() } else { String::new() };
            });
            ui::nav_refresh();
            if let Some(r) = chosen_name { load_files(hw, r, String::new()); }
        }
        TaskResult::Remotes(Err(e)) => { with(|d| d.status = format!("rclone error: {e}")); }
        TaskResult::Files(remote, subpath, Ok(entries)) => {
            with(|d| { d.subpath = subpath; d.selected = None; d.first = 0; d.status = tf!("{}: {} элементов", "{}: {} items", id: "{}: {} item", remote, entries.len()); d.entries = entries; });
        }
        TaskResult::Files(_, _, Err(e)) => { with(|d| d.status = format!("List error: {e}")); }
        TaskResult::Downloaded(Ok(name)) => { with(|d| d.status = tf!("Скачано: {} → Downloads", "Downloaded: {} → Downloads", id: "Terunduh: {} → Downloads", name)); }
        TaskResult::Downloaded(Err(e)) => { with(|d| d.status = format!("Download error: {e}")); }
        TaskResult::Deleted(name, Ok(())) => {
            super::invalidate_remote(&name);
            with(|d| d.status = tf!("Аккаунт удалён: {}", "Removed account: {}", id: "Akun dihapus: {}", name));
            load_remotes(hw);
        }
        TaskResult::Deleted(_, Err(e)) => { with(|d| d.status = format!("Delete error: {e}")); }
    }
    unsafe { InvalidateRect(hw, ptr::null(), 0); }
}

unsafe extern "system" fn proc(hw: HWND, msg: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        let hit = || {
            let l = lay_of(hw);
            let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
            with(|d| {
                let shown = d.entries.len().saturating_sub(d.first).min(l.lines());
                l.hit(x, y, d.rclone.is_some(), d.remotes.len().min(6), shown, !d.subpath.is_empty(), d.selected.is_some())
            }).unwrap_or(Hot::None)
        };
        match msg {
            WM_PAINT => on_paint(hw),
            WM_ERASEBKGND => return 1,
            WM_CLOUD_DONE => handle_done(hw),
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
                    with(|d| { let max = d.entries.len().saturating_sub(lines) as isize; d.first = (d.first as isize - steps as isize * 3).clamp(0, max) as usize; });
                    InvalidateRect(hw, ptr::null(), 0);
                }
            }
            WM_LBUTTONUP => {
                let target = hit();
                if with(|d| d.busy).unwrap_or(false) && !matches!(target, Hot::Disconnect | Hot::Close) { return 0; }
                match target {
                    Hot::Install => spawn_task(hw, t!("Скачивание rclone…", "Downloading rclone…", id: "Mengunduh rclone…"), || TaskResult::Installed(rclone::install_rclone())),
                    Hot::Provider(i) => {
                        if let Some((rc, prov)) = with(|d| d.rclone.clone().map(|r| (r, PROVIDERS[i]))).flatten() {
                            spawn_task(hw, t!("Завершите вход в браузере…", "Finish sign-in in browser…", id: "Selesaikan login di browser…"), move || TaskResult::Connected(rclone::connect_provider(&rc, prov)));
                        }
                    }
                    Hot::Remote(i) => {
                        if let Some(name) = with(|d| { d.active = Some(i); d.remotes.get(i).cloned() }).flatten() {
                            load_files(hw, name, String::new());
                        }
                    }
                    Hot::Up => {
                        if let Some((remote, parent)) = with(|d| {
                            let r = d.active.and_then(|i| d.remotes.get(i).cloned())?;
                            let p = d.subpath.rsplit_once('/').map(|(a, _)| a.to_string()).unwrap_or_default();
                            Some((r, p))
                        }).flatten() {
                            load_files(hw, remote, parent);
                        }
                    }
                    Hot::Row(rel) => {
                        let nav = with(|d| {
                            let idx = d.first + rel;
                            let entry = d.entries.get(idx)?;
                            if entry.is_dir && d.selected == Some(idx) {
                                let r = d.active.and_then(|i| d.remotes.get(i).cloned())?;
                                let sub = if d.subpath.is_empty() { entry.name.clone() } else { format!("{}/{}", d.subpath, entry.name) };
                                return Some((r, sub));
                            }
                            d.selected = Some(idx);
                            None
                        }).flatten();
                        if let Some((r, sub)) = nav { load_files(hw, r, sub); } else { InvalidateRect(hw, ptr::null(), 0); }
                    }
                    Hot::Download => {
                        if let Some((rc, remote, sub, entry)) = with(|d| {
                            let rc = d.rclone.clone()?;
                            let r = d.active.and_then(|i| d.remotes.get(i).cloned())?;
                            let e = d.selected.and_then(|i| d.entries.get(i).cloned())?;
                            Some((rc, r, d.subpath.clone(), e))
                        }).flatten() {
                            let name = entry.name.clone();
                            spawn_task(hw, t!("Скачивание…", "Downloading…", id: "Mengunduh…"), move || TaskResult::Downloaded(rclone::download_entry(&rc, &remote, &sub, &entry, &downloads_dir()).map(|_| name)));
                        }
                    }
                    Hot::Disconnect => {
                        if let Some((rc, name)) = with(|d| {
                            let rc = d.rclone.clone()?;
                            let name = d.active.and_then(|i| d.remotes.get(i).cloned())?;
                            Some((rc, name))
                        }).flatten() {
                            let label = name.clone();
                            spawn_task(hw, tf!("Удаление {}…", "Removing {}…", id: "Menghapus {}…", label), move || {
                                let res = rclone::delete_remote(&rc, &name);
                                TaskResult::Deleted(name, res)
                            });
                        }
                    }
                    Hot::Refresh => {
                        if let Some((r, sub)) = with(|d| d.active.and_then(|i| d.remotes.get(i).cloned()).map(|r| (r, d.subpath.clone()))).flatten() {
                            load_files(hw, r, sub);
                        } else {
                            load_remotes(hw);
                        }
                    }
                    Hot::Close => { with(|d| d.done = true); }
                    Hot::None => {}
                }
            }
            WM_KEYDOWN if wp as u16 == VK_ESCAPE => { with(|d| d.done = true); }
            WM_CLOSE => { with(|d| d.done = true); }
            _ => return DefWindowProcW(hw, msg, wp, lp),
        }
        0
    }
}

/// Opens the native WinRust Cloud Hub dialog.
pub(super) fn open(h: HWND, initial_remote: Option<String>) {
    unsafe {
        if let Some(win) = with(|d| d.win) { SetForegroundWindow(win); return; }
        let (inst, class) = (GetModuleHandleW(ptr::null()), w("RxCloudHub"));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: class.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), ..std::mem::zeroed() });
        let owner = if desk() { ptr::null_mut() } else { GetAncestor(h, GA_ROOT) };
        let (style, ex) = (WS_POPUP | WS_CAPTION | WS_SYSMENU, WS_EX_DLGMODALFRAME);
        let mut r = RECT { left: 0, top: 0, right: ui::sc(680), bottom: ui::sc(480) };
        AdjustWindowRectEx(&mut r, style, 0, ex);
        let (x, y) = appchooser::centred(owner, r.right - r.left, r.bottom - r.top);
        let win = CreateWindowExW(ex, class.as_ptr(), w("Cloud Hub").as_ptr(), style, x, y, r.right - r.left, r.bottom - r.top, owner, ptr::null_mut(), inst, ptr::null());
        if win.is_null() { return; }
        let found = rclone::find_rclone();
        DLG.set(Some(Dlg { win, rclone: found.clone(), remotes: Vec::new(), active: None, initial_remote, subpath: String::new(), entries: Vec::new(), selected: None, first: 0, busy: false, status: String::new(), rx: None, done: false, hot: Hot::None, tracking: false }));
        ui::dark_title(win);
        if !owner.is_null() { EnableWindow(owner, 0); }
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
        if found.is_some() { load_remotes(win); }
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
