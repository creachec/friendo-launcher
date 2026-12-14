//! A small text log of what the launcher does around the HUD and game streaming,
//! in `%LOCALAPPDATA%\Friendo Launcher\logs\launcher.log` (kept under ~1 MB).
//! When the HUD freezes, the last line says which step never finished.

use std::io::Write;

pub fn log(msg: impl AsRef<str>) {
    let dir = crate::app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("launcher.log");
    if std::fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = std::fs::rename(&path, dir.join("launcher.old.log"));
    }
    let thread = std::thread::current();
    let line = format!(
        "{} [{}] {}\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
        thread.name().unwrap_or("?"),
        msg.as_ref()
    );
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}
