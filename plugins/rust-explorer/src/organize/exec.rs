//! Executes planned file moves and rolls back the last batch using the Undo Journal.

use super::journal::{self, MoveRecord};
use super::plan::MoveItem;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Summary returned after applying an organize plan.
#[derive(Clone, Debug, Default)]
pub struct ApplyResult {
    pub moved: usize,
    pub failed: usize,
}

/// Summary returned after undoing the latest organize batch for a folder.
#[derive(Clone, Debug, Default)]
pub struct UndoResult {
    pub restored: usize,
    pub missing: usize,
    pub failed: usize,
}

/// Applies every item in `plan`, creating destination folders as needed and recording moved files for Undo.
pub fn apply_plan(dir: &Path, plan: &[MoveItem]) -> ApplyResult {
    let mut result = ApplyResult::default();
    let mut recorded = Vec::new();
    for item in plan {
        if let Some(parent) = item.to.parent() {
            if fs::create_dir_all(parent).is_err() {
                result.failed += 1;
                continue;
            }
        }
        match fs::rename(&item.from, &item.to) {
            Ok(()) => {
                result.moved += 1;
                recorded.push(MoveRecord { from: item.from.clone(), to: item.to.clone() });
            }
            Err(_) => {
                result.failed += 1;
            }
        }
    }
    let _ = journal::record_batch(dir, recorded);
    result
}

/// Undoes the latest recorded batch for `dir`, moving files back and removing now-empty category subfolders.
pub fn undo_last_batch(dir: &Path) -> UndoResult {
    let mut result = UndoResult::default();
    let Some(batch) = journal::pop_batch_for(dir) else { return result };
    let mut dirs_to_prune: BTreeSet<PathBuf> = BTreeSet::new();
    for rec in batch.moves.into_iter().rev() {
        if !rec.to.exists() {
            result.missing += 1;
            continue;
        }
        if let Some(parent) = rec.from.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Some(old_parent) = rec.to.parent() {
            if old_parent != dir {
                dirs_to_prune.insert(old_parent.to_path_buf());
            }
        }
        match fs::rename(&rec.to, &rec.from) {
            Ok(()) => result.restored += 1,
            Err(_) => result.failed += 1,
        }
    }
    // Deepest subfolders first so nested `Category\YYYY-MM` dirs are both cleaned if empty.
    for sub in dirs_to_prune.into_iter().rev() {
        let _ = fs::remove_dir(&sub);
        if let Some(parent) = sub.parent() {
            if parent != dir {
                let _ = fs::remove_dir(parent);
            }
        }
    }
    result
}
