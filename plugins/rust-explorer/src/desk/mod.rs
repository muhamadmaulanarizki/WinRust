//! The desktop's own logic: icons stay where the user puts them (positions saved per name), dropping one onto a folder
//! icon moves it into the folder, and a host window for Wallpaper Engine (it draws behind the icons).
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}};

pub const SPAWN_WORKERW: u32 = 0x052C; // what wallpaper apps send to "Progman" to get a window behind the icons

/// The desktop window clips its children so `WM_ERASEBKGND` never paints bare wallpaper over the icon list (#3771).
pub const DESKTOP_STYLE: u32 = WS_POPUP | WS_CLIPCHILDREN;

/// The view style of the desktop's icon list. It must not scroll: a list smaller than its icons (it is filled at 0x0, and a
/// monitor can be unplugged) would scroll to the first of them and stay there when it grows, so every icon would be drawn
/// that far up and left of its cell. The list also sees every icon at its one size: on a monitor with a lower scale the
/// last row or column reaches past the window for it, and it would scroll the whole desktop to show that.
pub const LIST_VIEW: u32 = LVS_ICON | LVS_NOSCROLL | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;

struct DragItem {
    cell: (i32, i32),
    icon: (i32, i32), // the icon's centre x and top y as drawn
    sys_idx: i32,
    link: bool,
}

struct DragPreview {
    grid: Grid,
    px: i32, // the icon size at the window's scale
    items: Vec<DragItem>,
    taken: HashSet<(i32, i32)>,
}

thread_local! {
    static DRAG_FROM: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // our own icon drag: where it started (list coords)
    static DROP_AT: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // ...and where it was dropped (screen coords)
    static PREVIEW: RefCell<Option<DragPreview>> = const { RefCell::new(None) };
    static WORKERW: Cell<isize> = const { Cell::new(0) };
}

/// The live-wallpaper window follows the desktop's size (monitors added, removed or resized).
pub unsafe fn size_workerw(cw: i32, ch: i32) {
    let ww = WORKERW.get() as HWND;
    if !ww.is_null() && IsWindow(ww) != 0 {
        MoveWindow(ww, 0, 0, cw, ch, 1);
    }
}

pub fn pos_file() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\desktop-icons.txt")
}

/// Saved icon positions: name -> (x, y), from the top left of the primary monitor's icon area.
fn saved() -> HashMap<String, (i32, i32)> {
    fs::read_to_string(pos_file()).unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.splitn(3, '\t');
        Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.to_string()))
    }).map(|(x, y, n): (i32, i32, String)| (n, (x, y))).collect()
}

fn names() -> Vec<String> { ST.with_borrow(|st| st.rows.iter().map(|r| r.name.clone()).collect()) }

// Directory entries give the actual spelling on Windows, including case-only renames.
fn rename_names(from: &Path, new: &str) -> Option<(bool, bool)> {
    let old = from.file_name()?;
    let mut found = (false, false);
    for entry in fs::read_dir(from.parent()?).ok()? {
        let name = entry.ok()?.file_name();
        found.0 |= name.as_os_str() == old;
        found.1 |= name.as_os_str() == std::ffi::OsStr::new(new);
    }
    Some(found)
}

// Keep the source handle open through the Shell rename, without blocking rename or following links.
pub(super) fn rename_entry(path: &Path) -> Option<(fs::File, (u64, [u8; 16]))> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(crate::exact::exact(path)).ok()?;
    let mut info = FILE_ID_INFO::default();
    if unsafe { GetFileInformationByHandleEx(file.as_raw_handle() as _, FileIdInfo, (&raw mut info).cast(), size_of::<FILE_ID_INFO>() as u32) } == 0
        || info.FileId.Identifier == [0; 16] { return None; }
    Some((file, (info.VolumeSerialNumber, info.FileId.Identifier)))
}

pub(super) fn rename_file(h: HWND, from: &PathBuf, new: &str) -> (sh::Outcome, Option<String>) {
    if !desk() { return sh::rename(h as _, from, new); }
    let was_renaming = RENAMING.swap(true, Relaxed);
    let old = ST.with_borrow(|st| st.rows.iter().find(|r| crate::exact::row_path(&st.dir, &r.name) == *from).map(|r| r.name.clone()))
        .filter(|_| rename_names(from, new) == Some((true, false)));
    let before = old.as_ref().and_then(|_| rename_entry(from));
    let (outcome, name) = sh::rename(h as _, from, new);
    if let Some((old, actual_name)) = old.zip(name.as_deref()).filter(|(_, n)| matches!(&outcome, sh::Outcome::Done)
        && rename_names(from, n) == Some((false, true))
        && before.as_ref().is_some_and(|(_, id)| rename_entry(&from.with_file_name(n)).is_some_and(|(_, actual)| actual == *id))) {
        let to = from.with_file_name(actual_name);
        let stored = if Path::new(&old).is_absolute() { to.to_string_lossy().into_owned() } else { actual_name.to_string() };
        layouts::rename_position(h, &old, &stored);
    }
    RENAMING.store(was_renaming, Relaxed);
    (outcome, name)
}

/// Where the primary monitor's icon area starts in list pixels. Positions are relative to it, so a monitor plugged in on
/// the left or a bar on top does not shift the saved icons.
fn origin() -> (i32, i32) {
    let (vx, vy, ..) = virt();
    (-vx + desk_sides().0 - list_offset().0, -vy + desk_top() - list_offset().1)
}

/// How far right of its cell an icon-view item's position lies: the list view puts the item's icon, not its cell, where
/// it is told, and centres the cell on the icon. Without this the cells of the primary's first column start left of
/// the monitor, and the tile and the label are drawn on the monitor next to it. Negative where the monitor's own cells
/// are narrower than the list's icon: the list has one icon size, and the smaller icon is drawn in the middle of it.
pub(super) fn cell_inset(cell_w: i32, icon_w: i32) -> i32 { (cell_w - icon_w) / 2 }

/// The list's cell size in px.
pub fn spacing(list: HWND) -> (i32, i32) {
    let s = put(list, LVM_GETITEMSPACING, 0, 0);
    if s <= 0 { let (_, cx, cy) = desk_metrics::desktop_metrics(desktop_scale()); return (ui::sc(cx), ui::sc(cy)); }
    (((s & 0xFFFF) as i32).max(1), ((s >> 16) as i32).max(1))
}

/// The width of the list's icons.
fn icon_w(list: HWND) -> i32 {
    let il = put(list, LVM_GETIMAGELIST, LVSIL_NORMAL as usize, 0);
    let (mut iw, mut ih) = (0, 0);
    // no image list yet: the list view sizes its icons like the system does
    if il == 0 || unsafe { ImageList_GetIconSize(il as _, &mut iw, &mut ih) } == 0 { iw = unsafe { GetSystemMetrics(SM_CXICON) }; }
    iw
}

/// The list's own position of an item, relative to the primary monitor's icon area.
fn icon_pos(list: HWND, g: &Grid, i: usize) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    put(list, LVM_GETITEMPOSITION, i, &mut p as *mut _ as isize);
    (p.x - g.o.0, p.y - g.o.1)
}

/// The cell an item is on, relative to the primary monitor's icon area.
fn pos(list: HWND, g: &Grid, i: usize) -> (i32, i32) { g.icon_cell(icon_pos(list, g, i)) }

fn set_pos(list: HWND, g: &Grid, i: usize, cell: (i32, i32)) {
    let (x, y) = g.cell_icon(cell);
    let p = POINT { x: x + g.o.0, y: y + g.o.1 };
    put(list, LVM_SETITEMPOSITION32, i, &p as *const _ as isize);
}

pub fn snapshot(list: HWND) -> (String, Vec<String>) {
    let names = names();
    if names.is_empty() || put(list, LVM_GETITEMCOUNT, 0, 0) as usize != names.len() { return (String::new(), Vec::new()); }
    let g = Grid::of(list);
    let lines: String = names.iter().enumerate().map(|(i, n)| { let (x, y) = pos(list, &g, i); format!("{x}\t{y}\t{n}\n") }).collect();
    (lines, names)
}

pub fn save(list: HWND) {
    if RENAMING.load(Relaxed) { return; }
    let (text, _) = snapshot(list);
    if !text.is_empty() { layouts::persist(list, &text); }
}

// Like relayout, do not pin a temporary fit while a monitor is unavailable.
pub fn temporary_fit(list: HWND, names: &[String]) -> bool {
    let (g, old) = (Grid::of(list), saved());
    let mut taken = HashSet::new();
    names.iter().filter_map(|n| old.get(n)).any(|&p| g.cell(p).is_none_or(|c| !taken.insert(c)))
}

/// The monitor at `m` (in desktop window coordinates), (vx, vy) = the virtual screen's corner.
fn monitor_at(m: RECT, (vx, vy): (i32, i32)) -> windows_sys::Win32::Graphics::Gdi::HMONITOR {
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromRect};
    let screen = RECT { left: m.left + vx, top: m.top + vy, right: m.right + vx, bottom: m.bottom + vy };
    unsafe { MonitorFromRect(&screen, MONITOR_DEFAULTTONEAREST) }
}

/// The scale of the monitor at `m` over the one the desktop window is drawn at.
fn monitor_scale(m: RECT, v: (i32, i32)) -> f32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut dpi, mut dy) = (0, 0);
    if unsafe { GetDpiForMonitor(monitor_at(m, v), MDT_EFFECTIVE_DPI, &mut dpi, &mut dy) } != 0 { return 1.0; }
    desk_metrics::relative_scale(dpi, ui::scale())
}

/// The work area of the monitor at `m`; both in desktop window coordinates, (vx, vy) = the virtual screen's corner.
fn work_area(m: RECT, (vx, vy): (i32, i32)) -> RECT {
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor_at(m, (vx, vy)), &mut mi) } == 0 { return m; }
    let r = mi.rcWork;
    RECT { left: r.left - vx, top: r.top - vy, right: r.right - vx, bottom: r.bottom - vy }
}

impl Grid {
    fn of(list: HWND) -> Grid {
        let cell = spacing(list);
        let (vx, vy, ..) = virt();
        let o = origin();
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        // the primary monitor first, without the bar's strips; of the others their work area (topbar has a bar there too)
        let (l, r) = desk_sides();
        let primary = RECT { left: -vx, top: -vy, right: sw - vx, bottom: sh - vy };
        let mut areas = vec![Area::new((0, 0, sw - l - r, sh - desk_top() - desk_bottom()), cell, monitor_scale(primary, (vx, vy)), 0)];
        areas.extend(super::wall::monitors(vx, vy).iter().filter(|m| (m.left, m.top) != (-vx, -vy)).map(|m| {
            let w = work_area(*m, (vx, vy));
            let rect = (w.left - o.0 - list_offset().0, w.top - o.1 - list_offset().1, w.right - o.0 - list_offset().0, w.bottom - o.1 - list_offset().1);
            Area::new(rect, cell, monitor_scale(*m, (vx, vy)), ui::sc(8))
        }));
        Grid::new(o, icon_w(list), areas)
    }
}

/// The scale of the monitor each of the first `n` icons is on, over the window's (1.0 = drawn at the list's own size).
pub fn icon_scales(list: HWND, n: usize) -> Vec<f32> {
    let g = Grid::of(list);
    (0..n).map(|i| g.icon_area(icon_pos(list, &g, i)).scale).collect()
}

/// Assign target cells in selection order. This one function drives both the live drag preview and the final drop,
/// so the painted positions and the committed positions cannot diverge.
fn placed_targets(grid: &Grid, cells: &[(i32, i32)], dx: i32, dy: i32, taken: &mut HashSet<(i32, i32)>) -> Vec<(i32, i32)> {
    cells.iter().map(|&(x, y)| {
        let (area, want) = grid.moved((x, y), (dx, dy));
        let c = Some(want).filter(|c| grid.cells.contains(c) && !taken.contains(c)).unwrap_or_else(|| grid.free(taken, Some((area, want))));
        taken.insert(c);
        c
    }).collect()
}

/// Fills the (non-virtual) desktop list with `n` rows and puts every icon on its saved cell, new ones on free cells.
pub fn fill(list: HWND, n: usize) {
    layouts::on_first_fill(list);
    for i in 0..n {
        let mut it: LVITEMW = unsafe { std::mem::zeroed() };
        it.mask = LVIF_TEXT | LVIF_IMAGE;
        it.iItem = i as i32;
        it.pszText = usize::MAX as *mut u16; // LPSTR_TEXTCALLBACKW: text and icon come from LVN_GETDISPINFO
        it.iImage = -1; // I_IMAGECALLBACK
        put(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
    }
    layout_grid(list, true);
    unsafe { desk_alpha::request_render(list) };
}

pub fn relayout(list: HWND) { layout_grid(list, false); }

fn layout_grid(list: HWND, persist_new: bool) {
    let names = names();
    // not filled yet: saving now would wipe the saved positions
    if names.is_empty() || put(list, LVM_GETITEMCOUNT, 0, 0) as usize != names.len() { return; }
    let (g, mut old) = (Grid::of(list), saved());
    // just created here: a saved cell under its name is a deleted file's
    let pending = place::take_pending_area_pt(list, &names);
    let stale = pending.as_ref().and_then(|(n, _)| names.iter().find(|name| name.eq_ignore_ascii_case(n))).filter(|n| old.remove(*n).is_some());
    let mut taken = HashSet::new();
    let mut later = vec![];
    for (i, name) in names.iter().enumerate() {
        match old.get(name).and_then(|&p| g.loose_cell(p)).filter(|c| !taken.contains(c)) {
            Some(c) => { taken.insert(c); set_pos(list, &g, i, c); }
            None => later.push(i),
        }
    }
    let plan = place::plan_later(&g, &names, &old, &later, &mut taken, pending.as_ref().map(|(n, p)| (n.as_str(), *p)));
    for (i, c) in plan.placements {
        set_pos(list, &g, i, c);
    }
    // a screen not settled yet (boot) must not overwrite existing saved positions (#288): keep the file untouched;
    // for partial `later`, append only the newly created entries so renames keep their cell (#1763)
    if persist_new && !RENAMING.load(Relaxed) {
        if plan.only_new { save(list); }
        else if !plan.new_entries.is_empty() { layouts::add_positions(list, &plan.new_entries, stale.map(String::as_str)); }
    }
    unsafe { desk_alpha::request_render(list) };
}

// ---------- moving icons ----------

pub(crate) mod autosort;
mod drag;
mod grid;
mod place;
mod wallpaper;
mod wallpaper_we;
pub use drag::{drag_end, drag_icon, drag_preview_begin, drag_start, dragging, dropped_here, forget_if_cancelled};
pub(crate) use drag::inserting;
pub(super) use drag::{drag_update_preview_at, hide_preview_ghost};
use grid::{Area, Grid};
pub(crate) use place::expect_new_at;
pub use wallpaper::{check_live, check_work_area, context_key, context_menu, defview_proc, erase, list_offset, place_list, spawn_workerw, work_area_changed, workerw_proc};
#[cfg(test)]
use wallpaper::wallpaper_region;

#[cfg(test)]
mod tests {
    #[test]
    fn wallpaper_input_leaves_widgets_and_other_displays_alone() {
        use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::{DeleteObject, PtInRegion}};
        let screens = [RECT { left: 0, top: 0, right: 2560, bottom: 1440 }, RECT { left: 4480, top: 0, right: 6400, bottom: 1080 }];
        let widget = RECT { left: 50, top: 40, right: 400, bottom: 300 };
        unsafe {
            let r = super::wallpaper_region(&screens, &[widget]);
            assert!(!r.is_null());
            assert_ne!(PtInRegion(r, 2000, 800), 0);
            assert_ne!(PtInRegion(r, 5000, 800), 0);
            assert_eq!(PtInRegion(r, 3000, 800), 0);
            assert_eq!(PtInRegion(r, 100, 100), 0);
            assert_eq!(PtInRegion(r, 5000, 1200), 0);
            DeleteObject(r);
        }
    }

    #[test]
    fn first_column_tiles_stay_on_the_primary() {
        // a monitor left of the primary: the primary's icon area starts at list x 1920, and nothing clips at that edge
        let left = 1920;
        for (icon, cell) in [(32, 76), (40, 76), (48, 78), (64, 92), (72, 117), (96, 156)] {
            // the list view puts the icon where it is told and centres the tile on it
            let cx = left + super::cell_inset(cell, icon) + icon / 2;
            let (tile, ..) = crate::desk_alpha::compute_tile_rect(cx, 100, icon, cell, 20, 6, 5, 6, 10_000, 10_000);
            assert!(tile.left >= left, "{icon}px icon in a {cell}px cell: tile starts at {}, left of {left}", tile.left);
            assert!(tile.right <= left + cell, "{icon}px icon in a {cell}px cell: tile ends past its cell");
        }
    }

    /// A real list with the desktop's style, never shown: filled before it has a size, then sized, made smaller than its
    /// icons and sized again. Every icon must stay in the middle of its cell.
    #[test]
    fn icons_stay_on_their_cells_when_the_list_is_resized() {
        use super::super::*;
        struct Handles { host: HWND, il: HIMAGELIST }
        impl Drop for Handles {
            fn drop(&mut self) {
                unsafe {
                    if !self.host.is_null() { DestroyWindow(self.host); } // and the list in it
                    if self.il != 0 { ImageList_Destroy(self.il); }
                }
            }
        }
        const ICON: i32 = 48;
        const CELL: (i32, i32) = (78, 98);
        // the primary has a monitor on its left and starts lower than it, so the first icon is far from the list's corner
        let cells = [(1920, 208), (1920, 208 + CELL.1), (1920 + CELL.0, 208)];
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES });
            let inst = GetModuleHandleW(ptr::null());
            let mut own = Handles { host: ptr::null_mut(), il: 0 };
            own.host = CreateWindowExW(0, w("STATIC").as_ptr(), ptr::null(), WS_POPUP, 0, 0, 3840, 1288, ptr::null_mut(), ptr::null_mut(), inst, ptr::null());
            assert!(!own.host.is_null());
            let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | super::LIST_VIEW | LVS_SHAREIMAGELISTS, 0, 0, 0, 0, own.host, ptr::null_mut(), inst, ptr::null());
            assert!(!list.is_null());
            own.il = ImageList_Create(ICON, ICON, ILC_COLOR32 | ILC_MASK, 1, 1);
            assert_ne!(own.il, 0);
            put(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, own.il as isize);
            put(list, LVM_SETICONSPACING, 0, ((CELL.1 as isize) << 16) | CELL.0 as isize);
            for i in 0..cells.len() {
                let text = w("App");
                let it = LVITEMW { mask: LVIF_TEXT, iItem: i as i32, pszText: text.as_ptr() as *mut u16, ..std::mem::zeroed() };
                assert_eq!(put(list, LVM_INSERTITEMW, 0, &it as *const _ as isize), i as isize);
            }
            for (cw, ch) in [(0, 0), (3840, 1288), (800, 600), (3840, 1288)] {
                MoveWindow(list, 0, 0, cw, ch, 0);
                for (i, &(x, y)) in cells.iter().enumerate() {
                    let p = POINT { x: x + super::cell_inset(CELL.0, ICON), y };
                    put(list, LVM_SETITEMPOSITION32, i, &p as *const _ as isize);
                }
                for (i, &(x, y)) in cells.iter().enumerate() {
                    let mut r = RECT { left: LVIR_ICON as i32, ..Default::default() };
                    assert_ne!(put(list, LVM_GETITEMRECT, i, &mut r as *mut _ as isize), 0);
                    let centre = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                    assert_eq!(centre, (x + CELL.0 / 2, y + ICON / 2), "icon {i} in a {cw}x{ch} list");
                }
            }
        }
    }

    #[test]
    fn desktop_window_and_list_clip_children_and_siblings() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_CLIPCHILDREN, WS_CLIPSIBLINGS};
        assert_ne!(super::DESKTOP_STYLE & WS_CLIPCHILDREN, 0);
        assert_ne!(super::LIST_VIEW & WS_CLIPCHILDREN, 0);
        assert_ne!(super::LIST_VIEW & WS_CLIPSIBLINGS, 0);
    }
}
