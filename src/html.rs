use crate::config::AppConfig;
use crate::journal::JournalSummary;
use crate::presets::Preset;
use crate::{APP_VERSION, META};
use cael_core::fonts::UserFontsPayload;
use cael_core::i18n::{strip_unsafe_bidi_controls, I18nBootPayload, Localizer};
use cael_core::themes::{
    load_custom_css, load_themes, neutralize_style_close, resolve_theme_css, ThemeInfo,
    ThemeWarning,
};
use cael_core::util::{escape_html_text, strip_bidi_controls};
use cael_shell::appearance::{effective_theme_str, ThemeMode};
use cael_shell::csp::{build_csp, generate_nonce, safe_json_for_script_tag, CspOptions};
use cael_shell::webview::custom_protocol_origin;
use cael_ui::{
    render_html_root_attrs_with_locale, render_shared_overlays_html_i18n, render_skip_link_html,
    render_sr_announcer_html,
};
use serde::Serialize;

#[derive(Serialize)]
struct RecentDisplayItem {
    path: String,
    display: String,
}

#[derive(Serialize)]
struct BootPayload<'a> {
    app_name: &'static str,
    version: &'static str,
    description: &'a str,
    repo_url: String,
    license_url: String,
    is_windows: bool,
    config: &'a AppConfig,
    effective_theme: &'static str,
    themes: Vec<ThemeInfo>,
    theme_warnings: Vec<ThemeWarning>,
    recent_display: Vec<RecentDisplayItem>,
    presets: &'a [Preset],
    preset_warnings: &'a [String],
    journal: &'a [JournalSummary],
    initial_folder: Option<String>,
    config_path_display: String,
    themes_dir_display: String,
    presets_dir_display: String,
    custom_css_display: String,
    i18n: I18nBootPayload,
    user_fonts: &'a UserFontsPayload,
}

pub fn render_theme_style_payload(color_theme: &str) -> String {
    let theme_css = neutralize_style_close(&resolve_theme_css(&META, color_theme));
    let custom_css = neutralize_style_close(&load_custom_css(&META));
    if custom_css.trim().is_empty() {
        theme_css
    } else {
        format!("{theme_css}\n/* custom.css */\n{custom_css}")
    }
}

#[allow(clippy::too_many_arguments)]
pub fn build_index_html(
    cfg: &AppConfig,
    system_dark: bool,
    initial_folder: Option<&str>,
    presets: &[Preset],
    preset_warnings: &[String],
    journal: &[JournalSummary],
    localizer: &Localizer,
    i18n_payload: I18nBootPayload,
    user_fonts: &UserFontsPayload,
) -> String {
    let nonce = generate_nonce();
    let app_origin = custom_protocol_origin(META.slug);
    let csp = build_csp(&CspOptions {
        nonce: &nonce,
        app_origin: &app_origin,
        extra_img_origins: &[],
        allow_remote_https_images: false,
        allow_data_images: true,
        allow_unsafe_inline_styles: true,
    });

    let effective_theme = effective_theme_str(cfg.theme_mode, system_dark);
    let mode_str = match cfg.theme_mode {
        ThemeMode::System => "system",
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    };
    let root_attrs = render_html_root_attrs_with_locale(
        localizer.active_locale(),
        localizer.dir().as_str(),
        effective_theme,
        mode_str,
        cfg.boost_contrast,
        cfg.backdrop_blur,
    );
    let style_css = render_theme_style_payload(&cfg.color_theme);
    let t = |key: &str| escape_html_text(&strip_unsafe_bidi_controls(localizer.t(key)));

    let skip_link = render_skip_link_html(
        "#diff-scroll-wrap",
        &strip_unsafe_bidi_controls(localizer.t("caelrename.a11y.skip_to_preview")),
    );
    let sr_announcer = render_sr_announcer_html();
    let overlays = render_shared_overlays_html_i18n(
        &strip_unsafe_bidi_controls(localizer.t("common.a11y.context_menu")),
        &strip_unsafe_bidi_controls(localizer.t("common.a11y.command_palette")),
    );

    let recent_display = cfg
        .recent_dirs
        .iter()
        .map(|p| RecentDisplayItem {
            path: p.clone(),
            display: strip_bidi_controls(p),
        })
        .collect();
    let theme_catalog = load_themes(&META);
    let boot = BootPayload {
        app_name: META.display_name,
        version: APP_VERSION,
        description: localizer.t("caelrename.app.description"),
        repo_url: META.repo_url(),
        license_url: "https://opensource.org/license/mit".to_string(),
        is_windows: cfg!(target_os = "windows"),
        config: cfg,
        effective_theme,
        themes: theme_catalog.themes,
        theme_warnings: theme_catalog.warnings,
        recent_display,
        presets,
        preset_warnings,
        journal,
        initial_folder: initial_folder.map(strip_bidi_controls),
        config_path_display: strip_bidi_controls(&META.config_toml_path().to_string_lossy()),
        themes_dir_display: strip_bidi_controls(&META.themes_dir().to_string_lossy()),
        presets_dir_display: strip_bidi_controls(
            &META.config_dir().join("presets").to_string_lossy(),
        ),
        custom_css_display: strip_bidi_controls(&META.custom_css_path().to_string_lossy()),
        i18n: i18n_payload,
        user_fonts,
    };
    let safe_boot_json = safe_json_for_script_tag(&boot);

    let toolbar_aria = t("caelrename.a11y.toolbar");
    let rules_aria = t("caelrename.a11y.rules_sidebar");
    let presets_label = t("caelrename.presets.label");
    let preset_load = t("caelrename.presets.load");
    let preset_save = t("caelrename.presets.save");
    let preset_delete = t("caelrename.presets.delete");
    let rules_title = t("caelrename.rules.title");
    let add_rule_label = t("caelrename.rules.add_rule");
    let rules_empty = t("caelrename.rules.empty");
    let clear_rules = t("caelrename.rules.clear_all");
    let welcome_aria = t("caelrename.a11y.welcome");
    let empty_subtitle = t("caelrename.empty.subtitle");
    let empty_choose_folder = t("caelrename.empty.choose_folder");
    let empty_recent = t("caelrename.empty.recent_folders");
    let empty_clear = t("caelrename.empty.clear");
    let summary_region_aria = t("caelrename.a11y.summary_bar");
    let filter_text_label = t("caelrename.filter.text_label");
    let filter_text_placeholder = t("caelrename.filter.text_placeholder");
    let filter_status_label = t("caelrename.filter.status_label");
    let filter_all = t("caelrename.filter.status_all");
    let filter_changed = t("caelrename.filter.status_changed");
    let filter_errors = t("caelrename.filter.status_errors");
    let filter_special = t("caelrename.filter.status_special");
    let filter_skipped = t("caelrename.filter.status_skipped");
    let col_state = t("caelrename.table.col_state");
    let col_before = t("caelrename.table.col_before");
    let col_after = t("caelrename.table.col_after");
    let col_notes = t("caelrename.table.col_notes");
    let rescan_title = t("caelrename.toolbar.rescan_title");
    let rescan_aria = t("caelrename.menu.rescan");
    let scope_recursive = t("caelrename.scope.recursive");
    let scope_folders = t("caelrename.scope.include_folders");
    let scope_hidden = t("caelrename.scope.show_hidden");
    let btn_apply = t("caelrename.action.apply");
    let btn_undo = t("caelrename.action.undo");
    let btn_history = t("caelrename.action.history");
    let sidebar_width = cfg.sidebar_width;

    format!(
        r#"<!DOCTYPE html>
<html {root_attrs}>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{csp}">
<title>CaelRename</title>
<link rel="stylesheet" href="/cael/base-tokens.css">
<link rel="stylesheet" href="/cael/chrome.css">
<link rel="stylesheet" href="/app.css">
<style id="cael-theme-style">{style_css}</style>
<script nonce="{nonce}">window.__BOOT__={safe_boot_json};</script>
</head>
<body>
<div id="app-root">
  {skip_link}
  {sr_announcer}
  <header id="toolbar" role="toolbar" aria-label="{toolbar_aria}" data-i18n-aria-label="caelrename.a11y.toolbar"></header>

  <div id="workspace" class="workspace" style="--sidebar-width: {sidebar_width}px;">
    <aside id="rules-sidebar" class="rules-sidebar" aria-label="{rules_aria}" data-i18n-aria-label="caelrename.a11y.rules_sidebar" tabindex="-1">
      <div class="preset-bar">
        <label class="sidebar-label" for="preset-select" data-i18n="caelrename.presets.label">{presets_label}</label>
        <div class="preset-row">
          <select id="preset-select" aria-label="{presets_label}" data-i18n-aria-label="caelrename.presets.label"></select>
          <button type="button" class="mini-btn" id="btn-preset-load" data-i18n="caelrename.presets.load">{preset_load}</button>
          <button type="button" class="mini-btn" id="btn-preset-save" data-i18n="caelrename.presets.save">{preset_save}</button>
          <button type="button" class="mini-btn cael-btn-danger" id="btn-preset-delete" disabled data-i18n="caelrename.presets.delete">{preset_delete}</button>
        </div>
        <div id="preset-warnings" class="inline-warnings hidden" role="status"></div>
      </div>

      <div class="rules-header">
        <h2 class="section-title" data-i18n="caelrename.rules.title">{rules_title}</h2>
        <button type="button" class="link-btn" id="btn-rules-clear" data-i18n="caelrename.rules.clear_all">{clear_rules}</button>
      </div>

      <div id="rule-stack" class="rule-stack" role="list" aria-label="{rules_title}"></div>
      <div id="rules-empty" class="rules-empty" data-i18n="caelrename.rules.empty">{rules_empty}</div>
      <div id="compile-errors" class="compile-errors hidden" role="alert"></div>

      <div class="add-rule-bar">
        <label class="sr-only" for="add-rule-kind" data-i18n="caelrename.rules.add_rule">{add_rule_label}</label>
        <select id="add-rule-kind"></select>
        <button type="button" class="about-btn about-btn-primary" id="btn-add-rule" data-i18n="caelrename.rules.add_rule">{add_rule_label}</button>
      </div>
    </aside>

    <div id="sidebar-resizer" class="cael-resizer" role="separator" aria-orientation="vertical" aria-label="Resize rules sidebar" aria-valuemin="220" aria-valuemax="560" aria-valuenow="{sidebar_width}" tabindex="0"></div>

    <main id="main-pane" class="main-pane" tabindex="-1">
      <section id="empty-state" class="empty-state" aria-label="{welcome_aria}" data-i18n-aria-label="caelrename.a11y.welcome">
        <div class="empty-card">
          <img class="empty-icon" src="/icon-128.png" alt="">
          <h1>CaelRename</h1>
          <p class="empty-subtitle" data-i18n="caelrename.empty.subtitle">{empty_subtitle}</p>
          <div class="empty-actions">
            <button class="about-btn about-btn-primary" id="btn-empty-open" type="button" data-i18n="caelrename.empty.choose_folder">{empty_choose_folder}</button>
          </div>
          <div id="recent-dirs-section" class="recent-section hidden">
            <div class="recent-header">
              <h2 data-i18n="caelrename.empty.recent_folders">{empty_recent}</h2>
              <button class="link-btn" id="btn-clear-recent" type="button" data-i18n="caelrename.empty.clear">{empty_clear}</button>
            </div>
            <ul id="recent-dirs-list" class="recent-list"></ul>
          </div>
        </div>
      </section>

      <section id="preview-view" class="preview-view hidden">
        <div class="folder-action-bar">
          <div class="folder-path-wrap">
            <bdi id="active-folder-path" class="active-folder-path cael-ltr-isolate" dir="ltr"></bdi>
          </div>
          <div class="scope-toggles">
            <button type="button" class="tb-btn rescan-btn" id="btn-rescan" title="{rescan_title}" aria-label="{rescan_aria}" data-i18n-title="caelrename.toolbar.rescan_title" data-i18n-aria-label="caelrename.menu.rescan" disabled><svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" focusable="false"><path d="M1.705 8.005a.75.75 0 0 1 .834.656 5.5 5.5 0 0 0 9.592 2.97l-1.204-1.204a.25.25 0 0 1 .177-.427h3.646a.25.25 0 0 1 .25.25v3.646a.25.25 0 0 1-.427.177l-1.38-1.38A7.002 7.002 0 0 1 1.05 8.84a.75.75 0 0 1 .656-.834ZM8 2.5a5.487 5.487 0 0 0-4.131 1.869l1.204 1.204A.25.25 0 0 1 4.896 6H1.25A.25.25 0 0 1 1 5.75V2.104a.25.25 0 0 1 .427-.177l1.38 1.38A7.002 7.002 0 0 1 14.95 7.16a.75.75 0 0 1-1.49.178A5.5 5.5 0 0 0 8 2.5Z"/></svg></button>
            <label class="toggle-chip"><input type="checkbox" id="chk-recursive"><span data-i18n="caelrename.scope.recursive">{scope_recursive}</span></label>
            <label class="toggle-chip"><input type="checkbox" id="chk-include-folders"><span data-i18n="caelrename.scope.include_folders">{scope_folders}</span></label>
            <label class="toggle-chip"><input type="checkbox" id="chk-show-hidden"><span data-i18n="caelrename.scope.show_hidden">{scope_hidden}</span></label>
          </div>
          <div class="primary-actions">
            <button type="button" class="about-btn" id="btn-undo-latest" disabled data-i18n="caelrename.action.undo">{btn_undo}</button>
            <button type="button" class="about-btn" id="btn-history" data-i18n="caelrename.action.history">{btn_history}</button>
            <button type="button" class="about-btn about-btn-primary" id="btn-apply-rename" disabled data-i18n="caelrename.action.apply">{btn_apply}</button>
          </div>
        </div>

        <div id="summary-bar" class="summary-bar" role="region" aria-label="{summary_region_aria}" data-i18n-aria-label="caelrename.a11y.summary_bar">
          <div id="summary-chips" class="summary-chips" aria-live="polite"></div>
          <div class="filter-controls" role="search">
            <label class="sr-only" for="filter-text" data-i18n="caelrename.filter.text_label">{filter_text_label}</label>
            <input id="filter-text" type="search" placeholder="{filter_text_placeholder}" data-i18n-placeholder="caelrename.filter.text_placeholder" autocomplete="off" spellcheck="false">
            <label class="sr-only" for="filter-status" data-i18n="caelrename.filter.status_label">{filter_status_label}</label>
            <select id="filter-status">
              <option value="all" data-i18n="caelrename.filter.status_all">{filter_all}</option>
              <option value="changed" data-i18n="caelrename.filter.status_changed">{filter_changed}</option>
              <option value="errors" data-i18n="caelrename.filter.status_errors">{filter_errors}</option>
              <option value="special" data-i18n="caelrename.filter.status_special">{filter_special}</option>
              <option value="skipped" data-i18n="caelrename.filter.status_skipped">{filter_skipped}</option>
            </select>
          </div>
        </div>

        <div id="diff-scroll-wrap" class="diff-scroll-wrap" dir="ltr" tabindex="0" role="region" aria-label="Before and after rename preview">
          <div id="diff-header" class="diff-grid-row diff-grid-header" dir="ltr" role="row">
            <div class="diff-cell diff-col-header col-state" data-col="state" data-i18n="caelrename.table.col_state">{col_state}</div>
            <div class="diff-cell diff-col-header col-before" data-col="before" data-i18n="caelrename.table.col_before">{col_before}</div>
            <div class="diff-cell diff-col-header col-after" data-col="after" data-i18n="caelrename.table.col_after">{col_after}</div>
            <div class="diff-cell diff-col-header col-notes" data-col="notes" data-i18n="caelrename.table.col_notes">{col_notes}</div>
          </div>
          <div id="diff-spacer" class="diff-spacer">
            <div id="diff-viewport" class="diff-viewport"></div>
          </div>
        </div>
      </section>
    </main>
  </div>

  <footer id="status-bar" role="contentinfo"></footer>

  <div id="history-modal" class="cael-modal-backdrop hidden" aria-modal="true" role="dialog" aria-labelledby="history-modal-title"></div>
  <div id="preset-save-modal" class="cael-modal-backdrop hidden" aria-modal="true" role="dialog" aria-labelledby="preset-save-title"></div>

  {overlays}
</div>
<script nonce="{nonce}" src="/cael/i18n.js"></script>
<script nonce="{nonce}" src="/cael/chrome.js"></script>
<script nonce="{nonce}" src="/app.js"></script>
</body>
</html>"#
    )
}
