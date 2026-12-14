pub mod backup;
pub mod clipboard;
pub mod diag;
pub mod hud_focus;
pub mod open;
pub mod single_instance;
pub mod storage;
pub mod themes;
pub mod toast_window;
pub mod updater;
pub mod volume;
pub mod webview_permissions;

pub use backup::{export_backup_zip, restore_backup_zip, BackupSummary};
pub use themes::{built_in_themes, import_theme_zip, list_all_themes, parse_color_txt, themes_dir};
pub use updater::{
    check_github_release, is_newer_semver, parse_github_release_json, UpdateCheckResult,
    DEFAULT_GITHUB_REPO,
};
