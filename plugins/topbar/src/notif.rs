//! Notifications under the calendar (#126): Windows keeps them; `UserNotificationListener` reads and dismisses them.
//! Uses incremental `(Id, CreationTime)` parsing, lock-free WinRT reads, pre-read WAL stamps, and coalesced retries.

use crate::notif_state::{
    CachedNote, PollOutcome, ReadStats, RetryState, Seen, Snapshot, cache_matches, fresh,
    mark_seen_in, one_line, prune_note_cache, record_seen, remember_listed, stamp,
};
pub(crate) use crate::notif_state::{quns_allows_toast, take_fresh_batch};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, atomic::{AtomicBool, AtomicUsize, Ordering::{Acquire, Relaxed, Release}}};
use std::time::Instant;
use windows::UI::Notifications::{
    KnownNotificationBindings, Management::UserNotificationListener,
    Management::UserNotificationListenerAccessStatus, NotificationKinds, UserNotification,
};

static POP_ALLOWED: AtomicBool = AtomicBool::new(false);
static LAST_ACCESS_OK: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_pop_allowed(allow: bool) { POP_ALLOWED.store(allow, Relaxed); }
pub(crate) fn watcher_active() -> bool {
    (POP_ALLOWED.load(Relaxed) || (crate::mac_dock() && crate::i18n::style::glass_cfg().bell))
        && !crate::quiet::on() && !super::FULLSCREEN.load(Relaxed)
}

#[derive(Clone, PartialEq)]
pub struct Note {
    pub id: u32,
    pub aumid: String,
    pub app: String,
    pub text: String,
}

pub const ROWS: usize = 3;
pub static LIST: Mutex<Option<Vec<Note>>> = Mutex::new(None);
pub static FRESH: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static LAST_SNAP: Mutex<Option<Snapshot>> = Mutex::new(None);
static RETRY: Mutex<RetryState> = Mutex::new(RetryState { dirty: false, first_event: None, busy_skips: 0, gap_skips: 0 });
static NOTE_CACHE: std::sync::LazyLock<Mutex<HashMap<u32, CachedNote>>> = std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

pub(crate) fn watcher_dirty() -> bool { RETRY.lock().unwrap_or_else(|e| e.into_inner()).dirty }

struct Busy(AtomicUsize);
struct BusyGuard(&'static AtomicUsize);
impl Busy {
    const fn new() -> Self { Self(AtomicUsize::new(0)) }
    fn try_enter(&'static self) -> Option<BusyGuard> {
        self.0.compare_exchange(0, 1, Acquire, Relaxed).ok()?;
        Some(BusyGuard(&self.0))
    }
    fn enter(&'static self) -> BusyGuard { self.0.fetch_add(1, Acquire); BusyGuard(&self.0) }
}
impl Drop for BusyGuard {
    fn drop(&mut self) {
        if self.0.fetch_sub(1, Release) == 1 && watcher_dirty() {
            crate::notif_watch::wake();
        }
    }
}
static BUSY: Busy = Busy::new();

fn parse_toast(n: &UserNotification, id: u32, ct: i64, stats: &mut ReadStats) -> Option<CachedNote> {
    let Ok(visual) = n.Notification().and_then(|x| x.Visual()) else { stats.drop_visual += 1; return None; };
    let Ok(binding) = visual.GetBinding(&KnownNotificationBindings::ToastGeneric().ok()?).or_else(|_| visual.Bindings().and_then(|b| b.GetAt(0))) else {
        stats.drop_binding += 1;
        return None;
    };
    let parts: Vec<String> = binding.GetTextElements().map(|els| els.into_iter().filter_map(|t| t.Text().ok().map(|s| s.to_string())).collect()).unwrap_or_default();
    let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default();
    let aumid = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|s| s.to_string()).unwrap_or_default();
    let text = one_line(&parts);
    if app.is_empty() && text.is_empty() { stats.drop_empty += 1; return None; }
    let (title, body) = crate::notify_ui::split_toast_parts(&parts);
    let time = crate::notify_ui::filetime_hms(ct);
    crate::notify_ui::record_toast_meta(id, title.clone(), body.clone(), time.clone());
    Some(CachedNote { creation_100ns: ct, note: Note { id, aumid, app, text }, title, body, time })
}

fn read(force_full: bool) -> (Option<Vec<Note>>, ReadStats) {
    let mut stats = ReadStats::default();
    let l = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => { stats.read_err_hr = Some(e.code().0 as u32); return (None, stats); }
    };
    let ok = match l.GetAccessStatus() {
        Ok(s) => s == UserNotificationListenerAccessStatus::Allowed,
        Err(e) => { stats.read_err_hr = Some(e.code().0 as u32); return (None, stats); }
    };
    LAST_ACCESS_OK.store(ok, Relaxed);
    if !ok { return (None, stats); }
    let all = match l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.join()) {
        Ok(a) => a,
        Err(e) => { stats.read_err_hr = Some(e.code().0 as u32); return (None, stats); }
    };
    let mut live_ids = HashSet::new();
    let mut notes = Vec::new();
    let mut cache = NOTE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    for n in all {
        stats.raw += 1;
        let Ok(id) = n.Id() else { stats.drop_err += 1; continue; };
        let ct = n.CreationTime().map(|dt| dt.UniversalTime).unwrap_or(0);
        live_ids.insert(id);
        if let Some(hit) = cache.get(&id) && cache_matches(hit, ct, force_full) {
            stats.cached += 1;
            crate::notify_ui::record_toast_meta(id, hit.title.clone(), hit.body.clone(), hit.time.clone());
            notes.push(hit.note.clone());
            continue;
        }
        if let Some(entry) = parse_toast(&n, id, ct, &mut stats) {
            notes.push(entry.note.clone());
            cache.insert(id, entry);
        }
    }
    prune_note_cache(&mut cache, &live_ids);
    drop(cache);
    if let Ok(fr) = FRESH.lock() { for n in fr.iter() { live_ids.insert(n.id); } }
    crate::notify_ui::prune_toast_meta(&live_ids);
    notes.reverse();
    stats.listed = notes.len();
    (Some(notes), stats)
}

fn check_due(from_event: bool) -> (bool, bool, u32) {
    let last = LAST_SNAP.lock().unwrap_or_else(|e| e.into_inner());
    match last.as_ref() {
        None => (true, false, 0),
        Some(s) if from_event => {
            let age = s.at.elapsed();
            let due = s.due_for_event(age);
            let rem = crate::notif_state::EVENT_MIN_GAP.saturating_sub(age).as_millis() as u32;
            (due, age >= crate::notif_state::RECONCILE_FLOOR, rem.max(1))
        }
        Some(s) => {
            let age = s.at.elapsed();
            (s.due(stamp(), age), age >= crate::notif_state::RECONCILE_FLOOR, 0)
        }
    }
}

/// Runs `read()` outside `LAST_SNAP` and stores the pre-read `stamp()` so mid-read WAL appends are never absorbed unseen.
fn refresh_list_inner(force: bool, from_event: bool) -> Option<ReadStats> {
    let (_, floor_due, _) = check_due(from_event);
    if !force && !from_event && !check_due(false).0 { return None; }
    let files_before = stamp();
    let (next, stats) = read(force || floor_due);
    let mut list = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let unchanged = if stats.read_err_hr.is_some() { true } else { *list == next };
    if stats.read_err_hr.is_none() { *list = next; } // preserve cached LIST across transient RPC errors
    drop(list);
    let mut last = LAST_SNAP.lock().unwrap_or_else(|e| e.into_inner());
    let delay = Snapshot::next_delay(last.as_ref(), unchanged);
    *last = Some(Snapshot { files: files_before, at: Instant::now(), delay });
    Some(stats)
}

fn remember_list() {
    if let Some(v) = LIST.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        remember_listed(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), v);
    }
}
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn run(f: Option<Box<dyn FnOnce(&UserNotificationListener) + Send>>, force: bool) {
    let Some(guard) = (if force { Some(BUSY.enter()) } else { BUSY.try_enter() }) else { return };
    crate::shared::spawn(move || {
        let _busy = guard;
        let _com = crate::notif_activate::com_guard(windows::Win32::System::Com::COINIT_MULTITHREADED);
        if let Some(f) = f && let Ok(l) = UserNotificationListener::Current() { f(&l); }
        let _ = refresh_list_inner(force, false);
        remember_list();
    });
}

pub fn refresh() { run(None, false); }
pub fn opened() { remember_list(); run(None, true); }
pub fn mark_seen(id: u32) {
    let list = LIST.lock().unwrap_or_else(|e| e.into_inner());
    mark_seen_in(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), list.as_deref(), id);
}

pub(crate) fn current_quns() -> Option<i32> {
    let mut quns = 0i32;
    (unsafe { windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut quns) } >= 0).then_some(quns)
}

pub fn welcome() -> bool { !crate::quiet::on() && quns_allows_toast(current_quns()) }

fn poll_inner(pop: bool, from_event: bool, src: &'static str, origin: Instant) -> PollOutcome {
    let (due, _, gap_rem) = check_due(from_event);
    if !due {
        if from_event {
            let earliest = RETRY.lock().unwrap_or_else(|e| e.into_inner()).defer_gap(origin);
            return PollOutcome::Deferred { retry_in_ms: gap_rem, first: earliest };
        }
        return PollOutcome::Disabled;
    }
    let Some(guard) = BUSY.try_enter() else {
        if from_event {
            let earliest = RETRY.lock().unwrap_or_else(|e| e.into_inner()).defer_busy(origin);
            return PollOutcome::Deferred { retry_in_ms: 50, first: earliest };
        }
        return PollOutcome::Disabled;
    };
    let (retry, busy_skip, gap_skip, retry_origin) = RETRY.lock().unwrap_or_else(|e| e.into_inner()).take_started();
    let origin = retry_origin.map_or(origin, |r| r.min(origin));
    let spawned = crate::shared::spawn(move || {
        let _busy = guard;
        let _com = crate::notif_activate::com_guard(windows::Win32::System::Com::COINIT_MULTITHREADED);
        let Some(stats) = refresh_list_inner(false, from_event) else { return };
        let new = LIST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|v| fresh(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), v));
        let fresh_count = new.as_ref().map_or(0, Vec::len);
        let quns_opt = current_quns();
        let quiet = crate::quiet::on();
        let allow = pop && fresh_count > 0 && !quiet && quns_allows_toast(quns_opt);
        if let Some(new) = new && allow {
            FRESH.lock().unwrap_or_else(|e| e.into_inner()).extend(take_fresh_batch(new));
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(super::BAR.load(Relaxed) as _, super::TOAST, 0, 0) };
        }
        if fresh_count > 0 || from_event || stats.drop_total() > 0 || stats.read_err_hr.is_some() {
            let tray = unsafe { super::tray::find_other("Shell_TrayWnd") };
            let tray_present = !tray.is_null();
            let tray_visible = tray_present && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(tray) != 0 };
            crate::notif_watch::write_timing_log(&crate::notif_watch::TimingMeta {
                src, delta_ms: origin.elapsed().as_millis() as u64, stats, fresh: fresh_count,
                access_ok: LAST_ACCESS_OK.load(Relaxed), tray_present, tray_visible,
                shell_explorer: super::SHELL_EXPLORER.load(Relaxed), quns: quns_opt.unwrap_or(-1),
                quiet, fullscreen: super::FULLSCREEN.load(Relaxed), pop, shown: allow, retry, busy_skip, gap_skip,
            });
        }
    });
    if spawned { PollOutcome::Started } else { PollOutcome::Disabled }
}

pub fn poll_from_watcher(first_event: Option<Instant>) -> PollOutcome {
    let pop = POP_ALLOWED.load(Relaxed);
    let mac_bell = crate::mac_dock() && crate::i18n::style::glass_cfg().bell;
    if !pop && !mac_bell { return PollOutcome::Disabled; }
    poll_inner(pop, true, "watcher", first_event.unwrap_or_else(Instant::now))
}

pub fn poll(pop: bool) {
    set_pop_allowed(pop);
    let _ = poll_inner(pop, false, "poll", Instant::now());
}

pub fn activate(id: u32) -> bool {
    crate::notif_activate::activate_sync(id)
}

pub fn dismiss(id: u32) {
    if let Some(v) = LIST.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { v.retain(|n| n.id != id); }
    record_seen(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), &[id]);
    run(Some(Box::new(move |l| _ = l.RemoveNotification(id))), true);
}

pub fn clear() {
    let ids: Vec<u32> = LIST.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map(|v| v.drain(..).map(|n| n.id).collect()).unwrap_or_default();
    record_seen(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()), &ids);
    run(Some(Box::new(move |l| {
        let _ = l.ClearNotifications();
        for id in ids { let _ = l.RemoveNotification(id); }
    })), true);
}

#[cfg(test)]
mod tests {
    use super::Busy;

    #[test]
    fn busy_tracks_ticks_forced_jobs_and_dropped_workers() {
        static B: Busy = Busy::new();
        let tick = B.try_enter().unwrap();
        assert!(B.try_enter().is_none());
        let forced = B.enter();
        drop(tick);
        assert!(B.try_enter().is_none());
        drop(forced);
        assert!(B.try_enter().is_some());
    }
}
