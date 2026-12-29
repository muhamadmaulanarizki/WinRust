//! Persistent Undo Journal for Smart File Organizer (`%APPDATA%\WinRust\organize-journal.tsv`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One completed file move recorded for undo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveRecord {
    pub from: PathBuf,
    pub to: PathBuf,
}

/// A batch of moves produced by one "Organize" click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub timestamp: u64,
    pub dir: PathBuf,
    pub moves: Vec<MoveRecord>,
}

const MAX_BATCHES: usize = 20;

fn journal_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("WinRust").join("organize-journal.tsv"))
}

fn escape(s: &str) -> String {
    s.replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => { out.push('\\'); out.push(other); }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Serializes batches to a compact, human-readable TSV format.
pub fn encode(batches: &[Batch]) -> String {
    let mut out = String::new();
    for b in batches {
        out.push_str(&format!("BATCH\t{}\t{}\n", b.timestamp, escape(&b.dir.to_string_lossy())));
        for m in &b.moves {
            out.push_str(&format!("MOVE\t{}\t{}\n", escape(&m.from.to_string_lossy()), escape(&m.to.to_string_lossy())));
        }
    }
    out
}

/// Parses batches back from TSV text, ignoring malformed lines.
pub fn decode(text: &str) -> Vec<Batch> {
    let mut batches: Vec<Batch> = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("BATCH"), Some(ts), Some(dir)) => {
                if let Ok(timestamp) = ts.parse::<u64>() {
                    batches.push(Batch { timestamp, dir: PathBuf::from(unescape(dir)), moves: Vec::new() });
                }
            }
            (Some("MOVE"), Some(from), Some(to)) => {
                if let Some(last) = batches.last_mut() {
                    last.moves.push(MoveRecord { from: PathBuf::from(unescape(from)), to: PathBuf::from(unescape(to)) });
                }
            }
            _ => {}
        }
    }
    batches
}

pub fn load() -> Vec<Batch> {
    let Some(path) = journal_path() else { return Vec::new() };
    fs::read_to_string(path).map(|t| decode(&t)).unwrap_or_default()
}

pub fn save(batches: &[Batch]) -> std::io::Result<()> {
    let Some(path) = journal_path() else { return Ok(()) };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let start = batches.len().saturating_sub(MAX_BATCHES);
    fs::write(path, encode(&batches[start..]))
}

pub fn record_batch(dir: &Path, moves: Vec<MoveRecord>) -> std::io::Result<()> {
    if moves.is_empty() {
        return Ok(());
    }
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut batches = load();
    batches.push(Batch { timestamp, dir: dir.to_path_buf(), moves });
    save(&batches)
}

pub fn has_batch_for(dir: &Path) -> bool {
    let key = dir.to_string_lossy().to_ascii_lowercase();
    load().iter().any(|b| b.dir.to_string_lossy().to_ascii_lowercase() == key && !b.moves.is_empty())
}

pub fn pop_batch_for(dir: &Path) -> Option<Batch> {
    let key = dir.to_string_lossy().to_ascii_lowercase();
    let mut batches = load();
    let pos = batches.iter().rposition(|b| b.dir.to_string_lossy().to_ascii_lowercase() == key && !b.moves.is_empty())?;
    let batch = batches.remove(pos);
    let _ = save(&batches);
    Some(batch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_batches_and_preserves_order() {
        let batches = vec![
            Batch {
                timestamp: 1_798_000_000,
                dir: PathBuf::from(r"C:\Users\me\Downloads"),
                moves: vec![
                    MoveRecord { from: PathBuf::from(r"C:\Users\me\Downloads\a.png"), to: PathBuf::from(r"C:\Users\me\Downloads\Images\a.png") },
                    MoveRecord { from: PathBuf::from(r"C:\Users\me\Downloads\b.pdf"), to: PathBuf::from(r"C:\Users\me\Downloads\Documents\b.pdf") },
                ],
            },
        ];
        let encoded = encode(&batches);
        assert_eq!(decode(&encoded), batches);
    }
}
