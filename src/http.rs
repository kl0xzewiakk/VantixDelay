//! Loopback-only HTTP server for the overlay, the OBS dock, the CLI and Stream Deck.
use crate::config::MAX_DELAY;
use crate::engine::Engine;
use crate::json::{parse_object, Obj, Value};
use crate::{lock, spawn, win, Event};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Action = Box<dyn Fn() + Send + Sync>;

pub struct Http { engine: Arc<Engine>, port: i32, clients: Mutex<Vec<Arc<Event>>>, on_show: Action, on_quit: Action }

const DOCK: &str = include_str!("../web/dock.html");
const OVERLAY: &str = include_str!("../web/overlay.html");
const FONT: &[u8] = include_bytes!("../assets/inter.woff2");

pub fn start(engine: Arc<Engine>, on_show: Action, on_quit: Action) -> Result<(), String> {
    let port = lock(&engine.gate).cfg.http_port;
    let l = win::listen(port as u16, 16).map_err(|_| format!("Port {port} is already used by another program. Change the control port in Settings."))?;
    let h = Arc::new(Http { engine: engine.clone(), port, clients: Mutex::new(Vec::new()), on_show, on_quit });
    let w = Arc::downgrade(&h);
    engine.on_change(move || if let Some(h) = w.upgrade() { for c in lock(&h.clients).iter() { c.set(); } });
    spawn("http", move || loop {
        match l.accept() {
            Ok((t, _)) => { let h = h.clone(); spawn("http-client", move || { let _ = h.handle(t); }); }
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    });
    Ok(())
}

fn reply(mut s: &TcpStream, code: i32, kind: &str, b: &[u8]) -> io::Result<()> {
    write!(s, "HTTP/1.1 {code}{}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: SAMEORIGIN\r\nConnection: close\r\n\r\n",
        if code == 200 { " OK" } else { " Error" }, b.len())?;
    s.write_all(b)
}

struct Leave<'a>(&'a Http, Arc<Event>);
impl Drop for Leave<'_> { fn drop(&mut self) { lock(&self.0.clients).retain(|c| !Arc::ptr_eq(c, &self.1)); } }

impl Http {
    fn local(&self, host: &str) -> bool { host == format!("127.0.0.1:{}", self.port) || host.eq_ignore_ascii_case(&format!("localhost:{}", self.port)) }
    fn status(&self) -> String { Value::from(self.engine.snap().to_json()).write() }

    fn handle(&self, t: TcpStream) -> io::Result<()> {
        t.set_read_timeout(Some(Duration::from_secs(5)))?;
        t.set_write_timeout(Some(Duration::from_secs(5)))?;
        let text = |code, m: &str| reply(&t, code, "text/plain", m.as_bytes());
        let mut r = BufReader::with_capacity(4096, &t);
        let mut lines = Vec::new();
        let mut head = (&mut r).take(16384);
        loop {
            let mut l = Vec::new();
            if head.read_until(b'\n', &mut l)? == 0 || l.last() != Some(&b'\n') { return Ok(()); }
            let l = String::from_utf8_lossy(&l).trim_end().to_string();
            if l.is_empty() { break; }
            lines.push(l);
        }
        let rq: Vec<&str> = lines.first().map(|l| l.split(' ').collect()).unwrap_or_default();
        if rq.len() < 3 { return text(400, "Bad request"); }
        let (mut host, mut origin, mut len) = ("", None, Some(0usize));
        for l in &lines[1..] {
            let Some((k, v)) = l.split_once(':') else { continue };
            let v = v.trim();
            match &k.to_ascii_lowercase()[..] { "host" => host = v, "origin" => origin = Some(v), "content-length" => len = v.parse().ok(), _ => {} }
        }
        // Host check stops DNS rebinding; Origin check stops other websites from driving the stream.
        if !self.local(host) { return text(403, "Forbidden host"); }
        if origin.is_some_and(|o| !o.strip_prefix("http://").is_some_and(|o| self.local(o))) { return text(403, "Forbidden origin"); }
        let Some(len) = len.filter(|n| *n <= 65536) else { return text(413, "Body too large") };
        let path = rq[1].split('?').next().unwrap_or("");
        const HTML: &str = "text/html; charset=utf-8";
        const JSON: &str = "application/json";
        match (rq[0], path) {
            ("GET", "/") => return reply(&t, 200, HTML, DOCK.trim_start_matches('\u{FEFF}').as_bytes()),
            ("GET", "/overlay") => return reply(&t, 200, HTML, OVERLAY.trim_start_matches('\u{FEFF}').as_bytes()),
            ("GET", "/inter.woff2") => return reply(&t, 200, "font/woff2", FONT),
            ("GET", "/api/status") => return reply(&t, 200, JSON, self.status().as_bytes()),
            ("GET", "/api/events") => return self.events(&t),
            ("GET", _) => return text(404, "Not found"),
            ("POST", _) => {}
            _ => return text(405, "Method not allowed"),
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body)?;
        let e = &self.engine;
        let mut after: Option<&Action> = None;
        let done = (|| -> Result<bool, String> {
            let d = if len == 0 { Obj::new() } else { parse_object(&String::from_utf8_lossy(&body))? };
            match path {
                "/api/delay" => match d.int("seconds", -1) {
                    n if (0..=MAX_DELAY).contains(&n) => e.set_delay(n),
                    _ => return Err(format!("seconds must be a number from 0 to {MAX_DELAY}.")),
                },
                "/api/adjust" => e.adjust(d.int("by", 0).clamp(-MAX_DELAY, MAX_DELAY)),
                "/api/arm" => match d.get("seconds").map(|_| d.int("seconds", -1)) {
                    None => e.arm(None),
                    Some(n) if (0..=MAX_DELAY).contains(&n) => e.arm(Some(n)),
                    _ => return Err(format!("seconds must be a number from 0 to {MAX_DELAY}.")),
                },
                "/api/disarm" => e.disarm(),
                "/api/go" => if !e.go() { return Err("No delay is prepared. Use arm first.".into()) },
                "/api/toggle" => e.toggle(),
                "/api/live" => e.set_delay(0),
                "/api/preview" => e.set_preview(d.str("state", "?"))?,
                "/api/config" => e.apply(&d)?,
                "/api/show" => after = Some(&self.on_show),
                "/api/quit" => after = Some(&self.on_quit),
                _ => return Ok(false),
            }
            Ok(true)
        })();
        match done {
            Err(m) => return reply(&t, 400, JSON, Value::from(Obj::new().with("error", m)).write().as_bytes()),
            Ok(false) => return text(404, "Not found"),
            Ok(true) => reply(&t, 200, JSON, self.status().as_bytes())?,
        }
        if let Some(f) = after { f(); }
        Ok(())
    }

    /// Server-sent events. Pushes on change, plus once a second while streaming, so idle pages cost nothing.
    fn events(&self, mut s: &TcpStream) -> io::Result<()> {
        let w = Arc::new(Event::new(true));
        {
            let mut c = lock(&self.clients);
            if c.len() >= 16 { drop(c); return reply(s, 503, "text/plain", b"Too many listeners"); }
            c.push(w.clone());
        }
        let _leave = Leave(self, w.clone());
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
        let mut ticking = false;
        loop {
            if !w.wait(if ticking { 1000 } else { 30000 }) && !ticking { s.write_all(b": ping\n\n")?; continue; }
            let x = self.engine.snap();
            ticking = x.state != "offline";
            s.write_all(format!("data: {}\n\n", Value::from(x.to_json()).write()).as_bytes())?;
        }
    }
}
