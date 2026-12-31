//! The Stream Deck plugin. The app writes it as one .streamDeckPlugin file that holds a copy of this program; Stream Deck
//! starts that copy with -port, and it passes key presses on to the running app.
use crate::config::{Config, MAX_DELAY};
use crate::gdi::{icons, r, rgb, startup, theme, Picture, WHITE};
use crate::json::{parse_object, Obj, Value};
use crate::{cli, lock, spawn, zip, VERSION};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const FILE: &str = "VantixDelay.streamDeckPlugin";
const ID: &str = "pl.vantixfps.delay";
const PROGRAM: &str = "vantixdelay-streamdeck.exe";

struct Key { action: String, seconds: i32, title: String, state: i32 }
/// `last` is the app's latest status, None while it is closed.
#[derive(Default)]
struct Board { keys: BTreeMap<String, Key>, last: Option<Obj> }
struct Deck { board: Mutex<Board>, sock: Mutex<TcpStream> }

/// Reads one WebSocket frame: whether it ends the message, its kind and its data.
fn frame(s: &mut impl Read) -> io::Result<(bool, u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    s.read_exact(&mut h)?;
    let mut n = (h[1] & 127) as u64;
    if n == 126 { let mut b = [0; 2]; s.read_exact(&mut b)?; n = u16::from_be_bytes(b) as u64; }
    else if n == 127 { let mut b = [0; 8]; s.read_exact(&mut b)?; n = u64::from_be_bytes(b); }
    if n > 1 << 20 { return Err(ErrorKind::InvalidData.into()); }
    let mut mask = [0u8; 4];
    if h[1] & 128 != 0 { s.read_exact(&mut mask)?; }
    let mut d = vec![0; n as usize];
    s.read_exact(&mut d)?;
    for (i, b) in d.iter_mut().enumerate() { *b ^= mask[i & 3]; }
    Ok((h[0] & 128 != 0, h[0] & 15, d))
}

pub fn run(args: &[String]) -> io::Result<()> {
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    let mut s = TcpStream::connect(("127.0.0.1", arg("-port").parse::<u16>().map_err(|_| ErrorKind::InvalidInput)?))?;
    s.set_nodelay(true)?;
    // The key only has to look right: this connection never leaves the PC.
    write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dmFudGl4ZGVsYXktZGVjaw==\r\nSec-WebSocket-Version: 13\r\n\r\n", arg("-port"))?;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        s.read_exact(&mut b)?;
        head.push(b[0]);
        if head.len() > 16384 { return Err(ErrorKind::InvalidData.into()); }
    }
    if !head.starts_with(b"HTTP/1.1 101") { return Err(ErrorKind::InvalidData.into()); }
    let d = Arc::new(Deck { board: Mutex::default(), sock: Mutex::new(s.try_clone()?) });
    d.send(Obj::new().with("event", arg("-registerEvent")).with("uuid", arg("-pluginUUID")));
    let f = d.clone();
    spawn("follow", move || f.follow());
    let mut msg = Vec::new();
    loop {
        let (end, kind, data) = frame(&mut s)?;
        match kind {
            8 => return Ok(()),
            9 => { d.write(10, &data); continue; }
            10 => continue,
            _ => msg.extend(data),
        }
        if !end { continue; }
        if let Ok(o) = parse_object(&String::from_utf8_lossy(&msg)) { d.handle(&o); }
        msg.clear();
    }
}

impl Deck {
    fn write(&self, kind: u8, d: &[u8]) {
        let mut f = vec![128 | kind];
        if d.len() < 126 { f.push(128 | d.len() as u8); } else { f.push(128 | 126); f.extend((d.len().min(65535) as u16).to_be_bytes()); }
        let mask = [0x5E, 0x3E, 0xD3, 0x17];
        f.extend(mask);
        f.extend(d.iter().take(65535).enumerate().map(|(i, b)| b ^ mask[i & 3]));
        let _ = lock(&self.sock).write_all(&f);
    }
    fn send(&self, o: Obj) { self.write(1, Value::from(o).write().as_bytes()); }
    fn tell(&self, event: &str, context: &str, payload: Option<Obj>) {
        let mut o = Obj::new().with("event", event).with("context", context);
        if let Some(p) = payload { o.set("payload", p); }
        self.send(o);
    }

    fn handle(self: &Arc<Self>, o: &Obj) {
        let (event, context, action) = (o.str("event", ""), o.str("context", "").to_string(), o.str("action", ""));
        if event == "willDisappear" { lock(&self.board).keys.remove(&context); return; }
        if !["willAppear", "didReceiveSettings", "keyDown"].contains(&event) { return; }
        let kind = action.rsplit('.').next().unwrap_or("").to_string();
        let mut seconds = if kind == "add" { 5 } else { 30 };
        if let Some(Value::Obj(p)) = o.get("payload") {
            if let Some(Value::Obj(s)) = p.get("settings") { seconds = s.int("seconds", seconds).clamp(1, MAX_DELAY); }
        }
        if event == "keyDown" { let d = self.clone(); spawn("press", move || d.press(&kind, seconds, &context)); return; }
        let mut b = lock(&self.board);
        b.keys.insert(context, Key { action: kind, seconds, title: String::new(), state: -1 });
        self.show(&mut b);
    }

    fn press(&self, kind: &str, seconds: i32, context: &str) {
        let (path, body) = match kind {
            "toggle" | "live" | "go" => (kind, String::new()),
            // A second press on the same key puts the prepared delay away again.
            "arm" if self.armed() == Some(seconds) => ("disarm", String::new()),
            "arm" => ("arm", format!("{{\"seconds\":{seconds}}}")),
            "add" => ("adjust", format!("{{\"by\":{seconds}}}")),
            _ => ("delay", format!("{{\"seconds\":{seconds}}}")),
        };
        let ok = Config::load().ok().and_then(|c| cli::send(c.http_port, "POST", &format!("/api/{path}"), &body).ok().flatten()).is_some();
        if !ok { self.tell("showAlert", context, None); }
    }

    fn armed(&self) -> Option<i32> { armed(&lock(&self.board).last) }

    /// Listens to the app and keeps the keys up to date. Waits quietly while the app is closed.
    fn follow(&self) {
        loop {
            if let Ok(c) = Config::load() {
                let _ = cli::follow(c.http_port, |j| { let mut b = lock(&self.board); b.last = parse_object(j).ok(); self.show(&mut b); });
            }
            let mut b = lock(&self.board);
            b.last = None;
            self.show(&mut b);
            drop(b);
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn show(&self, b: &mut Board) {
        let int = |k| b.last.as_ref().map_or(0, |l| l.int(k, 0));
        let target = int("target");
        // Going back takes until the next keyframe: do not say LIVE before it is.
        let shown = if target > 0 { target } else { int("current") };
        let armed = armed(&b.last);
        for (context, k) in &mut b.keys {
            let title = match &k.action[..] {
                "set" => format!("{}s", k.seconds),
                "add" => format!("+{}s", k.seconds),
                "live" => "LIVE".into(),
                "arm" => format!("ARM {}s", k.seconds),
                "go" => match armed { None => "GO".into(), Some(0) => "GO LIVE".into(), Some(n) => format!("GO {n}s") },
                _ => match &b.last {
                    None => "OFF".into(),
                    Some(l) if l.str("state", "") == "buffering" => format!("in {}s", int("remaining")),
                    _ if shown > 0 => format!("{shown}s"),
                    _ => "LIVE".into(),
                },
            };
            let state = match &k.action[..] { "toggle" => (shown > 0) as i32, "set" => (target == k.seconds) as i32, "arm" => (armed == Some(k.seconds)) as i32, "go" => armed.is_some() as i32, _ => 0 };
            if title != k.title { self.tell("setTitle", context, Some(Obj::new().with("title", &title[..]))); k.title = title; }
            if state != k.state && k.action != "add" && k.action != "live" { self.tell("setState", context, Some(Obj::new().with("state", state))); k.state = state; }
        }
    }
}

fn armed(last: &Option<Obj>) -> Option<i32> { last.as_ref().filter(|l| l.bool("armed", false)).map(|l| l.int("armedDelay", 0)) }

// ---- the file ----

pub fn save(path: &Path) -> io::Result<()> {
    startup();
    let mut z = zip::Writer::default();
    let mut put = |name: &str, d: &[u8]| z.add(&format!("{ID}.sdPlugin/{name}"), d);
    put("manifest.json", Value::from(manifest()).pretty().as_bytes());
    put("settings.html", include_bytes!("deck-settings.html"));
    put(PROGRAM, &std::fs::read(std::env::current_exe()?)?);
    images(&mut put, "plugin", 256, None, false, false);
    images(&mut put, "category", 28, None, false, false);
    for (i, (n, icon)) in [("toggle", icons::CLOCK), ("set", icons::CLOCK), ("arm", icons::AIM), ("go", icons::PLAY), ("add", icons::PLUS), ("live", icons::BOLT)].into_iter().enumerate() {
        images(&mut put, n, 20, Some(icon), false, false);
        images(&mut put, &format!("{n}-key"), 72, Some(icon), true, false);
        if i < 4 { images(&mut put, &format!("{n}-on"), 72, Some(icon), true, true); }
    }
    std::fs::write(path, z.finish())
}

/// One picture in normal and double size: the logo, a white list icon, or a full key.
fn images(put: &mut impl FnMut(&str, &[u8]), name: &str, size: usize, icon: Option<&'static str>, key: bool, on: bool) {
    for k in [1, 2] {
        let n = size * k;
        let b = Picture::new(n, n, vec![0; n * n]);
        {
            let p = b.painter();
            p.scale(k as f32);
            match icon {
                None => p.logo(0.0, 0.0, size as f32),
                Some(i) if key => {
                    let (c1, c2) = if on { if name.starts_with("arm") || name.starts_with("go") { (rgb(214, 140, 20), rgb(150, 88, 4)) } else { (rgb(94, 118, 250), rgb(58, 80, 204)) } } else { (rgb(34, 40, 50), rgb(15, 18, 23)) };
                    p.fill_down(r(0.0, 0.0, 72.0, 72.0), c1, c2);
                    p.icon(i, 36.0, 27.0, 32.0, if on { WHITE } else { theme::ACCENT }, false);
                }
                Some(i) => p.icon(i, 10.0, 10.0, 17.0, WHITE, false),
            }
        }
        put(&format!("{name}{}.png", if k == 2 { "@2x" } else { "" }), &zip::png(n, b.pixels()));
    }
}

fn state(image: &str, name: &str) -> Value {
    Obj::new().with("Image", image).with("Name", name).with("TitleAlignment", "bottom").with("FontSize", 14).with("FontStyle", "Bold").with("TitleColor", "#ffffff").into()
}

fn act(id: &str, name: &str, tip: &str, seconds: bool, states: Vec<Value>) -> Value {
    let mut o = Obj::new().with("UUID", format!("{ID}.{id}")).with("Name", name).with("Tooltip", tip).with("Icon", id).with("States", states).with("DisableAutomaticStates", true);
    if seconds { o.set("PropertyInspectorPath", "settings.html"); }
    o.into()
}

fn manifest() -> Obj {
    Obj::new().with("$schema", "https://schemas.elgato.com/streamdeck/plugins/manifest.json")
        .with("UUID", ID).with("Name", "VantixDelay").with("Version", format!("{VERSION}.0")).with("Author", "VANTIX").with("URL", crate::DESIGNER)
        .with("Description", "Change your stream delay from Stream Deck. Needs the VantixDelay app.")
        .with("Icon", "plugin").with("Category", "VantixDelay").with("CategoryIcon", "category").with("CodePath", PROGRAM).with("SDKVersion", 2)
        .with("Software", Obj::new().with("MinimumVersion", "6.4")).with("OS", vec![Obj::new().with("Platform", "windows").with("MinimumVersion", "10").into()])
        .with("Actions", vec![
            act("toggle", "Delay on/off", "Switches between live and your last delay, and shows which one is on", false, vec![state("toggle-key", "Live"), state("toggle-on", "Delayed")]),
            act("set", "Set delay", "Sets the delay to the seconds you choose", true, vec![state("set-key", "Off"), state("set-on", "On")]),
            act("arm", "Arm delay", "Prepares a delay without applying it. Press again to cancel", true, vec![state("arm-key", "Off"), state("arm-on", "Armed")]),
            act("go", "GO", "Applies the prepared delay", false, vec![state("go-key", "Nothing prepared"), state("go-on", "Ready")]),
            act("add", "Add seconds", "Makes the delay longer", true, vec![state("add-key", "Add")]),
            act("live", "Back to live", "Turns the delay off", false, vec![state("live-key", "Live")]),
        ])
}
