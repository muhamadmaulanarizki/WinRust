//! Safe HKCU-only Registry Cleaner for `debloat` (mandatory `.reg` backup + 1-click restore).

mod backup;
mod exec;
mod scan;

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegCategory {
    MuiCache,
    Startup,
}

impl RegCategory {
    pub fn label(self) -> &'static str {
        match self {
            Self::MuiCache => "MuiCache",
            Self::Startup => "Startup",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegFinding {
    pub category: RegCategory,
    pub key: String,
    pub value_name: String,
    pub target: String,
}

/// Entry point for `debloat regclean [--apply | --backups | --restore <file>]`.
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("--backups") {
        let list = backup::list_backups();
        if list.is_empty() {
            println!("No registry backups found.");
        } else {
            for p in list {
                println!("{}", p.display());
            }
        }
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--restore") {
        let file = args.get(pos + 1).ok_or_else(|| "missing backup file path after --restore".to_string())?;
        backup::restore_backup(&PathBuf::from(file))?;
        println!("Restored registry backup: {file}");
        return Ok(());
    }

    let findings = scan::scan_hkcu();
    println!("Registry Cleaner (HKCU): {} stale finding(s)", findings.len());
    for f in findings.iter().take(40) {
        println!("  [{:<8}] {} -> {}", f.category.label(), f.value_name, f.target);
    }
    if findings.len() > 40 {
        println!("  ... and {} more", findings.len() - 40);
    }
    if !has("--apply") {
        println!("Dry run only. Re-run with --apply to export a .reg backup and remove stale entries.");
        return Ok(());
    }
    if findings.is_empty() {
        println!("Nothing to fix.");
        return Ok(());
    }
    let backup_file = backup::export_hkcu_backups()?;
    println!("Saved .reg backup: {}", backup_file.display());
    let res = exec::apply_fixes(&findings);
    println!("Removed: {}, skipped: {}, failed: {}", res.removed, res.skipped, res.failed);
    if res.failed > 0 {
        return Err(format!("{} registry entry(ies) failed to remove", res.failed));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_exe_targets_and_parses_reg_query_lines() {
        assert_eq!(scan::extract_exe_path(r#""C:\Foo\app.exe" --flag"#), Some(r"C:\Foo\app.exe".into()));
        assert_eq!(scan::extract_exe_path(r"C:\Bar\tool.exe /silent"), Some(r"C:\Bar\tool.exe".into()));
        assert_eq!(scan::extract_exe_path("not a path"), None);
        let sample = "\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\n    Ghost    REG_SZ    \"C:\\NoSuch\\ghost.exe\" -min\n";
        let rows = scan::parse_reg_query_values(sample);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "Ghost");
    }
}
