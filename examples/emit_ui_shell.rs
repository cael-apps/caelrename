use cael_core::fonts::UserFontsPayload;
use cael_core::i18n::{build_boot_payload, build_localizer, BUILTIN_COMMON_LOCALES};
use cael_core::themes::BUILTIN_THEMES;
use cael_ui::get_asset;
use caelrename::config::AppConfig;
use caelrename::html::build_index_html;
use caelrename::i18n::BUILTIN_APP_LOCALES;
use caelrename::ipc::PreviewRowDto;
use caelrename::journal::JournalSummary;
use caelrename::planner::{IssueCode, PlanIssue, PlanSummary, RowStatus};
use caelrename::presets::builtin_presets;
use caelrename::META;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out_dir = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: emit_ui_shell <out_dir>")?,
    );
    fs::create_dir_all(out_dir.join("cael").join("fonts"))?;

    let empty = BTreeMap::new();
    let cfg = AppConfig::default();
    let user_fonts = UserFontsPayload::default();
    let presets = builtin_presets();
    let journal = vec![JournalSummary {
        tx_id: "tx-demo-1".to_string(),
        timestamp_epoch: 1_766_800_000,
        display_root: "D:\\Samples\\photos".to_string(),
        item_count: 3,
    }];

    let (en_loc, en_payload) = (
        build_localizer(
            "en-US",
            "en-US",
            BUILTIN_APP_LOCALES,
            BUILTIN_COMMON_LOCALES,
            &empty,
            &empty,
        )
        .0,
        build_boot_payload(
            &META,
            "system",
            "en-US",
            BUILTIN_APP_LOCALES,
            BUILTIN_COMMON_LOCALES,
            &empty,
            &empty,
            Vec::new(),
        ),
    );
    let html = build_index_html(
        &cfg,
        false,
        None,
        &presets,
        &[],
        &journal,
        &en_loc,
        en_payload,
        &user_fonts,
    );
    fs::write(out_dir.join("index.html"), html)?;

    for path in [
        "/cael/base-tokens.css",
        "/cael/fonts.css",
        "/cael/chrome.css",
        "/cael/chrome.js",
        "/cael/i18n.js",
        "/cael/fonts/AtkinsonHyperlegibleNext-Variable.woff2",
        "/cael/fonts/AtkinsonHyperlegibleNext-Italic-Variable.woff2",
        "/cael/fonts/AtkinsonHyperlegibleMono-Variable.woff2",
        "/cael/fonts/AtkinsonHyperlegibleMono-Italic-Variable.woff2",
        "/cael/fonts/OFL.txt",
    ] {
        let asset = get_asset(path).ok_or_else(|| format!("missing asset {path}"))?;
        let rel = path.trim_start_matches('/');
        fs::write(out_dir.join(rel), asset.bytes)?;
    }

    fs::write(out_dir.join("app.css"), include_str!("../assets/app.css"))?;
    fs::write(out_dir.join("app.js"), include_str!("../assets/app.js"))?;
    fs::write(
        out_dir.join("icon-128.png"),
        include_bytes!("../assets/icon-128.png"),
    )?;

    let themes_json: Vec<serde_json::Value> = BUILTIN_THEMES
        .iter()
        .map(|(id, name, css)| {
            serde_json::json!({
                "id": id,
                "name": name,
                "is_user": false,
                "css": css,
            })
        })
        .collect();
    fs::write(
        out_dir.join("themes.json"),
        serde_json::to_vec(&themes_json)?,
    )?;

    let mut all_locales = serde_json::Map::new();
    for entry in BUILTIN_APP_LOCALES {
        let payload = build_boot_payload(
            &META,
            entry.code,
            "en-US",
            BUILTIN_APP_LOCALES,
            BUILTIN_COMMON_LOCALES,
            &empty,
            &empty,
            Vec::new(),
        );
        all_locales.insert(entry.code.to_string(), serde_json::to_value(payload)?);
    }
    fs::write(
        out_dir.join("all_locales.json"),
        serde_json::to_vec(&all_locales)?,
    )?;

    let rows = vec![
        PreviewRowDto {
            entry_id: 1,
            rel_dir: String::new(),
            old_name: "a.txt".to_string(),
            new_name: "b.txt".to_string(),
            is_dir: false,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi: false,
            via_staging: true,
            status: RowStatus::Cycle,
            issues: Vec::new(),
        },
        PreviewRowDto {
            entry_id: 2,
            rel_dir: String::new(),
            old_name: "b.txt".to_string(),
            new_name: "a.txt".to_string(),
            is_dir: false,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi: false,
            via_staging: true,
            status: RowStatus::Cycle,
            issues: Vec::new(),
        },
        PreviewRowDto {
            entry_id: 3,
            rel_dir: String::new(),
            old_name: "foo.txt".to_string(),
            new_name: "FOO.txt".to_string(),
            is_dir: false,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi: false,
            via_staging: true,
            status: RowStatus::CaseOnly,
            issues: Vec::new(),
        },
        PreviewRowDto {
            entry_id: 4,
            rel_dir: String::new(),
            old_name: "bad.txt".to_string(),
            new_name: "CON.txt".to_string(),
            is_dir: false,
            is_symlink: false,
            is_non_utf8: false,
            has_bidi: false,
            via_staging: false,
            status: RowStatus::Error,
            issues: vec![PlanIssue {
                code: IssueCode::ReservedName,
                blocking: true,
                message: "Windows reserved device name.".to_string(),
            }],
        },
    ];
    let summary = PlanSummary {
        total_entries: rows.len(),
        changed_count: 3,
        unchanged_count: 0,
        error_count: 1,
        warning_count: 0,
        collision_count: 0,
        cycle_count: 2,
        case_only_count: 1,
        skipped_symlink_count: 0,
        skipped_non_utf8_count: 0,
        can_apply: false,
        compile_errors: Vec::new(),
    };
    let fixtures = serde_json::json!({
        "plan_gen": 1,
        "root_path": "D:\\Samples\\photos",
        "root_display": "D:\\Samples\\photos",
        "hidden_subdir_count": 0,
        "skipped_symlinks": 0,
        "skipped_errors": 0,
        "truncated": false,
        "summary": summary,
        "total_filtered": rows.len(),
        "offset": 0,
        "rows": rows,
        "presets": presets,
        "journal": journal,
    });
    fs::write(
        out_dir.join("fixtures.json"),
        serde_json::to_vec(&fixtures)?,
    )?;

    Ok(())
}
