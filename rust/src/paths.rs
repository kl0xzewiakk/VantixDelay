//! Where things are. The app was called LightDelay until 1.2.3, and copies from then keep their folders.
use std::path::PathBuf;

pub fn env(name: &str) -> Option<String> {
    ["VANTIXDELAY_", "LIGHTDELAY_"].iter().filter_map(|p| std::env::var(format!("{p}{name}")).ok()).find(|v| !v.is_empty())
}

pub fn app_data() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()) }

/// Settings: test override, else %APPDATA%\VantixDelay, or the folder from before when only that exists.
pub fn home() -> PathBuf {
    if let Some(h) = env("HOME") { return h.into(); }
    let (now, before) = (app_data().join("VantixDelay"), app_data().join("LightDelay"));
    if !now.join("config.json").exists() && before.join("config.json").exists() { before } else { now }
}

pub fn config_file() -> PathBuf { home().join("config.json") }

/// The window's program file, under its current name when that exists.
pub fn window_exe() -> PathBuf {
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let e = dir.join("VantixDelay.exe");
    if e.exists() { e } else { dir.join("LightDelay.exe") }
}
