//! Smart categorization rules ported from FileOrganizer's `fo-core/src/rules.rs` (pure, zero extra deps).

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Options controlling how files are categorized during an organize pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuleOptions {
    /// Put organized files inside a `YYYY-MM` subfolder based on last-modified time.
    pub date_subfolders: bool,
    /// Move files at or above `LARGE_FILE_BYTES` into `Large_Files`.
    pub isolate_large: bool,
}

impl Default for RuleOptions {
    fn default() -> Self {
        Self { date_subfolders: false, isolate_large: true }
    }
}

/// Threshold for `Large_Files` isolation (100 MB).
pub const LARGE_FILE_BYTES: u64 = 100 * 1024 * 1024;

/// Map a lowercase file extension to a destination category folder name.
pub fn category_for_ext(ext: &str) -> &'static str {
    match ext {
        // Images
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "heic" | "heif" | "ico" | "avif" | "svg" => "Images",
        // Videos
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg" => "Videos",
        // Audio
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "m4a" | "wma" | "opus" => "Audio",
        // Documents
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "epub" | "tex" | "log" => "Documents",
        // Spreadsheets
        "xls" | "xlsx" | "csv" | "ods" | "tsv" => "Spreadsheets",
        // Presentations
        "ppt" | "pptx" | "odp" | "key" => "Presentations",
        // Archives
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "zst" | "iso" => "Archives",
        // Installers
        "msi" | "msix" | "appx" | "appxbundle" | "exe" | "dmg" | "deb" | "rpm" => "Installers",
        // Code & Config
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "php" | "go" | "java" | "kt" | "cs" | "c" | "cpp" | "h" | "hpp"
        | "html" | "css" | "scss" | "json" | "toml" | "yaml" | "yml" | "xml" | "sql" | "sh" | "ps1" | "bat" | "cmd" => "Code",
        // Design
        "psd" | "ai" | "fig" | "sketch" | "xd" | "blend" | "fbx" | "obj" | "stl" => "Design",
        // Fonts
        "ttf" | "otf" | "woff" | "woff2" => "Fonts",
        _ => "Other",
    }
}

/// Optional high-priority keyword override (matches filename stem case-insensitively).
pub fn category_for_name(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    if lower.contains("invoice") || lower.contains("kwitansi") || lower.contains("receipt") || lower.contains("faktur") {
        return Some("Finance");
    }
    if lower.contains("screenshot") || lower.contains("screen shot") || lower.contains("tangkapan") {
        return Some("Screenshots");
    }
    None
}

/// Returns the destination relative subfolder (e.g. `Images` or `Images/2026-12`) for a file.
pub fn target_subfolder(file_name: &str, size: u64, modified: Option<SystemTime>, opts: RuleOptions) -> String {
    let category = if opts.isolate_large && size >= LARGE_FILE_BYTES {
        "Large_Files"
    } else if let Some(kw) = category_for_name(file_name) {
        kw
    } else {
        let ext = Path::new(file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        category_for_ext(&ext)
    };
    if opts.date_subfolders {
        if let Some(ym) = modified.and_then(format_year_month) {
            return format!("{category}\\{ym}");
        }
    }
    category.to_string()
}

/// Formats a `SystemTime` as UTC `YYYY-MM` without pulling in a date crate.
pub fn format_year_month(t: SystemTime) -> Option<String> {
    let secs = t.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let days = (secs / 86_400) as i64;
    let (year, month, _) = civil_from_days(days);
    Some(format!("{year:04}-{month:02}"))
}

/// Howard Hinnant's `civil_from_days` algorithm (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn categorizes_by_keyword_size_and_extension() {
        let opts = RuleOptions::default();
        assert_eq!(target_subfolder("invoice_2026.pdf", 1024, None, opts), "Finance");
        assert_eq!(target_subfolder("Screenshot 2026-12.png", 1024, None, opts), "Screenshots");
        assert_eq!(target_subfolder("movie.mkv", LARGE_FILE_BYTES, None, opts), "Large_Files");
        assert_eq!(target_subfolder("photo.JPG", 2048, None, opts), "Images");
        assert_eq!(target_subfolder("archive.7z", 2048, None, opts), "Archives");
        assert_eq!(target_subfolder("mystery.xyz", 2048, None, opts), "Other");
    }

    #[test]
    fn formats_date_subfolder_when_enabled() {
        let opts = RuleOptions { date_subfolders: true, isolate_large: true };
        // 2026-12-01T00:00:00Z = 1796083200s
        let ts = UNIX_EPOCH + Duration::from_secs(1_796_083_200);
        assert_eq!(target_subfolder("notes.txt", 10, Some(ts), opts), "Documents\\2026-12");
    }
}
