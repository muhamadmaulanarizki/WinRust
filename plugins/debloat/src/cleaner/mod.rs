//! Safe Junk Cleaner for `debloat` (temp, logs, cache, empty dirs, build artifacts).
//! Default is dry-run preview; `--execute` moves items to the Recycle Bin (never permanent delete).

mod exec;
mod scan;

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JunkCategory {
    Temp,
    Logs,
    Cache,
    BuildArtifacts,
    EmptyDir,
}

impl JunkCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::Temp => "Temp",
            Self::Logs => "Logs",
            Self::Cache => "Cache",
            Self::BuildArtifacts => "BuildArtifacts",
            Self::EmptyDir => "EmptyDir",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JunkFinding {
    pub path: PathBuf,
    pub category: JunkCategory,
    pub size: u64,
    pub is_dir: bool,
}

pub fn format_bytes(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    const KB: u64 = 1024;
    if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

fn default_target() -> PathBuf {
    std::env::temp_dir()
}

/// Entry point for `debloat clean [path] [--execute]`.
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let execute = args.iter().any(|a| a == "--execute");
    let root = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(default_target);
    if !root.is_dir() {
        return Err(format!("directory not found: {}", root.display()));
    }
    if scan::is_forbidden_root(&root) {
        return Err(format!("refusing to scan protected OS directory: {}", root.display()));
    }
    let findings = scan::scan_dir(&root);
    let total: u64 = findings.iter().map(|f| f.size).sum();
    println!("Junk Cleaner: {} finding(s), {} total in {}", findings.len(), format_bytes(total), root.display());
    for f in findings.iter().take(40) {
        println!("  [{:<14}] {:>9}  {}", f.category.label(), format_bytes(f.size), f.path.display());
    }
    if findings.len() > 40 {
        println!("  ... and {} more", findings.len() - 40);
    }
    if !execute {
        println!("Dry run only. Re-run with --execute to move these items to the Recycle Bin.");
        return Ok(());
    }
    let res = exec::send_to_recycle_bin(&findings);
    println!("Moved to Recycle Bin: {}, failed: {}", res.removed, res.failed);
    if res.failed > 0 {
        return Err(format!("{} item(s) could not be moved to the Recycle Bin", res.failed));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn protects_os_roots_and_finds_junk_and_build_artifacts() {
        assert!(scan::is_forbidden_root(Path::new(r"C:\")));
        assert!(scan::is_forbidden_root(Path::new(r"C:\Windows")));
        assert!(scan::is_forbidden_root(Path::new(r"C:\Program Files")));
        assert!(!scan::is_forbidden_root(Path::new(r"C:\Users\me\Projects")));

        let root = std::env::temp_dir().join(format!("debloat-clean-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::write(root.join("node_modules").join("a.js"), b"12345").unwrap();
        std::fs::create_dir_all(root.join("empty_sub")).unwrap();
        std::fs::write(root.join("debug.log"), b"logdata").unwrap();
        std::fs::write(root.join("scratch.tmp"), b"tmp").unwrap();

        let found = scan::scan_dir(&root);
        let has = |cat: JunkCategory| found.iter().any(|f| f.category == cat);
        assert!(has(JunkCategory::BuildArtifacts));
        assert!(has(JunkCategory::EmptyDir));
        assert!(has(JunkCategory::Logs));
        assert!(has(JunkCategory::Temp));
        let _ = std::fs::remove_dir_all(&root);
    }
}
