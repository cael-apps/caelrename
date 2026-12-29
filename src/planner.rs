use crate::raw_name::{CollisionKey, RawOsString, RawRelDir};
use crate::rules::{CompiledPipeline, Rule, RuleContext};
use crate::scanner::ScanSnapshot;
use cael_core::storage::is_windows_reserved_name;
use cael_core::util::{contains_bidi_control, is_unc_or_device_path_str, strip_bidi_controls};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub const MAX_COMPONENT_BYTES: usize = 255;
pub const MAX_PATH_WARN_CHARS: usize = 240;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    Unchanged,
    Planned,
    CaseOnly,
    Cycle,
    SkippedSymlink,
    SkippedNonUtf8,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCode {
    EmptyName,
    DotSegment,
    PathTraversal,
    PathSeparator,
    DriveOrColon,
    IllegalChar,
    ControlChar,
    ReservedName,
    TrailingDotOrSpace,
    TooLong,
    TargetCollision,
    ExistingCollision,
    NonUtf8Skipped,
    SymlinkSkipped,
    OutputTruncated,
    PathLengthWarning,
    BidiWarning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PlanIssue {
    pub code: IssueCode,
    pub blocking: bool,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct PlannedItem {
    pub entry_id: u32,
    pub rel_dir: RawRelDir,
    pub old_name: RawOsString,
    pub new_name: RawOsString,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_non_utf8: bool,
    pub has_bidi: bool,
    pub status: RowStatus,
    pub via_staging: bool,
    pub issues: Vec<PlanIssue>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlanSummary {
    pub total_entries: usize,
    pub changed_count: usize,
    pub unchanged_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub collision_count: usize,
    pub cycle_count: usize,
    pub case_only_count: usize,
    pub skipped_symlink_count: usize,
    pub skipped_non_utf8_count: usize,
    pub can_apply: bool,
    pub compile_errors: Vec<crate::rules::RuleCompileError>,
}

#[derive(Debug, Clone)]
pub struct RenamePlan {
    pub root_path: std::path::PathBuf,
    pub case_sensitive_fs: bool,
    pub items: Vec<PlannedItem>,
    pub summary: PlanSummary,
}

impl RenamePlan {
    pub fn executable_items(&self) -> Vec<&PlannedItem> {
        self.items
            .iter()
            .filter(|item| {
                matches!(
                    item.status,
                    RowStatus::Planned | RowStatus::CaseOnly | RowStatus::Cycle
                ) && item.old_name != item.new_name
            })
            .collect()
    }
}

/// Evaluates rules against a snapshot and builds a validated, collision-checked rename plan.
pub fn build_plan(snapshot: &ScanSnapshot, rules: &[Rule]) -> RenamePlan {
    let pipeline = CompiledPipeline::compile(rules);
    let mut items = Vec::with_capacity(snapshot.entries.len());

    // Track per-directory source keys being renamed away (only from non-errored, changing items).
    let mut source_counter = 0usize;

    for entry in &snapshot.entries {
        if entry.is_symlink {
            items.push(PlannedItem {
                entry_id: entry.id,
                rel_dir: entry.rel_dir.clone(),
                old_name: entry.name.clone(),
                new_name: entry.name.clone(),
                is_dir: entry.is_dir,
                is_symlink: true,
                is_non_utf8: entry.is_non_utf8,
                has_bidi: entry.has_bidi,
                status: RowStatus::SkippedSymlink,
                via_staging: false,
                issues: vec![PlanIssue {
                    code: IssueCode::SymlinkSkipped,
                    blocking: false,
                    message: "Symbolic links and junctions are never dereferenced or renamed."
                        .to_string(),
                }],
            });
            continue;
        }

        if entry.is_non_utf8 {
            items.push(PlannedItem {
                entry_id: entry.id,
                rel_dir: entry.rel_dir.clone(),
                old_name: entry.name.clone(),
                new_name: entry.name.clone(),
                is_dir: entry.is_dir,
                is_symlink: false,
                is_non_utf8: true,
                has_bidi: entry.has_bidi,
                status: RowStatus::SkippedNonUtf8,
                via_staging: false,
                issues: vec![PlanIssue {
                    code: IssueCode::NonUtf8Skipped,
                    blocking: false,
                    message: "Non-UTF-8 filename preserved untouched to avoid byte loss."
                        .to_string(),
                }],
            });
            continue;
        }

        let old_utf8 = entry.name.as_utf8().unwrap_or_default();
        let parent_name = entry.rel_dir.parent_name().unwrap_or_default();
        let ctx = RuleContext {
            index: source_counter,
            parent_name: &parent_name,
            tags: &entry.tags,
        };
        source_counter += 1;

        let (proposed, truncated) = if pipeline.has_active_rules() {
            pipeline.apply(old_utf8, entry.is_dir, &ctx)
        } else {
            (old_utf8.to_string(), false)
        };

        let mut issues = Vec::new();
        let has_bidi = entry.has_bidi || contains_bidi_control(&proposed);
        if has_bidi {
            issues.push(PlanIssue {
                code: IssueCode::BidiWarning,
                blocking: false,
                message: "Unicode bidirectional control characters stripped for display."
                    .to_string(),
            });
        }

        let changed = proposed != old_utf8;
        if truncated {
            issues.push(PlanIssue {
                code: IssueCode::OutputTruncated,
                blocking: true,
                message: "Output name exceeded the 1024-byte safety cap and was truncated."
                    .to_string(),
            });
        }

        if changed {
            validate_single_filename(&snapshot.root_path, &entry.rel_dir, &proposed, &mut issues);
        }

        let has_blocking = issues.iter().any(|i| i.blocking);
        let status = if has_blocking {
            RowStatus::Error
        } else if !changed {
            RowStatus::Unchanged
        } else {
            RowStatus::Planned
        };

        items.push(PlannedItem {
            entry_id: entry.id,
            rel_dir: entry.rel_dir.clone(),
            old_name: entry.name.clone(),
            new_name: RawOsString::from_utf8(proposed),
            is_dir: entry.is_dir,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi,
            status,
            via_staging: false,
            issues,
        });
    }

    let case_sensitive = snapshot.case_sensitive_fs;

    // Group proposed targets for collision analysis.
    let mut target_counts: HashMap<(Vec<CollisionKey>, CollisionKey), Vec<usize>> = HashMap::new();

    for (idx, item) in items.iter().enumerate() {
        if item.status == RowStatus::Planned {
            let dir_key = item.rel_dir.collision_key(case_sensitive);
            let new_key = item.new_name.collision_key(case_sensitive);
            target_counts
                .entry((dir_key, new_key))
                .or_default()
                .push(idx);
        }
    }

    let mut collision_count = 0usize;

    // 1. Target-vs-target collisions (two items mapping to same folded target in same dir).
    for indices in target_counts.values() {
        if indices.len() > 1 {
            for &idx in indices {
                items[idx].issues.push(PlanIssue {
                    code: IssueCode::TargetCollision,
                    blocking: true,
                    message: "Another item in this folder resolves to the same target name."
                        .to_string(),
                });
                items[idx].status = RowStatus::Error;
                collision_count += 1;
            }
        }
    }

    // Rebuild moving source keys strictly from still-planned items so errored items
    // rejected in Step 1 cannot mask ExistingCollision checks in Step 2.
    let mut moving_source_keys: HashMap<Vec<CollisionKey>, HashSet<CollisionKey>> = HashMap::new();
    for item in &items {
        if item.status == RowStatus::Planned {
            let dir_key = item.rel_dir.collision_key(case_sensitive);
            let old_key = item.old_name.collision_key(case_sensitive);
            moving_source_keys
                .entry(dir_key)
                .or_default()
                .insert(old_key);
        }
    }

    // 2. Target-vs-untouched-existing-file collisions.
    for item in &mut items {
        if item.status != RowStatus::Planned {
            continue;
        }
        let dir_key = item.rel_dir.collision_key(case_sensitive);
        let old_key = item.old_name.collision_key(case_sensitive);
        let new_key = item.new_name.collision_key(case_sensitive);

        // Case-only self-rename (e.g. `foo.txt -> FOO.txt` on Windows).
        if old_key == new_key {
            item.status = RowStatus::CaseOnly;
            item.via_staging = true;
            continue;
        }

        let exists_on_disk = snapshot
            .existing_by_dir
            .get(&dir_key)
            .is_some_and(|set| set.contains(&new_key));
        let is_moving_away = moving_source_keys
            .get(&dir_key)
            .is_some_and(|set| set.contains(&new_key));

        if exists_on_disk && !is_moving_away {
            item.issues.push(PlanIssue {
                code: IssueCode::ExistingCollision,
                blocking: true,
                message: "Target name already exists and would overwrite an untouched item."
                    .to_string(),
            });
            item.status = RowStatus::Error;
            collision_count += 1;
        }
    }

    // 3. Recompute active moving map (after collision rejections) and detect cycles / occupied targets.
    let mut active_by_dir_old: HashMap<(Vec<CollisionKey>, CollisionKey), usize> = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        if matches!(item.status, RowStatus::Planned | RowStatus::CaseOnly) {
            let dk = item.rel_dir.collision_key(case_sensitive);
            let ok = item.old_name.collision_key(case_sensitive);
            active_by_dir_old.insert((dk, ok), idx);
        }
    }

    // Mark every node whose target is another active node's source as `via_staging = true`,
    // and run an O(N) iterative 3-color traversal to mark true directed cycles (`a -> b -> ... -> a`).
    let n = items.len();
    let mut next_node: Vec<Option<usize>> = vec![None; n];
    let active_indices: Vec<usize> = active_by_dir_old.values().copied().collect();
    for &idx in &active_indices {
        if items[idx].status == RowStatus::CaseOnly {
            continue;
        }
        let dk = items[idx].rel_dir.collision_key(case_sensitive);
        let nk = items[idx].new_name.collision_key(case_sensitive);
        if let Some(&target_idx) = active_by_dir_old.get(&(dk, nk)) {
            items[idx].via_staging = true;
            next_node[idx] = Some(target_idx);
        }
    }

    // 0 = unvisited, 1 = visiting (on current chain), 2 = fully explored.
    let mut color: Vec<u8> = vec![0; n];
    let mut pos_in_chain: Vec<Option<usize>> = vec![None; n];
    let mut chain: Vec<usize> = Vec::new();
    for start in active_indices {
        if color[start] != 0 || items[start].status == RowStatus::CaseOnly {
            continue;
        }
        chain.clear();
        let mut cur_opt = Some(start);
        while let Some(cur) = cur_opt {
            if color[cur] == 1 {
                if let Some(cycle_start) = pos_in_chain[cur] {
                    for &cyc_idx in &chain[cycle_start..] {
                        items[cyc_idx].status = RowStatus::Cycle;
                        items[cyc_idx].via_staging = true;
                    }
                }
                break;
            }
            if color[cur] == 2 {
                break;
            }
            color[cur] = 1;
            pos_in_chain[cur] = Some(chain.len());
            chain.push(cur);
            cur_opt = next_node[cur];
        }
        for &node in &chain {
            color[node] = 2;
            pos_in_chain[node] = None;
        }
    }

    // Compute final summary.
    let mut changed_count = 0usize;
    let mut unchanged_count = 0usize;
    let mut error_count = 0usize;
    let mut warning_count = 0usize;
    let mut cycle_count = 0usize;
    let mut case_only_count = 0usize;
    let mut skipped_symlink_count = 0usize;
    let mut skipped_non_utf8_count = 0usize;

    for item in &items {
        warning_count += item.issues.iter().filter(|i| !i.blocking).count();
        match item.status {
            RowStatus::Planned => changed_count += 1,
            RowStatus::CaseOnly => {
                changed_count += 1;
                case_only_count += 1;
            }
            RowStatus::Cycle => {
                changed_count += 1;
                cycle_count += 1;
            }
            RowStatus::Unchanged => unchanged_count += 1,
            RowStatus::Error => error_count += 1,
            RowStatus::SkippedSymlink => skipped_symlink_count += 1,
            RowStatus::SkippedNonUtf8 => skipped_non_utf8_count += 1,
        }
    }

    let can_apply = changed_count > 0 && error_count == 0 && pipeline.errors.is_empty();

    RenamePlan {
        root_path: snapshot.root_path.clone(),
        case_sensitive_fs: case_sensitive,
        items,
        summary: PlanSummary {
            total_entries: snapshot.entries.len(),
            changed_count,
            unchanged_count,
            error_count,
            warning_count,
            collision_count,
            cycle_count,
            case_only_count,
            skipped_symlink_count,
            skipped_non_utf8_count,
            can_apply,
            compile_errors: pipeline.errors,
        },
    }
}

/// Strict directory-confinement and cross-platform filename validation.
pub fn validate_single_filename(
    root: &Path,
    rel_dir: &RawRelDir,
    name: &str,
    issues: &mut Vec<PlanIssue>,
) {
    if name.trim().is_empty() {
        issues.push(PlanIssue {
            code: IssueCode::EmptyName,
            blocking: true,
            message: "New filename cannot be empty.".to_string(),
        });
        return;
    }

    if name == "." || name == ".." {
        issues.push(PlanIssue {
            code: IssueCode::DotSegment,
            blocking: true,
            message: "Filename cannot be '.' or '..'.".to_string(),
        });
        return;
    }

    if is_unc_or_device_path_str(name) {
        issues.push(PlanIssue {
            code: IssueCode::PathTraversal,
            blocking: true,
            message: "UNC shares and device paths are blocked.".to_string(),
        });
        return;
    }

    if name.contains('\0') || name.chars().any(|c| c.is_control()) {
        issues.push(PlanIssue {
            code: IssueCode::ControlChar,
            blocking: true,
            message: "Filename contains NUL or control characters.".to_string(),
        });
    }

    if name.contains('/') || name.contains('\\') {
        let code = if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
            IssueCode::PathTraversal
        } else {
            IssueCode::PathSeparator
        };
        issues.push(PlanIssue {
            code,
            blocking: true,
            message: "Path separators and parent-directory escapes are not allowed.".to_string(),
        });
    } else if name.contains("..")
        && (name == ".." || name.starts_with("../") || name.ends_with("/.."))
    {
        issues.push(PlanIssue {
            code: IssueCode::PathTraversal,
            blocking: true,
            message: "Parent-directory traversal ('..') is not allowed.".to_string(),
        });
    }

    if name.contains(':') {
        issues.push(PlanIssue {
            code: IssueCode::DriveOrColon,
            blocking: true,
            message: "Drive prefixes and colons (NTFS ADS) are not allowed.".to_string(),
        });
    }

    if name
        .chars()
        .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        issues.push(PlanIssue {
            code: IssueCode::IllegalChar,
            blocking: true,
            message: "Filename contains characters disallowed on Windows (< > \" | ? *)."
                .to_string(),
        });
    }

    if name.ends_with('.') || name.ends_with(' ') {
        issues.push(PlanIssue {
            code: IssueCode::TrailingDotOrSpace,
            blocking: true,
            message: "Filenames ending in a dot or space are invalid on Windows.".to_string(),
        });
    }

    if is_windows_reserved_name(name) {
        issues.push(PlanIssue {
            code: IssueCode::ReservedName,
            blocking: true,
            message:
                "Windows reserved device names (CON, PRN, AUX, NUL, COM1–9, LPT1–9) are blocked."
                    .to_string(),
        });
    }

    if name.len() > MAX_COMPONENT_BYTES || name.encode_utf16().count() > MAX_COMPONENT_BYTES {
        issues.push(PlanIssue {
            code: IssueCode::TooLong,
            blocking: true,
            message: format!("Filename exceeds {MAX_COMPONENT_BYTES} bytes/UTF-16 units."),
        });
    }

    let full_len = root.to_string_lossy().chars().count()
        + rel_dir.to_lossy_display().chars().count()
        + 2
        + name.chars().count();
    if full_len >= MAX_PATH_WARN_CHARS {
        issues.push(PlanIssue {
            code: IssueCode::PathLengthWarning,
            blocking: false,
            message: format!(
                "Full path length ({full_len} chars) is near or above the classic 260-character Windows limit."
            ),
        });
    }
}

/// Formats a safe single-line display name with BiDi controls stripped.
pub fn safe_display_name(raw: &RawOsString) -> String {
    strip_bidi_controls(&raw.to_lossy_string())
}
