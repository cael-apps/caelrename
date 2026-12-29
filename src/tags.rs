use cael_core::util::{
    has_ntfs_ads_colon, is_symlink_or_reparse_path, is_unc_or_device_path_str, open_nofollow,
    strip_bidi_controls, symlink_targets_unc,
};
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::SystemTime;
use time::format_description::FormatItem;
use time::macros::format_description;
use time::OffsetDateTime;

/// Maximum image file size inspected for EXIF tags (prevents pathological allocations).
pub const MAX_IMAGE_TAG_BYTES: u64 = 128 * 1024 * 1024;
/// Maximum audio file size inspected for ID3/Vorbis/MP4 tags.
pub const MAX_AUDIO_TAG_BYTES: u64 = 512 * 1024 * 1024;
/// Maximum length of any single extracted metadata tag value.
pub const MAX_TAG_VALUE_CHARS: usize = 256;

const FMT_DATE: &[FormatItem<'_>] = format_description!("[year]-[month]-[day]");
const FMT_TIME: &[FormatItem<'_>] = format_description!("[hour]-[minute]-[second]");
const FMT_DATETIME: &[FormatItem<'_>] =
    format_description!("[year]-[month]-[day]_[hour]-[minute]-[second]");
const FMT_YEAR: &[FormatItem<'_>] = format_description!("[year]");
const FMT_MONTH: &[FormatItem<'_>] = format_description!("[month]");
const FMT_DAY: &[FormatItem<'_>] = format_description!("[day]");

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FileTags {
    pub modified_epoch: Option<i64>,
    pub created_epoch: Option<i64>,
    pub exif: HashMap<String, String>,
    pub audio: HashMap<String, String>,
    #[serde(default)]
    pub exif_loaded: bool,
    #[serde(default)]
    pub audio_loaded: bool,
}

impl FileTags {
    pub fn from_metadata(modified: Option<SystemTime>, created: Option<SystemTime>) -> Self {
        let to_epoch = |t: SystemTime| -> Option<i64> {
            t.duration_since(SystemTime::UNIX_EPOCH)
                .ok()
                .map(|d| d.as_secs() as i64)
        };
        Self {
            modified_epoch: modified.and_then(to_epoch),
            created_epoch: created.and_then(to_epoch),
            exif: HashMap::new(),
            audio: HashMap::new(),
            exif_loaded: false,
            audio_loaded: false,
        }
    }

    pub fn lookup_token(&self, token: &str, parent_name: &str, stem: &str, ext: &str) -> String {
        let trimmed = token.trim();
        let lower = trimmed.to_ascii_lowercase();

        match lower.as_str() {
            "name" | "stem" => return stem.to_string(),
            "ext" => return ext.to_string(),
            "parent" | "folder" => return parent_name.to_string(),
            "year" => {
                return self
                    .exif
                    .get("year")
                    .cloned()
                    .or_else(|| format_epoch(self.modified_epoch, FMT_YEAR))
                    .unwrap_or_default()
            }
            "month" => {
                return self
                    .exif
                    .get("month")
                    .cloned()
                    .or_else(|| format_epoch(self.modified_epoch, FMT_MONTH))
                    .unwrap_or_default()
            }
            "day" => {
                return self
                    .exif
                    .get("day")
                    .cloned()
                    .or_else(|| format_epoch(self.modified_epoch, FMT_DAY))
                    .unwrap_or_default()
            }
            "date" | "date:modified" => {
                return format_epoch(self.modified_epoch, FMT_DATE).unwrap_or_default()
            }
            "date:created" => {
                return format_epoch(self.created_epoch, FMT_DATE).unwrap_or_default()
            }
            "time" | "time:modified" => {
                return format_epoch(self.modified_epoch, FMT_TIME).unwrap_or_default()
            }
            "time:created" => {
                return format_epoch(self.created_epoch, FMT_TIME).unwrap_or_default()
            }
            "datetime" | "datetime:modified" => {
                return format_epoch(self.modified_epoch, FMT_DATETIME).unwrap_or_default()
            }
            "datetime:created" => {
                return format_epoch(self.created_epoch, FMT_DATETIME).unwrap_or_default()
            }
            _ => {}
        }

        if trimmed.len() >= 14 && lower.starts_with("date:modified:") {
            return format_custom_date(self.modified_epoch, &trimmed[14..]);
        }
        if trimmed.len() >= 13 && lower.starts_with("date:created:") {
            return format_custom_date(self.created_epoch, &trimmed[13..]);
        }
        if let Some(key) = lower.strip_prefix("exif:") {
            return self.exif.get(key).cloned().unwrap_or_default();
        }
        if let Some(key) = lower.strip_prefix("audio:") {
            return self.audio.get(key).cloned().unwrap_or_default();
        }
        String::new()
    }
}

fn format_epoch(epoch: Option<i64>, fmt: &[FormatItem<'_>]) -> Option<String> {
    let dt = OffsetDateTime::from_unix_timestamp(epoch?).ok()?;
    dt.format(fmt).ok()
}

/// Safe linear-time date format subset supporting `%Y`, `%m`, `%d`, `%H`, `%M`, `%S`, and `%%`.
fn format_custom_date(epoch: Option<i64>, spec: &str) -> String {
    let Some(dt) = epoch.and_then(|e| OffsetDateTime::from_unix_timestamp(e).ok()) else {
        return String::new();
    };
    let mut out = String::with_capacity(spec.len().min(64) + 16);
    let mut chars = spec.chars();
    let mut count = 0usize;
    while let Some(ch) = chars.next() {
        if count >= 64 {
            break;
        }
        count += 1;
        if ch == '%' {
            match chars.next() {
                Some('Y') => out.push_str(&format!("{:04}", dt.year())),
                Some('y') => out.push_str(&format!("{:02}", dt.year().rem_euclid(100))),
                Some('m') => out.push_str(&format!("{:02}", dt.month() as u8)),
                Some('d') => out.push_str(&format!("{:02}", dt.day())),
                Some('H') => out.push_str(&format!("{:02}", dt.hour())),
                Some('M') => out.push_str(&format!("{:02}", dt.minute())),
                Some('S') => out.push_str(&format!("{:02}", dt.second())),
                Some('%') => out.push('%'),
                Some(other) => {
                    out.push('%');
                    out.push(other);
                }
                None => out.push('%'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn is_exif_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "tif" | "tiff" | "heic" | "heif" | "avif" | "png" | "webp"
    )
}

pub fn is_audio_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp3" | "flac" | "m4a" | "mp4" | "ogg" | "opus" | "wav" | "aac" | "wma" | "aiff" | "ape"
    )
}

/// Checks if any template string in the active rule list references EXIF or audio tags.
pub fn templates_need_media_tags(template: &str) -> (bool, bool) {
    let lower = template.to_ascii_lowercase();
    let needs_exif = lower.contains("{exif:")
        || lower.contains("{year}")
        || lower.contains("{month}")
        || lower.contains("{day}");
    let needs_audio = lower.contains("{audio:");
    (needs_exif, needs_audio)
}

fn sanitize_tag_value(raw: &str) -> String {
    let stripped = strip_bidi_controls(raw);
    let cleaned: String = stripped
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TAG_VALUE_CHARS)
        .collect();
    cleaned.trim().to_string()
}

/// Reads EXIF and/or audio metadata from a single local regular file without following symlinks.
pub fn read_media_tags(
    path: &Path,
    ext: &str,
    read_exif: bool,
    read_audio: bool,
    tags: &mut FileTags,
) {
    if is_unc_or_device_path_str(&path.to_string_lossy())
        || has_ntfs_ads_colon(path)
        || symlink_targets_unc(path)
    {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if is_symlink_or_reparse_path(path, &meta) || !meta.file_type().is_file() {
        return;
    }

    if read_exif && !tags.exif_loaded {
        if is_exif_extension(ext) && meta.len() <= MAX_IMAGE_TAG_BYTES {
            read_exif_from_file(path, &mut tags.exif);
        }
        tags.exif_loaded = true;
    }
    if read_audio && !tags.audio_loaded {
        if is_audio_extension(ext) && meta.len() <= MAX_AUDIO_TAG_BYTES {
            read_audio_from_file(path, &mut tags.audio);
        }
        tags.audio_loaded = true;
    }
}

fn read_exif_from_file(path: &Path, out: &mut HashMap<String, String>) {
    let Ok(file) = open_nofollow(path) else {
        return;
    };
    let Ok(fmeta) = file.metadata() else {
        return;
    };
    if !fmeta.file_type().is_file() || fmeta.len() > MAX_IMAGE_TAG_BYTES {
        return;
    }
    let mut reader = BufReader::new(file.take(MAX_IMAGE_TAG_BYTES));
    let Ok(exif) = exif::Reader::new().read_from_container(&mut reader) else {
        return;
    };

    let get_str = |tag: exif::Tag| -> Option<String> {
        let field = exif.get_field(tag, exif::In::PRIMARY)?;
        let val = field.display_value().to_string();
        let cleaned = sanitize_tag_value(val.trim_matches('"'));
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    };

    if let Some(dt_raw) =
        get_str(exif::Tag::DateTimeOriginal).or_else(|| get_str(exif::Tag::DateTime))
    {
        // Typical format: "2026-12-27 14:30:05" or "2026:12:27 14:30:05"
        if let Some((date_part, time_part)) = dt_raw.split_once(' ') {
            let norm_date = date_part.replace(':', "-");
            let norm_time = time_part.replace(':', "-");
            out.insert("date".to_string(), norm_date.clone());
            out.insert("time".to_string(), norm_time.clone());
            out.insert("datetime".to_string(), format!("{norm_date}_{norm_time}"));
            let mut parts = norm_date.split('-');
            if let Some(y) = parts.next() {
                out.insert("year".to_string(), y.to_string());
            }
            if let Some(m) = parts.next() {
                out.insert("month".to_string(), m.to_string());
            }
            if let Some(d) = parts.next() {
                out.insert("day".to_string(), d.to_string());
            }
        }
    }

    let make = get_str(exif::Tag::Make);
    let model = get_str(exif::Tag::Model);
    if let Some(m) = &make {
        out.insert("make".to_string(), m.clone());
    }
    if let Some(m) = &model {
        out.insert("model".to_string(), m.clone());
    }
    match (make, model) {
        (Some(mk), Some(md)) => {
            if md
                .to_ascii_lowercase()
                .starts_with(&mk.to_ascii_lowercase())
            {
                out.insert("camera".to_string(), md);
            } else {
                out.insert("camera".to_string(), format!("{mk} {md}"));
            }
        }
        (None, Some(md)) => {
            out.insert("camera".to_string(), md);
        }
        (Some(mk), None) => {
            out.insert("camera".to_string(), mk);
        }
        (None, None) => {}
    }

    if let Some(lens) = get_str(exif::Tag::LensModel) {
        out.insert("lens".to_string(), lens);
    }
    if let Some(iso) = get_str(exif::Tag::PhotographicSensitivity) {
        out.insert("iso".to_string(), iso);
    }
    if let Some(w) = get_str(exif::Tag::PixelXDimension) {
        out.insert("width".to_string(), w);
    }
    if let Some(h) = get_str(exif::Tag::PixelYDimension) {
        out.insert("height".to_string(), h);
    }
    if let Some(orient) = get_str(exif::Tag::Orientation) {
        out.insert("orientation".to_string(), orient);
    }
}

fn read_audio_from_file(path: &Path, out: &mut HashMap<String, String>) {
    let Ok(file) = open_nofollow(path) else {
        return;
    };
    let Ok(fmeta) = file.metadata() else {
        return;
    };
    if !fmeta.file_type().is_file() || fmeta.len() > MAX_AUDIO_TAG_BYTES {
        return;
    }
    let mut reader = BufReader::new(file);
    let Ok(probe) = Probe::new(&mut reader).guess_file_type() else {
        return;
    };
    let Ok(tagged_file) = probe
        .options(ParseOptions::new().read_cover_art(false))
        .read()
    else {
        return;
    };

    if let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    {
        if let Some(v) = tag.artist() {
            let s = sanitize_tag_value(&v);
            if !s.is_empty() {
                out.insert("artist".to_string(), s);
            }
        }
        if let Some(v) = tag.album() {
            let s = sanitize_tag_value(&v);
            if !s.is_empty() {
                out.insert("album".to_string(), s);
            }
        }
        if let Some(v) = tag.title() {
            let s = sanitize_tag_value(&v);
            if !s.is_empty() {
                out.insert("title".to_string(), s);
            }
        }
        if let Some(v) = tag.track() {
            out.insert("track".to_string(), format!("{v:02}"));
        }
        if let Some(v) = tag.disk() {
            out.insert("disc".to_string(), format!("{v:02}"));
        }
        if let Some(v) = tag.year() {
            out.insert("year".to_string(), v.to_string());
        }
        if let Some(v) = tag.genre() {
            let s = sanitize_tag_value(&v);
            if !s.is_empty() {
                out.insert("genre".to_string(), s);
            }
        }
    }

    let props = tagged_file.properties();
    if let Some(br) = props.audio_bitrate() {
        out.insert("bitrate".to_string(), br.to_string());
    }
    if let Some(sr) = props.sample_rate() {
        out.insert("sample_rate".to_string(), sr.to_string());
    }
}
