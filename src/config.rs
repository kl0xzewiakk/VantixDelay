//! Settings, and the one place that checks changes to them.
use crate::json::{parse_object, Obj, Value};
use crate::{paths, win};

pub const MAX_DELAY: i32 = 600;
pub const MAX_LAG: i32 = 60;
pub const PLATFORMS: &[&str] = &["twitch", "youtube", "kick", "tiktok", "custom"];
pub const LANGS: &[&str] = &["en", "fr", "pl"];
pub const THEMES: &[&str] = &["clean", "light", "outline", "dark", "dark-glass", "light-glass"];
pub const SIZES: &[&str] = &["s", "m", "l", "xl"];
pub const ACCENTS: &[&str] = &["red", "orange", "yellow", "lime", "green", "teal", "cyan", "blue", "indigo", "violet", "pink", "white"];
pub const POSITIONS: &[&str] = &["top-left", "top-center", "top-right", "bottom-left", "bottom-center", "bottom-right"];
/// The platform that is set in OBS itself. Only the plugin has it; it is never saved here.
pub const MAIN: &str = "obs";
// Never change this text: saved stream keys could no longer be read.
const ENTROPY: &[u8] = b"LightDelay.StreamKey.v1";

#[derive(Clone, Debug)]
pub struct Destination { pub id: String, pub name: String, pub platform: String, pub url: String, pub key: String, pub enabled: bool, pub delayed: bool }

#[derive(Clone, Debug)]
pub struct Config {
    pub rtmp_port: i32,
    pub http_port: i32,
    pub mode: String,
    pub buffer_seconds: i32,
    pub last_delay: i32,
    /// Seconds viewers are behind anyway. Every delay in the app is the total they see, so this part is not added again.
    pub stream_lag: i32,
    pub lang: String,
    pub close_to_tray: bool,
    pub hotkeys: bool,
    pub auto_update: bool,
    pub theme: String,
    pub position: String,
    pub size: String,
    pub accent: String,
    pub radius: i32,
    /// How solid the background is, in percent. Text, icon and border always stay solid.
    pub opacity: i32,
    pub show_live: bool,
    pub popup: bool,
    pub badge: bool,
    pub icon: bool,
    pub motion: bool,
    pub icon_minimal: bool,
    pub icon_match: bool,
    pub live_green: bool,
    pub destinations: Vec<Destination>,
    /// Set aside while OBS itself streams there, see Engine::set_main.
    pub aside: Vec<Destination>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            rtmp_port: 1935, http_port: 7788, mode: "instant".into(), buffer_seconds: 60, last_delay: 30, stream_lag: 0, lang: "en".into(),
            close_to_tray: false, hotkeys: false, auto_update: true, theme: "clean".into(), position: "top-right".into(), size: "m".into(), accent: "violet".into(),
            radius: 100, opacity: 80, show_live: true, popup: true, badge: true, icon: true, motion: true, icon_minimal: true, icon_match: false, live_green: false,
            destinations: Vec::new(), aside: Vec::new(),
        }
    }
}

pub fn default_name(p: &str) -> &'static str {
    match p { "twitch" => "Twitch", "youtube" => "YouTube", "kick" => "Kick", "tiktok" => "TikTok", _ => "Custom" }
}

fn default_url(p: &str) -> &'static str {
    match p { "twitch" => "rtmp://live.twitch.tv/app", "youtube" => "rtmp://a.rtmp.youtube.com/live2", _ => "" } // Kick and TikTok show the URL in their own dashboards.
}

fn make(id: String, p: &str, enabled: bool) -> Destination {
    Destination { id, platform: p.into(), name: default_name(p).into(), url: default_url(p).into(), key: String::new(), enabled, delayed: true }
}

fn one_of(v: &str, a: &[&str], def: &str) -> String { if a.contains(&v) { v } else { def }.into() }

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(d: &[u8]) -> String {
    let mut s = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 { s.push(if i <= c.len() { B64[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' }); }
    }
    s
}

fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut n, mut bits, mut out) = (0u32, 0, Vec::new());
    for c in s.trim_end_matches('=').bytes() {
        n = n << 6 | B64.iter().position(|x| *x == c)? as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; out.push((n >> bits) as u8); n &= (1 << bits) - 1; }
    }
    Some(out)
}

/// Empty when the key was written by another Windows user.
fn unprotect(s: &str) -> String {
    if s.is_empty() { return String::new(); }
    unbase64(s).and_then(|b| win::unprotect(&b, ENTROPY)).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}

fn copy_file() -> std::path::PathBuf { paths::home().join("config.json.bak") }

impl Config {
    pub fn load() -> Result<Config, String> {
        let mut c = Config::default();
        let f = paths::config_file();
        if !f.exists() {
            c.lang = win::language().into();
            for (i, p) in ["twitch", "tiktok", "kick"].into_iter().enumerate() { c.destinations.push(make(p.into(), p, i == 0)); }
            return Ok(c);
        }
        let raw = std::fs::read(&f).map_err(|e| format!("Cannot read {}: {e}", f.display()))?;
        // A power cut can leave the file empty or cut off. The copy from the last start takes over then.
        let d = parse_object(&String::from_utf8_lossy(&raw))
            .or_else(|e| std::fs::read(copy_file()).ok().and_then(|b| parse_object(&String::from_utf8_lossy(&b)).ok()).ok_or(e))
            .map_err(|e| format!("Cannot read {}: {e}", f.display()))?;
        let port = |k, def| Some(d.int(k, def)).filter(|p| (1..65536).contains(p)).unwrap_or(def);
        c.rtmp_port = port("rtmpPort", 1935);
        c.http_port = port("httpPort", 7788);
        c.mode = one_of(d.str("mode", ""), &["instant", "overlay"], "instant");
        c.buffer_seconds = d.int("bufferSeconds", 60).clamp(5, MAX_DELAY);
        c.stream_lag = d.int("streamLag", 0).clamp(0, MAX_LAG);
        c.last_delay = d.int("lastDelay", 30).clamp(c.stream_lag + 1, MAX_DELAY);
        c.lang = one_of(d.str("lang", ""), LANGS, "en");
        c.close_to_tray = d.bool("closeToTray", false);
        c.hotkeys = d.bool("hotkeys", false);
        c.auto_update = d.bool("autoUpdate", true);
        // 1.2.1 replaced the large badge and popup with one small pill. Looks saved before that start over once.
        let pill = d.int("overlayDesign", 0) >= 2;
        if pill {
            c.theme = one_of(d.str("overlayTheme", ""), THEMES, "clean");
            c.size = one_of(d.str("overlayBadgeSize", ""), SIZES, "m");
            c.radius = d.int("overlayRadius", 100).clamp(0, 100);
            c.icon_minimal = d.bool("overlayIconMinimal", true);
        }
        c.position = one_of(d.str("overlayPosition", "top-right"), POSITIONS, "top-left");
        c.accent = one_of(d.str("overlayAccent", ""), ACCENTS, "violet");
        c.opacity = d.int("overlayOpacity", if c.theme == "light" || c.theme == "dark" { 100 } else { 80 }).clamp(0, 100);
        c.show_live = d.bool("overlayShowLive", true);
        c.popup = d.bool("overlayPopup", true);
        c.badge = d.bool("overlayBadge", true);
        c.icon = d.bool("overlayIcon", true);
        c.motion = d.bool("overlayMotion", true);
        c.icon_match = d.bool("overlayIconMatch", false);
        c.live_green = d.bool("overlayLiveGreen", false);
        if let Some(Value::List(l)) = d.get("destinations") {
            for x in l {
                let Value::Obj(x) = x else { continue };
                let p = one_of(x.str("platform", ""), PLATFORMS, "custom");
                let mut id = x.str("id", "").to_string();
                if id.is_empty() || c.find(&id).is_some() { id = c.free_id(&p); }
                c.destinations.push(Destination {
                    id, name: x.str("name", default_name(&p)).into(), url: x.str("url", "").into(), key: unprotect(x.str("keyProtected", "")),
                    enabled: x.bool("enabled", false), delayed: x.bool("delayed", true), platform: p,
                });
            }
        }
        Ok(c)
    }

    /// Called at every start: keeps a copy of settings that can be read.
    pub fn keep_copy() {
        let Ok(b) = std::fs::read(paths::config_file()) else { return };
        if parse_object(&String::from_utf8_lossy(&b)).is_ok() { let _ = std::fs::write(copy_file(), b); }
    }

    pub fn find(&self, id: &str) -> Option<&Destination> { self.destinations.iter().find(|d| d.id.to_lowercase() == id.to_lowercase()) }

    fn free_id(&self, p: &str) -> String {
        if self.find(p).is_none() { return p.into(); }
        (2..).map(|i| format!("{p}{i}")).find(|i| self.find(i).is_none()).unwrap()
    }

    pub fn save(&self) -> Result<(), String> {
        let mut list = Vec::new();
        for x in self.destinations.iter().chain(&self.aside).filter(|x| x.id != MAIN) {
            let key = if x.key.is_empty() { String::new() } else { base64(&win::protect(x.key.as_bytes(), ENTROPY).ok_or("Windows could not encrypt the stream key.")?) };
            list.push(Obj::new().with("id", &x.id[..]).with("platform", &x.platform[..]).with("name", &x.name[..]).with("url", &x.url[..])
                .with("keyProtected", key).with("enabled", x.enabled).with("delayed", x.delayed).into());
        }
        let mut d = Obj::new().with("rtmpPort", self.rtmp_port).with("httpPort", self.http_port).with("mode", &self.mode[..])
            .with("bufferSeconds", self.buffer_seconds).with("lastDelay", self.last_delay).with("streamLag", self.stream_lag).with("lang", &self.lang[..])
            .with("closeToTray", self.close_to_tray).with("hotkeys", self.hotkeys).with("autoUpdate", self.auto_update)
            .with("overlayTheme", &self.theme[..]).with("overlayPosition", &self.position[..])
            .with("overlayShowLive", self.show_live).with("overlayPopup", self.popup).with("overlayDesign", 2);
        self.overlay_extras(&mut d);
        d.set("destinations", list);
        let (f, tmp) = (paths::config_file(), paths::home().join("config.json.tmp"));
        let write = || {
            std::fs::create_dir_all(paths::home())?;
            std::fs::write(&tmp, Value::from(d).pretty())?;
            std::fs::rename(&tmp, &f)
        };
        write().map_err(|e: std::io::Error| format!("Cannot save {}: {e}", f.display()))
    }

    /// The look of the overlay, for the config file and the CLI.
    pub fn overlay_extras(&self, d: &mut Obj) {
        d.set("overlayBadge", self.badge); d.set("overlayIcon", self.icon); d.set("overlayIconMinimal", self.icon_minimal);
        d.set("overlayIconMatch", self.icon_match); d.set("overlayLiveGreen", self.live_green); d.set("overlayMotion", self.motion);
        d.set("overlayBadgeSize", &self.size[..]);
        d.set("overlayAccent", &self.accent[..]); d.set("overlayRadius", self.radius); d.set("overlayOpacity", self.opacity);
    }

    /// Applies a settings or destination change. The API, the window and the CLI (when the app is closed) all come
    /// through here. On an error `self` may be half changed: work on a copy.
    pub fn apply(&mut self, d: &Obj) -> Result<(), String> {
        let need = |c: &Config| {
            let id = d.str("id", "");
            if id.eq_ignore_ascii_case(MAIN) { return Err("This platform is set in OBS.".to_string()); }
            c.destinations.iter().position(|x| x.id.to_lowercase() == id.to_lowercase()).ok_or_else(|| format!("No destination called '{id}'."))
        };
        match d.str("op", "") {
            "add" => {
                let p = d.str("platform", "custom").to_lowercase();
                if !PLATFORMS.contains(&&p[..]) { return Err(format!("Unknown platform '{p}'. Use {}.", PLATFORMS.join(", "))); }
                if self.destinations.len() >= 12 { return Err("You can have at most 12 destinations.".into()); }
                let mut n = make(self.free_id(&p), &p, false);
                self.edit(&mut n, d)?;
                self.destinations.push(n);
            }
            "remove" => { let i = need(self)?; self.destinations.remove(i); }
            "edit" => {
                let i = need(self)?;
                let mut x = self.destinations[i].clone();
                self.edit(&mut x, d)?;
                self.destinations[i] = x;
            }
            "set" => self.set(d)?,
            op => return Err(format!("Unknown operation '{op}'.")),
        }
        Ok(())
    }

    fn edit(&self, x: &mut Destination, d: &Obj) -> Result<(), String> {
        let url = d.str("url", &x.url).trim().trim_end_matches('/').to_string();
        let key = d.str("key", &x.key).trim().to_string();
        let name = d.str("name", &x.name).trim().to_string();
        let enabled = d.bool("enabled", x.enabled);
        if !url.is_empty() {
            let u = RtmpUrl::parse(&url)?;
            if u.loopback() && u.port as i32 == self.rtmp_port { return Err("That URL points back to VantixDelay itself.".into()); }
        } else if enabled {
            return Err(format!("Set a server URL for {} before turning it on.", x.name));
        }
        if key.encode_utf16().count() > 512 || name.encode_utf16().count() > 40 { return Err("That value is too long.".into()); }
        x.url = url;
        x.key = key;
        x.enabled = enabled;
        if !name.is_empty() { x.name = name; }
        x.delayed = d.bool("delayed", x.delayed);
        Ok(())
    }

    fn set(&mut self, d: &Obj) -> Result<(), String> {
        for (k, v) in &d.0 {
            let k = &k[..];
            let choice = |a: &[&str]| match v { Value::Str(s) if a.contains(&&s[..]) => Ok(s.clone()), _ => Err(format!("{k} must be one of: {}.", a.join(", "))) };
            let range = |lo: i32, hi: i32| Some(d.int(k, i32::MIN)).filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("{k} must be a number from {lo} to {hi}."));
            let flag = || match v { Value::Bool(b) => Ok(*b), _ => Err(format!("{k} must be true or false.")) };
            match k {
                "op" => {}
                "mode" => self.mode = choice(&["instant", "overlay"])?,
                "lang" => self.lang = choice(LANGS)?,
                "overlayTheme" => self.theme = choice(THEMES)?,
                "overlayPosition" => self.position = choice(POSITIONS)?,
                "bufferSeconds" => self.buffer_seconds = range(5, MAX_DELAY)?,
                "streamLag" => { self.stream_lag = range(0, MAX_LAG)?; self.last_delay = self.last_delay.max(self.stream_lag + 1); }
                "rtmpPort" => self.rtmp_port = range(1, 65535)?,
                "httpPort" => self.http_port = range(1, 65535)?,
                "closeToTray" => self.close_to_tray = flag()?,
                "hotkeys" => self.hotkeys = flag()?,
                "autoUpdate" => self.auto_update = flag()?,
                "overlayShowLive" => self.show_live = flag()?,
                "overlayPopup" => self.popup = flag()?,
                "overlayBadge" => self.badge = flag()?,
                "overlayIcon" => self.icon = flag()?,
                "overlayMotion" => self.motion = flag()?,
                "overlayIconMinimal" => self.icon_minimal = flag()?,
                "overlayIconMatch" => self.icon_match = flag()?,
                "overlayLiveGreen" => self.live_green = flag()?,
                "overlayBadgeSize" => self.size = choice(SIZES)?,
                "overlayAccent" => self.accent = choice(ACCENTS)?,
                "overlayOpacity" => self.opacity = range(0, 100)?,
                "overlayRadius" => self.radius = range(0, 100)?,
                _ => return Err(format!("Unknown setting '{k}'.")),
            }
        }
        if self.rtmp_port == self.http_port { return Err("The RTMP port and the control port must be different.".into()); }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
pub struct RtmpUrl { pub tls: bool, pub host: String, pub port: u16, pub app: String, pub tc_url: String }

impl RtmpUrl {
    pub fn loopback(&self) -> bool { self.host == "127.0.0.1" || self.host == "::1" || self.host == "localhost" }

    pub fn parse(s: &str) -> Result<RtmpUrl, String> {
        const BAD: &str = "The server URL must look like rtmp://host/app or rtmps://host/app.";
        let (scheme, rest) = s.trim().split_once("://").ok_or(BAD)?;
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "rtmp" && scheme != "rtmps" { return Err(BAD.into()); }
        let tls = scheme == "rtmps";
        let rest = rest.split('#').next().unwrap_or("");
        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        let authority = authority.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
        let (host, port) = match authority.strip_prefix('[') {
            Some(v6) => { let (h, r) = v6.split_once(']').ok_or(BAD)?; (h, r.strip_prefix(':').unwrap_or(r)) }
            None => authority.split_once(':').unwrap_or((&authority, "")),
        };
        if host.is_empty() || !host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')) { return Err(BAD.into()); }
        let port: u16 = if port.is_empty() { 0 } else { port.parse().map_err(|_| BAD)? };
        let mut app = path.trim_matches('/').to_string();
        if app.is_empty() && !tls { return Err("The server URL is missing its app name, for example /app or /live2.".into()); }
        // Some dashboards (Kick, for example) show an rtmps host without its app.
        if app.is_empty() { app = "app".into(); }
        Ok(RtmpUrl { tls, host: host.into(), port: if port > 0 { port } else if tls { 443 } else { 1935 }, tc_url: format!("{scheme}://{authority}/{app}"), app })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        let u = RtmpUrl::parse("rtmps://FA723.global-contribute.live-video.net").unwrap();
        assert_eq!((u.tls, u.port, &u.app[..], &u.tc_url[..]), (true, 443, "app", "rtmps://fa723.global-contribute.live-video.net/app"));
        let u = RtmpUrl::parse("rtmp://127.0.0.1:19400/a/b?x=1").unwrap();
        assert_eq!((u.port, &u.app[..], u.loopback()), (19400, "a/b?x=1", true));
        for bad in ["http://x/y", "rtmp://", "rtmp:///app", "rtmp://host", "rtmp://a b/app", "rtmp://h:99999/app", "x"] { assert!(RtmpUrl::parse(bad).is_err(), "{bad}"); }
    }
    #[test]
    fn keys() {
        for n in 0..9 { let d: Vec<u8> = (0..n).map(|i| i * 37 + 250u8.wrapping_add(i)).collect::<Vec<u8>>(); assert_eq!(unbase64(&base64(&d)).unwrap(), d); }
        assert_eq!(unprotect(&base64(&win::protect(b"live_1", ENTROPY).unwrap())), "live_1");
        assert_eq!(unprotect("not base64!"), "");
    }
}
