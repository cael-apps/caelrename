use cael_core::fonts::{sanitize_font_pref, FONT_VALUE_DEFAULT};
use cael_core::i18n::sanitize_config_language;
use cael_core::themes::{sanitize_accent_pref, sanitize_theme_id, ACCENT_VALUE_DEFAULT};
use cael_core::util::{has_ntfs_ads_colon, is_unc_or_device_path_str, paths_equal};
use cael_shell::appearance::ThemeMode;
use cael_shell::config_store::ClampableConfig;
use cael_shell::window::WindowGeometry;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const MAX_RECENT_DIRS: usize = 10;
pub const MIN_ZOOM_PERCENT: u32 = 50;
pub const MAX_ZOOM_PERCENT: u32 = 250;
pub const DEFAULT_ZOOM_PERCENT: u32 = 100;
pub const DEFAULT_MAX_JOURNAL_ENTRIES: usize = 50;
pub const MIN_JOURNAL_ENTRIES: usize = 1;
pub const MAX_JOURNAL_ENTRIES: usize = 200;
pub const MIN_SIDEBAR_WIDTH: u32 = 220;
pub const MAX_SIDEBAR_WIDTH: u32 = 560;
pub const DEFAULT_SIDEBAR_WIDTH: u32 = 340;
pub const DEFAULT_COLUMN_ORDER: [&str; 4] = ["state", "before", "after", "notes"];

pub fn column_width_bounds(key: &str) -> Option<(u32, u32)> {
    match key {
        "state" => Some((76, 280)),
        "before" => Some((120, 900)),
        "after" => Some((120, 900)),
        "notes" => Some((100, 800)),
        _ => None,
    }
}

pub fn sanitize_column_order<S: AsRef<str>>(raw: &[S]) -> Vec<String> {
    let mut out = Vec::with_capacity(DEFAULT_COLUMN_ORDER.len());
    for entry in raw {
        let key = entry.as_ref();
        if DEFAULT_COLUMN_ORDER.contains(&key) && !out.iter().any(|existing| existing == key) {
            out.push(key.to_string());
        }
    }
    for key in DEFAULT_COLUMN_ORDER {
        if !out.iter().any(|existing| existing == key) {
            out.push(key.to_string());
        }
    }
    out
}

pub fn sanitize_column_widths(raw: &BTreeMap<String, u32>) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    for (key, &width) in raw {
        if let Some((min, max)) = column_width_bounds(key) {
            out.insert(key.clone(), width.clamp(min, max));
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme_mode: ThemeMode,
    pub color_theme: String,
    pub accent_light: String,
    pub accent_dark: String,
    pub language: String,
    pub ui_font: String,
    pub mono_font: String,
    pub boost_contrast: bool,
    pub backdrop_blur: bool,
    pub match_titlebar_color: bool,
    pub mica_backdrop: bool,
    pub gpu_acceleration: bool,
    pub show_ram_metrics: bool,
    pub always_on_top: bool,
    pub show_hidden: bool,
    pub include_files: bool,
    pub include_folders: bool,
    pub recursive: bool,
    pub max_journal_entries: usize,
    pub sidebar_width: u32,
    pub zoom_percent: u32,
    pub column_order: Vec<String>,
    pub column_widths: BTreeMap<String, u32>,
    pub recent_dirs: Vec<String>,
    pub window: WindowGeometry,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::System,
            color_theme: "default".to_string(),
            accent_light: ACCENT_VALUE_DEFAULT.to_string(),
            accent_dark: ACCENT_VALUE_DEFAULT.to_string(),
            language: "system".to_string(),
            ui_font: FONT_VALUE_DEFAULT.to_string(),
            mono_font: FONT_VALUE_DEFAULT.to_string(),
            boost_contrast: false,
            backdrop_blur: false,
            match_titlebar_color: true,
            mica_backdrop: false,
            gpu_acceleration: false,
            show_ram_metrics: false,
            always_on_top: false,
            show_hidden: false,
            include_files: true,
            include_folders: false,
            recursive: false,
            max_journal_entries: DEFAULT_MAX_JOURNAL_ENTRIES,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            zoom_percent: DEFAULT_ZOOM_PERCENT,
            column_order: DEFAULT_COLUMN_ORDER
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            column_widths: BTreeMap::new(),
            recent_dirs: Vec::new(),
            window: WindowGeometry::default(),
        }
    }
}

impl ClampableConfig for AppConfig {
    fn clamp(&mut self) {
        self.window.clamp();
        self.color_theme = sanitize_theme_id(&self.color_theme);
        self.accent_light = sanitize_accent_pref(&self.accent_light);
        self.accent_dark = sanitize_accent_pref(&self.accent_dark);
        self.language = sanitize_config_language(&self.language);
        self.ui_font = sanitize_font_pref(&self.ui_font);
        self.mono_font = sanitize_font_pref(&self.mono_font);
        self.max_journal_entries = self
            .max_journal_entries
            .clamp(MIN_JOURNAL_ENTRIES, MAX_JOURNAL_ENTRIES);
        self.sidebar_width = self
            .sidebar_width
            .clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
        self.zoom_percent = self.zoom_percent.clamp(MIN_ZOOM_PERCENT, MAX_ZOOM_PERCENT);
        self.column_order = sanitize_column_order(&self.column_order);
        self.column_widths = sanitize_column_widths(&self.column_widths);
        let mut cleaned = Vec::with_capacity(self.recent_dirs.len().min(MAX_RECENT_DIRS));
        for raw in self.recent_dirs.drain(..) {
            if !is_allowed_recent_entry(&raw) {
                continue;
            }
            let p = Path::new(&raw);
            if cleaned
                .iter()
                .any(|existing: &String| paths_equal(Path::new(existing), p))
            {
                continue;
            }
            cleaned.push(raw);
            if cleaned.len() >= MAX_RECENT_DIRS {
                break;
            }
        }
        self.recent_dirs = cleaned;
    }
}

impl AppConfig {
    pub fn record_recent_dir(&mut self, path: &str) {
        if !is_allowed_recent_entry(path) {
            return;
        }
        let target = Path::new(path);
        self.recent_dirs
            .retain(|existing| !paths_equal(Path::new(existing), target));
        self.recent_dirs.insert(0, path.to_string());
        if self.recent_dirs.len() > MAX_RECENT_DIRS {
            self.recent_dirs.truncate(MAX_RECENT_DIRS);
        }
    }
}

fn is_allowed_recent_entry(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || raw.contains('\0') {
        return false;
    }
    if is_unc_or_device_path_str(trimmed) {
        return false;
    }
    if has_ntfs_ads_colon(Path::new(trimmed)) {
        return false;
    }
    true
}
