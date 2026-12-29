//! Layout geometry and hit-testing for the native Junk & Registry Cleaner dialog.

use crate::ui;
use windows_sys::Win32::Foundation::RECT;

pub(super) const ROW: i32 = 22;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hot {
    None,
    TabJunk,
    TabReg,
    Scan,
    Restore,
    Close,
    Apply,
}

pub(super) struct Lay {
    pub(super) tab_junk: RECT,
    pub(super) tab_reg: RECT,
    pub(super) list: RECT,
    pub(super) scan: RECT,
    pub(super) restore: RECT,
    pub(super) close: RECT,
    pub(super) apply: RECT,
}

impl Lay {
    pub(super) fn lines(&self) -> usize {
        ((self.list.bottom - self.list.top) / ui::sc(ROW)).max(1) as usize
    }

    pub(super) fn hit(&self, x: i32, y: i32, busy: bool, is_reg: bool, can_apply: bool) -> Hot {
        let inside = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if inside(self.tab_junk) { Hot::TabJunk }
        else if inside(self.tab_reg) { Hot::TabReg }
        else if !busy && inside(self.scan) { Hot::Scan }
        else if !busy && is_reg && inside(self.restore) { Hot::Restore }
        else if !busy && can_apply && inside(self.apply) { Hot::Apply }
        else if inside(self.close) { Hot::Close }
        else { Hot::None }
    }
}

pub(super) fn lay(w: i32, h: i32) -> Lay {
    let pad = ui::sc(18);
    let gap = ui::sc(8);
    let top_y = pad + ui::sc(28);
    let half = (w - pad * 2 - gap) / 2;
    let tab_junk = RECT { left: pad, top: top_y, right: pad + half, bottom: top_y + ui::sc(30) };
    let tab_reg = RECT { left: tab_junk.right + gap, top: top_y, right: w - pad, bottom: top_y + ui::sc(30) };
    let btn_h = ui::sc(32);
    let btn_y = h - pad - btn_h;
    let apply = RECT { left: w - pad - ui::sc(168), top: btn_y, right: w - pad, bottom: btn_y + btn_h };
    let close = RECT { left: apply.left - gap - ui::sc(88), top: btn_y, right: apply.left - gap, bottom: btn_y + btn_h };
    let scan = RECT { left: pad, top: btn_y, right: pad + ui::sc(92), bottom: btn_y + btn_h };
    let restore = RECT { left: scan.right + gap, top: btn_y, right: scan.right + gap + ui::sc(126), bottom: btn_y + btn_h };
    let list = RECT { left: pad, top: tab_junk.bottom + ui::sc(12), right: w - pad, bottom: btn_y - ui::sc(28) };
    Lay { tab_junk, tab_reg, list, scan, restore, close, apply }
}
