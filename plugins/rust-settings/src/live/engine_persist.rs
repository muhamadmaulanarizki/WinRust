//! Persists the last-selected Wallpaper Engine wallpaper per monitor in `%APPDATA%\WinRust\wallpaper-engine.txt`
//! and replays it via `rust-settings.exe --restore-wall` at sign-in so restarts keep the chosen wallpaper.
use super::{RUN, RUN_NAME, engine};
use crate::sys;
use std::{fs, os::windows::process::CommandExt, path::PathBuf, process::Command};

const NO_WINDOW: u32 = 0x0800_0000;

pub fn state_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"WinRust\wallpaper-engine.txt"))
}

pub fn encode(entries: &[(usize, String)]) -> String {
    let mut out = String::new();
    for (m, file) in entries {
        out.push_str(&format!("{m}\t{file}\n"));
    }
    out
}

pub fn decode(text: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for line in text.lines() {
        let Some((m_str, file)) = line.split_once('\t') else { continue };
        let Ok(m) = m_str.trim().parse::<usize>() else { continue };
        let file = file.trim();
        if file.is_empty() {
            continue;
        }
        if let Some(pos) = out.iter().position(|(em, _)| *em == m) {
            out[pos].1 = file.to_string();
        } else {
            out.push((m, file.to_string()));
        }
    }
    out.sort_by_key(|(m, _)| *m);
    out
}

pub fn apply_update(mut entries: Vec<(usize, String)>, monitors: &[usize], video: Option<&str>) -> Vec<(usize, String)> {
    entries.retain(|(m, _)| !monitors.contains(m));
    if let Some(v) = video {
        let v = v.trim();
        if !v.is_empty() {
            for &m in monitors {
                entries.push((m, v.to_string()));
            }
        }
    }
    entries.sort_by_key(|(m, _)| *m);
    entries
}

pub fn load() -> Vec<(usize, String)> {
    state_path().and_then(|p| fs::read_to_string(p).ok()).map(|s| decode(&s)).unwrap_or_default()
}

pub fn save(entries: &[(usize, String)]) {
    let Some(path) = state_path() else { return };
    if entries.is_empty() {
        let _ = fs::remove_file(&path);
        sys::set_hkcu_string(RUN, RUN_NAME, "");
        return;
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::write(&path, encode(entries)).is_ok()
        && let Ok(exe) = std::env::current_exe()
    {
        sys::set_hkcu_string(RUN, RUN_NAME, &format!("\"{}\" --restore-wall", exe.display()));
    }
}

pub fn record(monitors: &[usize], video: Option<&str>) {
    let updated = apply_update(load(), monitors, video);
    save(&updated);
}

/// CLI entrypoint (`rust-settings.exe --restore-wall`): starts Wallpaper Engine if needed and replays saved monitors.
pub fn restore_last() {
    let entries: Vec<(usize, String)> = load()
        .into_iter()
        .filter(|(_, f)| PathBuf::from(f.replace('/', r"\")).exists())
        .collect();
    if entries.is_empty() {
        return;
    }
    let Some(exe) = engine() else { return };
    let running = || ["wallpaper64.exe", "wallpaper32.exe"].iter().any(|n| !winrust_common::proc::pids(n).is_empty());
    if !running() {
        let _ = Command::new(&exe).creation_flags(NO_WINDOW).spawn();
        let started = (0..40).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(500));
            running()
        });
        if !started {
            return;
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    for (m, file) in entries {
        let m = m.to_string();
        let _ = Command::new(&exe).args(["-control", "openWallpaper", "-file", &file, "-monitor", &m]).creation_flags(NO_WINDOW).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrips_and_deduplicates_monitors() {
        let raw = "1\tC:\\b.mp4\nbadline\n0\tC:\\a.mp4\n1\tC:\\c.mp4\n2\t   \n";
        let got = decode(raw);
        assert_eq!(got, vec![(0, r"C:\a.mp4".into()), (1, r"C:\c.mp4".into())]);
        assert_eq!(decode(&encode(&got)), got);
    }

    #[test]
    fn apply_update_replaces_and_clears_selected_monitors() {
        let init = vec![(0, r"C:\a.mp4".into()), (1, r"C:\b.mp4".into())];
        let upd = apply_update(init, &[1], Some(r"C:\c.mp4"));
        assert_eq!(upd, vec![(0, r"C:\a.mp4".into()), (1, r"C:\c.mp4".into())]);
        let cleared = apply_update(upd, &[0, 1], None);
        assert!(cleared.is_empty());
    }
}
