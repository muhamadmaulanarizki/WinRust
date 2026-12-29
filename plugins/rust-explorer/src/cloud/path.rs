//! Pure virtual path helpers for browsing cloud remotes inside the main Rust Explorer window.
//! Format: `::winrust-cloud:<remote>` or `::winrust-cloud:<remote>/<subpath>` (accepts `/` or `\`).

use std::path::{Path, PathBuf};

/// Prefix for sidebar entries and explorer virtual paths representing connected cloud remotes.
pub(crate) const REMOTE_PREFIX: &str = "::winrust-cloud:";

/// Builds a virtual cloud path for `remote` and optional `subpath`.
#[allow(dead_code)]
pub(crate) fn cloud_path(remote: &str, subpath: &str) -> PathBuf {
    let sub = subpath.replace('\\', "/");
    let sub = sub.trim_matches('/');
    if sub.is_empty() {
        PathBuf::from(format!("{REMOTE_PREFIX}{remote}"))
    } else {
        PathBuf::from(format!("{REMOTE_PREFIX}{remote}/{sub}"))
    }
}

/// Parses a virtual cloud path into `(remote, subpath)`.
pub(crate) fn split_cloud(path: &Path) -> Option<(String, String)> {
    let raw = path.to_str()?;
    let rest = raw.strip_prefix(REMOTE_PREFIX)?;
    let normalized = rest.replace('\\', "/");
    let trimmed = normalized.trim_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.split_once('/') {
        Some((remote, sub)) if !remote.is_empty() => Some((remote.to_string(), sub.trim_matches('/').to_string())),
        Some(_) => None,
        None => Some((trimmed.to_string(), String::new())),
    }
}

pub(crate) fn is_cloud(path: &Path) -> bool {
    split_cloud(path).is_some()
}

/// Parent virtual path (inside the remote), or `None` when already at the remote root.
pub(crate) fn cloud_parent(path: &Path) -> Option<PathBuf> {
    let (remote, sub) = split_cloud(path)?;
    if sub.is_empty() {
        return None;
    }
    let parent = sub.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    Some(cloud_path(&remote, parent))
}

/// Friendly address-bar string: `Cloud:\Gdrive Personal\Work\2026`.
pub(crate) fn cloud_address(path: &Path) -> Option<String> {
    let (remote, sub) = split_cloud(path)?;
    if sub.is_empty() {
        Some(format!(r"Cloud:\{remote}"))
    } else {
        Some(format!(r"Cloud:\{remote}\{}", sub.replace('/', "\\")))
    }
}

/// Short label for tab title / breadcrumb.
pub(crate) fn cloud_label(path: &Path) -> Option<String> {
    let (remote, sub) = split_cloud(path)?;
    if sub.is_empty() {
        Some(remote)
    } else {
        Some(sub.rsplit('/').next().unwrap_or(&remote).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_formats_cloud_paths_with_spaces_and_backslashes() {
        let root = cloud_path("Gdrive Personal", "");
        assert_eq!(split_cloud(&root), Some(("Gdrive Personal".into(), String::new())));
        assert_eq!(cloud_address(&root).as_deref(), Some(r"Cloud:\Gdrive Personal"));
        assert_eq!(cloud_parent(&root), None);
        assert_eq!(cloud_label(&root).as_deref(), Some("Gdrive Personal"));

        // Simulates `dir.join(name)` on Windows using `\`
        let child = root.join("Work").join("2026");
        assert_eq!(split_cloud(&child), Some(("Gdrive Personal".into(), "Work/2026".into())));
        assert_eq!(cloud_address(&child).as_deref(), Some(r"Cloud:\Gdrive Personal\Work\2026"));
        assert_eq!(cloud_parent(&child), Some(cloud_path("Gdrive Personal", "Work")));
        assert_eq!(cloud_label(&child).as_deref(), Some("2026"));
        assert!(!is_cloud(Path::new(r"C:\Users")));
    }
}
