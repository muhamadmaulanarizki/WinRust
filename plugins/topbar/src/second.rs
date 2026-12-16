//! topbar: a bar on every other monitor (#124), like Windows 11's: Start, the same pins and windows, the clock, and the
//! tray icons chosen for that monitor (#305). The system group stays on the primary one.
//! Uses each monitor's own DPI scale and supports tooltips, app jump-list right-click menus, and bar context menu.
use super::*;
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

thread_local! {
    static BARS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) }; // window and its monitor (l, t, r, b)
    static HOT: Cell<(HWND, i32)> = const { Cell::new((null_mut(), NONE)) };
}

fn off_marker() -> PathBuf {
    appdata_file("topbar-primary-only.txt")
}

pub(crate) fn enabled() -> bool {
    !off_marker().exists()
}

pub(crate) fn set_enabled(on: bool) {
    let _ = if on { std::fs::remove_file(off_marker()) } else { std::fs::write(off_marker(), "1") };
    if !on {
        for &t in unsafe { tray() }.iter().skip(1) {
            unsafe { ShowWindow(t, SW_SHOWNA) }; // our bars go: explorer's own come back on those monitors
        }
    }
}

fn bars() -> Vec<(HWND, [i32; 4])> {
    BARS.with_borrow(|b| b.clone())
}

fn rect([left, top, right, bottom]: [i32; 4]) -> RECT {
    RECT { left, top, right, bottom }
}

/// Every monitor but the primary one.
pub unsafe fn others() -> Vec<[i32; 4]> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m, &mut mi) != 0 && mi.dwFlags & 1 == 0 {
            // MONITORINFOF_PRIMARY
            let r = mi.rcMonitor;
            (*(lp as *mut Vec<[i32; 4]>)).push([r.left, r.top, r.right, r.bottom]);
        }
        1
    }
    let mut v: Vec<[i32; 4]> = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut v as *mut _ as LPARAM);
    v
}

unsafe fn mon_scale(hwnd: HWND) -> f32 {
    let dpi = if hwnd.is_null() { 0 } else { GetDpiForWindow(hwnd) };
    if dpi > 0 { dpi as f32 / 96.0 } else { SCALE.get() }
}

fn sv(s: f32, v: i32) -> i32 {
    (v as f32 * s).round() as i32
}

fn height_for(s: f32) -> i32 {
    if vert() {
        sv(s, BAR_H)
    } else {
        let d = [-6, 0, 8][i18n::style::bar_size() as usize % 3];
        sv(s, BAR_H + d)
    }
}

/// The bar's rectangle on a monitor.
fn bar_rect(m: [i32; 4], h: i32, top: bool) -> [i32; 4] {
    if top { [m[0], m[1], m[2], m[1] + h] } else { [m[0], m[3] - h, m[2], m[3]] }
}

/// What stays for maximized windows when the bar takes `strip` pixels.
fn work(m: [i32; 4], strip: i32, top: bool) -> [i32; 4] {
    if top { [m[0], m[1] + strip, m[2], m[3]] } else { [m[0], m[1], m[2], m[3] - strip] }
}

/// Creates, moves or removes the bars to match the monitors and settings. Called whenever the main bar is placed.
pub(crate) unsafe fn sync() {
    let want = if enabled() { others() } else { Vec::new() };
    if bars().iter().map(|b| b.1).ne(want.iter().copied()) {
        release();
        let hi = GetModuleHandleW(null());
        let class = wide("topbar_second");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() });
        let made: Vec<_> = want.iter().filter_map(|&m| {
            let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, m[0], m[1], 1, 1, null_mut(), null_mut(), hi, null());
            (!hw.is_null()).then_some((hw, m))
        }).collect();
        BARS.set(made);
    }
    for (w, m) in bars() {
        apply_opacity(w);
        let h = height_for(mon_scale(w));
        let b = bar_rect(m, h, at_top());
        SetWindowPos(w, HWND_TOPMOST, b[0], b[1], b[2] - b[0], b[3] - b[1], SWP_NOACTIVATE);
        set_work_area(rect(work(m, if i18n::style::autohide() { 0 } else { h }, at_top())));
        InvalidateRect(w, null(), 0);
    }
    update(BAR.load(Relaxed) as HWND);
}

/// Hidden under a fullscreen window of its monitor, and with auto-hide while the pointer is away.
pub(crate) unsafe fn update(main: HWND) {
    let list = bars();
    if list.is_empty() {
        return;
    }
    let covered = fullscreen_monitors(main);
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    for (w, m) in list {
        let shown = IsWindowVisible(w) != 0;
        let b = bar_rect(m, height_for(mon_scale(w)), at_top());
        let edge = if at_top() { pt.y == m[1] } else { pt.y == m[3] - 1 };
        let over = pt.x >= b[0] && pt.x < b[2] && (edge || (shown && pt.y >= b[1] && pt.y < b[3]));
        let hides = match i18n::style::autohide_mode() {
            i18n::style::AutoHide::Always => true,
            i18n::style::AutoHide::Smart => front_covers(w, b),
            i18n::style::AutoHide::Off => false,
        };
        let show = !covered.contains(&m) && (!hides || over || fly::any_open());
        if show != shown {
            if show {
                SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            } else {
                ShowWindow(w, SW_HIDE);
            }
        }
    }
}

pub(crate) unsafe fn invalidate() {
    for (w, _) in bars() {
        InvalidateRect(w, null(), 0);
    }
}

/// Removes the bars and gives their strips back.
pub(crate) unsafe fn release() {
    for (w, _) in BARS.take() {
        DestroyWindow(w);
    }
    restore_work_areas();
}

/// Also for `--restore`: a killed bar's strips are still reserved.
pub(crate) unsafe fn restore_work_areas() {
    for m in others() {
        set_work_area(rect(m));
    }
}

/// (left of the first button, button width) for `n` buttons on a bar `w` wide with `side` kept free at both ends.
fn row(w: i32, n: i32, gap: i32, max: i32, side: i32, left: bool) -> (i32, i32) {
    let n = n.max(1);
    let room = (w - 2 * side).max(max / 3);
    let bw = ((room + gap) / n - gap).clamp(max / 3, max);
    let used = n * (bw + gap) - gap;
    let max_x0 = (w - side - used).max(gap);
    let x0 = if left { gap } else { ((w - used) / 2).clamp(gap, max_x0) };
    (x0, bw)
}

fn clock_w(s: f32) -> i32 {
    sv(s, 96)
}

const CHEV: i32 = -20; // chooses the tray icons of this monitor
const TRAY_W: i32 = 28; // one tray cell, logical px

/// topbar-tray-monitors.txt: one "left,top<TAB>icon key" line per icon kept on a monitor.
fn kept(file: &str, monitor: [i32; 4]) -> Vec<String> {
    let id = format!("{},{}\t", monitor[0], monitor[1]);
    file.lines().filter_map(|l| l.strip_prefix(&id)).map(str::to_string).collect()
}

fn flipped(file: &str, monitor: [i32; 4], key: &str) -> String {
    let line = format!("{},{}\t{key}", monitor[0], monitor[1]);
    let mut v: Vec<&str> = file.lines().filter(|l| *l != line).collect();
    if v.len() == file.lines().count() {
        v.push(&line);
    }
    v.join("\n")
}

fn tray_file() -> PathBuf {
    appdata_file("topbar-tray-monitors.txt")
}

thread_local! {
    static KEPT: RefCell<Option<String>> = const { RefCell::new(None) }; // the file, read once: paint asks all the time
}

fn kept_file() -> String {
    KEPT.with_borrow_mut(|k| k.get_or_insert_with(|| std::fs::read_to_string(tray_file()).unwrap_or_default()).clone())
}

fn monitor_of(hwnd: HWND) -> [i32; 4] {
    bars().into_iter().find(|b| b.0 == hwnd).map_or([0; 4], |b| b.1)
}

/// Indices into TAPPS of the running icons this bar shows.
fn icons(hwnd: HWND) -> Vec<usize> {
    let keys = kept(&kept_file(), monitor_of(hwnd));
    TAPPS.with_borrow(|t| (0..t.len()).filter(|&i| !t[i].hidden && keys.contains(&t[i].key)).collect())
}

/// Left edge of tray cell `k` (the chevron is the leftmost, k = 0) on a bar `width` wide with `n` icons.
fn tray_x(s: f32, width: i32, n: usize, k: usize) -> i32 {
    width - clock_w(s) - (n as i32 + 1 - k as i32) * sv(s, TRAY_W)
}

fn tray_icon_bounds(s: f32, client: RECT, count: usize, slot: usize) -> RECT {
    let size = sv(s, 16);
    let left = tray_x(s, client.right, count, slot + 1) + (sv(s, TRAY_W) - size) / 2;
    let top = client.bottom / 2 - size / 2;
    RECT { left, top, right: left + size, bottom: top + size }
}

pub(super) unsafe fn tray_icon_rects(index: usize) -> Vec<(HWND, RECT)> {
    bars().into_iter().filter_map(|(window, _)| {
        if IsWindowVisible(window) == 0 { return None; }
        let shown = icons(window);
        let slot = shown.iter().position(|&i| i == index)?;
        let mut client = RECT::default();
        (GetClientRect(window, &mut client) != 0)
            .then_some((window, tray_icon_bounds(mon_scale(window), client, shown.len(), slot)))
    }).collect()
}

unsafe fn choose(hwnd: HWND) {
    let monitor = monitor_of(hwnd);
    let keys = kept(&kept_file(), monitor);
    let all: Vec<(String, String)> = TAPPS.with_borrow(|t| t.iter().filter(|x| !x.hidden).map(|x| (x.key.clone(), x.tip.lines().next().unwrap_or("").trim().to_string())).collect());
    let items = all.iter().map(|(key, tip)| fly::MItem::new(if tip.is_empty() { key.clone() } else { tip.clone() }).on(keys.contains(key))).collect();
    let head = (null_mut(), "\u{E7F4}", t!("Значки на этом мониторе", "Icons on this monitor", ja: "このモニターのアイコン", pt: "Ícones neste monitor", zh: "此显示器上的图标", es: "Iconos en este monitor", de: "Symbole auf diesem Monitor", fr: "Icônes sur cet écran", tr: "Bu ekrandaki simgeler", tw: "此顯示器上的圖示").to_string(), t!("Нажмите, чтобы показать или убрать", "Click to show or hide", ja: "クリックで表示 / 非表示", pt: "Clique para mostrar ou ocultar", zh: "点击显示或隐藏", es: "Haz clic para mostrar u ocultar", de: "Klicken zum Ein- oder Ausblenden", fr: "Cliquez pour afficher ou masquer", tr: "Göstermek veya gizlemek için tıkla", tw: "按一下以顯示或隱藏").to_string());
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::menu((b.left + b.right) / 2, Some(head), items, move |i| {
        if let Some((key, _)) = all.get(i) {
            let new = flipped(&kept_file(), monitor, key);
            let _ = std::fs::write(tray_file(), &new);
            KEPT.set(Some(new));
            invalidate();
        }
    });
    fly::move_to_bar(fly::Kind::Menu, b, at_top());
}

/// The BTNS indices this bar shows, Start first.
unsafe fn shown(w: HWND) -> Vec<usize> {
    if crate::opt(crate::Opt::OwnMonitor) == 0 {
        return (0..BTNS.with_borrow(|b| b.len())).collect();
    }
    let m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) as isize;
    BTNS.with_borrow(|b| {
        let own = |i: &usize| b[*i].mon == m;
        // Start, then pins with no window here (their primary entry launches), then this monitor's buttons
        let idle = |i: &usize| *i > 0 && b[*i].mon == 0 && b[*i].pin.is_some() && !b.iter().any(|o| o.mon == m && o.pin == b[*i].pin);
        std::iter::once(0).chain((0..b.len()).filter(idle)).chain((0..b.len()).filter(own)).collect()
    })
}

unsafe fn geometry(s: f32, width: i32, n: i32, n_icons: usize) -> (i32, i32, i32) {
    let tray = (n_icons + 1) as i32 * sv(s, TRAY_W);
    let (x0, bw) = row(width, n, sv(s, 4), sv(s, 44), clock_w(s) + tray, i18n::style::align_left());
    (x0, bw, n)
}

unsafe fn slots(s: f32, width: i32, list: &[usize], n_icons: usize) -> Vec<(i32, i32)> {
    let gap = sv(s, 4);
    if !crate::uncombine() {
        let (x0, bw, _) = geometry(s, width, list.len() as i32, n_icons);
        return (0..list.len()).map(|slot| (x0 + slot as i32 * (bw + gap), bw)).collect();
    }
    let own = crate::opt(crate::Opt::OwnMonitor) != 0;
    let labeled: Vec<bool> = BTNS.with_borrow(|btns| {
        list.iter()
            .map(|&i| i > 0 && btns.get(i).is_some_and(|b| !(own && b.mon == 0) && !b.wins.is_empty()))
            .collect()
    });
    let tray = (n_icons + 1) as i32 * sv(s, TRAY_W);
    let side = clock_w(s) + tray;
    let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
    let compact_n = labeled.len() as i32 - labeled_n;
    let avail = (width - side - 2 * gap).max(1);
    let (bw, lw) = crate::compute_widths(avail, gap, compact_n, labeled_n, sv(s, 15), sv(s, 44), sv(s, 160));
    let row_w = compact_n * bw + labeled_n * lw + (labeled.len() as i32 - 1).max(0) * gap;
    let right_limit = width - side - gap - row_w;
    let mut cur = if i18n::style::align_left() { gap } else { ((width - row_w) / 2).min(right_limit).max(gap) };
    labeled
        .into_iter()
        .map(|on| {
            let w_i = if on { lw } else { bw };
            let out = (cur, w_i);
            cur += w_i + gap;
            out
        })
        .collect()
}

/// CLOCK, CHEV, TAPP + the icon's place on this bar, a button index (0 = Start) or NONE.
unsafe fn hit(w: HWND, x: i32) -> i32 {
    hit_with_cx(w, x).0
}

unsafe fn hit_with_cx(w: HWND, x: i32) -> (i32, i32) {
    let s = mon_scale(w);
    let mut r: RECT = zeroed();
    GetClientRect(w, &mut r);
    if x >= r.right - clock_w(s) {
        return (CLOCK, r.right - clock_w(s) / 2);
    }
    let n_icons = icons(w).len();
    let tx0 = tray_x(s, r.right, n_icons, 0);
    if x >= tx0 {
        let tw = sv(s, TRAY_W).max(1);
        let k = ((x - tx0) / tw) as usize;
        let id = if k == 0 { CHEV } else { TAPP + k as i32 - 1 };
        return (id, tx0 + k as i32 * tw + tw / 2);
    }
    let list = shown(w);
    slots(s, r.right, &list, n_icons).iter().enumerate().find(|&(_, &(sx, sw))| x >= sx && x < sx + sw).map_or((NONE, x), |(idx, &(sx, sw))| (list[idx] as i32, sx + sw / 2))
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(hwnd, &mut cr);
    let s = mon_scale(hwnd);
    let alpha = bar_alpha();
    let dc = CreateCompatibleDC(wdc);
    let (bmp, bits) = back_buffer(wdc, cr.right, cr.bottom, alpha < 255);
    let old = SelectObject(dc, bmp);
    SetBkMode(dc, TRANSPARENT as i32);
    let [f_txt, f_small, _, f_bold] = bar_fonts_for(s);
    let of = SelectObject(dc, f_txt);
    fill(dc, cr, pal().bg, 0);
    let edge = if at_top() { cr.bottom - 1 } else { 0 };
    fill(dc, RECT { left: 0, top: edge, right: cr.right, bottom: edge + 1 }, pal().line, 0);
    let bg = background(bits, cr.right, cr.bottom);

    let (top, bot) = (sv(s, 4), cr.bottom - sv(s, 4));
    let mid = (top + bot) / 2;
    let hot = if HOT.get().0 == hwnd { HOT.get().1 } else { NONE };
    let fg = GetForegroundWindow();
    let kept = icons(hwnd);
    let list = shown(hwnd);
    let slots = slots(s, cr.right, &list, kept.len());
    BTNS.with_borrow(|btns| {
        for (slot, &i) in list.iter().enumerate() {
            let Some(b) = btns.get(i) else { continue };
            let (x, bw) = slots[slot];
            let r = RECT { left: x, top, right: x + bw, bottom: bot };
            let away = crate::opt(crate::Opt::OwnMonitor) != 0 && b.mon == 0;
            let labeled = crate::uncombine() && i > 0 && !away && !b.wins.is_empty() && bw > sv(s, 60);
            let act = !away && b.wins.contains(&fg);
            let att = !act && FLASH.with_borrow(|f| b.wins.iter().any(|w| f.contains(w)));
            if att {
                fill(dc, r, mix(pal().bg, pal().accent, 0.4), sv(s, 8));
            } else if act {
                fill(dc, r, mix(pal().active, pal().accent, 0.12), sv(s, 8));
            } else if hot == i as i32 {
                fill(dc, r, pal().hover, sv(s, 8));
            } else if labeled {
                fill(dc, r, mix(pal().bg, pal().text, 0.05), sv(s, 8));
            }
            if i == 0 {
                let (t, g, cx) = (sv(s, 8), sv(s, 1).max(1), (r.left + r.right) / 2);
                for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
                    let (px, py) = (cx + if dx < 0 { -t - g } else { g }, mid + if dy < 0 { -t - g } else { g });
                    fill(dc, RECT { left: px, top: py, right: px + t, bottom: py + t }, pal().accent, sv(s, 3));
                }
                continue;
            }
            let ic = match b.pin {
                Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(null_mut(), |p| p.icon)),
                None => b.icon,
            };
            let ic = if ic.is_null() { b.wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
            if labeled {
                let isz = sv(s, icon_px().min(labeled_icon_cap()).max(1)).min((bot - top - sv(s, 8)).max(sv(s, 12)));
                let ix = x + sv(s, 8);
                if !ic.is_null() {
                    DrawIconEx(dc, ix, mid - isz / 2 - sv(s, 1), ic, isz, isz, 0, null_mut(), DI_NORMAL);
                }
                let min = b.wins.iter().all(|&w| IsIconic(w) != 0);
                let tc = if act || att { pal().text } else if min { mix(pal().dim, pal().text, 0.3) } else { mix(pal().text, pal().dim, 0.15) };
                text(dc, &b.title, RECT { left: ix + isz + sv(s, 6), top, right: x + bw - sv(s, 8), bottom: bot - sv(s, 2) }, tc, DT_LEFT);
                let pw = if act { sv(s, 24) } else { sv(s, 8) };
                let col = if act || att { pal().accent } else if min { mix(pal().dim, pal().bg, 0.45) } else { pal().dim };
                fill(dc, RECT { left: x + (bw - pw) / 2, top: bot - sv(s, 4), right: x + (bw + pw) / 2, bottom: bot - sv(s, 1) }, col, sv(s, 3));
            } else {
                let isz = sv(s, (24.0 * i18n::style::icon_size() as f32 / 100.0).round() as i32).max(1).min(bw - sv(s, 6));
                if !ic.is_null() {
                    DrawIconEx(dc, x + (bw - isz) / 2, mid - isz / 2 - sv(s, 2), ic, isz, isz, 0, null_mut(), DI_NORMAL);
                }
                if !away && !b.wins.is_empty() {
                    let pw = if act { sv(s, 18) } else { sv(s, 6) };
                    fill(dc, RECT { left: x + (bw - pw) / 2, top: bot - sv(s, 4), right: x + (bw + pw) / 2, bottom: bot - sv(s, 1) }, if act || att { pal().accent } else { pal().dim }, sv(s, 3));
                }
            }
        }
    });

    let cell = |k: usize| {
        let left = tray_x(s, cr.right, kept.len(), k);
        RECT { left, top, right: left + sv(s, TRAY_W), bottom: bot }
    };
    if hot == CHEV {
        fill(dc, cell(0), pal().hover, sv(s, 8));
    }
    text(dc, if at_top() { "⌄" } else { "⌃" }, cell(0), pal().dim, DT_CENTER);
    TAPPS.with_borrow(|t| {
        for (k, &i) in kept.iter().enumerate() {
            let r = cell(k + 1);
            if hot == TAPP + k as i32 {
                fill(dc, r, pal().hover, sv(s, 8));
            }
            let bounds = tray_icon_bounds(s, cr, kept.len(), k);
            let size = bounds.right - bounds.left;
            DrawIconEx(dc, bounds.left, bounds.top, t[i].icon, size, size, 0, null_mut(), DI_NORMAL);
        }
    });

    let cb = RECT { left: cr.right - clock_w(s), top, right: cr.right - sv(s, 6), bottom: bot };
    if hot == CLOCK {
        fill(dc, cb, pal().hover, sv(s, 8));
    }
    let (tm, dt) = clock_texts();
    SelectObject(dc, f_bold);
    text(dc, &tm, RECT { bottom: mid + sv(s, 1), ..cb }, pal().text, DT_CENTER);
    SelectObject(dc, f_small);
    text(dc, &dt, RECT { top: mid - sv(s, 1), ..cb }, mix(pal().dim, pal().text, 0.35), DT_CENTER);

    present(hwnd, wdc, dc, bits, &bg, cr, alpha);
    SelectObject(dc, of);
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    EndPaint(hwnd, &ps);
}

/// Start and the calendar open next to this bar instead of the primary one.
unsafe fn panel(hwnd: HWND, kind: fly::Kind) {
    fly::toggle_click(kind);
    let mut b: RECT = zeroed();
    GetWindowRect(hwnd, &mut b);
    fly::move_to_bar(kind, b, at_top());
}

unsafe fn press_button(hwnd: HWND, i: i32, msg: u32) {
    match i {
        CLOCK if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Cal),
        CHEV if msg == WM_LBUTTONDOWN => choose(hwnd),
        0 if msg == WM_LBUTTONDOWN => panel(hwnd, fly::Kind::Start),
        1.. => {
            let mut wins = BTNS.with_borrow(|b| b.get(i as usize).map(|b| b.wins.clone())).unwrap_or_default();
            if crate::opt(crate::Opt::OwnMonitor) != 0 {
                wins.retain(|&w| MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
            }
            let at = wins.iter().position(|&w| w == GetForegroundWindow());
            match msg {
                // several windows: the next one each click (the list menu belongs to the primary bar)
                WM_LBUTTONDOWN if wins.len() > 1 => {
                    let w = wins[at.map_or(0, |a| (a + 1) % wins.len())];
                    if IsIconic(w) != 0 {
                        ShowWindow(w, SW_RESTORE);
                    }
                    SetForegroundWindow(w);
                }
                // idle here but maybe open elsewhere: launch, and never touch that monitor's windows
                WM_LBUTTONDOWN | WM_MBUTTONDOWN if wins.is_empty() && crate::opt(crate::Opt::OwnMonitor) != 0 => {
                    if msg == WM_LBUTTONDOWN {
                        let pin = BTNS.with_borrow(|b| b.get(i as usize).and_then(|b| b.pin));
                        if let Some(l) = pin.and_then(|p| PINS.with_borrow(|v| v.get(p).map(|x| x.lnk.clone()))) {
                            crate::open(&l);
                        }
                    }
                }
                WM_LBUTTONDOWN => click(i, true, false),
                WM_MBUTTONDOWN => click(i, false, true),
                _ => {}
            }
        }
        _ => {}
    }
}

unsafe fn tip_for(hwnd: HWND, h: i32) -> String {
    if h == CHEV {
        return t!("Значки на этом мониторе", "Icons on this monitor", ja: "このモニターのアイコン", pt: "Ícones neste monitor", zh: "此显示器上的图标", id: "Ikon di monitor ini").into();
    }
    if (TAPP..TAPP + 64).contains(&h) {
        let k = (h - TAPP) as usize;
        return icons(hwnd).get(k).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| x.tip.clone()))).unwrap_or_default();
    }
    tip_text(h)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xffff) as i16 as i32;
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_TIMER if wp == 2 => {
            KillTimer(hwnd, 2);
            let (hw, h) = HOT.get();
            if hw == hwnd && h != NONE && !fly::any_open() {
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                ScreenToClient(hwnd, &mut pt);
                let (h2, cx) = hit_with_cx(hwnd, pt.x);
                if h2 == h {
                    let mut b: RECT = zeroed();
                    GetWindowRect(hwnd, &mut b);
                    show_tip_at(tip_for(hwnd, h), b.left + cx, Some(b));
                }
            }
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let now = (hwnd, hit(hwnd, x));
            if HOT.replace(now) != now {
                hide_tip(hwnd);
                if now.1 != NONE {
                    SetTimer(hwnd, 2, 450, None);
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            HOT.set((null_mut(), NONE));
            hide_tip(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP | WM_RBUTTONUP if (TAPP..TAPP + 64).contains(&hit(hwnd, x)) => {
            hide_tip(hwnd);
            let k = (hit(hwnd, x) - TAPP) as usize;
            if let Some(&i) = icons(hwnd).get(k) {
                let t = TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver)));
                t.into_iter().for_each(|t| tray_click(t, msg == WM_LBUTTONUP));
            }
        }
        WM_RBUTTONDOWN => {
            hide_tip(hwnd);
            let (h, cx) = hit_with_cx(hwnd, x);
            let mut b: RECT = zeroed();
            GetWindowRect(hwnd, &mut b);
            if h >= 1 {
                app_menu_at(b.left + cx, h);
                fly::move_to_bar(fly::Kind::Menu, b, at_top());
            } else if h == NONE || h == CLOCK {
                fly::context_menu(b.left + x);
                fly::move_to_bar(fly::Kind::Menu, b, at_top());
            }
        }
        WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
            hide_tip(hwnd);
            press_button(hwnd, hit(hwnd, x), msg);
            InvalidateRect(hwnd, null(), 0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_at_the_monitors_edge() {
        let m = [1920, -200, 3840, 880]; // right of the primary, higher up
        assert_eq!(bar_rect(m, 40, false), [1920, 840, 3840, 880]);
        assert_eq!(bar_rect(m, 40, true), [1920, -200, 3840, -160]);
        assert_eq!(work(m, 40, false), [1920, -200, 3840, 840]);
        assert_eq!(work(m, 0, true), m); // auto-hide reserves nothing
    }

    #[test]
    fn each_monitor_keeps_its_own_tray_icons() {
        let (a, b) = ([1920, 0, 3840, 1080], [-1280, 0, 0, 1024]);
        let f = flipped("", a, "steam");
        let f = flipped(&f, b, "discord");
        assert_eq!(kept(&f, a), ["steam"]);
        assert_eq!(kept(&f, b), ["discord"]);
        assert_eq!(kept(&flipped(&f, a, "steam"), a), Vec::<String>::new());
    }

    #[test]
    fn buttons_centered_and_shrinking() {
        assert_eq!(row(1000, 3, 4, 44, 96, false), (430, 44));
        assert_eq!(row(1000, 3, 4, 44, 96, true), (4, 44));
        let (x0, bw) = row(1000, 40, 4, 44, 96, false);
        assert!(bw < 44 && x0 >= 96 && x0 + 40 * (bw + 4) <= 1000 - 96 + 4);
    }
}
