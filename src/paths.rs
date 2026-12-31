//! Where things are. The app was called LightDelay until 1.2.3, and copies from then keep their folders.
use std::path::PathBuf;

pub fn env(name: &str) -> Option<String> {
    ["VANTIXDELAY_", "LIGHTDELAY_"].iter().filter_map(|p| std::env::var(format!("{p}{name}")).ok()).find(|v| !v.is_empty())
}

pub fn app_data() -> PathBuf { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()) }

pub fn home() -> PathBuf { crate::plugin().map_or_else(app_home, |p| p.home.clone()) }

/// Settings of the app: test override, else %APPDATA%\VantixDelay, or the folder from before when only that exists.
pub fn app_home() -> PathBuf {
    if let Some(h) = env("HOME") { return h.into(); }
    let (now, before) = (app_data().join("VantixDelay"), app_data().join("LightDelay"));
    if !now.join("config.json").exists() && before.join("config.json").exists() { before } else { now }
}

pub fn config_file() -> PathBuf { home().join("config.json") }

/// The window's program file, under its current name when that exists.
pub fn window_exe() -> PathBuf {
    let e = dir().join(NOW[0]);
    if e.exists() { e } else { dir().join(BEFORE[0]) }
}

const NOW: [&str; 2] = ["VantixDelay.exe", "vdelay.exe"];
const BEFORE: [&str; 2] = ["LightDelay.exe", "ldelay.exe"];

pub fn dir() -> PathBuf { std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_default() }

/// File names an update writes, each with the file from the release it comes from. The old names stay as working copies.
pub fn targets() -> Vec<(&'static str, &'static str)> {
    NOW.iter().zip(BEFORE).flat_map(|(n, b)| [(*n, *n)].into_iter().chain(dir().join(b).exists().then_some((b, *n)))).collect()
}

/// After the update that brought the new name: adds the new program files and renames the Start menu entry.
pub fn adopt() {
    let d = dir();
    if !d.join(BEFORE[0]).exists() { return; }
    for (n, b) in NOW.iter().zip(BEFORE) {
        let (to, from) = (d.join(n), d.join(b));
        if !to.exists() && crate::win::file_version(&from).is_some_and(|v| v == parse_version(crate::VERSION).unwrap_or_default()) { let _ = std::fs::copy(&from, &to); }
    }
    let menu = env("PROGRAMS").map(PathBuf::from).unwrap_or_else(|| app_data().join("Microsoft\\Windows\\Start Menu\\Programs"));
    let (old, exe) = (menu.join("LightDelay.lnk"), d.join(NOW[0]));
    if !old.exists() || !exe.exists() { return; }
    // Another copy's shortcut is left alone.
    if !crate::win::shortcut_target(&old).is_some_and(|t| t.to_lowercase() == d.join(BEFORE[0]).to_string_lossy().to_lowercase()) { return; }
    if crate::win::make_shortcut(&menu.join("VantixDelay.lnk"), &exe, &d) { let _ = std::fs::remove_file(&old); }
}

/// "1.2.14" as numbers, so 1.2.9 sorts before 1.2.14.
pub fn parse_version(s: &str) -> Option<[u16; 3]> {
    let v: Vec<u16> = s.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}
