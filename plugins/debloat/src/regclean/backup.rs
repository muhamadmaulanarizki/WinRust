//! Mandatory `.reg` backup export and 1-click restore for Safe Registry Cleaner.

use super::scan::{MUI_KEY, RUN_KEY};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn backup_dir() -> Result<PathBuf, String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or_else(|| "LOCALAPPDATA missing".to_string())?;
    Ok(PathBuf::from(local).join("WinRust").join("registry-backups"))
}

/// Exports the two HKCU keys touched by `regclean` into a single combined `.reg` backup file.
pub fn export_hkcu_backups() -> Result<PathBuf, String> {
    let dir = backup_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let out_path = dir.join(format!("regbackup-{ts}.reg"));
    let mut combined = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    for (idx, key) in [RUN_KEY, MUI_KEY].iter().enumerate() {
        let tmp = dir.join(format!("_tmp-{ts}-{idx}.reg"));
        let status = Command::new("reg")
            .args(["export", key])
            .arg(&tmp)
            .arg("/y")
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            if let Ok(bytes) = fs::read(&tmp) {
                let text = if bytes.starts_with(&[0xFF, 0xFE]) {
                    let u16s: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                    String::from_utf16_lossy(&u16s)
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                for line in text.lines().skip(1) {
                    combined.push_str(line);
                    combined.push_str("\r\n");
                }
            }
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(&out_path, combined).map_err(|e| e.to_string())?;
    Ok(out_path)
}

pub fn list_backups() -> Vec<PathBuf> {
    let Ok(dir) = backup_dir() else { return Vec::new() };
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("reg")))
        .collect();
    files.sort();
    files.reverse();
    files
}

pub fn restore_backup(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("backup file not found: {}", path.display()));
    }
    let out = Command::new("reg")
        .args(["import"])
        .arg(path)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}
