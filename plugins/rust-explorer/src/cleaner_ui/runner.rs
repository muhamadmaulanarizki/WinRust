//! Background runner calling `debloat.exe clean` and `debloat.exe regclean`.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Locates `debloat.exe` in standard WinRust locations.
pub fn find_debloat() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("debloat.exe"));
        }
    }
    candidates.push(PathBuf::from(r"C:\Program Files\debloat\debloat.exe"));
    candidates.push(PathBuf::from(r"C:\Program Files\rtaskmgr\debloat.exe"));
    candidates.into_iter().find(|p| p.is_file())
}

/// Runs `debloat.exe` with `args` silently and returns `(summary, detail_lines)`.
pub fn parse_output(stdout: &str) -> (String, Vec<String>) {
    let mut summary = String::new();
    let mut items = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if summary.is_empty() {
            summary = trimmed.to_string();
        } else if !trimmed.starts_with("Dry run only.") {
            items.push(trimmed.to_string());
        }
    }
    (summary, items)
}

pub fn run_debloat(exe: &Path, args: &[&str]) -> Result<(String, Vec<String>), String> {
    let out = Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if !out.status.success() && stdout.trim().is_empty() {
        return Err(stderr.trim().to_string());
    }
    Ok(parse_output(&stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_debloat_clean_output() {
        let sample = "Junk Cleaner: 2 finding(s), 1.5 MB total in C:\\Temp\n  [Temp          ]    1.5 MB  C:\\Temp\\a.tmp\nDry run only. Re-run with --execute.\n";
        let (summary, lines) = parse_output(sample);
        assert!(summary.contains("2 finding(s)"));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("a.tmp"));
    }
}
