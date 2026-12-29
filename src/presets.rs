use crate::rules::{CaseMode, ExtMode, Position, Rule, RuleKind, RuleTarget};
use cael_core::storage::{atomic_write_file, read_bytes_capped};
use cael_core::util::{
    ensure_safe_dir_with_base, has_ntfs_ads_colon, is_symlink_or_reparse_path,
    is_unc_or_device_path_str, strip_bidi_controls,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_PRESET_BYTES: u64 = 128 * 1024;
pub const MAX_PRESET_FILES: usize = 100;
pub const MAX_PRESET_NAME_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    pub rules: Vec<Rule>,
}

pub fn builtin_presets() -> Vec<Preset> {
    vec![
        Preset {
            id: "builtin-photo-exif".to_string(),
            name: "Photo Date Prefix (EXIF)".to_string(),
            description:
                "Prefixes image filenames with EXIF capture date and lowercases extension."
                    .to_string(),
            builtin: true,
            rules: vec![
                Rule {
                    id: "r1".to_string(),
                    enabled: true,
                    spec: RuleKind::InsertTemplate {
                        template: "{exif:date}".to_string(),
                        position: Position::Prefix,
                        separator: "_".to_string(),
                    },
                },
                Rule {
                    id: "r2".to_string(),
                    enabled: true,
                    spec: RuleKind::Extension {
                        mode: ExtMode::Lower,
                        value: String::new(),
                    },
                },
            ],
        },
        Preset {
            id: "builtin-music-tags".to_string(),
            name: "Music Track - Artist - Title".to_string(),
            description: "Formats audio files using ID3/Vorbis/MP4 track, artist, and title tags."
                .to_string(),
            builtin: true,
            rules: vec![Rule {
                id: "r1".to_string(),
                enabled: true,
                spec: RuleKind::InsertTemplate {
                    template: "{audio:track} - {audio:artist} - {audio:title}".to_string(),
                    position: Position::Replace,
                    separator: String::new(),
                },
            }],
        },
        Preset {
            id: "builtin-web-slug".to_string(),
            name: "Clean Web Slugs (kebab-case)".to_string(),
            description: "Converts stems to kebab-case and lowercases extensions.".to_string(),
            builtin: true,
            rules: vec![
                Rule {
                    id: "r1".to_string(),
                    enabled: true,
                    spec: RuleKind::Case {
                        mode: CaseMode::KebabCase,
                        target: RuleTarget::Stem,
                    },
                },
                Rule {
                    id: "r2".to_string(),
                    enabled: true,
                    spec: RuleKind::Extension {
                        mode: ExtMode::Lower,
                        value: String::new(),
                    },
                },
            ],
        },
        Preset {
            id: "builtin-seq-counter".to_string(),
            name: "Sequential Counter (001_)".to_string(),
            description: "Prepends a zero-padded 3-digit counter to each item.".to_string(),
            builtin: true,
            rules: vec![Rule {
                id: "r1".to_string(),
                enabled: true,
                spec: RuleKind::Counter {
                    start: 1,
                    step: 1,
                    pad_width: 3,
                    position: Position::Prefix,
                    separator: "_".to_string(),
                },
            }],
        },
    ]
}

/// Sanitizes a preset ID strictly to lowercase ASCII letters, digits, hyphens, and underscores.
pub fn sanitize_preset_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_PRESET_NAME_LEN {
        return Err("Preset name must be 1–64 characters.".to_string());
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut prev_dash = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if matches!(ch, ' ' | '-' | '_') && !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() || out.starts_with("builtin-") {
        return Err("Preset name is invalid or reserved.".to_string());
    }
    Ok(out)
}

fn preset_file_path(dir: &Path, id: &str) -> Result<PathBuf, String> {
    let safe_id = sanitize_preset_id(id)?;
    let path = dir.join(format!("{safe_id}.toml"));
    if is_unc_or_device_path_str(&path.to_string_lossy()) || has_ntfs_ads_colon(&path) {
        return Err("Invalid preset path.".to_string());
    }
    Ok(path)
}

pub fn load_all_presets(dir: &Path, app_base: Option<&Path>) -> (Vec<Preset>, Vec<String>) {
    let mut presets = builtin_presets();
    let mut warnings = Vec::new();

    if is_unc_or_device_path_str(&dir.to_string_lossy()) || has_ntfs_ads_colon(dir) {
        warnings.push("Blocked unsafe presets directory path.".to_string());
        return (presets, warnings);
    }
    if let Some(base) = app_base {
        if cael_core::util::has_relative_symlink_component(base, dir) {
            warnings.push("Skipped symlinked presets directory.".to_string());
            return (presets, warnings);
        }
    }
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return (presets, warnings);
    };
    if is_symlink_or_reparse_path(dir, &meta) || !meta.file_type().is_dir() {
        warnings.push("Skipped invalid presets directory.".to_string());
        return (presets, warnings);
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return (presets, warnings);
    };

    let mut paths: Vec<PathBuf> = read_dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        })
        .take(MAX_PRESET_FILES)
        .collect();
    paths.sort();

    for path in paths {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("preset.toml")
            .to_string();
        match read_bytes_capped(&path, MAX_PRESET_BYTES) {
            Ok((bytes, _)) => match std::str::from_utf8(&bytes)
                .map_err(|_| "Preset file is not valid UTF-8.".to_string())
                .and_then(|text| {
                    toml::from_str::<Preset>(text).map_err(|e| format!("Invalid TOML: {e}"))
                }) {
                Ok(mut preset) => {
                    preset.builtin = false;
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        if let Ok(safe_id) = sanitize_preset_id(stem) {
                            preset.id = safe_id;
                            preset.name = strip_bidi_controls(&preset.name);
                            preset.description = strip_bidi_controls(&preset.description);
                            if preset.name.trim().is_empty() {
                                preset.name = preset.id.clone();
                            }
                            if preset.rules.len() <= crate::rules::MAX_RULES {
                                presets.push(preset);
                            } else {
                                warnings.push(format!("Skipped {fname}: too many rules."));
                            }
                        } else {
                            warnings.push(format!("Skipped {fname}: invalid preset ID."));
                        }
                    }
                }
                Err(msg) => warnings.push(format!("Skipped {fname}: {msg}")),
            },
            Err(err) => warnings.push(format!("Skipped {fname}: {err}")),
        }
    }

    (presets, warnings)
}

pub fn save_user_preset(
    dir: &Path,
    app_base: Option<&Path>,
    name: &str,
    description: &str,
    rules: &[Rule],
) -> Result<Preset, String> {
    if rules.len() > crate::rules::MAX_RULES {
        return Err(format!(
            "Presets can contain at most {} rules.",
            crate::rules::MAX_RULES
        ));
    }
    let id = sanitize_preset_id(name)?;
    ensure_safe_dir_with_base(app_base, dir)?;
    let canon_dir = cael_core::util::canonical_local_path(dir)
        .map_err(|_| "Invalid presets directory path.".to_string())?;
    let target = preset_file_path(&canon_dir, &id)?;
    let preset = Preset {
        id: id.clone(),
        name: name.trim().chars().take(MAX_PRESET_NAME_LEN).collect(),
        description: description.trim().chars().take(240).collect(),
        builtin: false,
        rules: rules.to_vec(),
    };
    let encoded = toml::to_string_pretty(&preset).map_err(|e| format!("Serialize error: {e}"))?;
    atomic_write_file(
        &target,
        Some(&canon_dir),
        encoded.as_bytes(),
        MAX_PRESET_BYTES,
    )
    .map_err(|e| format!("Could not save preset: {e}"))?;
    Ok(preset)
}

pub fn delete_user_preset(dir: &Path, app_base: Option<&Path>, id: &str) -> Result<(), String> {
    if id.starts_with("builtin-") {
        return Err("Built-in presets cannot be deleted.".to_string());
    }
    if let Some(base) = app_base {
        if cael_core::util::has_relative_symlink_component(base, dir) {
            return Err("Invalid presets directory.".to_string());
        }
    }
    let target = preset_file_path(dir, id)?;
    let meta = std::fs::symlink_metadata(&target).map_err(|_| "Preset not found.".to_string())?;
    if is_symlink_or_reparse_path(&target, &meta) || !meta.file_type().is_file() {
        return Err("Refusing to delete non-regular preset path.".to_string());
    }
    std::fs::remove_file(&target).map_err(|e| format!("Could not delete preset: {e}"))
}
