//! Safe Recycle Bin executor for Junk Cleaner (never performs permanent delete).

use super::JunkFinding;
use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct CleanResult {
    pub removed: usize,
    pub failed: usize,
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Moves every finding to the Windows Recycle Bin using `Microsoft.VisualBasic.FileIO.FileSystem`.
pub fn send_to_recycle_bin(findings: &[JunkFinding]) -> CleanResult {
    let mut result = CleanResult { removed: 0, failed: 0 };
    if findings.is_empty() {
        return result;
    }
    for item in findings {
        let p = ps_quote(&item.path.to_string_lossy());
        let call = if item.is_dir {
            format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory({p}, 'OnlyErrorDialogs', 'SendToRecycleBin')")
        } else {
            format!("Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile({p}, 'OnlyErrorDialogs', 'SendToRecycleBin')")
        };
        let ok = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &call])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            result.removed += 1;
        } else {
            result.failed += 1;
        }
    }
    result
}
