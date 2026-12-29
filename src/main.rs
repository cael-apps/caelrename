#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use cael_core::app_meta::AppMeta;
use cael_core::fonts::{list_system_fonts, sanitize_font_pref, UserFontStore};
use cael_core::i18n::{sanitize_config_language, write_exported_locale_atomic, Localizer};
use cael_core::metrics::sample_memory_metrics;
use cael_core::single_instance;
use cael_core::themes::{
    build_export_theme_css, invalidate_themes_cache, load_themes, render_theme_style_payload,
    sanitize_accent_pref, sanitize_theme_id, write_exported_theme_atomic,
};
use cael_core::updater::check_for_updates;
use cael_core::util::{ensure_safe_dir, strip_bidi_controls};
use cael_core::windows_assoc;
use cael_shell::appearance::{apply_window_appearance, effective_theme_str, ThemeMode};
use cael_shell::config_store::{load_from, DebouncedConfigWriter};
use cael_shell::dialog::{AppDialogSpec, PendingDialogGuard};
use cael_shell::protocol::{build_asset_response, resolve_cael_asset};
#[cfg(target_os = "windows")]
use cael_shell::webview::build_webview2_browser_args;
use cael_shell::webview::{
    cleanup_stale_ephemeral_profiles, init_linux_webkit_env_pre_threads, prepare_web_context,
    WebViewLaunchOptions,
};
use cael_shell::window::{
    build_zero_flash_window, toggle_always_on_top, window_hwnd, ZeroFlashWindowOptions,
};
use caelrename::config::{
    sanitize_column_order, sanitize_column_widths, AppConfig, MAX_JOURNAL_ENTRIES,
    MAX_SIDEBAR_WIDTH, MAX_ZOOM_PERCENT, MIN_JOURNAL_ENTRIES, MIN_SIDEBAR_WIDTH, MIN_ZOOM_PERCENT,
};
use caelrename::executor::{execute_plan, execute_undo_tx};
use caelrename::html::build_index_html;
use caelrename::i18n::{build_export_locale_json, load_runtime_i18n};
use caelrename::ipc::{
    build_push_script, parse_ipc_request, AppEvent, IpcRequest, PreviewRowDto, RecentItemMsg,
    ServerMessage, MAX_PREVIEW_LIMIT,
};
use caelrename::journal::UndoJournal;
use caelrename::planner::{build_plan, safe_display_name, PlannedItem, RenamePlan, RowStatus};
use caelrename::presets::{delete_user_preset, load_all_presets, save_user_preset};
use caelrename::rules::{CompiledPipeline, Rule};
use caelrename::scanner::{
    ensure_media_tags_loaded, scan_directory, ScanError, ScanOptions, ScanSnapshot,
};
use caelrename::{APP_VERSION, META};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::Fullscreen;
use wry::http::{header, Response, StatusCode};
use wry::WebViewBuilder;

const ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");
const ICON_128_PNG: &[u8] = include_bytes!("../assets/icon-128.png");
const APP_CSS: &str = include_str!("../assets/app.css");
const APP_JS: &str = include_str!("../assets/app.js");

struct CliArgs {
    new_window: bool,
    initial_folder: Option<PathBuf>,
}

enum PendingDialogKind {
    ApplyRename { plan_gen: u64 },
    ClearJournal,
    UndoTx { tx_id: String },
    ExternalLink(String),
}

fn print_help(localizer: &Localizer) {
    let description = localizer.t("caelrename.app.description");
    println!(
        "{}",
        localizer.t_fmt(
            "caelrename.cli.help",
            &[
                ("app", META.display_name),
                ("version", APP_VERSION),
                ("description", description),
                ("slug", META.slug),
            ],
        )
    );
}

fn parse_cli_args() -> Option<CliArgs> {
    let mut new_window = false;
    let mut initial_folder: Option<PathBuf> = None;
    for arg in std::env::args_os().skip(1) {
        let s = arg.to_string_lossy();
        match s.as_ref() {
            "-h" | "--help" => {
                let (loc, _) = load_runtime_i18n("system");
                print_help(&loc);
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("{} {}", META.display_name, APP_VERSION);
                std::process::exit(0);
            }
            "--new-window" => {
                new_window = true;
            }
            other if other.starts_with('-') && initial_folder.is_none() => {
                let (loc, _) = load_runtime_i18n("system");
                eprintln!(
                    "{}",
                    loc.t_fmt("caelrename.cli.unknown_option", &[("option", other)])
                );
                std::process::exit(2);
            }
            _ => {
                if initial_folder.is_none() {
                    initial_folder = Some(PathBuf::from(arg));
                }
            }
        }
    }
    Some(CliArgs {
        new_window,
        initial_folder,
    })
}

fn app_base_dir(dir: &Path) -> Option<&Path> {
    dir.parent().and_then(Path::parent)
}

fn journal_path() -> PathBuf {
    META.data_dir().join("undo-journal.jsonl")
}

fn presets_dir() -> PathBuf {
    META.config_dir().join("presets")
}

fn is_allowed_protocol_navigation(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if cfg!(target_os = "windows") {
        lower == "http://caelrename.localhost" || lower.starts_with("http://caelrename.localhost/")
    } else {
        lower == "caelrename://localhost" || lower.starts_with("caelrename://localhost/")
    }
}

fn push_msg(webview: &wry::WebView, msg: &ServerMessage<'_>) {
    let script = build_push_script(msg);
    let _ = webview.evaluate_script(&script);
}

fn recent_items_msg(cfg: &AppConfig) -> Vec<RecentItemMsg> {
    cfg.recent_dirs
        .iter()
        .map(|p| RecentItemMsg {
            path: p.clone(),
            display: strip_bidi_controls(p),
        })
        .collect()
}

fn theme_mode_str(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::System => "system",
        ThemeMode::Light => "light",
        ThemeMode::Dark => "dark",
    }
}

fn build_http_response(
    status: StatusCode,
    mime: &str,
    body: Vec<u8>,
) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Cow::Owned(body))
        .unwrap_or_else(|_| {
            Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Cow::Borrowed(&b"Internal error"[..]))
                .expect("fallback response")
        })
}

fn sanitize_title_fragment(raw: &str) -> String {
    strip_bidi_controls(raw)
        .chars()
        .filter(|c| !c.is_control() && !matches!(*c, '\u{2028}' | '\u{2029}'))
        .collect()
}

fn format_window_title(folder_name: Option<&str>) -> String {
    match folder_name
        .map(sanitize_title_fragment)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(name) => format!("{} - {name}", META.display_name),
        None => META.display_name.to_string(),
    }
}

fn folder_basename_display(path: &Path) -> String {
    path.file_name()
        .map(|n| sanitize_title_fragment(&n.to_string_lossy()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| sanitize_title_fragment(&path.to_string_lossy()))
}

fn save_window_geometry(
    window: &tao::window::Window,
    base: &cael_shell::window::WindowGeometry,
    cfg_writer: &DebouncedConfigWriter<AppConfig>,
) {
    let is_max = window.is_maximized();
    let inner = window.inner_size().to_logical::<u32>(window.scale_factor());
    let pos = window.outer_position().ok();
    let mut geom = base.clone();
    geom.maximized = is_max;
    if !is_max {
        geom.width = Some(inner.width);
        geom.height = Some(inner.height);
        if let Some(p) = pos {
            geom.x = Some(p.x);
            geom.y = Some(p.y);
        }
    }
    geom.clamp();
    cfg_writer.schedule(move |c| {
        c.window = geom;
    });
}

fn item_matches_filter(item: &PlannedItem, filter_lower: &str, filter_status: &str) -> bool {
    let status_ok = match filter_status {
        "changed" => matches!(
            item.status,
            RowStatus::Planned | RowStatus::CaseOnly | RowStatus::Cycle
        ),
        "errors" => item.status == RowStatus::Error,
        "special" => matches!(item.status, RowStatus::CaseOnly | RowStatus::Cycle),
        "skipped" => matches!(
            item.status,
            RowStatus::SkippedSymlink | RowStatus::SkippedNonUtf8
        ),
        _ => true,
    };
    if !status_ok {
        return false;
    }
    if filter_lower.is_empty() {
        return true;
    }
    safe_display_name(&item.old_name)
        .to_lowercase()
        .contains(filter_lower)
        || safe_display_name(&item.new_name)
            .to_lowercase()
            .contains(filter_lower)
        || item
            .rel_dir
            .to_lossy_display()
            .to_lowercase()
            .contains(filter_lower)
}

fn slice_plan_rows(
    plan: &RenamePlan,
    offset: usize,
    limit: usize,
    filter_text: &str,
    filter_status: &str,
) -> (usize, usize, Vec<PreviewRowDto>) {
    let clamped_limit = limit.clamp(1, MAX_PREVIEW_LIMIT);
    let filter_lower = filter_text.trim().to_lowercase();
    let mut matched = Vec::new();
    let mut total_filtered = 0usize;

    for item in &plan.items {
        if !item_matches_filter(item, &filter_lower, filter_status) {
            continue;
        }
        if total_filtered >= offset && matched.len() < clamped_limit {
            matched.push(PreviewRowDto {
                entry_id: item.entry_id,
                rel_dir: strip_bidi_controls(&item.rel_dir.to_lossy_display()),
                old_name: safe_display_name(&item.old_name),
                new_name: safe_display_name(&item.new_name),
                is_dir: item.is_dir,
                is_symlink: item.is_symlink,
                is_non_utf8: item.is_non_utf8,
                has_bidi: item.has_bidi,
                via_staging: item.via_staging,
                status: item.status,
                issues: item.issues.clone(),
            });
        }
        total_filtered += 1;
    }

    (total_filtered, offset.min(total_filtered), matched)
}

fn scan_error_headline(localizer: &Localizer, err: &ScanError) -> String {
    let key = match err {
        ScanError::InvalidRoot(_) => "caelrename.scan.err_invalid_root",
        ScanError::NotADirectory(_) => "caelrename.scan.err_not_a_directory",
        ScanError::SymlinkRoot(_) => "caelrename.scan.err_symlink_root",
        ScanError::Io(_) => "caelrename.scan.err_io",
    };
    localizer.t(key).to_string()
}

fn ensure_file_exists_with_comment(path: &Path, header: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Invalid file path.".to_string())?;
    ensure_safe_dir(parent)?;
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if cael_core::util::is_symlink_or_reparse_path(path, &meta)
                || !meta.file_type().is_file()
            {
                return Err("Refusing to open symbolic link or non-regular file.".to_string());
            }
            return Ok(());
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Could not inspect file: {e}")),
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("Could not create file: {e}"))?;
    std::io::Write::write_all(&mut file, header.as_bytes())
        .map_err(|e| format!("Could not write file header: {e}"))?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn load_folder_into_state(
    folder: PathBuf,
    cfg: &mut AppConfig,
    cfg_writer: &DebouncedConfigWriter<AppConfig>,
    rules: &[Rule],
    plan_gen: &mut u64,
    folder_start_plan_gen: &mut u64,
    snapshot_opt: &mut Option<ScanSnapshot>,
    plan_opt: &mut Option<RenamePlan>,
    last_root: &mut Option<PathBuf>,
    window: &tao::window::Window,
    wv: &wry::WebView,
    localizer: &Localizer,
) {
    let opts = ScanOptions {
        recursive: cfg.recursive,
        include_files: cfg.include_files,
        include_folders: cfg.include_folders,
        show_hidden: cfg.show_hidden,
    };
    match scan_directory(&folder, &opts) {
        Ok(mut snap) => {
            let compiled = CompiledPipeline::compile(rules);
            ensure_media_tags_loaded(&mut snap, compiled.needs_exif, compiled.needs_audio);
            let plan = build_plan(&snap, rules);
            *plan_gen = plan_gen.wrapping_add(1).max(1);
            *folder_start_plan_gen = *plan_gen;
            let root_str = snap.root_path.to_string_lossy().into_owned();
            let root_display = snap.root_display.clone();
            let hidden_subdir_count = snap.hidden_subdir_count;
            let skipped_symlinks = snap.skipped_symlinks;
            let skipped_errors = snap.skipped_errors;
            let truncated = snap.truncated;
            let (total_filtered, offset, rows) = slice_plan_rows(&plan, 0, 200, "", "all");

            cfg.record_recent_dir(&root_str);
            let recents_copy = cfg.recent_dirs.clone();
            cfg_writer.schedule(move |c| {
                c.recent_dirs = recents_copy;
            });
            *last_root = Some(snap.root_path.clone());
            window.set_title(&format_window_title(Some(&folder_basename_display(
                &snap.root_path,
            ))));
            push_msg(
                wv,
                &ServerMessage::RecentUpdated {
                    items: recent_items_msg(cfg),
                },
            );
            push_msg(
                wv,
                &ServerMessage::FolderLoaded {
                    plan_gen: *plan_gen,
                    root_path: root_str,
                    root_display,
                    hidden_subdir_count,
                    skipped_symlinks,
                    skipped_errors,
                    truncated,
                    summary: plan.summary.clone(),
                    total_filtered,
                    offset,
                    rows,
                },
            );
            *snapshot_opt = Some(snap);
            *plan_opt = Some(plan);
        }
        Err(err) => {
            push_msg(
                wv,
                &ServerMessage::ScanError {
                    headline: scan_error_headline(localizer, &err),
                    detail: err.detail(),
                },
            );
        }
    }
}

fn main() {
    let Some(cli) = parse_cli_args() else {
        return;
    };

    let cfg_path = META.config_toml_path();
    let mut cfg: AppConfig = load_from(&cfg_path);

    // Must run before spawning threads or initializing GTK/EventLoop on Linux.
    init_linux_webkit_env_pre_threads(cfg.gpu_acceleration);

    let pipe_name = single_instance::default_pipe_name(&META);
    if !cli.new_window
        && single_instance::try_forward_to_existing(&pipe_name, cli.initial_folder.as_deref())
    {
        return;
    }

    cleanup_stale_ephemeral_profiles(&META);

    let event_loop = EventLoopBuilder::<AppEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    if !cli.new_window {
        let ipc_proxy = proxy.clone();
        single_instance::start_listener(&META, pipe_name, move |path| {
            let _ = ipc_proxy.send_event(AppEvent::OpenExternalFolder(path));
        });
    }

    let window = build_zero_flash_window(
        &event_loop,
        &ZeroFlashWindowOptions {
            title: META.display_name,
            default_size: (1260, 800),
            geometry: &cfg.window,
            always_on_top: cfg.always_on_top,
            icon_rgba64: Some(ICON_64_RGBA),
        },
    )
    .expect("create main window");

    let hwnd = window_hwnd(&window);
    let system_dark = windows_assoc::is_system_dark_mode();
    let bg_rgb = apply_window_appearance(
        hwnd,
        &META,
        cfg.theme_mode,
        &cfg.color_theme,
        system_dark,
        cfg.match_titlebar_color,
        cfg.mica_backdrop,
    );

    let launch_opts = WebViewLaunchOptions {
        ephemeral: true,
        gpu_acceleration: cfg.gpu_acceleration,
        devtools: cfg!(debug_assertions),
    };
    let (mut web_context, mut ephemeral_guard) = prepare_web_context(&META, &launch_opts);

    let j_path = journal_path();
    let j_dir = j_path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut journal = UndoJournal::load(&j_path, app_base_dir(&j_dir), cfg.max_journal_entries);
    let p_dir = presets_dir();
    let (boot_presets, boot_preset_warnings) = load_all_presets(&p_dir, app_base_dir(&p_dir));

    let initial_cfg_snapshot = cfg.clone();
    let (mut localizer, _initial_i18n_payload) = load_runtime_i18n(&cfg.language);
    let shared_language = Arc::new(Mutex::new(cfg.language.clone()));
    let proto_language = Arc::clone(&shared_language);
    let user_fonts = Arc::new(UserFontStore::new());
    user_fonts.reload(&META.fonts_dir(), &AppMeta::shared_fonts_dir());
    let proto_user_fonts = Arc::clone(&user_fonts);
    let initial_folder_arg = cli.initial_folder.clone();
    let boot_presets_clone = boot_presets.clone();
    let boot_preset_warnings_clone = boot_preset_warnings.clone();
    let boot_journal_summaries = journal.summaries_newest_first();
    let ipc_proxy = proxy.clone();

    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_background_color((bg_rgb.0, bg_rgb.1, bg_rgb.2, 255))
        .with_devtools(launch_opts.devtools)
        .with_custom_protocol(META.slug.to_string(), move |_id, request| {
            let path = request.uri().path();
            if let Some(asset) = resolve_cael_asset(path, Some(&proto_user_fonts)) {
                return build_asset_response(200, asset.mime, asset.bytes);
            }
            match path {
                "/" | "/index.html" => {
                    let initial_disp = initial_folder_arg
                        .as_deref()
                        .map(|p| p.to_string_lossy().into_owned());
                    let current_lang = proto_language
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| initial_cfg_snapshot.language.clone());
                    let (proto_loc, proto_i18n) = load_runtime_i18n(&current_lang);
                    let mut cfg_snapshot = initial_cfg_snapshot.clone();
                    cfg_snapshot.language = current_lang;
                    let user_fonts_snap = proto_user_fonts.snapshot();
                    let html = build_index_html(
                        &cfg_snapshot,
                        windows_assoc::is_system_dark_mode(),
                        initial_disp.as_deref(),
                        &boot_presets_clone,
                        &boot_preset_warnings_clone,
                        &boot_journal_summaries,
                        &proto_loc,
                        proto_i18n,
                        &user_fonts_snap,
                    );
                    build_http_response(
                        StatusCode::OK,
                        "text/html; charset=utf-8",
                        html.into_bytes(),
                    )
                }
                "/app.css" => build_http_response(
                    StatusCode::OK,
                    "text/css; charset=utf-8",
                    APP_CSS.as_bytes().to_vec(),
                ),
                "/app.js" => build_http_response(
                    StatusCode::OK,
                    "application/javascript; charset=utf-8",
                    APP_JS.as_bytes().to_vec(),
                ),
                "/icon-128.png" => {
                    build_http_response(StatusCode::OK, "image/png", ICON_128_PNG.to_vec())
                }
                _ => build_http_response(
                    StatusCode::NOT_FOUND,
                    "text/plain; charset=utf-8",
                    b"Not found".to_vec(),
                ),
            }
        })
        .with_ipc_handler(move |req| {
            let uri_str = req.uri().to_string();
            if is_allowed_protocol_navigation(&uri_str) {
                if let Some(parsed) = parse_ipc_request(req.body()) {
                    let _ = ipc_proxy.send_event(AppEvent::Ipc(parsed));
                }
            }
        })
        .with_incognito(launch_opts.ephemeral)
        .with_drag_drop_handler(|_| false)
        .with_navigation_handler(|url| is_allowed_protocol_navigation(&url))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);

    #[cfg(target_os = "windows")]
    {
        use wry::WebViewBuilderExtWindows;
        let browser_args = build_webview2_browser_args(cfg.gpu_acceleration);
        builder = builder
            .with_additional_browser_args(&browser_args)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_theme(cael_shell::appearance::to_wry_theme(cfg.theme_mode));
    }

    let start_url = if cfg!(target_os = "windows") {
        "http://caelrename.localhost/"
    } else {
        "caelrename://localhost/"
    };
    let webview = builder
        .with_url(start_url)
        .build(&window)
        .expect("build webview");

    #[cfg(target_os = "windows")]
    cael_shell::webview::tune_webview2_runtime(&webview);

    let cfg_writer = DebouncedConfigWriter::<AppConfig>::new(cfg_path);
    let mut snapshot_opt: Option<ScanSnapshot> = None;
    let mut plan_opt: Option<RenamePlan> = None;
    let mut active_rules: Vec<Rule> = Vec::new();
    let mut plan_gen: u64 = 0;
    let mut folder_start_plan_gen: u64 = 0;
    let mut last_root: Option<PathBuf> = cli.initial_folder.clone();
    let mut pending_dialogs = PendingDialogGuard::<PendingDialogKind>::new();
    let mut nav_version: u64 = 1;
    let mut webview_opt = Some(webview);
    let mut web_context_opt = Some(web_context);
    let mut window_shown = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) => {
                if !window_shown {
                    window.set_visible(true);
                    window_shown = true;
                }
            }
            Event::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    save_window_geometry(&window, &cfg.window, &cfg_writer);
                    *control_flow = ControlFlow::Exit;
                }
                WindowEvent::ThemeChanged(_) => {
                    let _ = proxy.send_event(AppEvent::SystemThemeChanged);
                }
                _ => {}
            },
            Event::UserEvent(app_event) => {
                let Some(ref wv) = webview_opt else {
                    return;
                };
                match app_event {
                    AppEvent::SystemThemeChanged => {
                        if cfg.theme_mode == ThemeMode::System {
                            let sys_dark = windows_assoc::is_system_dark_mode();
                            let _ = apply_window_appearance(
                                hwnd,
                                &META,
                                cfg.theme_mode,
                                &cfg.color_theme,
                                sys_dark,
                                cfg.match_titlebar_color,
                                cfg.mica_backdrop,
                            );
                            let css = render_theme_style_payload(
                                &META,
                                &cfg.color_theme,
                                &cfg.accent_light,
                                &cfg.accent_dark,
                            );
                            push_msg(
                                wv,
                                &ServerMessage::ThemeApplied {
                                    effective_theme: effective_theme_str(cfg.theme_mode, sys_dark),
                                    theme_mode: theme_mode_str(cfg.theme_mode),
                                    color_theme: &cfg.color_theme,
                                    boost_contrast: cfg.boost_contrast,
                                    backdrop_blur: cfg.backdrop_blur,
                                    css: &css,
                                },
                            );
                        }
                    }
                    AppEvent::OpenExternalFolder(path_opt) => {
                        window.set_minimized(false);
                        window.set_focus();
                        if let Some(p) = path_opt {
                            nav_version = nav_version.wrapping_add(1);
                            pending_dialogs.clear();
                            load_folder_into_state(
                                p,
                                &mut cfg,
                                &cfg_writer,
                                &active_rules,
                                &mut plan_gen,
                                &mut folder_start_plan_gen,
                                &mut snapshot_opt,
                                &mut plan_opt,
                                &mut last_root,
                                &window,
                                wv,
                                &localizer,
                            );
                        }
                    }
                    AppEvent::FontsListed(fonts) => {
                        push_msg(wv, &ServerMessage::FontsListed { fonts });
                    }
                    AppEvent::UpdateChecked(result) => {
                        push_msg(wv, &ServerMessage::UpdateResult { result });
                    }
                    AppEvent::Ipc(req) => match req {
                        IpcRequest::Ready => {
                            if let Some(folder) = cli.initial_folder.clone() {
                                if snapshot_opt.is_none() {
                                    load_folder_into_state(
                                        folder,
                                        &mut cfg,
                                        &cfg_writer,
                                        &active_rules,
                                        &mut plan_gen,
                                        &mut folder_start_plan_gen,
                                        &mut snapshot_opt,
                                        &mut plan_opt,
                                        &mut last_root,
                                        &window,
                                        wv,
                                        &localizer,
                                    );
                                }
                            }
                        }
                        IpcRequest::ChooseFolder => {
                            if let Some(folder) = rfd::FileDialog::new()
                                .set_title(localizer.t("caelrename.dialog.choose_folder_title"))
                                .pick_folder()
                            {
                                nav_version = nav_version.wrapping_add(1);
                                pending_dialogs.clear();
                                load_folder_into_state(
                                    folder,
                                    &mut cfg,
                                    &cfg_writer,
                                    &active_rules,
                                    &mut plan_gen,
                                    &mut folder_start_plan_gen,
                                    &mut snapshot_opt,
                                    &mut plan_opt,
                                    &mut last_root,
                                    &window,
                                    wv,
                                    &localizer,
                                );
                            }
                        }
                        IpcRequest::OpenFolder { path } => {
                            nav_version = nav_version.wrapping_add(1);
                            pending_dialogs.clear();
                            load_folder_into_state(
                                PathBuf::from(path),
                                &mut cfg,
                                &cfg_writer,
                                &active_rules,
                                &mut plan_gen,
                                &mut folder_start_plan_gen,
                                &mut snapshot_opt,
                                &mut plan_opt,
                                &mut last_root,
                                &window,
                                wv,
                                &localizer,
                            );
                        }
                        IpcRequest::Rescan => {
                            if let Some(root) = last_root.clone() {
                                nav_version = nav_version.wrapping_add(1);
                                pending_dialogs.clear();
                                load_folder_into_state(
                                    root,
                                    &mut cfg,
                                    &cfg_writer,
                                    &active_rules,
                                    &mut plan_gen,
                                    &mut folder_start_plan_gen,
                                    &mut snapshot_opt,
                                    &mut plan_opt,
                                    &mut last_root,
                                    &window,
                                    wv,
                                    &localizer,
                                );
                            }
                        }
                        IpcRequest::UpdateRules {
                            plan_gen: req_gen,
                            rules,
                            filter_text,
                            filter_status,
                        } => {
                            if req_gen > 0 && req_gen < folder_start_plan_gen {
                                return;
                            }
                            active_rules = rules;
                            pending_dialogs.clear();
                            if let Some(ref mut snap) = snapshot_opt {
                                let compiled = CompiledPipeline::compile(&active_rules);
                                ensure_media_tags_loaded(
                                    snap,
                                    compiled.needs_exif,
                                    compiled.needs_audio,
                                );
                                let plan = build_plan(snap, &active_rules);
                                plan_gen = plan_gen.wrapping_add(1).max(1);
                                let status_str = if filter_status.is_empty() {
                                    "all"
                                } else {
                                    filter_status.as_str()
                                };
                                let (total_filtered, offset, rows) =
                                    slice_plan_rows(&plan, 0, 200, &filter_text, status_str);
                                push_msg(
                                    wv,
                                    &ServerMessage::PlanUpdated {
                                        plan_gen,
                                        summary: plan.summary.clone(),
                                        total_filtered,
                                        offset,
                                        rows,
                                    },
                                );
                                plan_opt = Some(plan);
                            }
                        }
                        IpcRequest::QueryPreview {
                            query_id,
                            plan_gen: req_gen,
                            offset,
                            limit,
                            filter_text,
                            filter_status,
                        } => {
                            if req_gen != plan_gen {
                                return;
                            }
                            if let Some(ref plan) = plan_opt {
                                let (total_filtered, safe_offset, rows) =
                                    slice_plan_rows(plan, offset, limit, &filter_text, &filter_status);
                                push_msg(
                                    wv,
                                    &ServerMessage::PreviewSlice {
                                        query_id,
                                        plan_gen,
                                        total_filtered,
                                        offset: safe_offset,
                                        rows,
                                    },
                                );
                            }
                        }
                        IpcRequest::RequestApply { plan_gen: req_gen } => {
                            if req_gen != plan_gen {
                                return;
                            }
                            let Some(ref plan) = plan_opt else {
                                return;
                            };
                            if !plan.summary.can_apply {
                                push_msg(
                                    wv,
                                    &ServerMessage::Dialog {
                                        spec: AppDialogSpec::notice_i18n(
                                            &localizer,
                                            "warning",
                                            localizer.t("caelrename.dialog.cannot_apply_title"),
                                            localizer.t("caelrename.dialog.cannot_apply_body"),
                                            None,
                                        ),
                                    },
                                );
                                return;
                            }
                            let id = pending_dialogs.alloc_id();
                            let msg = localizer.t_plural(
                                "caelrename.dialog.confirm_apply_body",
                                plan.summary.changed_count as u64,
                                &[],
                            );
                            let detail = format!(
                                "Cycles: {} | Case-only: {} | Skipped symlinks: {}",
                                plan.summary.cycle_count,
                                plan.summary.case_only_count,
                                plan.summary.skipped_symlink_count
                            );
                            let spec = AppDialogSpec::confirm_i18n(
                                &localizer,
                                id,
                                "info",
                                localizer.t("caelrename.dialog.confirm_apply_title"),
                                msg,
                                Some(detail),
                                "apply",
                                localizer.t("caelrename.action.apply"),
                                "primary",
                            );
                            pending_dialogs.set(
                                id,
                                nav_version,
                                plan_gen,
                                PendingDialogKind::ApplyRename { plan_gen },
                            );
                            push_msg(wv, &ServerMessage::Dialog { spec });
                        }
                        IpcRequest::UndoLatest => {
                            if let Some(tx) = journal.latest().cloned() {
                                let id = pending_dialogs.alloc_id();
                                let spec = AppDialogSpec::confirm_i18n(
                                    &localizer,
                                    id,
                                    "info",
                                    localizer.t("caelrename.dialog.confirm_undo_title"),
                                    localizer.t_plural(
                                        "caelrename.dialog.confirm_undo_body",
                                        tx.item_count as u64,
                                        &[("folder", tx.display_root.as_str())],
                                    ),
                                    None,
                                    "undo",
                                    localizer.t("caelrename.action.undo"),
                                    "primary",
                                );
                                pending_dialogs.set(
                                    id,
                                    nav_version,
                                    0,
                                    PendingDialogKind::UndoTx { tx_id: tx.tx_id },
                                );
                                push_msg(wv, &ServerMessage::Dialog { spec });
                            }
                        }
                        IpcRequest::UndoTx { tx_id } => {
                            if let Some(tx) = journal.entries.iter().find(|t| t.tx_id == tx_id) {
                                let id = pending_dialogs.alloc_id();
                                let spec = AppDialogSpec::confirm_i18n(
                                    &localizer,
                                    id,
                                    "info",
                                    localizer.t("caelrename.dialog.confirm_undo_title"),
                                    localizer.t_plural(
                                        "caelrename.dialog.confirm_undo_body",
                                        tx.item_count as u64,
                                        &[("folder", tx.display_root.as_str())],
                                    ),
                                    None,
                                    "undo",
                                    localizer.t("caelrename.action.undo"),
                                    "primary",
                                );
                                pending_dialogs.set(
                                    id,
                                    nav_version,
                                    0,
                                    PendingDialogKind::UndoTx {
                                        tx_id: tx.tx_id.clone(),
                                    },
                                );
                                push_msg(wv, &ServerMessage::Dialog { spec });
                            }
                        }
                        IpcRequest::RequestClearJournal => {
                            let id = pending_dialogs.alloc_id();
                            let spec = AppDialogSpec::confirm_i18n(
                                &localizer,
                                id,
                                "warning",
                                localizer.t("caelrename.dialog.clear_journal_title"),
                                localizer.t("caelrename.dialog.clear_journal_body"),
                                None,
                                "clear_journal",
                                localizer.t("caelrename.dialog.clear_journal_confirm"),
                                "danger",
                            );
                            pending_dialogs.set(
                                id,
                                nav_version,
                                0,
                                PendingDialogKind::ClearJournal,
                            );
                            push_msg(wv, &ServerMessage::Dialog { spec });
                        }
                        IpcRequest::SavePreset {
                            name,
                            description,
                            rules,
                        } => {
                            let dir = presets_dir();
                            match save_user_preset(&dir, app_base_dir(&dir), &name, &description, &rules)
                            {
                                Ok(saved) => {
                                    let (presets, warnings) =
                                        load_all_presets(&dir, app_base_dir(&dir));
                                    push_msg(
                                        wv,
                                        &ServerMessage::PresetsUpdated { presets, warnings },
                                    );
                                    push_msg(
                                        wv,
                                        &ServerMessage::Toast {
                                            message: localizer.t_fmt(
                                                "caelrename.toast.preset_saved",
                                                &[("name", saved.name.as_str())],
                                            ),
                                        },
                                    );
                                }
                                Err(err) => {
                                    push_msg(
                                        wv,
                                        &ServerMessage::Dialog {
                                            spec: AppDialogSpec::notice_i18n(
                                                &localizer,
                                                "warning",
                                                localizer.t("common.dialog.notice_title"),
                                                err,
                                                None,
                                            ),
                                        },
                                    );
                                }
                            }
                        }
                        IpcRequest::DeletePreset { id } => {
                            let dir = presets_dir();
                            match delete_user_preset(&dir, app_base_dir(&dir), &id) {
                                Ok(()) => {
                                    let (presets, warnings) =
                                        load_all_presets(&dir, app_base_dir(&dir));
                                    push_msg(
                                        wv,
                                        &ServerMessage::PresetsUpdated { presets, warnings },
                                    );
                                    push_msg(
                                        wv,
                                        &ServerMessage::Toast {
                                            message: localizer
                                                .t("caelrename.toast.preset_deleted")
                                                .to_string(),
                                        },
                                    );
                                }
                                Err(err) => {
                                    push_msg(
                                        wv,
                                        &ServerMessage::Dialog {
                                            spec: AppDialogSpec::notice_i18n(
                                                &localizer,
                                                "warning",
                                                localizer.t("common.dialog.notice_title"),
                                                err,
                                                None,
                                            ),
                                        },
                                    );
                                }
                            }
                        }
                        IpcRequest::ReloadPresets => {
                            let dir = presets_dir();
                            let (presets, warnings) = load_all_presets(&dir, app_base_dir(&dir));
                            push_msg(wv, &ServerMessage::PresetsUpdated { presets, warnings });
                        }
                        IpcRequest::DialogResponse { id, choice } => {
                            let Some(kind) = pending_dialogs.take_matching(
                                id,
                                nav_version,
                                plan_gen,
                                |k| !matches!(k, PendingDialogKind::ApplyRename { .. }),
                            ) else {
                                return;
                            };
                            match kind {
                                PendingDialogKind::ApplyRename { plan_gen: pg }
                                    if choice == "apply" && pg == plan_gen =>
                                {
                                    let Some(ref plan) = plan_opt else {
                                        return;
                                    };
                                    match execute_plan(plan) {
                                        Ok(success) => {
                                            journal.max_entries = cfg.max_journal_entries;
                                            journal.push(success.tx);
                                            if let Err(jerr) =
                                                journal.save(&j_path, app_base_dir(&j_dir))
                                            {
                                                push_msg(
                                                    wv,
                                                    &ServerMessage::Dialog {
                                                        spec: AppDialogSpec::notice_i18n(
                                                            &localizer,
                                                            "warning",
                                                            localizer
                                                                .t("common.dialog.notice_title"),
                                                            "Rename succeeded, but the undo journal could not be saved locally.",
                                                            Some(jerr),
                                                        ),
                                                    },
                                                );
                                            }
                                            push_msg(
                                                wv,
                                                &ServerMessage::JournalUpdated {
                                                    entries: journal.summaries_newest_first(),
                                                },
                                            );
                                            push_msg(
                                                wv,
                                                &ServerMessage::Toast {
                                                    message: localizer.t_plural(
                                                        "caelrename.toast.applied",
                                                        success.renamed_count as u64,
                                                        &[],
                                                    ),
                                                },
                                            );
                                            if let Some(root) = last_root.clone() {
                                                nav_version = nav_version.wrapping_add(1);
                                                load_folder_into_state(
                                                    root,
                                                    &mut cfg,
                                                    &cfg_writer,
                                                    &active_rules,
                                                    &mut plan_gen,
                                                    &mut folder_start_plan_gen,
                                                    &mut snapshot_opt,
                                                    &mut plan_opt,
                                                    &mut last_root,
                                                    &window,
                                                    wv,
                                                    &localizer,
                                                );
                                            }
                                        }
                                        Err(err) => {
                                            let detail = if err.rollback_errors.is_empty() {
                                                format!(
                                                    "{}\nRolled back {} step(s).",
                                                    err.detail, err.rolled_back_count
                                                )
                                            } else {
                                                format!(
                                                    "{}\nRolled back {} step(s).\nRollback errors:\n{}",
                                                    err.detail,
                                                    err.rolled_back_count,
                                                    err.rollback_errors.join("\n")
                                                )
                                            };
                                            push_msg(
                                                wv,
                                                &ServerMessage::Dialog {
                                                    spec: AppDialogSpec::notice_i18n(
                                                        &localizer,
                                                        "error",
                                                        localizer.t(
                                                            "caelrename.dialog.apply_failed_title",
                                                        ),
                                                        err.message,
                                                        Some(detail),
                                                    ),
                                                },
                                            );
                                        }
                                    }
                                }
                                PendingDialogKind::UndoTx { tx_id } if choice == "undo" => {
                                    let Some(tx) =
                                        journal.entries.iter().find(|t| t.tx_id == tx_id).cloned()
                                    else {
                                        return;
                                    };
                                    match execute_undo_tx(&tx, cfg!(not(target_os = "windows"))) {
                                        Ok(success) => {
                                            journal.remove_by_id(&tx_id);
                                            if let Err(jerr) =
                                                journal.save(&j_path, app_base_dir(&j_dir))
                                            {
                                                push_msg(
                                                    wv,
                                                    &ServerMessage::Dialog {
                                                        spec: AppDialogSpec::notice_i18n(
                                                            &localizer,
                                                            "warning",
                                                            localizer
                                                                .t("common.dialog.notice_title"),
                                                            "Undo succeeded, but the updated journal could not be saved locally.",
                                                            Some(jerr),
                                                        ),
                                                    },
                                                );
                                            }
                                            push_msg(
                                                wv,
                                                &ServerMessage::JournalUpdated {
                                                    entries: journal.summaries_newest_first(),
                                                },
                                            );
                                            push_msg(
                                                wv,
                                                &ServerMessage::Toast {
                                                    message: localizer.t_plural(
                                                        "caelrename.toast.undone",
                                                        success.renamed_count as u64,
                                                        &[],
                                                    ),
                                                },
                                            );
                                            if let Some(root) = last_root.clone() {
                                                nav_version = nav_version.wrapping_add(1);
                                                load_folder_into_state(
                                                    root,
                                                    &mut cfg,
                                                    &cfg_writer,
                                                    &active_rules,
                                                    &mut plan_gen,
                                                    &mut folder_start_plan_gen,
                                                    &mut snapshot_opt,
                                                    &mut plan_opt,
                                                    &mut last_root,
                                                    &window,
                                                    wv,
                                                    &localizer,
                                                );
                                            }
                                        }
                                        Err(err) => {
                                            push_msg(
                                                wv,
                                                &ServerMessage::Dialog {
                                                    spec: AppDialogSpec::notice_i18n(
                                                        &localizer,
                                                        "error",
                                                        localizer
                                                            .t("caelrename.dialog.undo_failed_title"),
                                                        err.message,
                                                        Some(err.detail),
                                                    ),
                                                },
                                            );
                                        }
                                    }
                                }
                                PendingDialogKind::ClearJournal if choice == "clear_journal" => {
                                    let prev_entries = journal.entries.clone();
                                    journal.clear();
                                    if let Err(err) = journal.save(&j_path, app_base_dir(&j_dir)) {
                                        journal.entries = prev_entries;
                                        push_msg(
                                            wv,
                                            &ServerMessage::Dialog {
                                                spec: AppDialogSpec::notice_i18n(
                                                    &localizer,
                                                    "error",
                                                    localizer.t("common.dialog.notice_title"),
                                                    err,
                                                    None,
                                                ),
                                            },
                                        );
                                    } else {
                                        push_msg(
                                            wv,
                                            &ServerMessage::JournalUpdated {
                                                entries: Vec::new(),
                                            },
                                        );
                                        push_msg(
                                            wv,
                                            &ServerMessage::Toast {
                                                message: localizer
                                                    .t("caelrename.toast.journal_cleared")
                                                    .to_string(),
                                            },
                                        );
                                    }
                                }
                                PendingDialogKind::ExternalLink(url) if choice == "open" => {
                                    let _ = windows_assoc::open_external_url(&url);
                                }
                                _ => {}
                            }
                        }
                        IpcRequest::SetPref { key, value } => {
                            let mut reapply_theme = false;
                            let mut rescan_needed = false;
                            match key.as_str() {
                                "theme_mode" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.theme_mode = match s {
                                            "light" => ThemeMode::Light,
                                            "dark" => ThemeMode::Dark,
                                            _ => ThemeMode::System,
                                        };
                                        reapply_theme = true;
                                    }
                                }
                                "color_theme" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.color_theme = sanitize_theme_id(s);
                                        reapply_theme = true;
                                    }
                                }
                                "accent_light" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.accent_light = sanitize_accent_pref(s);
                                        reapply_theme = true;
                                    }
                                }
                                "accent_dark" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.accent_dark = sanitize_accent_pref(s);
                                        reapply_theme = true;
                                    }
                                }
                                "ui_font" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.ui_font = sanitize_font_pref(s);
                                    }
                                }
                                "mono_font" => {
                                    if let Some(s) = value.as_str() {
                                        cfg.mono_font = sanitize_font_pref(s);
                                    }
                                }
                                "boost_contrast" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.boost_contrast = b;
                                        reapply_theme = true;
                                    }
                                }
                                "backdrop_blur" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.backdrop_blur = b;
                                        reapply_theme = true;
                                    }
                                }
                                "match_titlebar_color" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.match_titlebar_color = b;
                                        reapply_theme = true;
                                    }
                                }
                                "mica_backdrop" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.mica_backdrop = b;
                                        reapply_theme = true;
                                    }
                                }
                                "gpu_acceleration" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.gpu_acceleration = b;
                                    }
                                }
                                "show_ram_metrics" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.show_ram_metrics = b;
                                    }
                                }
                                "always_on_top" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.always_on_top = b;
                                        window.set_always_on_top(b);
                                    }
                                }
                                "show_hidden" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.show_hidden = b;
                                        rescan_needed = true;
                                    }
                                }
                                "include_files" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.include_files = b;
                                        rescan_needed = true;
                                    }
                                }
                                "include_folders" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.include_folders = b;
                                        rescan_needed = true;
                                    }
                                }
                                "recursive" => {
                                    if let Some(b) = value.as_bool() {
                                        cfg.recursive = b;
                                        rescan_needed = true;
                                    }
                                }
                                "max_journal_entries" => {
                                    if let Some(n) = value.as_u64() {
                                        cfg.max_journal_entries = (n as usize)
                                            .clamp(MIN_JOURNAL_ENTRIES, MAX_JOURNAL_ENTRIES);
                                        journal.max_entries = cfg.max_journal_entries;
                                    }
                                }
                                "sidebar_width" => {
                                    if let Some(n) = value.as_u64() {
                                        cfg.sidebar_width =
                                            (n as u32).clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
                                    }
                                }
                                "zoom_percent" => {
                                    if let Some(n) = value.as_u64() {
                                        cfg.zoom_percent =
                                            (n as u32).clamp(MIN_ZOOM_PERCENT, MAX_ZOOM_PERCENT);
                                    }
                                }
                                "column_order" => {
                                    if let Some(arr) = value.as_array() {
                                        let items: Vec<String> = arr
                                            .iter()
                                            .filter_map(|v| v.as_str().map(str::to_string))
                                            .collect();
                                        cfg.column_order = sanitize_column_order(&items);
                                    }
                                }
                                "column_widths" => {
                                    if let Some(obj) = value.as_object() {
                                        let mut parsed = std::collections::BTreeMap::new();
                                        for (k, v) in obj {
                                            let width = if let Some(u) = v.as_u64() {
                                                Some(u.min(u32::MAX as u64) as u32)
                                            } else if let Some(f) = v.as_f64() {
                                                if f.is_finite() && f >= 0.0 {
                                                    Some(f.round().min(u32::MAX as f64) as u32)
                                                } else {
                                                    None
                                                }
                                            } else {
                                                None
                                            };
                                            if let Some(w) = width {
                                                parsed.insert(k.clone(), w);
                                            }
                                        }
                                        cfg.column_widths = sanitize_column_widths(&parsed);
                                    }
                                }
                                _ => {}
                            }
                            let snapshot = cfg.clone();
                            cfg_writer.schedule(move |c| {
                                *c = snapshot;
                            });
                            if reapply_theme {
                                let sys_dark = windows_assoc::is_system_dark_mode();
                                let _ = apply_window_appearance(
                                    hwnd,
                                    &META,
                                    cfg.theme_mode,
                                    &cfg.color_theme,
                                    sys_dark,
                                    cfg.match_titlebar_color,
                                    cfg.mica_backdrop,
                                );
                                let css = render_theme_style_payload(
                                    &META,
                                    &cfg.color_theme,
                                    &cfg.accent_light,
                                    &cfg.accent_dark,
                                );
                                push_msg(
                                    wv,
                                    &ServerMessage::ThemeApplied {
                                        effective_theme: effective_theme_str(
                                            cfg.theme_mode,
                                            sys_dark,
                                        ),
                                        theme_mode: theme_mode_str(cfg.theme_mode),
                                        color_theme: &cfg.color_theme,
                                        boost_contrast: cfg.boost_contrast,
                                        backdrop_blur: cfg.backdrop_blur,
                                        css: &css,
                                    },
                                );
                            }
                            push_msg(wv, &ServerMessage::ConfigUpdated { config: &cfg });
                            if rescan_needed {
                                if let Some(root) = last_root.clone() {
                                    nav_version = nav_version.wrapping_add(1);
                                    pending_dialogs.clear();
                                    load_folder_into_state(
                                        root,
                                        &mut cfg,
                                        &cfg_writer,
                                        &active_rules,
                                        &mut plan_gen,
                                        &mut folder_start_plan_gen,
                                        &mut snapshot_opt,
                                        &mut plan_opt,
                                        &mut last_root,
                                        &window,
                                        wv,
                                        &localizer,
                                    );
                                }
                            }
                        }
                        IpcRequest::OpenThemesDir => {
                            let dir = META.themes_dir();
                            if let Err(err) = ensure_safe_dir(&dir)
                                .and_then(|()| windows_assoc::open_folder(&dir))
                            {
                                push_msg(
                                    wv,
                                    &ServerMessage::Dialog {
                                        spec: AppDialogSpec::notice_i18n(
                                            &localizer,
                                            "warning",
                                            localizer.t("common.dialog.notice_title"),
                                            err,
                                            None,
                                        ),
                                    },
                                );
                            }
                        }
                        IpcRequest::OpenCustomCss => {
                            let path = META.custom_css_path();
                            if let Err(err) = ensure_file_exists_with_comment(
                                &path,
                                "/* CaelRename custom CSS overrides */\n",
                            )
                            .and_then(|()| windows_assoc::reveal_in_explorer(&path))
                            {
                                push_msg(
                                    wv,
                                    &ServerMessage::Dialog {
                                        spec: AppDialogSpec::notice_i18n(
                                            &localizer,
                                            "warning",
                                            localizer.t("common.dialog.notice_title"),
                                            err,
                                            None,
                                        ),
                                    },
                                );
                            }
                        }
                        IpcRequest::ReloadThemes => {
                            invalidate_themes_cache();
                            let catalog = load_themes(&META);
                            let css = render_theme_style_payload(
                                &META,
                                &cfg.color_theme,
                                &cfg.accent_light,
                                &cfg.accent_dark,
                            );
                            push_msg(
                                wv,
                                &ServerMessage::ThemesReloaded {
                                    themes: catalog.themes,
                                    theme_warnings: catalog.warnings,
                                    css: &css,
                                },
                            );
                            push_msg(
                                wv,
                                &ServerMessage::Toast {
                                    message: localizer.t("common.prefs.theme.reloaded").to_string(),
                                },
                            );
                        }
                        IpcRequest::ExportTheme => {
                            let (suggested, css) = build_export_theme_css(&META, &cfg.color_theme);
                            let dir = META.themes_dir();
                            let mut dialog = rfd::FileDialog::new()
                                .add_filter("CSS", &["css"])
                                .set_file_name(&suggested);
                            if ensure_safe_dir(&dir).is_ok() {
                                dialog = dialog.set_directory(&dir);
                            }
                            if let Some(target) = dialog.save_file() {
                                match write_exported_theme_atomic(&target, &css) {
                                    Ok(()) => {
                                        let fname = target
                                            .to_string_lossy()
                                            .rsplit(['/', '\\'])
                                            .next()
                                            .map(strip_bidi_controls)
                                            .unwrap_or_else(|| suggested.clone());
                                        push_msg(
                                            wv,
                                            &ServerMessage::Toast {
                                                message: localizer.t_fmt(
                                                    "common.prefs.theme.exported",
                                                    &[("file", fname.as_str())],
                                                ),
                                            },
                                        );
                                    }
                                    Err(err) => {
                                        push_msg(
                                            wv,
                                            &ServerMessage::Dialog {
                                                spec: AppDialogSpec::notice_i18n(
                                                    &localizer,
                                                    "warning",
                                                    localizer.t("common.dialog.notice_title"),
                                                    err,
                                                    None,
                                                ),
                                            },
                                        );
                                    }
                                }
                            }
                        }
                        IpcRequest::ListFonts => {
                            let p = proxy.clone();
                            let _ = std::thread::Builder::new()
                                .name("caelrename-fonts".to_string())
                                .spawn(move || {
                                    let fonts = list_system_fonts();
                                    let _ = p.send_event(AppEvent::FontsListed(fonts));
                                });
                        }
                        IpcRequest::ReloadFonts => {
                            let payload =
                                user_fonts.reload(&META.fonts_dir(), &AppMeta::shared_fonts_dir());
                            push_msg(
                                wv,
                                &ServerMessage::UserFontsUpdated {
                                    user_fonts: payload,
                                },
                            );
                            push_msg(
                                wv,
                                &ServerMessage::Toast {
                                    message: localizer.t("common.prefs.font.reloaded").to_string(),
                                },
                            );
                        }
                        IpcRequest::OpenFontsFolder => {
                            let dir = META.fonts_dir();
                            if let Err(err) = ensure_safe_dir(&dir)
                                .and_then(|()| windows_assoc::open_folder(&dir))
                            {
                                push_msg(
                                    wv,
                                    &ServerMessage::Dialog {
                                        spec: AppDialogSpec::notice_i18n(
                                            &localizer,
                                            "warning",
                                            localizer.t("common.dialog.notice_title"),
                                            err,
                                            None,
                                        ),
                                    },
                                );
                            }
                        }
                        IpcRequest::SetLanguage { language } => {
                            let next_lang = sanitize_config_language(&language);
                            cfg.language = next_lang.clone();
                            if let Ok(mut guard) = shared_language.lock() {
                                *guard = next_lang.clone();
                            }
                            cfg_writer.schedule(move |c| {
                                c.language = next_lang;
                            });
                            let (new_localizer, i18n_payload) = load_runtime_i18n(&cfg.language);
                            let lang_label = i18n_payload
                                .available_locales
                                .iter()
                                .find(|s| s.code == i18n_payload.active_locale)
                                .map(|s| s.native_name.clone())
                                .unwrap_or_else(|| i18n_payload.active_locale.clone());
                            localizer = new_localizer;
                            push_msg(wv, &ServerMessage::ConfigUpdated { config: &cfg });
                            push_msg(wv, &ServerMessage::I18nUpdated { i18n: i18n_payload });
                            push_msg(
                                wv,
                                &ServerMessage::Toast {
                                    message: localizer.t_fmt(
                                        "common.prefs.language.changed",
                                        &[("language", lang_label.as_str())],
                                    ),
                                },
                            );
                        }
                        IpcRequest::ReloadLocales => {
                            let (new_localizer, i18n_payload) = load_runtime_i18n(&cfg.language);
                            localizer = new_localizer;
                            push_msg(wv, &ServerMessage::I18nUpdated { i18n: i18n_payload });
                            push_msg(
                                wv,
                                &ServerMessage::Toast {
                                    message: localizer
                                        .t("common.prefs.language.reloaded")
                                        .to_string(),
                                },
                            );
                        }
                        IpcRequest::OpenLocalesFolder => {
                            let dir = META.locales_dir();
                            if let Err(err) = ensure_safe_dir(&dir)
                                .and_then(|()| windows_assoc::open_folder(&dir))
                            {
                                push_msg(
                                    wv,
                                    &ServerMessage::Dialog {
                                        spec: AppDialogSpec::notice_i18n(
                                            &localizer,
                                            "warning",
                                            localizer.t("common.dialog.notice_title"),
                                            err,
                                            None,
                                        ),
                                    },
                                );
                            }
                        }
                        IpcRequest::ExportLocaleTemplate { mode } => {
                            if let Ok((suggested, json)) =
                                build_export_locale_json(&mode, &cfg.language)
                            {
                                let dir = META.locales_dir();
                                let mut dialog = rfd::FileDialog::new()
                                    .add_filter("JSON", &["json"])
                                    .set_file_name(&suggested);
                                if ensure_safe_dir(&dir).is_ok() {
                                    dialog = dialog.set_directory(&dir);
                                }
                                if let Some(target) = dialog.save_file() {
                                    if let Ok(()) = write_exported_locale_atomic(&target, &json) {
                                        push_msg(
                                            wv,
                                            &ServerMessage::Toast {
                                                message: strip_bidi_controls(
                                                    &target.to_string_lossy(),
                                                ),
                                            },
                                        );
                                    }
                                }
                            }
                        }
                        IpcRequest::ToggleAlwaysOnTop => {
                            let mut cur = cfg.always_on_top;
                            let next = toggle_always_on_top(&window, &mut cur);
                            cfg.always_on_top = next;
                            cfg_writer.schedule(move |c| {
                                c.always_on_top = next;
                            });
                            push_msg(wv, &ServerMessage::ConfigUpdated { config: &cfg });
                        }
                        IpcRequest::ToggleFullscreen => {
                            if window.fullscreen().is_some() {
                                window.set_fullscreen(None);
                            } else {
                                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                            }
                        }
                        IpcRequest::CheckUpdates => {
                            use std::sync::atomic::{AtomicBool, Ordering};
                            static UPDATE_CHECK_INFLIGHT: AtomicBool = AtomicBool::new(false);
                            struct Guard;
                            impl Drop for Guard {
                                fn drop(&mut self) {
                                    UPDATE_CHECK_INFLIGHT.store(false, Ordering::Release);
                                }
                            }
                            if !UPDATE_CHECK_INFLIGHT.swap(true, Ordering::AcqRel) {
                                let p = proxy.clone();
                                let spawned = std::thread::Builder::new()
                                    .name("caelrename-updater".to_string())
                                    .spawn(move || {
                                        let _guard = Guard;
                                        let res = check_for_updates(&META, APP_VERSION);
                                        let _ = p.send_event(AppEvent::UpdateChecked(res));
                                    });
                                if spawned.is_err() {
                                    UPDATE_CHECK_INFLIGHT.store(false, Ordering::Release);
                                }
                            }
                        }
                        IpcRequest::OpenExternal { url } => {
                            let trimmed = url.trim().to_string();
                            let lower = trimmed.to_ascii_lowercase();
                            if !(lower.starts_with("https://")
                                || lower.starts_with("http://")
                                || lower.starts_with("mailto:"))
                            {
                                return;
                            }
                            let id = pending_dialogs.alloc_id();
                            let spec =
                                AppDialogSpec::confirm_external_link_i18n(&localizer, id, &trimmed);
                            pending_dialogs.set(
                                id,
                                nav_version,
                                0,
                                PendingDialogKind::ExternalLink(trimmed),
                            );
                            push_msg(wv, &ServerMessage::Dialog { spec });
                        }
                        IpcRequest::RequestRamMetrics => {
                            if cfg.show_ram_metrics {
                                let metrics = sample_memory_metrics();
                                push_msg(wv, &ServerMessage::RamMetrics { metrics });
                            }
                        }
                        IpcRequest::ClearRecent => {
                            cfg.recent_dirs.clear();
                            cfg_writer.schedule(|c| {
                                c.recent_dirs.clear();
                            });
                            push_msg(wv, &ServerMessage::RecentUpdated { items: Vec::new() });
                        }
                        IpcRequest::Exit => {
                            save_window_geometry(&window, &cfg.window, &cfg_writer);
                            *control_flow = ControlFlow::Exit;
                        }
                    },
                }
            }
            Event::LoopDestroyed => {
                cfg_writer.flush();
                drop(webview_opt.take());
                drop(web_context_opt.take());
                ephemeral_guard.cleanup_now();
            }
            _ => {}
        }
    });
}
