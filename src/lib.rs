pub mod config;
pub mod executor;
pub mod html;
pub mod i18n;
pub mod ipc;
pub mod journal;
pub mod planner;
pub mod presets;
pub mod raw_name;
pub mod rules;
pub mod scanner;
pub mod tags;

use cael_core::AppMeta;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const META: AppMeta = AppMeta {
    display_name: "CaelRename",
    slug: "caelrename",
    winget_id: "Cael.CaelRename",
    repo_owner: "cael-apps",
    repo_slug: "caelrename",
    description: "Strictly offline batch file and folder renamer with stackable rules, EXIF and audio tag tokens, live collision preview, two-phase cyclic and case-only execution, and transactional undo.",
    prog_id: "CaelRename.Folder",
    file_type_name: "Directory",
    file_extensions: &[],
    mime_types: &[],
    desktop_categories: "Utility;Filesystem;",
};
