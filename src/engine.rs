//! Takes the stream from OBS, keeps the last seconds of it and runs one output per destination.
use crate::buffer::MediaBuffer;
use crate::config::{Config, Destination, MAIN, MAX_DELAY};
use crate::json::{Obj, Value};
use crate::output::Output;
use crate::rtmp::{amf, Buf, Conn, Link, Msg};
use crate::{lock, now, spawn, win};
use std::io;
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How much of the delay buffer stays in RAM. The rest goes to a file.
const RAM_MB: usize = 8;
/// Platforms ask for a keyframe every 2 s. Anything clearly above that is worth a warning.
const LONG_GAP: i64 = 2500;
/// What Kick documents as its highest bitrate, and where its servers really cut the connection (picture and sound together).
pub const KICK_LIMIT: i64 = 8000;
const KICK_CUTS: i64 = 8500;

pub struct Session {
    pub id: u64,
    key: String,
    started_at: i64,
    pub ended_at: i64,
    pub ended: bool,
    pub enhanced: bool,
    saw_video: bool,
    last_key: Option<i64>,
    /// The last few distances between keyframes, in milliseconds.
    key_gaps: [i64; 4],
    /// Start and size of the running measurement, and the last two results in kb/s.
    rate: (i64, i64),
    rates: [i64; 2],
    pub buf: MediaBuffer,
    pub meta: Option<Vec<u8>>,
    pub video: Option<Vec<u8>>,
    pub audio: Option<Vec<u8>>,
    /// The sound track Twitch uses for the VOD.
    pub vod_audio: Option<Vec<u8>>,
    pub outputs: Vec<Output>,
}

impl Session {
    fn count(&mut self, bytes: usize, now: i64) {
        self.rate.1 += bytes as i64;
        let ms = now - self.rate.0;
        if ms < 4000 { return; }
        self.rates = [self.rates[1], self.rate.1 * 8 / ms];
        self.rate = (now, 0);
    }
    /// What OBS sends, in kb/s. The lower of two results, so one burst is not taken for a high bitrate.
    pub fn bitrate(&self) -> i64 { if self.rates[0] > 0 { self.rates[0].min(self.rates[1]) } else { self.rates[1] } }
    pub fn too_much_for_kick(&self) -> bool { self.bitrate() > KICK_CUTS }
    fn on_keyframe(&mut self, ts: i64) {
        if let Some(last) = self.last_key.replace(ts) { self.key_gaps.rotate_left(1); self.key_gaps[3] = ts - last; }
    }
    /// How far apart the keyframes are when that is too far, otherwise 0. One long gap alone can be a hiccup.
    fn long_gap(&self) -> i64 {
        if self.key_gaps.iter().filter(|g| **g > LONG_GAP).count() < 2 { return 0; }
        self.key_gaps.iter().copied().max().unwrap_or(0)
    }
}

pub struct Inner {
    pub cfg: Config,
    pub cur: Option<Session>,
    pub bytes_out: i64,
    bytes_in: i64,
    target: i32,
    /// A delay (0 = back to live) that waits for GO. Viewers notice nothing, but the buffer for it already fills.
    armed: Option<i32>,
    /// Sample shown on the overlay while no stream runs: live, adding, delayed or nothing.
    preview: String,
    listen_error: String,
    ids: u64,
    updating: bool,
    idle_since: i64,
}

impl Inner {
    fn close(&mut self) { self.cur = None; self.idle_since = now(); }
    /// True when nothing is streaming, nothing is still playing out and no delay is set or prepared for the next stream.
    fn idle_for(&self, ms: i64) -> bool { self.cur.is_none() && self.target == 0 && self.armed.is_none() && now() - self.idle_since >= ms }
}

type Listener = Box<dyn Fn() + Send + Sync>;

pub struct Engine {
    pub gate: Mutex<Inner>,
    changed: Mutex<Vec<Arc<Listener>>>,
}

pub struct DestStatus { pub id: String, pub name: String, pub platform: String, pub url: String, pub state: &'static str, pub error: String, pub has_key: bool, pub enabled: bool, pub delayed: bool, pub current: i32 }

pub struct Snapshot {
    pub state: &'static str,
    pub error: String,
    pub preview: String,
    pub streaming: bool,
    pub vod_track: bool,
    /// Milliseconds between keyframes from OBS when that is too long for the platforms, otherwise 0.
    pub keyframe_gap: i64,
    /// What OBS sends, in kb/s.
    pub bitrate: i64,
    /// The highest bitrate a platform in use accepts, when OBS sends more than that, otherwise 0.
    pub bitrate_limit: i64,
    pub target: i32,
    pub current: i32,
    pub remaining: i32,
    pub armed: Option<i32>,
    /// Seconds until the prepared delay can start without waiting.
    pub armed_in: i32,
    pub buffered: i32,
    pub uptime: i64,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub destinations: Vec<DestStatus>,
    pub cfg: Config,
}

impl Snapshot {
    pub fn to_json(&self) -> Obj {
        let c = &self.cfg;
        let dests = self.destinations.iter().map(|x| Obj::new().with("id", &x.id[..]).with("name", &x.name[..]).with("platform", &x.platform[..]).with("url", &x.url[..])
            .with("hasKey", x.has_key).with("enabled", x.enabled).with("delayed", x.delayed).with("state", x.state).with("current", x.current).with("error", &x.error[..]).into()).collect::<Vec<Value>>();
        Obj::new().with("app", if crate::plugin().is_some() { "VantixDelay OBS" } else { "VantixDelay" }).with("version", crate::version())
            .with("state", self.state).with("mode", &c.mode[..]).with("error", &self.error[..]).with("streaming", self.streaming).with("vodTrack", self.vod_track).with("keyframeGap", self.keyframe_gap)
            .with("bitrate", self.bitrate).with("bitrateLimit", self.bitrate_limit)
            .with("target", self.target).with("current", self.current).with("remaining", self.remaining)
            .with("armed", self.armed.is_some()).with("armedDelay", self.armed.unwrap_or(0)).with("armedIn", self.armed_in).with("lastDelay", c.last_delay).with("streamLag", c.stream_lag)
            .with("bufferSeconds", c.buffer_seconds).with("buffered", self.buffered)
            .with("uptime", self.uptime).with("bytesIn", self.bytes_in).with("bytesOut", self.bytes_out).with("destinations", dests)
            .with("overlay", Obj::new().with("theme", &c.theme[..]).with("position", &c.position[..]).with("showLive", c.show_live).with("popup", c.popup)
                .with("badge", c.badge).with("icon", c.icon).with("iconMinimal", c.icon_minimal).with("iconMatch", c.icon_match)
                .with("liveGreen", c.live_green).with("motion", c.motion).with("badgeSize", &c.size[..])
                .with("accent", &c.accent[..]).with("radius", c.radius).with("opacity", c.opacity).with("lang", &c.lang[..]).with("preview", &self.preview[..]))
    }
}

/// Ends the session when its connection does, also if the thread ever panics.
struct Ending(Arc<Engine>, Option<u64>);
impl Drop for Ending { fn drop(&mut self) { if let Some(id) = self.1 { self.0.end(id); } } }

impl Engine {
    pub fn new(cfg: Config) -> Arc<Self> {
        Arc::new(Engine {
            gate: Mutex::new(Inner { cfg, cur: None, bytes_out: 0, bytes_in: 0, target: 0, armed: None, preview: String::new(), listen_error: String::new(), ids: 0, updating: false, idle_since: -3600000 }),
            changed: Mutex::new(Vec::new()),
        })
    }

    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) { lock(&self.changed).push(Arc::new(Box::new(f))); }

    /// Never call this while holding the gate.
    pub fn raise_changed(&self) { for f in lock(&self.changed).clone() { f(); } }

    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let port = lock(&self.gate).cfg.rtmp_port;
        // Loopback only: nothing on the network can publish to or read from VantixDelay.
        match win::listen(port as u16, 4) {
            Ok(l) => {
                // Port 0 means any free one.
                if let (0, Ok(a)) = (port, l.local_addr()) { lock(&self.gate).cfg.rtmp_port = a.port() as i32; }
                let e = self.clone(); spawn("rtmp", move || e.accept(l));
                Ok(())
            }
            Err(_) => {
                let m = format!("Port {port} is already used by another program. Close it or change the RTMP port in Settings.");
                lock(&self.gate).listen_error = m.clone();
                self.raise_changed();
                Err(m)
            }
        }
    }

    fn accept(self: Arc<Self>, l: TcpListener) {
        loop {
            match l.accept() {
                Ok((t, _)) => { let e = self.clone(); spawn("ingest", move || { let _ = e.ingest(t); }); }
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    }

    fn ingest(self: Arc<Self>, t: TcpStream) -> io::Result<()> {
        let mut session = Ending(self.clone(), None);
        t.set_nodelay(true)?;
        win::receive_buffer(&t, 262144);
        t.set_read_timeout(Some(Duration::from_secs(20)))?;
        t.set_write_timeout(Some(Duration::from_secs(10)))?;
        let t = Arc::new(t);
        let mut c = Conn::new(Link::plain(t.clone()));
        let out = c.out.clone();
        c.server_handshake()?;
        loop {
            let m = c.read()?;
            if m.kind != 20 && m.kind != 17 {
                if let Some(id) = session.1 { self.media(id, m)?; }
                continue;
            }
            let a = amf(if m.kind == 17 { m.data.get(1..).unwrap_or(&[]) } else { m.data })?;
            let Some(Value::Str(cmd)) = a.first() else { continue };
            let tx = match a.get(1) { Some(Value::Num(n)) => *n, _ => 0.0 };
            match &cmd[..] {
                "connect" => {
                    out.control(5, Buf::new().u32(2500000))?;
                    out.control(6, Buf::new().u32(2500000).u8(2))?;
                    out.large_chunks()?;
                    out.command(0, Buf::new().str("_result").num(tx)
                        .obj().prop("fmsVer").str("FMS/3,0,1,123").prop("capabilities").num(31.0).end()
                        .obj().prop("level").str("status").prop("code").str("NetConnection.Connect.Success")
                        .prop("description").str("Connection succeeded.").prop("objectEncoding").num(0.0).end())?;
                }
                "createStream" => out.command(0, Buf::new().str("_result").num(tx).null().num(1.0))?,
                "releaseStream" | "FCPublish" => out.command(0, Buf::new().str("_result").num(tx).null().u8(6))?,
                "publish" => {
                    let key = match a.get(3) { Some(Value::Str(s)) => s, _ => "" };
                    if session.1.is_none() { session.1 = self.begin(key); }
                    let ok = session.1.is_some();
                    out.command(1, Buf::new().str("onStatus").num(0.0).null().obj()
                        .prop("level").str(if ok { "status" } else { "error" })
                        .prop("code").str(if ok { "NetStream.Publish.Start" } else { "NetStream.Publish.BadName" })
                        .prop("description").str(if ok { "Publishing" } else { "VantixDelay is already receiving a stream" }).end())?;
                    if !ok { return Ok(()); }
                    t.set_read_timeout(None)?;
                }
                "FCUnpublish" | "deleteStream" | "closeStream" if session.1.is_some() => return Ok(()),
                "play" => return Ok(()), // VantixDelay only accepts publishers
                _ => {}
            }
        }
    }

    fn begin(self: &Arc<Self>, key: &str) -> Option<u64> {
        let key = if key == crate::LOCAL_KEY || key == crate::OLD_LOCAL_KEY { "" } else { key }; // never forwarded to a platform
        let id = {
            let mut g = lock(&self.gate);
            if g.updating || g.cur.as_ref().is_some_and(|s| !s.ended) { return None; }
            if let Some(old) = g.cur.take() { for o in &old.outputs { o.stop(); } }
            g.ids += 1;
            let id = g.ids;
            g.cur = Some(Session {
                id, key: key.into(), started_at: now(), ended_at: 0, ended: false, enhanced: false, saw_video: false, last_key: None, key_gaps: [0; 4], rate: (now(), 0), rates: [0; 2], buf: MediaBuffer::new(RAM_MB),
                meta: None, video: None, audio: None, vod_audio: None, outputs: Vec::new(),
            });
            g.preview.clear(); // viewers must never see the sample
            g.bytes_in = 0;
            g.bytes_out = 0;
            self.sync(&mut g);
            id
        };
        self.raise_changed();
        Some(id)
    }

    fn end(&self, id: u64) {
        {
            let mut g = lock(&self.gate);
            let Some(s) = g.cur.as_mut().filter(|s| s.id == id) else { return };
            s.ended = true;
            s.ended_at = now();
            for o in &mut s.outputs { o.on_media(); }
            if s.outputs.is_empty() { g.close(); }
        }
        self.raise_changed();
    }

    pub fn output_done(&self, sid: u64, uid: u64) {
        {
            let mut g = lock(&self.gate);
            if let Some(s) = g.cur.as_mut().filter(|s| s.id == sid) {
                s.outputs.retain(|o| o.uid != uid);
                if s.ended && s.outputs.is_empty() { g.close(); }
            }
        }
        self.raise_changed();
    }

    fn media(&self, id: u64, m: Msg) -> io::Result<()> {
        let d = m.data;
        if d.is_empty() || !matches!(m.kind, 8 | 9 | 18) { return Ok(()); }
        let (mut key, mut enhanced, mut track, mut cts) = (false, false, 0u8, 0);
        let header;
        if m.kind == 9 {
            enhanced = d[0] & 0x80 != 0; // Enhanced RTMP: HEVC, AV1, VP9
            let (frame, low) = (d[0] >> 4 & 7, d[0] & 15);
            if enhanced { header = low == 0; key = frame == 1 && (low == 1 || low == 3); }
            else { header = low == 7 && d.len() > 1 && d[1] == 0; key = frame == 1 && !header; }
            // HEVC and H.264 carry a display offset
            let at = if !enhanced { 2 } else if low == 1 && d.len() > 5 && &d[1..3] == b"hv" { 5 } else { 0 };
            if at > 0 && !header && d.len() > at + 2 { cts = i32::from_be_bytes([d[at], d[at + 1], d[at + 2], 0]) >> 8; }
        } else if m.kind == 8 {
            // Enhanced RTMP, one packet of an additional track: 0x95, kind, codec (4 bytes), track number
            if d[0] == 0x95 {
                if d.len() < 8 || d[1] >> 4 != 0 || d[6] != 1 { return Ok(()); }
                track = 1;
                header = d[1] & 15 == 0;
            } else {
                header = d[0] >> 4 == 10 && d.len() > 1 && d[1] == 0 || d[0] >> 4 == 9 && d[0] & 15 == 0;
            }
        } else {
            header = matches!(amf(d)?.first(), Some(Value::Str(s)) if s == "@setDataFrame" || s == "onMetaData");
        }

        let mut g = lock(&self.gate);
        let g = &mut *g;
        let Some(s) = g.cur.as_mut().filter(|s| s.id == id) else { return Ok(()) };
        let now = now();
        g.bytes_in += d.len() as i64;
        s.count(d.len(), now);
        s.enhanced |= enhanced;
        s.saw_video |= m.kind == 9;
        if m.kind == 9 && key { s.on_keyframe(m.ts); }
        if header {
            let slot = match (m.kind, track) { (9, _) => &mut s.video, (8, 0) => &mut s.audio, (8, _) => &mut s.vod_audio, _ => &mut s.meta };
            if slot.replace(d.to_vec()).is_none() { return Ok(()); } // outputs send the first headers when they connect
        }
        // Audio-only streams can be cut anywhere.
        if m.kind == 8 && track == 0 && !header && !s.saw_video && now - s.started_at > 3000 { key = true; }
        s.buf.append(m.kind, key, m.ts, now, d, cts, track);
        if s.buf.next() & 63 == 0 {
            let mut keep = if g.cfg.mode == "instant" { g.cfg.buffer_seconds as i64 * 1000 } else { 0 };
            for o in &s.outputs { keep = keep.max(o.applied).max(o.target); }
            if let Some(a) = g.armed { keep = keep.max(added_for(&g.cfg, a)); }
            s.buf.trim(now - keep - 10000);
        }
        for o in &mut s.outputs { o.on_media(); }
        Ok(())
    }

    // ---- automatic updates ----

    pub fn auto_update(&self) -> bool { lock(&self.gate).cfg.auto_update }
    pub fn idle_for(&self, ms: i64) -> bool { lock(&self.gate).idle_for(ms) }
    /// Checks for idle and blocks new streams in one step, so a stream can never start in the middle of an update.
    pub fn hold_for_update(&self, ms: i64) -> bool { let mut g = lock(&self.gate); g.updating = g.idle_for(ms); g.updating }
    pub fn release_hold(&self) { lock(&self.gate).updating = false; }

    /// The delay the main button turns on. Saved once it is used.
    pub fn set_last_delay(&self, s: i32) { lock(&self.gate).cfg.last_delay = s; }

    // ---- control surface (window, HTTP API, hotkeys) ----

    pub fn set_delay(self: &Arc<Self>, seconds: i32) {
        {
            let mut g = lock(&self.gate);
            let s = possible(&g.cfg, seconds);
            g.target = s;
            g.armed = None;
            let save = s > 0 && g.cfg.last_delay != s;
            if save { g.cfg.last_delay = s; }
            self.sync(&mut g);
            if save { let _ = g.cfg.save(); } // remembering the last value is never worth interrupting a stream
        }
        self.raise_changed();
    }

    /// Prepares a delay without changing what viewers see. Without a number: the last delay, or live when that is already on.
    pub fn arm(self: &Arc<Self>, seconds: Option<i32>) {
        {
            let mut g = lock(&self.gate);
            let s = seconds.unwrap_or(if g.target == g.cfg.last_delay { 0 } else { g.cfg.last_delay });
            g.armed = Some(possible(&g.cfg, s));
        }
        self.raise_changed();
    }

    pub fn disarm(&self) { lock(&self.gate).armed = None; self.raise_changed(); }

    /// Turns the prepared delay on. False when there is none.
    pub fn go(self: &Arc<Self>) -> bool {
        let Some(s) = lock(&self.gate).armed else { return false };
        self.set_delay(s);
        true
    }

    /// The main button: GO when a delay is prepared, otherwise on or off.
    pub fn toggle(self: &Arc<Self>) {
        if self.go() { return; }
        let next = { let g = lock(&self.gate); if g.target > 0 { 0 } else { g.cfg.last_delay } };
        self.set_delay(next);
    }

    pub fn adjust(self: &Arc<Self>, by: i32) {
        let next = {
            let g = lock(&self.gate);
            let n = if g.target > 0 { g.target } else { g.cfg.stream_lag } + by;
            if n <= g.cfg.stream_lag { 0 } else { n }
        };
        self.set_delay(next);
    }

    /// Shows a sample on the overlay in OBS while no stream runs. It ends by itself when one starts.
    pub fn set_preview(&self, s: &str) -> Result<(), String> {
        let s = if s == "off" { "" } else { s };
        if !["", "live", "adding", "delayed"].contains(&s) { return Err("preview must be one of: live, adding, delayed, off.".into()); }
        {
            let mut g = lock(&self.gate);
            if !s.is_empty() && g.cur.is_some() { return Err("The preview only works while no stream is running.".into()); }
            g.preview = s.into();
        }
        self.raise_changed();
        Ok(())
    }

    pub fn apply(self: &Arc<Self>, change: &Obj) -> Result<(), String> {
        {
            let mut g = lock(&self.gate);
            let mut c = g.cfg.clone();
            c.apply(change)?;
            c.save()?;
            g.cfg = c;
            if g.target > 0 { g.target = g.target.max(g.cfg.stream_lag + 1); }
            g.armed = g.armed.map(|a| possible(&g.cfg, a));
            self.sync(&mut g);
        }
        self.raise_changed();
        Ok(())
    }

    /// The platform chosen in OBS, for the plugin. A saved platform with the same key would send the stream there twice.
    pub fn set_main(self: &Arc<Self>, main: Option<Destination>) {
        {
            let mut g = lock(&self.gate);
            let c = &mut g.cfg;
            c.destinations.append(&mut c.aside);
            c.destinations.retain(|x| x.id != MAIN);
            if let Some(m) = main {
                let same = |x: &Destination| if x.key.is_empty() { x.platform == m.platform && m.platform != "custom" } else { x.key == m.key };
                (c.aside, c.destinations) = std::mem::take(&mut c.destinations).into_iter().partition(same);
                c.destinations.insert(0, m);
            }
            self.sync(&mut g);
        }
        self.raise_changed();
    }

    /// A problem to show until the next one, or "" for none.
    pub fn set_notice(&self, s: &str) { lock(&self.gate).listen_error = s.into(); self.raise_changed(); }

    /// Makes the running outputs match the configured destinations.
    fn sync(self: &Arc<Self>, g: &mut Inner) {
        let added = added(g);
        let Inner { cfg, cur, ids, .. } = g;
        let Some(s) = cur else { return };
        if s.ended && s.outputs.is_empty() { return; }
        let Session { outputs, buf, key, .. } = s;
        outputs.retain_mut(|o| match cfg.find(&o.id) {
            Some(d) if d.enabled && o.matches(d, key) => { o.retarget(if d.delayed { added } else { 0 }, buf); true }
            _ => { o.stop(); false }
        });
        if s.ended {
            if s.outputs.is_empty() { g.close(); }
            return;
        }
        for d in &cfg.destinations {
            if !d.enabled || s.outputs.iter().any(|o| o.id == d.id) { continue; }
            *ids += 1;
            let o = Output::new(*ids, d, &s.key, if d.delayed { added } else { 0 });
            o.start(self.clone(), s.id);
            s.outputs.push(o);
        }
    }

    pub fn snap(&self) -> Snapshot {
        let g = lock(&self.gate);
        let now = now();
        let s = g.cur.as_ref();
        // The total viewers see for a delay added here, in seconds.
        let total = |added: i64| if added > 0 { (added / 1000) as i32 + g.cfg.stream_lag } else { 0 };
        let (mut applied, mut remaining, mut pending, mut any) = (0, 0, false, false);
        let mut destinations = Vec::new();
        for d in &g.cfg.destinations {
            let mut x = DestStatus {
                id: d.id.clone(), name: d.name.clone(), platform: d.platform.clone(), url: d.url.clone(), has_key: !d.key.is_empty(), enabled: d.enabled, delayed: d.delayed,
                state: if d.enabled { "waiting" } else { "off" }, error: String::new(), current: 0,
            };
            if let Some((s, o)) = s.and_then(|s| s.outputs.iter().find(|o| o.id == d.id).map(|o| (s, o))) {
                x.state = o.state;
                x.error = o.error.clone();
                x.current = if o.started { total(o.applied) } else { 0 };
                if d.delayed {
                    any = true;
                    if o.started { applied = applied.max(o.applied); }
                    let rem = o.remaining(now, &s.buf);
                    remaining = remaining.max(rem);
                    pending |= o.applied != o.target || rem > 0;
                }
            }
            destinations.push(x);
        }
        let state = match s {
            None => "offline",
            Some(_) if !any => "live",
            Some(_) if pending => if added(&g) > applied { "buffering" } else { "switching" },
            Some(_) => if g.target > 0 { "delayed" } else { "live" },
        };
        let armed_in = g.armed.filter(|a| *a > 0 && any).map_or(0, |a| {
            let need = added_for(&g.cfg, a);
            if need <= applied { return 0; }
            s.map_or(0, |s| s.buf.find_key(s.buf.first, 0).map_or(need, |k| (s.buf.at(k).at + need - now).max(0)))
        });
        Snapshot {
            armed: g.armed, armed_in: ((armed_in + 999) / 1000) as i32,
            state, error: g.listen_error.clone(), preview: g.preview.clone(), streaming: s.is_some_and(|s| !s.ended), vod_track: s.is_some_and(|s| s.vod_audio.is_some()),
            keyframe_gap: s.filter(|s| !s.ended).map_or(0, Session::long_gap),
            bitrate: s.filter(|s| !s.ended).map_or(0, Session::bitrate),
            bitrate_limit: if s.is_some_and(|s| !s.ended && s.too_much_for_kick()) && g.cfg.destinations.iter().any(|d| d.enabled && d.platform == "kick") { KICK_LIMIT } else { 0 },
            target: g.target, current: if any { total(applied) } else if s.is_none() { g.target } else { 0 }, remaining: ((remaining + 999) / 1000) as i32,
            buffered: s.filter(|s| s.buf.next() > s.buf.first).map_or(0, |s| ((now - s.buf.at(s.buf.first).at) / 1000) as i32),
            uptime: s.map_or(0, |s| (if s.ended { s.ended_at } else { now } - s.started_at) / 1000),
            bytes_in: g.bytes_in, bytes_out: g.bytes_out, destinations, cfg: g.cfg.clone(),
        }
    }
}

/// What VantixDelay itself has to add to reach the chosen total, in milliseconds.
fn added(g: &Inner) -> i64 { added_for(&g.cfg, g.target) }
fn added_for(c: &Config, total: i32) -> i64 { if total > 0 { (total - c.stream_lag) as i64 * 1000 } else { 0 } }
/// A total below the normal lag is impossible, so the smallest delay is one second more.
fn possible(c: &Config, seconds: i32) -> i32 { if seconds <= 0 { 0 } else { seconds.clamp(c.stream_lag + 1, MAX_DELAY) } }
