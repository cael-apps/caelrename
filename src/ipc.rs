use crate::journal::JournalSummary;
use crate::planner::{PlanIssue, PlanSummary, RowStatus};
use crate::presets::Preset;
use crate::rules::Rule;
use cael_core::fonts::{SystemFonts, UserFontsPayload};
use cael_core::i18n::I18nBootPayload;
use cael_core::metrics::MemoryMetrics;
use cael_shell::csp::safe_json_for_script_tag;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const MAX_IPC_MESSAGE_BYTES: usize = 256 * 1024;
pub const MAX_PREVIEW_LIMIT: usize = 500;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum IpcRequest {
    Ready,
    ChooseFolder,
    OpenFolder {
        path: String,
    },
    Rescan,
    UpdateRules {
        plan_gen: u64,
        rules: Vec<Rule>,
        #[serde(default)]
        filter_text: String,
        #[serde(default)]
        filter_status: String,
    },
    QueryPreview {
        query_id: u64,
        plan_gen: u64,
        offset: usize,
        limit: usize,
        #[serde(default)]
        filter_text: String,
        #[serde(default)]
        filter_status: String,
    },
    RequestApply {
        plan_gen: u64,
    },
    UndoLatest,
    UndoTx {
        tx_id: String,
    },
    RequestClearJournal,
    SavePreset {
        name: String,
        #[serde(default)]
        description: String,
        rules: Vec<Rule>,
    },
    DeletePreset {
        id: String,
    },
    ReloadPresets,
    SetPref {
        key: String,
        value: serde_json::Value,
    },
    OpenThemesDir,
    OpenCustomCss,
    ReloadThemes,
    ExportTheme,
    ListFonts,
    ReloadFonts,
    OpenFontsFolder,
    SetLanguage {
        language: String,
    },
    ReloadLocales,
    OpenLocalesFolder,
    ExportLocaleTemplate {
        mode: String,
    },
    ToggleAlwaysOnTop,
    ToggleFullscreen,
    CheckUpdates,
    OpenExternal {
        url: String,
    },
    RequestRamMetrics,
    ClearRecent,
    DialogResponse {
        id: u64,
        choice: String,
    },
    Exit,
}

pub fn parse_ipc_request(raw: &str) -> Option<IpcRequest> {
    if raw.len() > MAX_IPC_MESSAGE_BYTES {
        return None;
    }
    serde_json::from_str::<IpcRequest>(raw).ok()
}

#[derive(Debug)]
pub enum AppEvent {
    Ipc(IpcRequest),
    OpenExternalFolder(Option<PathBuf>),
    FontsListed(SystemFonts),
    UpdateChecked(cael_core::updater::UpdateCheckResult),
    SystemThemeChanged,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewRowDto {
    pub entry_id: u32,
    pub rel_dir: String,
    pub old_name: String,
    pub new_name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub is_non_utf8: bool,
    pub has_bidi: bool,
    pub via_staging: bool,
    pub status: RowStatus,
    pub issues: Vec<PlanIssue>,
}

#[derive(Debug, Serialize)]
pub struct RecentItemMsg {
    pub path: String,
    pub display: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage<'a> {
    FolderLoaded {
        plan_gen: u64,
        root_path: String,
        root_display: String,
        hidden_subdir_count: usize,
        skipped_symlinks: usize,
        skipped_errors: usize,
        truncated: bool,
        summary: PlanSummary,
        total_filtered: usize,
        offset: usize,
        rows: Vec<PreviewRowDto>,
    },
    PlanUpdated {
        plan_gen: u64,
        summary: PlanSummary,
        total_filtered: usize,
        offset: usize,
        rows: Vec<PreviewRowDto>,
    },
    PreviewSlice {
        query_id: u64,
        plan_gen: u64,
        total_filtered: usize,
        offset: usize,
        rows: Vec<PreviewRowDto>,
    },
    ScanError {
        headline: String,
        detail: String,
    },
    JournalUpdated {
        entries: Vec<JournalSummary>,
    },
    PresetsUpdated {
        presets: Vec<Preset>,
        warnings: Vec<String>,
    },
    ThemeApplied {
        effective_theme: &'static str,
        theme_mode: &'static str,
        color_theme: &'a str,
        boost_contrast: bool,
        backdrop_blur: bool,
        css: &'a str,
    },
    ThemesReloaded {
        themes: Vec<cael_core::themes::ThemeInfo>,
        theme_warnings: Vec<cael_core::themes::ThemeWarning>,
        css: &'a str,
    },
    FontsListed {
        fonts: SystemFonts,
    },
    UserFontsUpdated {
        user_fonts: UserFontsPayload,
    },
    RecentUpdated {
        items: Vec<RecentItemMsg>,
    },
    ConfigUpdated {
        config: &'a crate::config::AppConfig,
    },
    I18nUpdated {
        i18n: I18nBootPayload,
    },
    RamMetrics {
        metrics: MemoryMetrics,
    },
    UpdateResult {
        result: cael_core::updater::UpdateCheckResult,
    },
    Dialog {
        spec: cael_shell::dialog::AppDialogSpec,
    },
    Toast {
        message: String,
    },
}

pub fn build_push_script(msg: &ServerMessage<'_>) -> String {
    let payload = safe_json_for_script_tag(msg);
    format!("window.__caelReceive && window.__caelReceive({payload});")
}
