use crate::raw_name::{CollisionKey, RawOsString, RawRelDir};
use crate::tags::{read_media_tags, FileTags};
use cael_core::util::{
    contains_bidi_control, has_ntfs_ads_colon, is_symlink_or_reparse_path,
    is_unc_or_device_path_str, strip_bidi_controls, strip_verbatim, symlink_targets_unc,
};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const MAX_SCAN_ENTRIES: usize = 100_000;

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub recursive: bool,
    pub include_files: bool,
    pub include_folders: bool,
    pub show_hidden: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        Self {
            recursive: false,
            include_files: true,
            include_folders: false,
            show_hidden: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanError {
    InvalidRoot(String),
    NotADirectory(String),
    SymlinkRoot(String),
    Io(String),
}

impl ScanError {
    pub fn detail(&self) -> String {
        match self {
            Self::InvalidRoot(s) | Self::NotADirectory(s) | Self::SymlinkRoot(s) | Self::Io(s) => {
                s.clone()
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedEntry {
    pub id: u32,
    pub rel_dir: RawRelDir,
    pub name: RawOsString,
    pub display_name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_non_utf8: bool,
    pub has_bidi: bool,
    pub size: u64,
    pub ext: String,
    pub tags: FileTags,
}

#[derive(Debug, Clone)]
pub struct ScanSnapshot {
    pub root_path: PathBuf,
    pub root_display: String,
    pub entries: Vec<ScannedEntry>,
    /// All existing entry names in every scanned directory (including hidden, skipped symlinks,
    /// and excluded files/folders) so `PlanValidator` never collides with untouched items.
    pub existing_by_dir: HashMap<Vec<CollisionKey>, HashSet<CollisionKey>>,
    pub hidden_subdir_count: usize,
    pub skipped_symlinks: usize,
    pub skipped_errors: usize,
    pub truncated: bool,
    pub case_sensitive_fs: bool,
}

pub fn validate_scan_root(path: &Path) -> Result<PathBuf, ScanError> {
    let raw = path.to_string_lossy();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(ScanError::InvalidRoot("Empty or invalid path.".to_string()));
    }
    if is_unc_or_device_path_str(&raw) || has_ntfs_ads_colon(path) || symlink_targets_unc(path) {
        return Err(ScanError::InvalidRoot(
            "UNC shares, device paths, and NTFS alternate data streams are blocked.".to_string(),
        ));
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| ScanError::Io(e.to_string()))?;
    if is_symlink_or_reparse_path(path, &meta) {
        return Err(ScanError::SymlinkRoot(
            "Symbolic links and junctions cannot be used as the root folder.".to_string(),
        ));
    }
    if !meta.file_type().is_dir() {
        return Err(ScanError::NotADirectory(
            "Selected path is not a directory.".to_string(),
        ));
    }
    let canon = std::fs::canonicalize(path).map_err(|e| ScanError::Io(e.to_string()))?;
    let clean = strip_verbatim(&canon);
    if is_unc_or_device_path_str(&clean.to_string_lossy()) || has_ntfs_ads_colon(&clean) {
        return Err(ScanError::InvalidRoot(
            "Resolved directory path is blocked.".to_string(),
        ));
    }
    let clean_meta = std::fs::symlink_metadata(&clean).map_err(|e| ScanError::Io(e.to_string()))?;
    if is_symlink_or_reparse_path(&clean, &clean_meta) || !clean_meta.file_type().is_dir() {
        return Err(ScanError::SymlinkRoot(
            "Resolved root is a symbolic link or not a directory.".to_string(),
        ));
    }
    Ok(clean)
}

pub fn scan_directory(root: &Path, opts: &ScanOptions) -> Result<ScanSnapshot, ScanError> {
    scan_directory_with_fs_mode(root, opts, cfg!(not(target_os = "windows")))
}

pub fn scan_directory_with_fs_mode(
    root: &Path,
    opts: &ScanOptions,
    case_sensitive_fs: bool,
) -> Result<ScanSnapshot, ScanError> {
    let canon = validate_scan_root(root)?;
    let root_display = strip_bidi_controls(&canon.to_string_lossy());

    let mut entries = Vec::new();
    let mut existing_by_dir: HashMap<Vec<CollisionKey>, HashSet<CollisionKey>> = HashMap::new();
    let mut hidden_subdir_count = 0usize;
    let mut skipped_symlinks = 0usize;
    let mut skipped_errors = 0usize;
    let mut truncated = false;
    let mut next_id = 1u32;

    let max_depth = if opts.recursive { usize::MAX } else { 1 };
    let mut walker = WalkDir::new(&canon)
        .min_depth(1)
        .max_depth(max_depth)
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name()
        .into_iter();

    while let Some(res) = walker.next() {
        let entry = match res {
            Ok(e) => e,
            Err(_) => {
                skipped_errors += 1;
                continue;
            }
        };

        let path = entry.path();
        let Ok(rel) = path.strip_prefix(&canon) else {
            continue;
        };
        let Some(name_os) = path.file_name() else {
            continue;
        };
        let parent_rel = rel.parent().unwrap_or_else(|| Path::new(""));
        let rel_dir = RawRelDir::from_rel_path(parent_rel);
        let raw_name = RawOsString::from_os_str(name_os);
        let dir_key = rel_dir.collision_key(case_sensitive_fs);

        let meta = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(_) => {
                skipped_errors += 1;
                if entry.file_type().is_dir() {
                    walker.skip_current_dir();
                }
                continue;
            }
        };

        let is_symlink = is_symlink_or_reparse_path(path, &meta);
        // Record EVERY existing item in its parent dir so we never clobber hidden/excluded/symlink items.
        existing_by_dir
            .entry(dir_key)
            .or_default()
            .insert(raw_name.collision_key(case_sensitive_fs));

        if is_symlink {
            skipped_symlinks += 1;
            if meta.file_type().is_dir() {
                walker.skip_current_dir();
            }
        }

        let is_dir = meta.file_type().is_dir() && !is_symlink;
        let lossy = raw_name.to_lossy_string();
        let is_hidden = lossy.starts_with('.');
        if is_hidden && !opts.show_hidden {
            if is_dir {
                walker.skip_current_dir();
            }
            continue;
        }
        if !is_symlink && ((is_dir && !opts.include_folders) || (!is_dir && !opts.include_files)) {
            if is_dir && !opts.recursive && !opts.include_folders && entry.depth() == 1 {
                hidden_subdir_count += 1;
            }
            continue;
        }
        if entries.len() >= MAX_SCAN_ENTRIES {
            truncated = true;
            if is_dir {
                walker.skip_current_dir();
            }
            break;
        }

        let has_bidi = contains_bidi_control(&lossy);
        let display_name = strip_bidi_controls(&lossy);
        let is_non_utf8 = !raw_name.is_valid_utf8();
        let ext = if is_dir {
            String::new()
        } else {
            crate::rules::split_stem_ext(&lossy, false).1
        };
        let tags = FileTags::from_metadata(meta.modified().ok(), meta.created().ok());

        entries.push(ScannedEntry {
            id: next_id,
            rel_dir,
            name: raw_name,
            display_name,
            is_dir,
            is_symlink,
            is_non_utf8,
            has_bidi,
            size: if is_dir { 0 } else { meta.len() },
            ext,
            tags,
        });
        next_id += 1;
    }

    Ok(ScanSnapshot {
        root_path: canon,
        root_display,
        entries,
        existing_by_dir,
        hidden_subdir_count,
        skipped_symlinks,
        skipped_errors,
        truncated,
        case_sensitive_fs,
    })
}

/// Lazily populates EXIF and/or audio tags on scanned entries only when active rules request them.
pub fn ensure_media_tags_loaded(snapshot: &mut ScanSnapshot, need_exif: bool, need_audio: bool) {
    if !need_exif && !need_audio {
        return;
    }
    for entry in &mut snapshot.entries {
        if entry.is_dir || entry.is_symlink {
            continue;
        }
        let want_exif = need_exif && !entry.tags.exif_loaded;
        let want_audio = need_audio && !entry.tags.audio_loaded;
        if !want_exif && !want_audio {
            continue;
        }
        let full = crate::raw_name::join_in_dir(
            &snapshot.root_path,
            &entry.rel_dir.to_path_buf(),
            &entry.name,
        );
        read_media_tags(&full, &entry.ext, want_exif, want_audio, &mut entry.tags);
    }
}
