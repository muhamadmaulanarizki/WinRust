//! Lightweight `rclone` CLI wrapper for Cloud Hub (zero extra Cargo deps).

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// One entry returned by `rclone lsf`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Supported cloud providers for 1-click browser OAuth setup.
#[derive(Clone, Copy, Debug)]
pub struct Provider {
    pub id: &'static str,
    pub label: &'static str,
    pub default_alias: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "drive", label: "Google Drive", default_alias: "gdrive" },
    Provider { id: "onedrive", label: "OneDrive", default_alias: "onedrive" },
    Provider { id: "dropbox", label: "Dropbox", default_alias: "dropbox" },
];

/// Location where 1-click install stores `rclone.exe`.
pub fn managed_rclone_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("WinRust").join("tools").join("rclone.exe"))
}

/// Locates `rclone.exe` beside `rust-explorer.exe`, in WinRust tools, or on `PATH`.
pub fn find_rclone() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let beside = dir.join("rclone.exe");
            if beside.is_file() {
                return Some(beside);
            }
        }
    }
    if let Some(managed) = managed_rclone_path() {
        if managed.is_file() {
            return Some(managed);
        }
    }
    let out = Command::new("where").arg("rclone").creation_flags(CREATE_NO_WINDOW).output().ok()?;
    if out.status.success() {
        let first = String::from_utf8_lossy(&out.stdout).lines().next()?.trim().to_string();
        let p = PathBuf::from(first);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Parses `rclone listremotes` output into clean remote names (without trailing `:`).
pub fn parse_remotes(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.trim_end_matches(':').to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// Parses `rclone lsf --format "ps" --separator "\t"` output.
pub fn parse_lsf(stdout: &str) -> Vec<RemoteEntry> {
    let mut out = Vec::new();
    for line in stdout.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let mut parts = line.splitn(2, '\t');
        let raw_name = parts.next().unwrap_or("").trim();
        if raw_name.is_empty() {
            continue;
        }
        let is_dir = raw_name.ends_with('/');
        let name = raw_name.trim_end_matches('/').to_string();
        let size = parts.next().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
        out.push(RemoteEntry { name, is_dir, size });
    }
    out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())));
    out
}

/// Joins remote name and subpath into `remote:sub/path`.
pub fn remote_spec(remote: &str, subpath: &str) -> String {
    let trimmed = subpath.trim_matches('/');
    if trimmed.is_empty() {
        format!("{remote}:")
    } else {
        format!("{remote}:{trimmed}")
    }
}

/// Lists configured rclone remotes.
pub fn list_remotes(rclone: &Path) -> Result<Vec<String>, String> {
    let out = Command::new(rclone)
        .arg("listremotes")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(parse_remotes(&String::from_utf8_lossy(&out.stdout)))
}

/// Lists files and folders at `remote:subpath`.
pub fn list_files(rclone: &Path, remote: &str, subpath: &str) -> Result<Vec<RemoteEntry>, String> {
    let spec = remote_spec(remote, subpath);
    let out = Command::new(rclone)
        .args(["lsf", "--format", "ps", "--separator", "\t", "--contimeout", "5s", "--timeout", "10s", "--retries", "1", "--low-level-retries", "1", &spec])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(parse_lsf(&String::from_utf8_lossy(&out.stdout)))
}

/// Launches `rclone config create <alias> <provider>` so the user can complete browser OAuth.
pub fn connect_provider(rclone: &Path, provider: Provider) -> Result<(), String> {
    let remotes = list_remotes(rclone).unwrap_or_default();
    let mut alias = provider.default_alias.to_string();
    let mut n = 2u32;
    while remotes.iter().any(|r| r.eq_ignore_ascii_case(&alias)) {
        alias = format!("{}{n}", provider.default_alias);
        n += 1;
    }
    let status = Command::new(rclone)
        .args(["config", "create", &alias, provider.id])
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("rclone exited with {status}"));
    }
    Ok(())
}

/// Deletes a configured `rclone` remote (`rclone config delete <name>`).
pub fn delete_remote(rclone: &Path, name: &str) -> Result<(), String> {
    let out = Command::new(rclone)
        .args(["config", "delete", name])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

/// Copies a remote file or folder into `dest_dir`.
pub fn download_entry(rclone: &Path, remote: &str, subpath: &str, entry: &RemoteEntry, dest_dir: &Path) -> Result<(), String> {
    let rel = if subpath.is_empty() { entry.name.clone() } else { format!("{}/{}", subpath.trim_matches('/'), entry.name) };
    let spec = remote_spec(remote, &rel);
    let target = if entry.is_dir { dest_dir.join(&entry.name) } else { dest_dir.to_path_buf() };
    let out = Command::new(rclone)
        .args(["copy", &spec])
        .arg(&target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}

/// Downloads the official `rclone` Windows amd64 binary into `%LOCALAPPDATA%\WinRust\tools\rclone.exe`.
pub fn install_rclone() -> Result<PathBuf, String> {
    let dest = managed_rclone_path().ok_or_else(|| "LOCALAPPDATA missing".to_string())?;
    let dir = dest.parent().ok_or_else(|| "invalid destination".to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let zip = dir.join("rclone.zip");
    let script = format!(
        "$ErrorActionPreference='Stop'; \
         $u='https://downloads.rclone.org/rclone-current-windows-amd64.zip'; \
         Invoke-WebRequest -Uri $u -OutFile '{}'; \
         $tmp='{}'; if (Test-Path $tmp) {{ Remove-Item -Recurse -Force $tmp }}; \
         Expand-Archive -Path '{}' -DestinationPath $tmp -Force; \
         $exe = Get-ChildItem -Path $tmp -Recurse -Filter rclone.exe | Select-Object -First 1; \
         if (-not $exe) {{ throw 'rclone.exe not found in archive' }}; \
         Copy-Item -Force $exe.FullName '{}'; \
         Remove-Item -Recurse -Force $tmp; Remove-Item -Force '{}'",
        zip.display(),
        dir.join("_extract").display(),
        zip.display(),
        dest.display(),
        zip.display()
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    if !dest.is_file() {
        return Err("rclone.exe missing after install".into());
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_remotes_and_lsf_entries() {
        assert_eq!(parse_remotes("gdrive:\nonedrive:\n\n"), vec!["gdrive", "onedrive"]);
        let lsf = "notes.txt\t42\nPhotos/\t-1\narchive.zip\t1024\n";
        let entries = parse_lsf(lsf);
        assert_eq!(entries.len(), 3);
        assert!(entries[0].is_dir && entries[0].name == "Photos");
        assert!(!entries[1].is_dir && entries[1].name == "archive.zip" && entries[1].size == 1024);
        assert_eq!(remote_spec("gdrive", "Work/Docs"), "gdrive:Work/Docs");
        assert_eq!(remote_spec("gdrive", ""), "gdrive:");
    }
}
