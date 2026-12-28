//! OBS can send a second sound track that Twitch uses only for the VOD, but hides the option for custom servers
//! unless its own settings file says otherwise. This turns that one line on, at the user's request.
use std::path::PathBuf;

const KEY: &str = "EnableCustomServerVodTrack";

/// OBS 31 and later read user.ini, OBS 30 reads global.ini. None when OBS has never run here.
fn file() -> Option<PathBuf> {
    let dir = crate::paths::env("OBS").map(PathBuf::from).unwrap_or_else(|| crate::paths::app_data().join("obs-studio"));
    ["user.ini", "global.ini"].iter().map(|n| dir.join(n)).find(|f| f.exists())
}

pub fn found() -> bool { file().is_some() }
pub fn enabled() -> bool { file().and_then(|f| std::fs::read_to_string(f).ok()).is_some_and(|t| edit(t.trim_start_matches('\u{FEFF}')).is_none()) }

pub fn enable() -> Result<(), String> {
    let f = file().ok_or("OBS settings were not found. Start OBS once first.")?;
    let text = String::from_utf8(std::fs::read(&f).map_err(|e| e.to_string())?).map_err(|_| "The OBS settings file could not be read.")?;
    let (bom, body) = match text.strip_prefix('\u{FEFF}') { Some(b) => ("\u{FEFF}", b), None => ("", &text[..]) };
    let Some(edited) = edit(body) else { return Ok(()) };
    // OBS writes its settings when it closes and would undo this.
    if crate::paths::env("OBS").is_none() && crate::win::running("obs64.exe") { return Err("Close OBS first, then try again.".into()); }
    let with = |end: &str| { let mut n = f.clone().into_os_string(); n.push(end); PathBuf::from(n) };
    let tmp = with(".vantixdelay-new");
    std::fs::copy(&f, with(".vantixdelay-backup")).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, format!("{bom}{edited}")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &f).map_err(|e| e.to_string())
}

/// The settings with the option on, or None when it already is.
fn edit(text: &str) -> Option<String> {
    let nl = if text.contains("\r\n") || !text.contains('\n') { "\r\n" } else { "\n" };
    let plain = text.replace("\r\n", "\n");
    let mut l: Vec<String> = plain.split('\n').map(String::from).collect();
    let (mut general, mut inside) = (None, false);
    for i in 0..l.len() {
        let s = l[i].trim();
        if s.starts_with('[') {
            inside = s == "[General]";
            if inside && general.is_none() { general = Some(i); }
            continue;
        }
        let Some((k, v)) = s.split_once('=') else { continue };
        if !inside || k.trim() != KEY { continue; }
        if v.trim() == "true" { return None; }
        l[i] = format!("{KEY}=true");
        return Some(l.join(nl));
    }
    match general {
        None => Some(format!("[General]{nl}{KEY}=true{nl}{nl}{}", l.join(nl))),
        Some(g) => { l[g] += &format!("{nl}{KEY}=true"); Some(l.join(nl)) }
    }
}
