//! HKCU-only stale registry entry scanner (`MuiCache` and `Run` startup keys).

use super::{RegCategory, RegFinding};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
pub const MUI_KEY: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";

/// Extracts a candidate `.exe` path from a registry command string or MuiCache value name.
pub fn extract_exe_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        let candidate = rest[..end].trim();
        return candidate.to_ascii_lowercase().ends_with(".exe").then(|| candidate.to_string());
    }
    let lower = trimmed.to_ascii_lowercase();
    let idx = lower.find(".exe")?;
    let candidate = trimmed[..idx + 4].trim();
    if candidate.contains(':') { Some(candidate.to_string()) } else { None }
}

/// Parses `reg query <key>` output into `(value_name, data)` tuples.
pub fn parse_reg_query_values(stdout: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("HKEY_") {
            continue;
        }
        let mut parts = trimmed.split("    ").filter(|s| !s.is_empty());
        let (Some(name), Some(kind), Some(data)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        if kind.starts_with("REG_") {
            out.push((name.trim().to_string(), data.trim().to_string()));
        }
    }
    out
}

fn query_key(key: &str) -> Vec<(String, String)> {
    let Ok(out) = Command::new("reg").args(["query", key]).creation_flags(CREATE_NO_WINDOW).output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_reg_query_values(&String::from_utf8_lossy(&out.stdout))
}

fn is_missing_local_exe(exe: &str) -> bool {
    let lower = exe.to_ascii_lowercase();
    // Skip system/environment paths that may resolve outside direct filesystem checks.
    if lower.contains('%') || lower.starts_with(r"c:\windows\") {
        return false;
    }
    let p = Path::new(exe);
    p.is_absolute() && !p.exists()
}

/// Scans HKCU `Run` and `MuiCache` for references to `.exe` files that no longer exist.
pub fn scan_hkcu() -> Vec<RegFinding> {
    let mut out = Vec::new();
    for (name, data) in query_key(RUN_KEY) {
        if let Some(exe) = extract_exe_path(&data) {
            if is_missing_local_exe(&exe) {
                out.push(RegFinding { category: RegCategory::Startup, key: RUN_KEY.into(), value_name: name, target: exe });
            }
        }
    }
    for (name, _data) in query_key(MUI_KEY) {
        if let Some(exe) = extract_exe_path(&name) {
            if is_missing_local_exe(&exe) {
                out.push(RegFinding { category: RegCategory::MuiCache, key: MUI_KEY.into(), value_name: name, target: exe });
            }
        }
    }
    out
}
