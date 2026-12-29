use crate::raw_name::{RawOsString, RawPath, RawRelDir};
use cael_core::storage::{atomic_write_file, read_bytes_capped};
use cael_core::util::{
    ensure_safe_dir_with_base, has_ntfs_ads_colon, is_symlink_or_reparse_path,
    is_unc_or_device_path_str, strip_bidi_controls,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DEFAULT_JOURNAL_RETENTION: usize = 50;
pub const MAX_JOURNAL_FILE_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalStep {
    pub rel_dir: RawRelDir,
    pub old_name: RawOsString,
    pub new_name: RawOsString,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalTx {
    pub tx_id: String,
    pub timestamp_epoch: i64,
    pub root_path: RawPath,
    pub display_root: String,
    pub item_count: usize,
    pub steps: Vec<JournalStep>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JournalSummary {
    pub tx_id: String,
    pub timestamp_epoch: i64,
    pub display_root: String,
    pub item_count: usize,
}

impl JournalTx {
    pub fn summary(&self) -> JournalSummary {
        JournalSummary {
            tx_id: self.tx_id.clone(),
            timestamp_epoch: self.timestamp_epoch,
            display_root: self.display_root.clone(),
            item_count: self.item_count,
        }
    }
}

/// Durable local undo journal capped to `max_entries` (default 50) transactions.
/// Stored as JSON Lines and rewritten atomically via `cael_core::storage::atomic_write_file`.
#[derive(Debug, Clone, Default)]
pub struct UndoJournal {
    pub entries: Vec<JournalTx>,
    pub max_entries: usize,
}

impl UndoJournal {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries: max_entries.clamp(1, 200),
        }
    }

    pub fn load(path: &Path, app_base: Option<&Path>, max_entries: usize) -> Self {
        let mut journal = Self::new(max_entries);
        if is_unc_or_device_path_str(&path.to_string_lossy()) || has_ntfs_ads_colon(path) {
            return journal;
        }
        if let Some(base) = app_base {
            if cael_core::util::has_relative_symlink_component(base, path) {
                return journal;
            }
        }
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return journal;
        };
        if is_symlink_or_reparse_path(path, &meta) || !meta.file_type().is_file() {
            return journal;
        }
        let Ok((bytes, _)) = read_bytes_capped(path, MAX_JOURNAL_FILE_BYTES) else {
            return journal;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            return journal;
        };
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(mut tx) = serde_json::from_str::<JournalTx>(trimmed) {
                if validate_journal_tx(&mut tx) {
                    journal.entries.push(tx);
                }
            }
        }
        journal.trim();
        journal
    }

    pub fn push(&mut self, tx: JournalTx) {
        self.entries.push(tx);
        self.trim();
    }

    pub fn pop_latest(&mut self) -> Option<JournalTx> {
        self.entries.pop()
    }

    pub fn latest(&self) -> Option<&JournalTx> {
        self.entries.last()
    }

    pub fn remove_by_id(&mut self, tx_id: &str) -> Option<JournalTx> {
        let pos = self.entries.iter().position(|t| t.tx_id == tx_id)?;
        Some(self.entries.remove(pos))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn summaries_newest_first(&self) -> Vec<JournalSummary> {
        self.entries.iter().rev().map(JournalTx::summary).collect()
    }

    fn trim(&mut self) {
        let max = self.max_entries.max(1);
        if self.entries.len() > max {
            let drop_count = self.entries.len() - max;
            self.entries.drain(0..drop_count);
        }
    }

    pub fn save(&self, path: &Path, app_base: Option<&Path>) -> Result<(), String> {
        let parent = path
            .parent()
            .ok_or_else(|| "Invalid journal file path.".to_string())?;
        ensure_safe_dir_with_base(app_base, parent)?;
        let canon_parent = cael_core::util::canonical_local_path(parent)
            .map_err(|_| "Invalid journal directory path.".to_string())?;
        let file_name = path
            .file_name()
            .ok_or_else(|| "Invalid journal file name.".to_string())?;
        let target = canon_parent.join(file_name);

        let budget = MAX_JOURNAL_FILE_BYTES as usize;
        let mut selected: Vec<String> = Vec::with_capacity(self.entries.len());
        let mut used_bytes = 0usize;
        for tx in self.entries.iter().rev() {
            let line = serde_json::to_string(tx).map_err(|e| format!("Serialize error: {e}"))?;
            let needed = line.len().saturating_add(1);
            if used_bytes.saturating_add(needed) > budget {
                break;
            }
            used_bytes = used_bytes.saturating_add(needed);
            selected.push(line);
        }
        selected.reverse();

        let mut buf = String::with_capacity(used_bytes);
        for line in selected {
            buf.push_str(&line);
            buf.push('\n');
        }
        atomic_write_file(
            &target,
            Some(&canon_parent),
            buf.as_bytes(),
            MAX_JOURNAL_FILE_BYTES,
        )
        .map_err(|e| format!("Could not save undo journal: {e}"))?;
        Ok(())
    }
}

fn validate_journal_tx(tx: &mut JournalTx) -> bool {
    let root = tx.root_path.to_path_buf();
    let root_str = root.to_string_lossy();
    if root_str.trim().is_empty()
        || root_str.contains('\0')
        || is_unc_or_device_path_str(&root_str)
        || has_ntfs_ads_colon(&root)
    {
        return false;
    }
    for step in &tx.steps {
        if crate::executor::verify_confined_rel_dir(&step.rel_dir).is_err()
            || crate::executor::verify_confined_segment(&step.old_name).is_err()
            || crate::executor::verify_confined_segment(&step.new_name).is_err()
        {
            return false;
        }
    }
    tx.display_root = strip_bidi_controls(&tx.display_root);
    true
}
