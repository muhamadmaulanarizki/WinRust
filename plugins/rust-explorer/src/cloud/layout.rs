//! Layout geometry and hit-testing for the native WinRust Cloud Hub dialog.

use crate::ui;
use windows_sys::Win32::Foundation::RECT;

pub(super) const ROW: i32 = 24;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hot {
    None,
    Install,
    Provider(usize),
    Remote(usize),
    Up,
    Row(usize),
    Download,
    Disconnect,
    Refresh,
    Close,
}

pub(super) struct Lay {
    pub(super) install: RECT,
    pub(super) providers: [RECT; 3],
    pub(super) remotes_row: RECT,
    pub(super) up_btn: RECT,
    pub(super) list: RECT,
    pub(super) download: RECT,
    pub(super) disconnect: RECT,
    pub(super) refresh: RECT,
    pub(super) close: RECT,
}

impl Lay {
    pub(super) fn lines(&self) -> usize {
        ((self.list.bottom - self.list.top) / ui::sc(ROW)).max(1) as usize
    }

    pub(super) fn remote_rect(&self, idx: usize, count: usize) -> RECT {
        let gap = ui::sc(6);
        let n = count.max(1) as i32;
        let w = ((self.remotes_row.right - self.remotes_row.left) - gap * (n - 1)) / n;
        let left = self.remotes_row.left + idx as i32 * (w + gap);
        RECT { left, top: self.remotes_row.top, right: left + w, bottom: self.remotes_row.bottom }
    }

    pub(super) fn hit(&self, x: i32, y: i32, has_rclone: bool, remote_count: usize, row_count: usize, can_up: bool, can_dl: bool) -> Hot {
        let inside = |r: RECT| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        if !has_rclone && inside(self.install) { return Hot::Install; }
        if has_rclone {
            for (i, r) in self.providers.iter().enumerate() {
                if inside(*r) { return Hot::Provider(i); }
            }
            for i in 0..remote_count {
                if inside(self.remote_rect(i, remote_count)) { return Hot::Remote(i); }
            }
            if can_up && inside(self.up_btn) { return Hot::Up; }
            if inside(self.list) {
                let row_h = ui::sc(ROW);
                let idx = ((y - self.list.top) / row_h) as usize;
                if idx < row_count { return Hot::Row(idx); }
            }
            if can_dl && inside(self.download) { return Hot::Download; }
            if remote_count > 0 && inside(self.disconnect) { return Hot::Disconnect; }
            if inside(self.refresh) { return Hot::Refresh; }
        }
        if inside(self.close) { Hot::Close } else { Hot::None }
    }
}

pub(super) fn lay(w: i32, h: i32) -> Lay {
    let pad = ui::sc(18);
    let gap = ui::sc(8);
    let btn_h = ui::sc(32);
    let top_y = pad + ui::sc(28);
    let third = (w - pad * 2 - gap * 2) / 3;
    let providers = [
        RECT { left: pad, top: top_y, right: pad + third, bottom: top_y + ui::sc(30) },
        RECT { left: pad + third + gap, top: top_y, right: pad + third * 2 + gap, bottom: top_y + ui::sc(30) },
        RECT { left: pad + (third + gap) * 2, top: top_y, right: w - pad, bottom: top_y + ui::sc(30) },
    ];
    let install = RECT { left: pad, top: top_y, right: w - pad, bottom: top_y + ui::sc(34) };
    let remotes_row = RECT { left: pad, top: providers[0].bottom + ui::sc(10), right: w - pad, bottom: providers[0].bottom + ui::sc(38) };
    let up_btn = RECT { left: pad, top: remotes_row.bottom + ui::sc(8), right: pad + ui::sc(92), bottom: remotes_row.bottom + ui::sc(32) };
    let btn_y = h - pad - btn_h;
    let close = RECT { left: w - pad - ui::sc(92), top: btn_y, right: w - pad, bottom: btn_y + btn_h };
    let refresh = RECT { left: close.left - gap - ui::sc(96), top: btn_y, right: close.left - gap, bottom: btn_y + btn_h };
    let download = RECT { left: pad, top: btn_y, right: pad + ui::sc(168), bottom: btn_y + btn_h };
    let disconnect = RECT { left: download.right + gap, top: btn_y, right: download.right + gap + ui::sc(112), bottom: btn_y + btn_h };
    let list = RECT { left: pad, top: up_btn.bottom + ui::sc(8), right: w - pad, bottom: btn_y - ui::sc(28) };
    Lay { install, providers, remotes_row, up_btn, list, download, disconnect, refresh, close }
}
