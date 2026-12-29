//! Layout geometry and hit-testing for the Smart File Organizer modal dialog.

use crate::ui;
use windows_sys::Win32::Foundation::RECT;

pub(super) const ROW: i32 = 24;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hot {
    None,
    DateToggle,
    LargeToggle,
    RadarToggle,
    Undo,
    Cancel,
    Apply,
}

pub(super) struct Lay {
    pub(super) date_toggle: RECT,
    pub(super) large_toggle: RECT,
    pub(super) radar_toggle: RECT,
    pub(super) preview: RECT,
    pub(super) undo: RECT,
    pub(super) cancel: RECT,
    pub(super) apply: RECT,
}

impl Lay {
    pub(super) fn lines(&self) -> usize {
        ((self.preview.bottom - self.preview.top) / ui::sc(ROW)).max(1) as usize
    }

    pub(super) fn hit(&self, x: i32, y: i32, can_undo: bool, can_apply: bool) -> Hot {
        let inside = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if inside(self.date_toggle) { Hot::DateToggle }
        else if inside(self.large_toggle) { Hot::LargeToggle }
        else if inside(self.radar_toggle) { Hot::RadarToggle }
        else if can_undo && inside(self.undo) { Hot::Undo }
        else if inside(self.cancel) { Hot::Cancel }
        else if can_apply && inside(self.apply) { Hot::Apply }
        else { Hot::None }
    }
}

pub(super) fn lay(w: i32, h: i32) -> Lay {
    let pad = ui::sc(18);
    let gap = ui::sc(8);
    let btn_h = ui::sc(32);
    let top_y = pad + ui::sc(28);
    let third = (w - pad * 2 - gap * 2) / 3;
    let date_toggle = RECT { left: pad, top: top_y, right: pad + third, bottom: top_y + ui::sc(30) };
    let large_toggle = RECT { left: date_toggle.right + gap, top: top_y, right: date_toggle.right + gap + third, bottom: top_y + ui::sc(30) };
    let radar_toggle = RECT { left: large_toggle.right + gap, top: top_y, right: w - pad, bottom: top_y + ui::sc(30) };
    let btn_y = h - pad - btn_h;
    let bw = ui::sc(110);
    let apply = RECT { left: w - pad - bw, top: btn_y, right: w - pad, bottom: btn_y + btn_h };
    let cancel = RECT { left: apply.left - ui::sc(10) - ui::sc(92), top: btn_y, right: apply.left - ui::sc(10), bottom: btn_y + btn_h };
    let undo = RECT { left: pad, top: btn_y, right: pad + ui::sc(128), bottom: btn_y + btn_h };
    let preview = RECT { left: pad, top: date_toggle.bottom + ui::sc(14), right: w - pad, bottom: btn_y - ui::sc(28) };
    Lay { date_toggle, large_toggle, radar_toggle, preview, undo, cancel, apply }
}
