//! Fixed footer Gear (Settings) button pinned at the bottom-left of the navigation pane.

use super::*;
use std::cell::Cell;

pub(crate) const FOOTER_H: i32 = 36;

thread_local! {
    static GEAR_HOT: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn footer_rect(cr: &RECT) -> RECT {
    let h = sc(FOOTER_H);
    rc(0, (cr.bottom - h).max(0), cr.right, cr.bottom)
}

pub(crate) fn button_rect(cr: &RECT) -> RECT {
    let f = footer_rect(cr);
    rc(sc(8), f.top + sc(4), (cr.right - sc(8)).max(sc(8)), (f.bottom - sc(4)).max(f.top + sc(4)))
}

pub(crate) fn hit_coords(cr: &RECT, x: i32, y: i32) -> bool {
    let r = button_rect(cr);
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

pub(crate) fn set_hot(on: bool) -> bool {
    GEAR_HOT.replace(on) != on
}

pub(crate) fn clear_hot() -> bool {
    GEAR_HOT.replace(false)
}

pub(crate) unsafe fn anchor_screen(h: HWND) -> Option<POINT> {
    unsafe {
        let mut cr: RECT = std::mem::zeroed();
        GetClientRect(h, &mut cr);
        let r = button_rect(&cr);
        let mut pt = POINT { x: r.left, y: r.top };
        ClientToScreen(h, &mut pt);
        Some(pt)
    }
}

pub(crate) unsafe fn paint(dc: HDC, cr: &RECT) {
    unsafe {
        let f = footer_rect(cr);
        let bg = CreateSolidBrush(pal().bg);
        FillRect(dc, &f, bg);
        DeleteObject(bg);
        winrust_common::style::backdrop(dc, f, sc(100) as f32 / 100.0);
        fill(dc, rc(sc(12), f.top, cr.right - sc(12), f.top + 1), pal().line, 0);

        let r = button_rect(cr);
        let hot = GEAR_HOT.get();
        if hot {
            fill(dc, r, mix(pal().bg, pal().hover, 1.0), sc(8));
        }
        let ink = if hot { pal().text } else { pal().dim };
        let f_glyph = kept_font(15, 400, winrust_common::style::icon_face()) as HFONT;
        let f_txt = kept_font(13, 400, ui_face()) as HFONT;
        SelectObject(dc, f_glyph);
        text(dc, "\u{E713}", rc(r.left + sc(6), r.top, r.left + sc(32), r.bottom), ink, DT_CENTER);
        SelectObject(dc, f_txt);
        let lbl = t!("Настройки", "Settings", id: "Pengaturan");
        text(dc, lbl, rc(r.left + sc(36), r.top, r.right - sc(8), r.bottom), ink, DT_LEFT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_button_bounds_and_hit_test() {
        let cr = RECT { left: 0, top: 0, right: 220, bottom: 500 };
        let b = button_rect(&cr);
        assert!(hit_coords(&cr, b.left + 4, b.top + 4));
        assert!(!hit_coords(&cr, b.left + 4, 10));
        assert!(!hit_coords(&cr, b.right + 4, b.top + 4));
    }
}
