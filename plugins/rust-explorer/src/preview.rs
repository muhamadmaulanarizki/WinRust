//! A bigger picture next to the pointer while it rests on a picture or a video (#139), like QTTabBar.
//! shortcut: a video shows its thumbnail frame, it does not play; playing needs Media Foundation.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell, RefCell}, fs, os::windows::fs::MetadataExt, path::{Path, PathBuf}, ptr, sync::{Arc, Condvar, Mutex, OnceLock, atomic::{AtomicUsize, Ordering::Relaxed}, mpsc}, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

use crate::wm::WM_IMAGE;
const WM_QUICKLOOK: u32 = WM_APP + 21; // worker -> list: wp = ql seq, lp = Box<QuickData>
const SIZE: i32 = 400;
const QL_SIZE: i32 = 520;

#[derive(Clone)]
struct PreviewJob { asked: usize, list: usize, main: isize, era: u32, path: PathBuf }
static LATEST: AtomicUsize = AtomicUsize::new(0);
static QL_LATEST: AtomicUsize = AtomicUsize::new(0);
#[allow(dead_code)]
static PREVIEW_TX: OnceLock<mpsc::Sender<(usize, usize, PathBuf)>> = OnceLock::new();
static PREVIEW_SLOT: OnceLock<Arc<(Mutex<Option<PreviewJob>>, Condvar)>> = OnceLock::new();

struct QuickData {
    title: String,
    meta: String,
    body: String,
    bmp: isize,
}

fn should_decode(asked: usize, latest: &AtomicUsize) -> bool {
    asked == latest.load(Relaxed)
}

thread_local! {
    static POPUP: Cell<isize> = const { Cell::new(0) };
    static ROW: Cell<isize> = const { Cell::new(-1) }; // the row being previewed
    static ASKED: Cell<usize> = const { Cell::new(0) }; // counts requests: a late picture of an earlier one is dropped
    static JOB: RefCell<Option<PreviewJob>> = const { RefCell::new(None) }; // the last request
    static BMP: Cell<isize> = const { Cell::new(0) };
    static QL_POPUP: Cell<isize> = const { Cell::new(0) };
    static QL_ASKED: Cell<usize> = const { Cell::new(0) };
    static QL_DATA: std::cell::RefCell<Option<QuickData>> = const { std::cell::RefCell::new(None) };
}

fn is_text_file(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        [
            "txt", "md", "rs", "toml", "json", "yaml", "yml", "xml", "html", "htm", "css", "js", "ts", "tsx", "jsx",
            "py", "c", "cpp", "h", "hpp", "java", "go", "php", "rb", "ini", "cfg", "conf", "log", "ps1", "bat", "cmd",
            "sh", "rhai", "sql", "csv", "gitignore", "env",
        ]
        .contains(&e.to_ascii_lowercase().as_str())
    })
}

fn read_text_preview(p: &Path) -> Option<String> {
    use std::io::Read;
    let mut f = fs::File::open(p).ok()?;
    let mut buf = [0u8; 16 * 1024];
    let n = f.read(&mut buf).ok()?;
    let slice = &buf[..n];
    if slice.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(slice);
    let mut lines = Vec::new();
    for line in text.lines().take(32) {
        let clipped: String = if line.chars().count() > 110 {
            format!("{}…", line.chars().take(109).collect::<String>())
        } else {
            line.to_string()
        };
        lines.push(clipped);
    }
    if n == buf.len() {
        lines.push("…".into());
    }
    Some(lines.join("\r\n"))
}

fn fmt_bytes(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else if b < 1024 * 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", b as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

unsafe fn ql_visible() -> bool {
    let p = QL_POPUP.get() as HWND;
    !p.is_null() && IsWindowVisible(p) != 0
}

unsafe fn ql_hide() {
    let next = QL_ASKED.get().wrapping_add(1);
    QL_ASKED.set(next);
    QL_LATEST.store(next, Relaxed);
    if QL_POPUP.get() != 0 {
        ShowWindow(QL_POPUP.get() as HWND, SW_HIDE);
    }
    if let Some(old) = QL_DATA.take()
        && old.bmp != 0
    {
        DeleteObject(old.bmp as _);
    }
}

unsafe fn quick_look_toggle(list: HWND) {
    if ql_visible() {
        ql_hide();
        return;
    }
    hide();
    let idx = SendMessageW(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
    if idx < 0 {
        return;
    }
    let path = super::ST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|st| st.rows.get(idx as usize).filter(|r| !r.hdr).map(|r| st.dir.join(&r.name)))
    });
    let Some(path) = path else { return };
    let next = QL_ASKED.get().wrapping_add(1);
    QL_ASKED.set(next);
    QL_LATEST.store(next, Relaxed);
    let to = list as usize;
    std::thread::spawn(move || {
        if !should_decode(next, &QL_LATEST) {
            return;
        }
        let title = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        let meta = match fs::metadata(&path) {
            Ok(m) if m.is_dir() => {
                let count = fs::read_dir(&path).map(|d| d.count()).unwrap_or(0);
                format!("Folder · {count} items")
            }
            Ok(m) => {
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("file").to_uppercase();
                format!("{ext} · {}", fmt_bytes(m.len()))
            }
            Err(_) => String::new(),
        };
        let bmp = if is_media(&path) && path.is_file() {
            super::sh::image(&path, QL_SIZE).unwrap_or(0)
        } else {
            0
        };
        let body = if bmp != 0 {
            String::new()
        } else if path.is_dir() {
            fs::read_dir(&path)
                .ok()
                .map(|rd| {
                    rd.flatten()
                        .take(20)
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("\r\n")
                })
                .unwrap_or_default()
        } else if is_text_file(&path) && path.is_file() {
            read_text_preview(&path).unwrap_or_else(|| "Unable to preview text.".into())
        } else {
            format!("{}", path.display())
        };
        let data = Box::new(QuickData { title, meta, body, bmp });
        if !should_decode(next, &QL_LATEST) || unsafe { PostMessageW(to as HWND, WM_QUICKLOOK, next, Box::into_raw(data) as isize) } == 0 {
            if bmp != 0 {
                unsafe { DeleteObject(bmp as _) };
            }
        }
    });
}

unsafe fn ql_show(list: HWND, data: QuickData) {
    let inst = GetModuleHandleW(ptr::null());
    if QL_POPUP.get() == 0 {
        let class = super::w("RxQuickLook");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(ql_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let p = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            ptr::null(),
            WS_POPUP | WS_BORDER,
            0,
            0,
            1,
            1,
            GetAncestor(list, GA_ROOT),
            ptr::null_mut(),
            inst,
            ptr::null(),
        );
        QL_POPUP.set(p as isize);
    }
    if let Some(old) = QL_DATA.replace(Some(data))
        && old.bmp != 0
    {
        DeleteObject(old.bmp as _);
    }
    let (pw, ph) = QL_DATA.with_borrow(|d| {
        if let Some(q) = d.as_ref()
            && q.bmp != 0
        {
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(q.bmp as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
            ((bm.bmWidth + 24).max(340), (bm.bmHeight + 56).max(240))
        } else {
            (580, 440)
        }
    });
    let mut wr: RECT = std::mem::zeroed();
    GetWindowRect(GetAncestor(list, GA_ROOT), &mut wr);
    let x = wr.left + ((wr.right - wr.left) - pw) / 2;
    let y = wr.top + ((wr.bottom - wr.top) - ph) / 2;
    let popup = QL_POPUP.get() as HWND;
    SetWindowPos(popup, HWND_TOP, x.max(0), y.max(0), pw, ph, SWP_NOACTIVATE);
    ShowWindow(popup, SW_SHOWNOACTIVATE);
    InvalidateRect(popup, ptr::null(), 1);
}

unsafe extern "system" fn ql_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_LBUTTONDOWN || m == WM_RBUTTONDOWN {
        ql_hide();
        return 0;
    }
    if m != WM_PAINT {
        return DefWindowProcW(h, m, wp, lp);
    }
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let pal = super::ui::pal();
    let bg = CreateSolidBrush(pal.bg);
    FillRect(dc, &r, bg);
    DeleteObject(bg as _);
    SetBkMode(dc, TRANSPARENT as i32);

    QL_DATA.with_borrow(|d| {
        let Some(q) = d.as_ref() else { return };
        let hdr_f = CreateFontW(18, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, super::w("Segoe UI").as_ptr());
        let sub_f = CreateFontW(14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, super::w("Segoe UI").as_ptr());
        let mono_f = CreateFontW(15, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 1, super::w("Consolas").as_ptr());

        let old_f = SelectObject(dc, hdr_f as _);
        SetTextColor(dc, pal.text);
        let mut tr = RECT { left: 14, top: 10, right: r.right - 14, bottom: 34 };
        let tw = super::w(&q.title);
        DrawTextW(dc, tw.as_ptr(), (tw.len() - 1) as i32, &mut tr, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

        SelectObject(dc, sub_f as _);
        SetTextColor(dc, pal.dim);
        let mut mr = RECT { left: 14, top: 34, right: r.right - 14, bottom: 52 };
        let mw = super::w(&q.meta);
        DrawTextW(dc, mw.as_ptr(), (mw.len() - 1) as i32, &mut mr, DT_LEFT | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

        let line = CreateSolidBrush(pal.line);
        FillRect(dc, &RECT { left: 12, top: 54, right: r.right - 12, bottom: 55 }, line);
        DeleteObject(line as _);

        if q.bmp != 0 {
            let mut bm: BITMAP = std::mem::zeroed();
            GetObjectW(q.bmp as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
            let mem = CreateCompatibleDC(dc);
            let ob = SelectObject(mem, q.bmp as _);
            let bx = ((r.right - bm.bmWidth) / 2).max(12);
            let by = 60 + (((r.bottom - 68) - bm.bmHeight) / 2).max(0);
            BitBlt(dc, bx, by, bm.bmWidth, bm.bmHeight, mem, 0, 0, SRCCOPY);
            SelectObject(mem, ob);
            DeleteDC(mem);
        } else {
            SelectObject(dc, mono_f as _);
            SetTextColor(dc, pal.text);
            let mut br = RECT { left: 14, top: 62, right: r.right - 14, bottom: r.bottom - 12 };
            let bw = super::w(&q.body);
            DrawTextW(dc, bw.as_ptr(), (bw.len() - 1) as i32, &mut br, DT_LEFT | DT_TOP | DT_NOPREFIX);
        }

        SelectObject(dc, old_f);
        DeleteObject(hdr_f as _);
        DeleteObject(sub_f as _);
        DeleteObject(mono_f as _);
    });
    EndPaint(h, &ps);
    0
}

thread_local! {
    static OFF_CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

/// The marker's presence turns the preview off.
pub fn off_marker() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\no-hover-preview")
}

pub fn reset_off_cache() { OFF_CACHE.set(None); }

pub(crate) fn is_off() -> bool {
    if let Some((at, off)) = OFF_CACHE.get() && at.elapsed() < Duration::from_secs(2) {
        return off;
    }
    let off = off_marker().exists();
    OFF_CACHE.set(Some((Instant::now(), off)));
    off
}

fn is_media(p: &Path) -> bool {
    super::is_pic(p) || p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["mp4", "mkv", "avi", "mov", "wmv", "webm", "m4v", "mpg", "mpeg", "ts"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Whether the file is on this disk, or only in the cloud: reading it would download it (#134), but the cloud has a small picture of it.
/// None: it is neither, as a file in an archive.
fn here(p: &Path) -> Option<bool> {
    const CLOUD: u32 = 0x0040_0000; // RECALL_ON_DATA_ACCESS
    const AWAY: u32 = 0x1000 | 0x0004_0000; // OFFLINE, RECALL_ON_OPEN
    let has = fs::metadata(p).ok().filter(|m| m.is_file())?.file_attributes();
    if has & CLOUD != 0 { Some(false) } else { (has & AWAY == 0).then_some(true) }
}

/// Top left of a w x h popup at the pointer: below right of it, on the other side where the work area ends.
fn place((x, y): (i32, i32), (w, h): (i32, i32), a: RECT) -> (i32, i32) {
    const GAP: i32 = 20;
    let px = if x + GAP + w <= a.right { x + GAP } else { x - GAP - w };
    let py = if y + GAP + h <= a.bottom { y + GAP } else { y - GAP - h };
    (px.max(a.left), py.max(a.top))
}

pub unsafe fn attach(list: HWND) {
    SetWindowSubclass(list, Some(list_proc), 1, 0);
}

unsafe fn hide() {
    ROW.set(-1);
    let next = ASKED.get().wrapping_add(1);
    ASKED.set(next);
    LATEST.store(next, Relaxed);
    if POPUP.get() != 0 {
        ShowWindow(POPUP.get() as HWND, SW_HIDE);
    }
}

unsafe fn row_at(list: HWND) -> isize {
    let mut ht: LVHITTESTINFO = std::mem::zeroed();
    GetCursorPos(&mut ht.pt);
    ScreenToClient(list, &mut ht.pt);
    SendMessageW(list, LVM_HITTEST, 0, &mut ht as *mut _ as isize)
}

unsafe fn follow() {
    let popup = POPUP.get() as HWND;
    if popup.is_null() || IsWindowVisible(popup) == 0 {
        return;
    }
    let mut c = POINT { x: 0, y: 0 };
    GetCursorPos(&mut c);
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(popup, &mut r);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST), &mut mi);
    let (x, y) = place((c.x, c.y), (r.right - r.left, r.bottom - r.top), mi.rcWork);
    SetWindowPos(popup, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
}

unsafe fn ask(list: HWND) {
    let row = row_at(list);
    if row < 0 || row == ROW.get() || is_off() || GetForegroundWindow() != GetAncestor(list, GA_ROOT) {
        return;
    }
    let path = super::ST.with(|c| c.try_borrow().ok().and_then(|st| st.rows.get(row as usize).filter(|r| !r.hdr && !r.dir).map(|r| crate::exact::row_path(&st.dir, &r.name))));
    hide();
    let Some(path) = path.filter(|p| is_media(p)) else { return };
    ROW.set(row);
    let job = PreviewJob { asked: ASKED.get(), list: list as usize, main: GetAncestor(list, GA_ROOT) as isize, era: crate::wm::LISTING.current(), path };
    JOB.set(Some(job.clone()));
    push(job);
}

/// The shell has the picture of `path` now: asked for once more when it is the one being previewed.
pub(crate) fn made_later(path: &Path) {
    let job = JOB.with_borrow(|j| j.as_ref().filter(|j| j.asked == ASKED.get() && crate::pins::same_path(&j.path, path)).cloned());
    if let Some(job) = job { push(job); }
}

fn push(job: PreviewJob) {
    let shared = PREVIEW_SLOT.get_or_init(|| {
        let shared = Arc::new((Mutex::new(None::<PreviewJob>), Condvar::new()));
        let worker = Arc::clone(&shared);
        std::thread::spawn(move || unsafe {
            let (lock, cvar) = &*worker;
            loop {
                let job = {
                    let Ok(mut slot) = lock.lock() else { return };
                    while slot.is_none() {
                        slot = match cvar.wait(slot) { Ok(g) => g, Err(_) => return };
                    }
                    slot.take()
                };
                let Some(job) = job else { continue };
                if !should_decode(job.asked, &LATEST) {
                    continue;
                }
                let Some(here) = here(&job.path) else { continue };
                if let Some(bmp) = super::sh::image_so_far(&job.path, SIZE, here, job.main, job.era) && (!should_decode(job.asked, &LATEST) || PostMessageW(job.list as HWND, WM_IMAGE, job.asked, bmp) == 0) {
                    DeleteObject(bmp as _);
                }
            }
        });
        shared
    });
    if let Ok(mut slot) = shared.0.lock() {
        *slot = Some(job);
        shared.1.notify_one();
    }
}

unsafe fn show(list: HWND, bmp: isize) {
    let mut bm: BITMAP = std::mem::zeroed();
    GetObjectW(bmp as _, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
    let inst = GetModuleHandleW(ptr::null());
    if POPUP.get() == 0 {
        let class = super::w("RxPreview");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(popup_proc);
        wc.hInstance = inst;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let p = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, class.as_ptr(), ptr::null(), WS_POPUP | WS_BORDER, 0, 0, 1, 1, GetAncestor(list, GA_ROOT), ptr::null_mut(), inst, ptr::null());
        POPUP.set(p as isize);
    }
    let old = BMP.replace(bmp);
    if old != 0 {
        DeleteObject(old as _);
    }
    let popup = POPUP.get() as HWND;
    SetWindowPos(popup, HWND_TOPMOST, 0, 0, bm.bmWidth + 2, bm.bmHeight + 2, SWP_NOMOVE | SWP_NOACTIVATE);
    ShowWindow(popup, SW_SHOWNOACTIVATE);
    InvalidateRect(popup, ptr::null(), 0);
    follow();
}

unsafe extern "system" fn popup_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m != WM_PAINT {
        return DefWindowProcW(h, m, wp, lp);
    }
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let mem = CreateCompatibleDC(dc);
    let old = SelectObject(mem, BMP.get() as _);
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    BitBlt(dc, 0, 0, r.right, r.bottom, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    DeleteDC(mem);
    EndPaint(h, &ps);
    0
}

unsafe extern "system" fn list_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match m {
        WM_MOUSEMOVE => {
            if ROW.get() >= 0 && row_at(h) != ROW.get() {
                hide();
            }
            follow();
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_HOVER | TME_LEAVE, hwndTrack: h, dwHoverTime: 400 };
            TrackMouseEvent(&mut t);
        }
        // ours alone (TME_HOVER above): the list view selects the row under the pointer on WM_MOUSEHOVER once it has been
        // clicked, so passing it on made every row the pointer rested on the selection (#230)
        WM_MOUSEHOVER => {
            ask(h);
            return 0;
        }
        WM_IMAGE => {
            if wp == ASKED.get() && ROW.get() >= 0 {
                show(h, lp);
            } else {
                DeleteObject(lp as _);
            }
            return 0;
        }
        WM_QUICKLOOK => {
            let data = *Box::from_raw(lp as *mut QuickData);
            if wp == QL_ASKED.get() {
                ql_show(h, data);
            } else if data.bmp != 0 {
                DeleteObject(data.bmp as _);
            }
            return 0;
        }
        WM_KEYDOWN if wp == VK_SPACE as usize && SendMessageW(h, LVM_GETEDITCONTROL, 0, 0) == 0 => {
            quick_look_toggle(h);
            return 0;
        }
        WM_KEYDOWN if wp == VK_ESCAPE as usize && ql_visible() => {
            ql_hide();
            return 0;
        }
        // anything that moves or replaces the rows under the pointer
        WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_KEYDOWN | WM_KILLFOCUS | LVM_SETITEMCOUNT => {
            hide();
            if matches!(m, WM_KILLFOCUS | LVM_SETITEMCOUNT) {
                ql_hide();
            }
        }
        _ => {}
    }
    DefSubclassProc(h, m, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn popup_stays_in_the_work_area() {
        let a = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        assert_eq!(place((100, 100), (400, 300), a), (120, 120));
        assert_eq!(place((900, 700), (400, 300), a), (480, 380)); // flips to the other side of the pointer
        assert_eq!(place((10, 10), (2000, 2000), a), (0, 0));
    }

    #[test]
    fn pictures_and_videos_only() {
        assert!(is_media(Path::new("a.MP4")) && is_media(Path::new("b.jpg")));
        assert!(!is_media(Path::new("c.txt")) && !is_media(Path::new("mp4")));
    }

    #[test]
    fn stale_preview_requests_are_skipped() {
        let latest = AtomicUsize::new(5);
        assert!(should_decode(5, &latest));
        assert!(!should_decode(4, &latest));
        latest.store(6, Relaxed);
        assert!(!should_decode(5, &latest));
        latest.store(6, Relaxed);
        assert!(should_decode(6, &latest));
    }

    #[test]
    fn text_preview_detects_text_and_rejects_binary() {
        let dir = std::env::temp_dir().join(format!("winrust-ql-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let txt = dir.join("sample.rs");
        fs::write(&txt, "fn main() {\n    println!(\"hi\");\n}\n").unwrap();
        assert!(is_text_file(&txt));
        let out = read_text_preview(&txt).unwrap();
        assert!(out.contains("fn main()"));
        let bin = dir.join("raw.txt");
        fs::write(&bin, b"abc\x00def").unwrap();
        assert_eq!(read_text_preview(&bin), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
