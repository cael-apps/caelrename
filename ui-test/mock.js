(() => {
  "use strict";

  const ALL_LOCALES = window.__MOCK_LOCALES || {};
  const THEMES = Array.isArray(window.__MOCK_THEMES) ? window.__MOCK_THEMES : [];
  const FIXTURE = window.__MOCK_FIXTURE || {};

  const M = {
    calls: [],
    config: {
      theme_mode: "system",
      color_theme: "default",
      accent_light: "default",
      accent_dark: "default",
      ui_font: "default",
      mono_font: "default",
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
      max_journal_entries: 50,
      sidebar_width: 340,
      zoom_percent: 100,
      column_order: ["state", "before", "after", "notes"],
      column_widths: {},
      language: "system",
    },
    themes: THEMES.map((t) => ({ id: t.id, name: t.name, is_user: Boolean(t.is_user) })),
    themeWarnings: [],
    userFonts: { generation: 1, families: [], faces: [], warnings: [] },
    systemFonts: { all: ["Arial", "Georgia", "Segoe UI"], monospace: ["Consolas", "Courier New"] },
    systemDark: false,
    planGen: 1,
  };
  window.__MOCK = M;

  function emit(msg) {
    setTimeout(() => {
      if (typeof window.__caelReceive === "function") {
        window.__caelReceive(msg);
      }
    }, 0);
  }

  function themeCssFor(id) {
    const found = THEMES.find((t) => t.id === id) || THEMES[0];
    return found && typeof found.css === "string" ? found.css : "";
  }

  function resolveEffective() {
    if (M.config.theme_mode === "dark") return "dark";
    if (M.config.theme_mode === "light") return "light";
    return M.systemDark ? "dark" : "light";
  }

  function localePayloadFor(lang) {
    const code = !lang || lang === "system" ? "en-US" : lang;
    const base = ALL_LOCALES[code] || ALL_LOCALES["en-US"];
    if (!base) return null;
    return { ...base, config_language: lang || "system" };
  }

  M.emitFolderLoaded = () => {
    emit({
      type: "folder_loaded",
      plan_gen: M.planGen,
      root_path: FIXTURE.root_path,
      root_display: FIXTURE.root_display,
      hidden_subdir_count: FIXTURE.hidden_subdir_count || 0,
      skipped_symlinks: FIXTURE.skipped_symlinks || 0,
      skipped_errors: FIXTURE.skipped_errors || 0,
      truncated: Boolean(FIXTURE.truncated),
      summary: FIXTURE.summary,
      total_filtered: FIXTURE.total_filtered || 0,
      offset: 0,
      rows: FIXTURE.rows || [],
    });
  };
  M.emitDirect = emit;

  window.ipc = {
    postMessage: (raw) => {
      let msg = null;
      try {
        msg = JSON.parse(raw);
      } catch (_err) {
        return;
      }
      if (!msg || typeof msg.action !== "string") return;
      M.calls.push(msg);

      switch (msg.action) {
        case "update_rules": {
          M.planGen += 1;
          emit({
            type: "plan_updated",
            plan_gen: M.planGen,
            summary: FIXTURE.summary,
            total_filtered: FIXTURE.total_filtered || 0,
            offset: 0,
            rows: FIXTURE.rows || [],
          });
          break;
        }
        case "query_preview": {
          emit({
            type: "preview_slice",
            query_id: msg.query_id,
            plan_gen: msg.plan_gen,
            total_filtered: FIXTURE.total_filtered || 0,
            offset: msg.offset || 0,
            rows: FIXTURE.rows || [],
          });
          break;
        }
        case "set_language": {
          M.config.language = msg.language || "system";
          const i18n = localePayloadFor(M.config.language);
          if (i18n) emit({ type: "i18n_updated", i18n });
          break;
        }
        case "set_pref": {
          const k = msg.key;
          const v = msg.value;
          M.config[k] = v;
          emit({ type: "config_updated", config: { ...M.config } });
          if (
            k === "theme_mode" ||
            k === "color_theme" ||
            k === "accent_light" ||
            k === "accent_dark" ||
            k === "boost_contrast" ||
            k === "backdrop_blur"
          ) {
            emit({
              type: "theme_applied",
              effective_theme: resolveEffective(),
              theme_mode: M.config.theme_mode,
              color_theme: M.config.color_theme,
              boost_contrast: M.config.boost_contrast,
              backdrop_blur: M.config.backdrop_blur,
              css: themeCssFor(M.config.color_theme),
            });
          }
          break;
        }
        case "reload_themes": {
          emit({
            type: "themes_reloaded",
            themes: M.themes.map((t) => ({ ...t })),
            theme_warnings: M.themeWarnings.map((w) => ({ ...w })),
            css: themeCssFor(M.config.color_theme),
          });
          break;
        }
        case "list_fonts": {
          emit({ type: "fonts_listed", fonts: M.systemFonts });
          break;
        }
        case "reload_fonts": {
          emit({ type: "user_fonts_updated", user_fonts: M.userFonts });
          break;
        }
        case "request_ram_metrics": {
          emit({
            type: "ram_metrics",
            metrics: { app_bytes: 12_000_000, webview_bytes: 28_000_000, total_bytes: 40_000_000, webview_processes: 1 },
          });
          break;
        }
        case "check_updates": {
          emit({
            type: "update_result",
            result: {
              status: "up_to_date",
              message: "You are up to date (v0.2.0).",
              retry_after_secs: 30,
            },
          });
          break;
        }
        default:
          break;
      }
    },
  };
})();
