//! Preview/dry-run planner for Smart File Organizer (pure logic, no disk writes).

use super::rules::{RuleOptions, target_subfolder};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A candidate file found directly inside the target directory.
#[derive(Clone, Debug)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
}

/// One planned move operation shown in the preview list before anything is touched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveItem {
    pub from: PathBuf,
    pub to: PathBuf,
    pub file_name: String,
    pub rel_dest: String,
    pub category: String,
}

/// Protects WinRust binaries and the currently running executable from ever being swept.
fn is_protected_exe(name: &str, current_exe_name: Option<&str>) -> bool {
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "rust-explorer.exe" | "topbar.exe" | "rust-settings.exe" | "rtaskmgr-win32.exe"
            | "plugin-launcher.exe" | "winrust.exe" | "fo-gui.exe" | "fo-cli.exe"
    ) {
        return true;
    }
    current_exe_name.is_some_and(|cur| lower == cur.to_ascii_lowercase())
}

/// Splits a filename into `(stem, ext_with_dot)` while preserving dotfiles.
fn split_stem_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(pos) if pos > 0 => (&name[..pos], &name[pos..]),
        _ => (name, ""),
    }
}

/// Computes a collision-free destination path using `stem (n).ext`.
fn unique_dest(dest_dir: &Path, name: &str, reserved: &mut HashSet<String>, exists: impl Fn(&Path) -> bool) -> (PathBuf, String) {
    let mut candidate = dest_dir.join(name);
    let mut final_name = name.to_string();
    let key = |p: &Path| p.to_string_lossy().to_ascii_lowercase();
    if !reserved.contains(&key(&candidate)) && !exists(&candidate) {
        reserved.insert(key(&candidate));
        return (candidate, final_name);
    }
    let (stem, ext) = split_stem_ext(name);
    for n in 1..10_000u32 {
        final_name = format!("{stem} ({n}){ext}");
        candidate = dest_dir.join(&final_name);
        if !reserved.contains(&key(&candidate)) && !exists(&candidate) {
            reserved.insert(key(&candidate));
            return (candidate, final_name);
        }
    }
    reserved.insert(key(&candidate));
    (candidate, final_name)
}

/// Builds a dry-run move plan for files in `dir`. Hidden/system files and protected executables are skipped.
pub fn build_plan(
    dir: &Path,
    entries: &[FileEntry],
    opts: RuleOptions,
    current_exe_name: Option<&str>,
    exists: impl Fn(&Path) -> bool,
) -> Vec<MoveItem> {
    let mut reserved = HashSet::new();
    let mut items = Vec::new();
    for e in entries {
        if e.hidden || is_protected_exe(&e.name, current_exe_name) {
            continue;
        }
        let lower = e.name.to_ascii_lowercase();
        if lower == "desktop.ini" || lower == "thumbs.db" {
            continue;
        }
        let sub = target_subfolder(&e.name, e.size, e.modified, opts);
        let dest_dir = dir.join(&sub);
        let (to, final_name) = unique_dest(&dest_dir, &e.name, &mut reserved, &exists);
        if to == e.path {
            continue;
        }
        let category = sub.split('\\').next().unwrap_or(&sub).to_string();
        items.push(MoveItem {
            from: e.path.clone(),
            to,
            file_name: e.name.clone(),
            rel_dest: format!("{sub}\\{final_name}"),
            category,
        });
    }
    items.sort_by(|a, b| a.rel_dest.to_ascii_lowercase().cmp(&b.rel_dest.to_ascii_lowercase()));
    items
}

/// Reads top-level regular files directly inside `dir` (never recurses into subfolders).
pub fn read_entries(dir: &Path) -> std::io::Result<Vec<FileEntry>> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let Ok(entry) = entry else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let attrs = meta.file_attributes();
        out.push(FileEntry {
            path: entry.path(),
            name: entry.file_name().to_string_lossy().into_owned(),
            size: meta.len(),
            modified: meta.modified().ok(),
            hidden: (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_hidden_system_and_protected_exes_and_resolves_conflicts() {
        let dir = Path::new(r"C:\Test");
        let entries = vec![
            FileEntry { path: dir.join("photo.png"), name: "photo.png".into(), size: 10, modified: None, hidden: false },
            FileEntry { path: dir.join("desktop.ini"), name: "desktop.ini".into(), size: 10, modified: None, hidden: false },
            FileEntry { path: dir.join("secret.txt"), name: "secret.txt".into(), size: 10, modified: None, hidden: true },
            FileEntry { path: dir.join("rust-explorer.exe"), name: "rust-explorer.exe".into(), size: 10, modified: None, hidden: false },
        ];
        let plan = build_plan(dir, &entries, RuleOptions::default(), Some("custom.exe"), |p| {
            p == dir.join(r"Images\photo.png")
        });
        assert_eq!(plan.len(), 1);
        assert_eq!(plan[0].rel_dest, r"Images\photo (1).png");
        assert_eq!(plan[0].to, dir.join(r"Images\photo (1).png"));
    }
}
