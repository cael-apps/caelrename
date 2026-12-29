use crate::journal::{JournalStep, JournalTx};
use crate::planner::{RenamePlan, RowStatus};
use crate::raw_name::{join_in_dir, RawOsString, RawPath, RawRelDir};
use cael_core::util::{
    has_ntfs_ads_colon, is_symlink_or_reparse_path, is_unc_or_device_path_str, strip_bidi_controls,
    symlink_targets_unc,
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct ExecStep {
    pub rel_dir: RawRelDir,
    pub old_name: RawOsString,
    pub new_name: RawOsString,
    pub is_dir: bool,
    pub via_staging: bool,
}

#[derive(Debug, Clone)]
pub struct TxError {
    pub message: String,
    pub detail: String,
    pub failed_step: usize,
    pub rolled_back_count: usize,
    pub rollback_errors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TxSuccess {
    pub tx: JournalTx,
    pub renamed_count: usize,
}

fn generate_tx_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut rnd = [0u8; 8];
    let _ = getrandom::fill(&mut rnd);
    let hi = u64::from_le_bytes(rnd);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("tx-{hi:016x}-{seq}")
}

fn current_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn make_stage_name(tx_id: &str, idx: usize) -> String {
    let mut rnd = [0u8; 4];
    let _ = getrandom::fill(&mut rnd);
    let tag = u32::from_le_bytes(rnd);
    format!(".caelrename-stage-{tx_id}-{idx}-{tag:08x}.tmp")
}

/// Validates that a single filename segment contains no path escapes, separators, control
/// characters, illegal Windows characters, ADS colons, or Windows reserved device names.
pub(crate) fn verify_confined_segment(name: &RawOsString) -> io::Result<()> {
    let os = name.to_os_string();
    let p = Path::new(&os);
    let mut comps = p.components();
    match (comps.next(), comps.next()) {
        (Some(std::path::Component::Normal(seg)), None) => {
            if let Some(s) = seg.to_str() {
                if s.contains(':')
                    || s.contains('\0')
                    || s.chars()
                        .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
                    || s.ends_with('.')
                    || s.ends_with(' ')
                    || cael_core::storage::is_windows_reserved_name(s)
                {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "Reserved or illegal filename segment rejected.",
                    ));
                }
            }
            Ok(())
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsafe filename segment rejected.",
        )),
    }
}

/// Validates every component of a relative directory path stays strictly confined.
pub(crate) fn verify_confined_rel_dir(rel_dir: &RawRelDir) -> io::Result<()> {
    for part in &rel_dir.parts {
        verify_confined_segment(part)?;
    }
    Ok(())
}

fn verify_safe_root(root: &Path) -> io::Result<()> {
    let raw = root.to_string_lossy();
    if is_unc_or_device_path_str(&raw) || has_ntfs_ads_colon(root) || symlink_targets_unc(root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Root directory path is blocked.",
        ));
    }
    let meta = std::fs::symlink_metadata(root)?;
    if is_symlink_or_reparse_path(root, &meta) || !meta.file_type().is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Root directory is a symbolic link or not a directory.",
        ));
    }
    Ok(())
}

/// Executes a non-clobbering single rename in the OS.
///
/// On Windows, `std::fs::rename` uses `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`
/// so it fails with `AlreadyExists` rather than clobbering.
/// On Unix, regular files use `hard_link` + `remove_file` for atomic `EEXIST` non-clobber
/// (falling back to `symlink_metadata` + `rename` only on filesystems lacking hard links).
pub fn rename_no_clobber(src: &Path, dst: &Path, is_dir: bool) -> io::Result<()> {
    match std::fs::symlink_metadata(dst) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Target already exists.",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }

    #[cfg(unix)]
    {
        if !is_dir {
            match std::fs::hard_link(src, dst) {
                Ok(()) => {
                    if let Err(e) = std::fs::remove_file(src) {
                        let _ = std::fs::remove_file(dst);
                        return Err(e);
                    }
                    return Ok(());
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
                Err(e)
                    if matches!(
                        e.raw_os_error(),
                        Some(38 | 95 | 1 | 18) // ENOSYS, EOPNOTSUPP, EPERM, EXDEV
                    ) =>
                {
                    // Fall through to checked rename below on filesystems without hard links.
                }
                Err(e) => return Err(e),
            }
        }
    }
    let _ = is_dir;
    std::fs::rename(src, dst)
}

/// Runs a validated `RenamePlan` using two-phase temporary staging with full rollback.
pub fn execute_plan(plan: &RenamePlan) -> Result<TxSuccess, TxError> {
    if !plan.summary.can_apply {
        return Err(TxError {
            message: "Cannot apply rename plan while blocking errors exist.".to_string(),
            detail: format!("{} blocking error(s)", plan.summary.error_count),
            failed_step: 0,
            rolled_back_count: 0,
            rollback_errors: Vec::new(),
        });
    }

    let mut steps: Vec<ExecStep> = plan
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.status,
                RowStatus::Planned | RowStatus::CaseOnly | RowStatus::Cycle
            ) && i.old_name != i.new_name
        })
        .map(|i| ExecStep {
            rel_dir: i.rel_dir.clone(),
            old_name: i.old_name.clone(),
            new_name: i.new_name.clone(),
            is_dir: i.is_dir,
            via_staging: i.via_staging,
        })
        .collect();

    // Sort deepest path first so children are renamed before their parent directories.
    steps.sort_by_key(|s| std::cmp::Reverse(s.rel_dir.depth()));

    execute_steps_with_hook(
        &plan.root_path,
        &steps,
        plan.case_sensitive_fs,
        rename_no_clobber,
    )
}

/// Executes an explicit undo transaction safely (shallowest directory first so parent folders
/// revert to their original names before child entries inside them are reverted).
pub fn execute_undo_tx(tx: &JournalTx, case_sensitive_fs: bool) -> Result<TxSuccess, TxError> {
    let root = tx.root_path.to_path_buf();
    let mut steps: Vec<ExecStep> = tx
        .steps
        .iter()
        .rev()
        .map(|s| ExecStep {
            rel_dir: s.rel_dir.clone(),
            old_name: s.new_name.clone(),
            new_name: s.old_name.clone(),
            is_dir: s.is_dir,
            // Stage all undo steps in case of cycles or case-only reversals.
            via_staging: true,
        })
        .collect();
    steps.sort_by_key(|s| s.rel_dir.depth());

    execute_steps_with_hook(&root, &steps, case_sensitive_fs, |src, dst, is_dir| {
        rename_no_clobber(src, dst, is_dir)
    })
}

/// Core two-phase execution engine with injectable rename hook for deterministic rollback testing.
pub fn execute_steps_with_hook<F>(
    root: &Path,
    steps: &[ExecStep],
    case_sensitive_fs: bool,
    mut rename_fn: F,
) -> Result<TxSuccess, TxError>
where
    F: FnMut(&Path, &Path, bool) -> io::Result<()>,
{
    if steps.is_empty() {
        return Err(TxError {
            message: "No changes to apply.".to_string(),
            detail: String::new(),
            failed_step: 0,
            rolled_back_count: 0,
            rollback_errors: Vec::new(),
        });
    }

    if let Err(e) = verify_safe_root(root) {
        return Err(TxError {
            message: "Target directory failed safety validation.".to_string(),
            detail: e.to_string(),
            failed_step: 0,
            rolled_back_count: 0,
            rollback_errors: Vec::new(),
        });
    }

    let _ = case_sensitive_fs;
    let tx_id = generate_tx_id();

    // Validate segment confinement (including relative parent path parts) for all steps up front.
    for (idx, step) in steps.iter().enumerate() {
        if let Err(e) = verify_confined_rel_dir(&step.rel_dir)
            .and_then(|()| verify_confined_segment(&step.old_name))
            .and_then(|()| verify_confined_segment(&step.new_name))
        {
            return Err(TxError {
                message: "Blocked unsafe filename in rename plan.".to_string(),
                detail: e.to_string(),
                failed_step: idx,
                rolled_back_count: 0,
                rollback_errors: Vec::new(),
            });
        }
    }

    // Track completed primitive moves `(from, to, is_dir)` in chronological order for LIFO rollback.
    let mut completed: Vec<(PathBuf, PathBuf, bool)> = Vec::with_capacity(steps.len() * 2);
    // For staged items, remember `(step_idx, stage_path, final_dst_path, is_dir)`.
    let mut staged: Vec<(usize, PathBuf, PathBuf, bool)> = Vec::new();

    // Group execution order by depth level so recursive forward renames (deepest-first) and
    // recursive undo renames (shallowest-first) validate each band after parent folders exist
    // at their band paths.
    let mut band_start = 0usize;
    while band_start < steps.len() {
        let band_depth = steps[band_start].rel_dir.depth();
        let mut band_end = band_start;
        while band_end < steps.len() && steps[band_end].rel_dir.depth() == band_depth {
            band_end += 1;
        }
        let band_needs_staging = steps[band_start..band_end].iter().any(|s| s.via_staging);

        // Per-band disk pre-flight validation (symlink/UNC/type/existence checks).
        for (offset, step) in steps[band_start..band_end].iter().enumerate() {
            let idx = band_start + offset;
            let parent_rel = step.rel_dir.to_path_buf();
            let src = join_in_dir(root, &parent_rel, &step.old_name);
            let fail =
                |msg: &str, detail: String, completed: &[(PathBuf, PathBuf, bool)], rf: &mut F| {
                    let (rb_count, rb_errs) = rollback_moves(completed, rf);
                    Err(TxError {
                        message: msg.to_string(),
                        detail,
                        failed_step: idx,
                        rolled_back_count: rb_count,
                        rollback_errors: rb_errs,
                    })
                };
            if !step.rel_dir.parts.is_empty() {
                let parent_dir = root.join(&parent_rel);
                if is_unc_or_device_path_str(&parent_dir.to_string_lossy())
                    || has_ntfs_ads_colon(&parent_dir)
                    || symlink_targets_unc(&parent_dir)
                    || cael_core::util::has_relative_symlink_component(root, &parent_dir)
                {
                    return fail(
                        "Blocked unsafe parent directory path.",
                        strip_bidi_controls(&step.rel_dir.to_lossy_display()),
                        &completed,
                        &mut rename_fn,
                    );
                }
                let parent_meta = match std::fs::symlink_metadata(&parent_dir) {
                    Ok(m) => m,
                    Err(e) => {
                        return fail(
                            "Parent directory is missing or inaccessible.",
                            format!(
                                "{}: {e}",
                                strip_bidi_controls(&step.rel_dir.to_lossy_display())
                            ),
                            &completed,
                            &mut rename_fn,
                        );
                    }
                };
                if is_symlink_or_reparse_path(&parent_dir, &parent_meta)
                    || !parent_meta.file_type().is_dir()
                {
                    return fail(
                        "Refusing to traverse symbolic link or non-directory parent.",
                        strip_bidi_controls(&step.rel_dir.to_lossy_display()),
                        &completed,
                        &mut rename_fn,
                    );
                }
            }
            if is_unc_or_device_path_str(&src.to_string_lossy())
                || has_ntfs_ads_colon(&src)
                || symlink_targets_unc(&src)
            {
                return fail(
                    "Blocked unsafe source path.",
                    strip_bidi_controls(&step.old_name.to_lossy_string()),
                    &completed,
                    &mut rename_fn,
                );
            }
            let meta = match std::fs::symlink_metadata(&src) {
                Ok(m) => m,
                Err(e) => {
                    return fail(
                        "Source file is missing or inaccessible.",
                        format!(
                            "{}: {e}",
                            strip_bidi_controls(&step.old_name.to_lossy_string())
                        ),
                        &completed,
                        &mut rename_fn,
                    );
                }
            };
            if is_symlink_or_reparse_path(&src, &meta) {
                return fail(
                    "Refusing to rename symbolic link or reparse point.",
                    strip_bidi_controls(&step.old_name.to_lossy_string()),
                    &completed,
                    &mut rename_fn,
                );
            }
            if meta.file_type().is_dir() != step.is_dir {
                return fail(
                    "Item type changed on disk since scanning.",
                    strip_bidi_controls(&step.old_name.to_lossy_string()),
                    &completed,
                    &mut rename_fn,
                );
            }
        }

        // Phase 1: Stage entries in this depth band.
        for (offset, step) in steps[band_start..band_end].iter().enumerate() {
            let idx = band_start + offset;
            let parent_rel = step.rel_dir.to_path_buf();
            let src = join_in_dir(root, &parent_rel, &step.old_name);
            let dst = join_in_dir(root, &parent_rel, &step.new_name);

            if step.via_staging || band_needs_staging {
                let mut stage_opt = None;
                for _ in 0..8 {
                    let cand = join_in_dir(
                        root,
                        &parent_rel,
                        &RawOsString::from_utf8(make_stage_name(&tx_id, idx)),
                    );
                    if std::fs::symlink_metadata(&cand).is_err() {
                        stage_opt = Some(cand);
                        break;
                    }
                }
                let Some(stage_path) = stage_opt else {
                    let (rb_count, rb_errs) = rollback_moves(&completed, &mut rename_fn);
                    return Err(TxError {
                        message: "Could not allocate a unique temporary staging name.".to_string(),
                        detail: strip_bidi_controls(&step.old_name.to_lossy_string()),
                        failed_step: idx,
                        rolled_back_count: rb_count,
                        rollback_errors: rb_errs,
                    });
                };

                if let Err(e) = rename_fn(&src, &stage_path, step.is_dir) {
                    let (rb_count, rb_errs) = rollback_moves(&completed, &mut rename_fn);
                    return Err(TxError {
                        message: "Failed during staging phase; rolled back previous renames."
                            .to_string(),
                        detail: format!(
                            "{} -> staging: {e}",
                            strip_bidi_controls(&step.old_name.to_lossy_string())
                        ),
                        failed_step: idx,
                        rolled_back_count: rb_count,
                        rollback_errors: rb_errs,
                    });
                }
                completed.push((src, stage_path.clone(), step.is_dir));
                staged.push((idx, stage_path, dst, step.is_dir));
            } else {
                if let Err(e) = rename_fn(&src, &dst, step.is_dir) {
                    let (rb_count, rb_errs) = rollback_moves(&completed, &mut rename_fn);
                    return Err(TxError {
                        message: "Failed to rename item; rolled back previous renames.".to_string(),
                        detail: format!(
                            "{} -> {}: {e}",
                            strip_bidi_controls(&step.old_name.to_lossy_string()),
                            strip_bidi_controls(&step.new_name.to_lossy_string())
                        ),
                        failed_step: idx,
                        rolled_back_count: rb_count,
                        rollback_errors: rb_errs,
                    });
                }
                completed.push((src, dst, step.is_dir));
            }
        }

        // Phase 2: Move staged entries in this depth band to final destinations.
        for (idx, stage_path, dst, is_dir) in staged.drain(..) {
            if let Err(e) = rename_fn(&stage_path, &dst, is_dir) {
                let (rb_count, rb_errs) = rollback_moves(&completed, &mut rename_fn);
                return Err(TxError {
                    message: "Failed during commit phase; rolled back previous renames."
                        .to_string(),
                    detail: format!(
                        "{}: {e}",
                        strip_bidi_controls(&dst.file_name().unwrap_or_default().to_string_lossy())
                    ),
                    failed_step: idx,
                    rolled_back_count: rb_count,
                    rollback_errors: rb_errs,
                });
            }
            completed.push((stage_path, dst, is_dir));
        }

        band_start = band_end;
    }

    let journal_steps: Vec<JournalStep> = steps
        .iter()
        .map(|s| JournalStep {
            rel_dir: s.rel_dir.clone(),
            old_name: s.old_name.clone(),
            new_name: s.new_name.clone(),
            is_dir: s.is_dir,
        })
        .collect();

    let tx = JournalTx {
        tx_id,
        timestamp_epoch: current_epoch_secs(),
        root_path: RawPath::from_path(root),
        display_root: strip_bidi_controls(&root.to_string_lossy()),
        item_count: journal_steps.len(),
        steps: journal_steps,
    };

    Ok(TxSuccess {
        renamed_count: tx.item_count,
        tx,
    })
}

fn rollback_moves<F>(
    completed: &[(PathBuf, PathBuf, bool)],
    rename_fn: &mut F,
) -> (usize, Vec<String>)
where
    F: FnMut(&Path, &Path, bool) -> io::Result<()>,
{
    let mut rolled_back = 0usize;
    let mut errors = Vec::new();
    for (from, to, is_dir) in completed.iter().rev() {
        match rename_fn(to, from, *is_dir) {
            Ok(()) => rolled_back += 1,
            Err(e) => {
                errors.push(format!(
                    "rollback {} -> {}: {e}",
                    strip_bidi_controls(&to.file_name().unwrap_or_default().to_string_lossy()),
                    strip_bidi_controls(&from.file_name().unwrap_or_default().to_string_lossy())
                ));
            }
        }
    }
    (rolled_back, errors)
}
