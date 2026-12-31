//! The vdelay command. Talks to the running app's loopback API.
use crate::config::{Config, MAX_DELAY};
use crate::engine::Engine;
use crate::json::{parse_object, Obj, Value};
use crate::{http, obsvod, paths, win, Event, VERSION};
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::net::TcpStream;
use std::sync::OnceLock;
use std::time::Duration;

const NOT_RUNNING: &str = "VantixDelay is not running. Start it with: vdelay start";

pub struct Fail(i32, String);
impl From<String> for Fail { fn from(m: String) -> Self { Fail(1, m) } }
impl From<io::Error> for Fail { fn from(e: io::Error) -> Self { Fail(1, e.to_string()) } }
type R<T> = Result<T, Fail>;

fn usage(m: String) -> Fail { Fail(2, m + " See: vdelay --help") }

/// Prints a line. A closed pipe is not an error worth reporting.
fn say(s: &str) { let mut o = io::stdout().lock(); let _ = writeln!(o, "{s}"); let _ = o.flush(); }

fn request(port: i32, method: &str, path: &str, body: &str) -> io::Result<Option<TcpStream>> {
    let Ok(mut s) = TcpStream::connect(("127.0.0.1", port as u16)) else { return Ok(None) };
    s.write_all(format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())?;
    Ok(Some(s))
}

/// None when the app is not running.
pub fn send(port: i32, method: &str, path: &str, body: &str) -> R<Option<Obj>> {
    let mut all = Vec::new();
    if let Ok(s) = request(port, method, path, body) {
        let Some(mut s) = s else { return Ok(None) };
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let _ = s.read_to_end(&mut all);
    }
    let all = String::from_utf8_lossy(&all);
    let d = all.split_once("\r\n\r\n").and_then(|x| parse_object(x.1).ok());
    if let Some(d) = d {
        if d.get("app").is_none() && d.get("error").is_some() { return Err(Fail(1, d.str("error", "Request failed").into())); }
        if ["VantixDelay", "LightDelay"].contains(&d.str("app", "")) { return Ok(Some(d)); }
    }
    Err(Fail(3, format!("Port {port} is used by a program that is not VantixDelay.")))
}

/// Calls `f` with every status the app pushes, until the app closes.
pub fn follow(port: i32, mut f: impl FnMut(&str)) -> R<()> {
    let s = request(port, "GET", "/api/events", "")?.ok_or_else(|| Fail(3, NOT_RUNNING.into()))?;
    for l in BufReader::new(s).lines() {
        let Ok(l) = l else { break };
        if let Some(j) = l.strip_prefix("data: ") { f(j); }
    }
    Ok(())
}

fn call(method: &str, path: &str, body: &str) -> R<Obj> { send(Config::load()?.http_port, method, path, body)?.ok_or_else(|| Fail(3, NOT_RUNNING.into())) }

struct Cli { json: bool, a: Vec<String> }

pub fn run(argv: Vec<String>) -> i32 {
    let json = argv.iter().any(|x| x == "--json");
    let c = Cli { json, a: argv.into_iter().filter(|x| x != "--json").collect() };
    match c.dispatch() {
        Ok(()) => 0,
        Err(Fail(code, m)) => {
            let _ = if json { writeln!(io::stderr(), "{}", Value::from(Obj::new().with("error", m)).write()) } else { writeln!(io::stderr(), "vdelay: {m}") };
            code
        }
    }
}

fn seconds(s: &str) -> R<i32> {
    let n = s.strip_suffix(['s', 'S']).unwrap_or(s);
    Some(n).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|n| n.parse().ok()).filter(|v| *v <= MAX_DELAY)
        .ok_or_else(|| Fail(1, format!("'{s}' is not a number of seconds from 0 to {MAX_DELAY}.")))
}

fn summary(d: &Obj) -> String {
    let armed = if d.bool("armed", false) { format!("   [armed: {}]", match d.int("armedDelay", 0) { 0 => "live".into(), n => format!("{n}s") }) } else { String::new() };
    let (cur, target, rem) = (d.int("current", 0), d.int("target", 0), d.int("remaining", 0));
    let now = match d.str("state", "") {
        "offline" if target > 0 => format!("OFFLINE    waiting for OBS, next stream starts with {target}s delay"),
        "offline" => "OFFLINE    waiting for OBS".into(),
        "live" => "LIVE       0s".into(),
        "delayed" => format!("DELAYED    {cur}s"),
        "buffering" => format!("BUFFERING  {target}s in {rem}s (now {cur}s)"),
        _ => format!("SWITCHING  {cur}s to {target}s at the next keyframe"),
    };
    now + &armed
}

/// Sends a config change to the running app, or edits the config file when it is closed.
fn submit(change: Obj) -> R<()> {
    let mut c = Config::load()?;
    if send(c.http_port, "POST", "/api/config", &Value::from(change.clone()).write())?.is_some() { return Ok(()); }
    c.apply(&change)?;
    Ok(c.save()?)
}

fn plain(v: &Value) -> String { v.write().trim_matches('"').into() }

impl Cli {
    fn arg(&self, i: usize, what: &str) -> R<&str> { self.a.get(i).map(|s| &s[..]).ok_or_else(|| usage(format!("Missing {what}."))) }
    fn max(&self, n: usize) -> R<()> { self.a.get(n).map_or(Ok(()), |x| Err(usage(format!("Unexpected argument '{x}'.")))) }
    fn secs(&self) -> R<i32> { self.max(2)?; seconds(self.arg(1, "number of seconds")?) }
    fn note(&self, s: &str) { if !self.json { say(s); } }

    fn dispatch(&self) -> R<()> {
        let cmd = self.a.first().map_or("--help".into(), |c| c.to_lowercase());
        match &cmd[..] {
            "--help" | "-h" | "help" => say(include_str!("help.txt").replace("{VERSION}", VERSION).trim_end()),
            "--version" | "-v" | "version" => say(VERSION),
            "set" => self.post("/api/delay", Some(("seconds", self.secs()?)))?,
            "add" => self.post("/api/adjust", Some(("by", self.secs()?)))?,
            "sub" => self.post("/api/adjust", Some(("by", -self.secs()?)))?,
            "on" => { self.max(1)?; self.post("/api/delay", Some(("seconds", call("GET", "/api/status", "")?.int("lastDelay", 30))))? }
            "off" | "live" => { self.max(1)?; self.post("/api/live", None)? }
            "toggle" => { self.max(1)?; self.post("/api/toggle", None)? }
            "arm" => self.post("/api/arm", if self.a.len() > 1 { Some(("seconds", self.secs()?)) } else { None })?,
            "go" => { self.max(1)?; self.post("/api/go", None)? }
            "disarm" => { self.max(1)?; self.post("/api/disarm", None)? }
            "status" => { self.max(1)?; self.print(call("GET", "/api/status", "")?) }
            "watch" => { self.max(1)?; self.watch()? }
            "mode" => { self.max(2)?; self.change("mode", self.arg(1, "mode (instant or overlay)")?.to_lowercase().into())? }
            "lag" => self.change("streamLag", self.secs()?.into())?,
            "buffer" => self.change("bufferSeconds", self.secs()?.into())?,
            "preview" => {
                self.max(2)?;
                let s = self.arg(1, "preview (live, adding, delayed or off)")?.to_lowercase();
                call("POST", "/api/preview", &Value::from(Obj::new().with("state", &s[..])).write())?;
                self.note(&format!("Overlay preview: {s}"));
            }
            "obs-vod" => { self.max(1)?; obsvod::enable()?; self.note("The Twitch VOD Track option is unlocked in OBS."); }
            "config" => self.config()?,
            "dest" | "destination" => self.dest()?,
            "start" => {
                self.max(1)?;
                let e = paths::window_exe();
                if !e.exists() { return Err(Fail(1, "VantixDelay.exe must be in the same folder as vdelay.exe.".into())); }
                if !win::open(&e.to_string_lossy()) { return Err(Fail(1, "Windows could not start VantixDelay.exe.".into())); }
            }
            "run" => { self.max(1)?; headless()? }
            "stop" | "quit" => { self.max(1)?; call("POST", "/api/quit", "")?; self.note("VantixDelay stopped."); }
            _ => return Err(usage(format!("Unknown command '{}'.", self.a[0]))),
        }
        Ok(())
    }

    fn post(&self, path: &str, kv: Option<(&str, i32)>) -> R<()> {
        let body = kv.map_or(String::new(), |(k, v)| Value::from(Obj::new().with(k, v)).write());
        self.print(call("POST", path, &body)?);
        Ok(())
    }

    fn print(&self, d: Obj) {
        if self.json { return say(&Value::from(d).write()); }
        say(&summary(&d));
        if !d.str("error", "").is_empty() { say(&format!("Problem:   {}", d.str("error", ""))); }
        if d.int("bitrateLimit", 0) > 0 { say(&format!("Warning:   OBS sends {} kb/s, Kick allows {} and cuts the stream. Lower the bitrate in OBS.", d.int("bitrate", 0), d.int("bitrateLimit", 0))); }
        if d.int("keyframeGap", 0) > 0 { say(&format!("Warning:   OBS sends a keyframe every {:.1}s, platforms want 2s. See Setup, step 4.", d.int("keyframeGap", 0) as f64 / 1000.0)); }
        let mode = d.str("mode", "");
        say(&format!("Mode:      {mode}{}", if mode == "instant" { format!(" ({}s buffer)", d.int("bufferSeconds", 0)) } else { String::new() }));
        if d.int("streamLag", 0) > 0 { say(&format!("Lag:       {}s, counted in the delay", d.int("streamLag", 0))); }
        let Some(Value::List(l)) = d.get("destinations") else { return };
        for x in l {
            let Value::Obj(x) = x else { continue };
            if x.bool("enabled", false) { say(&format!("  {:<12}{:<12}{}s  {}", x.str("name", ""), x.str("state", ""), x.int("current", 0), x.str("error", ""))); }
        }
    }

    fn watch(&self) -> R<()> {
        let mut last = String::new();
        follow(Config::load()?.http_port, |j| {
            if self.json { return say(j); }
            let Ok(o) = parse_object(j) else { return };
            let s = summary(&o);
            if s != last { say(&format!("{}  {s}", win::local_time())); last = s; }
        })
    }

    fn change(&self, k: &str, v: Value) -> R<()> {
        submit(Obj::new().with("op", "set").with(k, v.clone()))?;
        self.note(&format!("{k} = {}{}", plain(&v), if k == "rtmpPort" || k == "httpPort" { " (applies after VantixDelay restarts)" } else { "" }));
        Ok(())
    }

    fn config(&self) -> R<()> {
        self.max(3)?;
        if self.a.len() == 2 { return Err(usage(format!("Missing value for {}.", self.a[1]))); }
        if self.a.len() == 3 {
            let v = &self.a[2][..];
            let v = match v {
                "true" | "yes" | "on" => true.into(),
                "false" | "no" | "off" => false.into(),
                n if !n.is_empty() && n.len() < 16 && n.bytes().all(|b| b.is_ascii_digit()) => Value::Num(n.parse().unwrap_or(0.0)),
                s => s.into(),
            };
            return self.change(&self.a[1], v);
        }
        let c = Config::load()?;
        let mut d = Obj::new().with("mode", &c.mode[..]).with("streamLag", c.stream_lag).with("bufferSeconds", c.buffer_seconds).with("rtmpPort", c.rtmp_port).with("httpPort", c.http_port)
            .with("lang", &c.lang[..]).with("closeToTray", c.close_to_tray).with("hotkeys", c.hotkeys).with("autoUpdate", c.auto_update)
            .with("overlayTheme", &c.theme[..]).with("overlayPosition", &c.position[..]).with("overlayShowLive", c.show_live).with("overlayPopup", c.popup);
        c.overlay_extras(&mut d);
        if self.json { say(&Value::from(d).write()); return Ok(()); }
        for (k, v) in &d.0 { say(&format!("{k:<18}{}", plain(v))); }
        say(&format!("File:             {}", paths::config_file().display()));
        Ok(())
    }

    fn dest(&self) -> R<()> {
        let op = self.arg(1, "dest command")?.to_lowercase();
        if op == "list" || op == "ls" {
            self.max(2)?;
            let mut l = Vec::new();
            for x in Config::load()?.destinations {
                let own = !x.key.is_empty();
                self.note(&format!("{:<12}{}{}{}{}", x.id, if x.enabled { "on   " } else { "off  " }, if x.delayed { "delayed      " } else { "always live  " },
                    if own { "own key  " } else { "OBS key  " }, if x.url.is_empty() { "(no URL yet)" } else { &x.url }));
                l.push(Obj::new().with("id", x.id).with("name", x.name).with("platform", x.platform).with("enabled", x.enabled).with("delayed", x.delayed).with("url", x.url).with("hasKey", own).into());
            }
            if self.json { say(&Value::List(l).write()); }
            return Ok(());
        }
        let who = self.arg(2, if op == "add" { "platform" } else { "destination id" })?;
        let mut d = Obj::new().with(if op == "add" { "platform" } else { "id" }, who);
        match &op[..] {
            "add" | "edit" => d.set("op", &op[..]),
            "remove" | "rm" => { d.set("op", "remove"); self.max(3)?; }
            "enable" | "disable" => { d.set("op", "edit"); d.set("enabled", op == "enable"); self.max(3)?; }
            _ => return Err(usage(format!("Unknown dest command '{op}'."))),
        }
        let mut i = 3;
        while let Some(o) = self.a.get(i) {
            i += 1;
            let mut value = |what| { i += 1; self.arg(i - 1, what) };
            match &o[..] {
                "--url" => d.set("url", value("URL")?),
                "--name" => d.set("name", value("name")?),
                "--clear-key" => d.set("key", ""),
                "--key-stdin" => { let mut s = String::new(); io::stdin().read_line(&mut s)?; d.set("key", s.trim_start_matches('\u{FEFF}').trim()); }
                "--key-prompt" => {
                    if !io::stdin().is_terminal() { return Err(usage("--key-prompt needs a terminal. Use --key-stdin.".into())); }
                    eprint!("Stream key: ");
                    d.set("key", win::read_hidden()?);
                    eprintln!();
                }
                "--delayed" => match &value("yes or no")?.to_lowercase()[..] { "yes" => d.set("delayed", true), "no" => d.set("delayed", false), _ => return Err(usage("--delayed takes yes or no.".into())) },
                _ => return Err(usage(format!("Unknown option '{o}'."))),
            }
        }
        if op == "add" && d.get("url").is_some() { d.set("enabled", true); }
        submit(d)?;
        self.note(&format!("{} {who}.", match &op[..] { "add" => "Added", "remove" | "rm" => "Removed", _ => "Updated" }));
        Ok(())
    }
}

fn headless() -> R<()> {
    static QUIT: OnceLock<Event> = OnceLock::new();
    fn quit() { QUIT.get_or_init(|| Event::new(false)).set(); }
    let c = Config::load()?;
    Config::keep_copy();
    let (rtmp, port) = (c.rtmp_port, c.http_port);
    let e = Engine::new(c);
    http::start(e.clone(), Box::new(|| {}), Box::new(quit))?;
    e.start()?;
    win::on_ctrl_c(quit);
    say(&format!("VantixDelay {VERSION} is ready.\n  OBS server:  rtmp://127.0.0.1:{rtmp}/live\n  Control:     http://127.0.0.1:{port}/"));
    QUIT.get_or_init(|| Event::new(false)).wait(i32::MAX as i64 * 1000);
    Ok(())
}
