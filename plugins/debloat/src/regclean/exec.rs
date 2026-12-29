//! Live pre-delete re-validation and HKCU registry value removal.

use super::RegFinding;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct FixResult {
    pub removed: usize,
    pub skipped: usize,
    pub failed: usize,
}

/// Removes validated HKCU findings; refuses any non-HKCU key as a hard safety invariant.
pub fn apply_fixes(findings: &[RegFinding]) -> FixResult {
    let mut res = FixResult { removed: 0, skipped: 0, failed: 0 };
    for f in findings {
        if !f.key.starts_with("HKCU\\") || Path::new(&f.target).exists() {
            res.skipped += 1;
            continue;
        }
        let ok = Command::new("reg")
            .args(["delete", &f.key, "/v", &f.value_name, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            res.removed += 1;
        } else {
            res.failed += 1;
        }
    }
    res
}
