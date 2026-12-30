//! Sends one session to one platform, `applied` milliseconds behind live.
//!
//! Changing delay never pauses the upstream connection. The read cursor jumps to the keyframe that is exactly the new
//! delay old, and outgoing timestamps are "capture time + delay", so the timeline the platform sees never drifts,
//! however often you switch.
//!
//! The join is made by those timestamps, not by when data happened to arrive: the old position plays up to the moment
//! the new keyframe takes over, so no frame is sent twice for one moment and none is missing. What cannot line up
//! exactly (sound packets, a late keyframe) is shifted by a few milliseconds and eased back.
use crate::buffer::{Cache, Entry, MediaBuffer};
use crate::config::{Destination, RtmpUrl};
use crate::engine::{Engine, Session, KICK_LIMIT};
use crate::json::{Obj, Value};
use crate::rtmp::{amf, bad, frame, Buf, Conn, Link, Writer, OUT_CHUNK};
use crate::{lock, now, spawn, Event};
use std::io::{self, ErrorKind};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the sending thread and the engine share without holding the engine's lock.
pub struct Signals { pub wake: Event, stopped: Event, stop: AtomicBool, broken: AtomicBool, reason: Mutex<Option<String>>, tcp: Mutex<Option<Arc<TcpStream>>> }

/// One running output. Lives in its session, so the engine's lock guards it.
pub struct Output {
    pub uid: u64,
    pub id: String,
    url: String,
    key: String,
    platform: String,
    /// Only Twitch knows what to do with the VOD sound track.
    vod: bool,
    pub applied: i64,
    pub target: i64,
    requested_at: i64,
    scan: i64,
    switch: Option<i64>,
    pub started: bool,
    hungry: bool,
    pub state: &'static str,
    pub error: String,
    pub sig: Arc<Signals>,
}

impl Output {
    pub fn new(uid: u64, d: &Destination, session_key: &str, target: i64) -> Self {
        Output {
            uid, id: d.id.clone(), url: d.url.clone(), platform: d.platform.clone(), key: if d.key.is_empty() { session_key } else { &d.key }.into(),
            vod: d.platform == "twitch" || d.url.to_lowercase().contains(".twitch.tv"),
            applied: target, target, requested_at: 0, scan: 0, switch: None, started: false, hungry: false, state: "connecting", error: String::new(),
            sig: Arc::new(Signals { wake: Event::new(false), stopped: Event::new(false), stop: false.into(), broken: false.into(), reason: Mutex::new(None), tcp: Mutex::new(None) }),
        }
    }

    pub fn matches(&self, d: &Destination, session_key: &str) -> bool { d.url == self.url && (if d.key.is_empty() { session_key } else { &d.key }) == self.key }

    pub fn retarget(&mut self, ms: i64, buf: &MediaBuffer) {
        if self.target == ms { return; }
        self.target = ms;
        if !self.started { self.applied = ms; }
        self.requested_at = now() + 150; // time to see the join coming and stop at the right frame
        self.scan = buf.first;
        self.switch = None;
        self.sig.wake.set();
    }

    pub fn stop(&self) {
        self.sig.stop.store(true, SeqCst);
        self.sig.stopped.set();
        self.sig.wake.set();
        if let Some(t) = &*lock(&self.sig.tcp) { let _ = t.shutdown(Shutdown::Both); }
    }

    /// Called whenever new media arrived or the session ended.
    pub fn on_media(&mut self) { if std::mem::take(&mut self.hungry) { self.sig.wake.set(); } }

    /// Milliseconds until the requested delay is reached, or 0.
    pub fn remaining(&self, now: i64, buf: &MediaBuffer) -> i64 {
        if !self.started {
            if self.applied == 0 { return 0; }
            return buf.find_key(buf.first, 0).map_or(self.applied, |k| (buf.at(k).at + self.applied - now).max(0));
        }
        if self.target <= self.applied { return 0; }
        let i = self.switch.filter(|s| *s >= buf.first).or_else(|| buf.find_key(self.scan, self.requested_at - self.target));
        i.map_or(self.target, |i| (buf.at(i).at + self.target - now).max(0))
    }

    pub fn start(&self, engine: Arc<Engine>, sid: u64) {
        let r = Runner { engine, sid, uid: self.uid, url: self.url.clone(), key: self.key.clone(), custom: self.platform == "custom", kick: self.platform == "kick", vod: self.vod, sig: self.sig.clone(), stream: 1.0 };
        spawn(&format!("out-{}", self.id), move || r.run());
    }
}

struct Runner { engine: Arc<Engine>, sid: u64, uid: u64, url: String, key: String, custom: bool, kick: bool, vod: bool, sig: Arc<Signals>, stream: f64 }

enum Pass { Send, Wait(i64), Done }

/// Where the outgoing timeline is. Kept by the sending thread between passes.
struct Line {
    cursor: Option<i64>,
    base: i64,
    last_video: i64,
    last_shown: i64,
    // Sound is kept per track: 0 is what viewers hear, 1 is the Twitch VOD.
    last_sound: [i64; 2],
    sound_shift: [i64; 2],
    join_sound: [bool; 2],
    sound_step: f64,
    slip: i64, // milliseconds added at the last join, easing back to 0
    joined_at: i64,
    drop_video: bool,
}

/// Tells the engine that the output is over, also if its thread ever panics.
struct Done(Arc<Engine>, u64, u64);
impl Drop for Done { fn drop(&mut self) { self.0.output_done(self.1, self.2); } }

impl Runner {
    fn stopping(&self) -> bool { self.sig.stop.load(SeqCst) }

    /// Runs with this output's session locked. None when either is gone.
    fn with<T>(&self, f: impl FnOnce(&mut Session, usize) -> T) -> Option<T> {
        let mut g = lock(&self.engine.gate);
        let s = g.cur.as_mut().filter(|s| s.id == self.sid)?;
        let i = s.outputs.iter().position(|o| o.uid == self.uid)?;
        Some(f(s, i))
    }

    fn set_state(&self, s: &'static str, err: &str) {
        self.with(|x, i| { x.outputs[i].state = s; x.outputs[i].error = err.into(); });
        self.engine.raise_changed();
    }

    fn run(mut self) {
        let _done = Done(self.engine.clone(), self.sid, self.uid);
        crate::win::stay_awake(); // OBS stops doing this when it stops, but a delayed ending still has to play out
        let mut backoff = 1000;
        while !self.stopping() {
            if !self.wait_for_first_keyframe() { break; }
            let mut connected = 0;
            let r = self.attempt(&mut connected);
            if let Some(t) = lock(&self.sig.tcp).take() { let _ = t.shutdown(Shutdown::Both); }
            let Err(e) = r else { break };
            if self.stopping() { break; }
            if connected > 0 && now() - connected > 30000 { backoff = 1000; }
            self.with(|s, i| s.outputs[i].started = false);
            let reason = lock(&self.sig.reason).take();
            self.set_state("error", &reason.unwrap_or_else(|| self.explain(&e, if connected > 0 { now() - connected } else { 0 })));
            self.sig.stopped.wait(backoff);
            backoff = (backoff * 2).min(15000);
        }
    }

    /// Why the connection ended, after `lived` milliseconds on air.
    fn explain(&self, e: &io::Error, lived: i64) -> String {
        if lived == 0 || !closed(e) { return describe(e); }
        if self.kick {
            if let Some(Some(n)) = self.with(|s, _| s.too_much_for_kick().then(|| s.bitrate())) { return format!("The limit is {KICK_LIMIT} kb/s, OBS sends {n}. Lower it in OBS."); }
        }
        if lived < 3000 { return describe(e); }
        if lived < 60000 { "The server dropped the stream. Check bitrate and stream key." } else { "The connection was lost. Reconnecting..." }.into()
    }

    fn attempt(&mut self, connected: &mut i64) -> io::Result<()> {
        if self.key.is_empty() && !self.custom { return Err(bad("No stream key. Paste your platform key in Setup.")); }
        self.set_state("connecting", "");
        let out = self.connect()?;
        *connected = now();
        self.set_state("live", "");
        self.pump(&out)?;
        if !self.stopping() {
            out.command(0, Buf::new().str("FCUnpublish").num(6.0).null().str(&self.key))?;
            out.command(0, Buf::new().str("deleteStream").num(7.0).null().num(self.stream))?;
        }
        Ok(())
    }

    /// Waits until there is something due to send. Returns false when there never will be.
    fn wait_for_first_keyframe(&self) -> bool {
        while !self.stopping() {
            let r = self.with(|s, i| {
                let (now, k, o) = (now(), s.buf.find_key(s.buf.first, 0), &mut s.outputs[i]);
                if s.ended && (k.is_none() || now > s.ended_at + o.applied) { return Err(false); }
                let mut wait = 1000;
                match k {
                    Some(k) => {
                        // Connect slightly early so a delayed start begins on time.
                        wait = s.buf.at(k).at + o.applied - 1500 - now;
                        if o.applied == 0 || wait <= 0 { return Err(true); }
                    }
                    None => o.hungry = true,
                }
                o.state = "waiting";
                Ok(wait)
            });
            match r { None => return false, Some(Err(go)) => return go, Some(Ok(w)) => { self.sig.wake.wait(w.min(60000)); } }
        }
        false
    }

    fn connect(&mut self) -> io::Result<Arc<Writer>> {
        let u = RtmpUrl::parse(&self.url).map_err(|e| bad(&e))?;
        self.sig.broken.store(false, SeqCst);
        *lock(&self.sig.reason) = None;
        let mut last = bad("Server not found. Check the URL.");
        let mut found = None;
        for a in (&u.host[..], u.port).to_socket_addrs().map_err(|_| bad("Server not found. Check the URL."))? {
            match TcpStream::connect_timeout(&a, Duration::from_secs(10)) { Ok(t) => { found = Some(t); break; } Err(e) => last = e }
            if self.stopping() { break; }
        }
        let Some(t) = found else { return Err(last) };
        let t = Arc::new(t);
        t.set_nodelay(true)?;
        t.set_read_timeout(Some(Duration::from_secs(10)))?;
        t.set_write_timeout(Some(Duration::from_secs(10)))?;
        *lock(&self.sig.tcp) = Some(t.clone());
        if self.stopping() { return Err(ErrorKind::Interrupted.into()); }
        let link = if u.tls { Link::tls(t.clone(), &u.host)? } else { Link::plain(t.clone()) };
        let mut c = Conn::new(link);
        let out = c.out.clone();
        c.client_handshake()?;
        out.large_chunks()?;
        let mut b = Buf::new().str("connect").num(1.0).obj().prop("app").str(&u.app).prop("type").str("nonprivate")
            .prop("flashVer").str("FMLE/3.0 (compatible; VantixDelay)").prop("tcUrl").str(&u.tc_url);
        if self.with(|s, _| s.enhanced) == Some(true) { b = b.prop("fourCcList").u8(10).u32(3).str("hvc1").str("av01").str("vp09"); }
        out.command(0, b.end())?;
        await_result(&mut c, 1.0, "The server refused the connection")?;
        out.command(0, Buf::new().str("releaseStream").num(2.0).null().str(&self.key))?;
        out.command(0, Buf::new().str("FCPublish").num(3.0).null().str(&self.key))?;
        out.command(0, Buf::new().str("createStream").num(4.0).null())?;
        let r = await_result(&mut c, 4.0, "The server refused to create a stream")?;
        self.stream = match r.get(3) { Some(Value::Num(n)) => *n, _ => 1.0 };
        out.command(self.stream as u32, Buf::new().str("publish").num(5.0).null().str(&self.key).str("live"))?;
        loop {
            let m = next_command(&mut c)?;
            if name(&m) != "onStatus" { continue; }
            if field(&m, "code") == "NetStream.Publish.Start" { break; }
            if field(&m, "level") == "error" { return Err(bad(&status(&m, "The server rejected the stream key"))); }
        }
        t.set_read_timeout(None)?;
        let sig = self.sig.clone();
        // Blocks on the server's replies: answers pings, notices disconnects and rejections.
        spawn("in", move || {
            while let Ok(m) = next_command(&mut c) {
                if name(&m) == "onStatus" && field(&m, "level") == "error" { *lock(&sig.reason) = Some(status(&m, "The server stopped the stream")); break; }
            }
            sig.broken.store(true, SeqCst);
            sig.wake.set();
        });
        Ok(out)
    }

    fn pump(&self, out: &Writer) -> io::Result<()> {
        let mut o = Vec::with_capacity(65536);
        let mut cache = Cache::default();
        let mut l = Line { cursor: None, base: 0, last_video: -1, last_shown: -1, last_sound: [-1; 2], sound_shift: [0; 2], join_sound: [false; 2], sound_step: 0.0, slip: 0, joined_at: 0, drop_video: false };
        loop {
            o.clear();
            if self.sig.broken.load(SeqCst) { return Err(ErrorKind::UnexpectedEof.into()); }
            let mut switched = false;
            let r = {
                let mut g = lock(&self.engine.gate);
                if self.stopping() { return Ok(()); }
                let g = &mut *g;
                let Some(s) = g.cur.as_mut().filter(|s| s.id == self.sid) else { return Ok(()) };
                let Some(i) = s.outputs.iter().position(|x| x.uid == self.uid) else { return Ok(()) };
                let r = self.pass(s, i, &mut l, &mut o, &mut cache, &mut switched)?;
                g.bytes_out += o.len() as i64;
                r
            };
            if switched { self.engine.raise_changed(); }
            if !o.is_empty() {
                out.write(&o)?;
                if o.capacity() > 1 << 20 { o = Vec::with_capacity(65536); } // don't hold on to a rare huge keyframe
            }
            match r { Pass::Done => return Ok(()), Pass::Wait(ms) => { self.sig.wake.wait(ms.max(1)); } Pass::Send => {} }
        }
    }

    /// Puts everything that is due into `o`.
    fn pass(&self, s: &mut Session, i: usize, l: &mut Line, o: &mut Vec<u8>, cache: &mut Cache, switched: &mut bool) -> io::Result<Pass> {
        let sid = self.stream as u32;
        let Session { buf, outputs, meta, video, audio, vod_audio, ended, .. } = s;
        let (me, ended) = (&mut outputs[i], *ended);
        let now = now();
        let mut wait = 60000;
        let mut join = false;
        if l.cursor.is_none() {
            if let Some(k) = buf.last_key(now - me.applied) {
                l.cursor = Some(k);
                l.base = buf.at(k).ts + me.applied;
                me.started = true;
                *switched = true;
                let mut header = |csid, kind, d: &Option<Vec<u8>>| if let Some(d) = d { frame(o, csid, kind, 0, sid, d, OUT_CHUNK) };
                header(4, 18, meta);
                header(6, 9, video);
                header(4, 8, audio);
                if self.vod { header(4, 8, vod_audio); }
            } else {
                match buf.find_key(buf.first, 0) {
                    None if ended => return Ok(Pass::Done),
                    None => me.hungry = true,
                    Some(k) => wait = buf.at(k).at + me.applied - now,
                }
            }
        }
        let Some(mut cursor) = l.cursor else { return Ok(Pass::Wait(wait)) };
        if me.target != me.applied {
            if ended {
                if me.target == 0 { return Ok(Pass::Done); }
                me.target = me.applied;
            } else {
                if me.switch.map_or(true, |k| k < buf.first) {
                    me.switch = buf.find_key(me.scan, me.requested_at - me.target);
                    if me.switch.is_none() { me.scan = buf.next(); }
                }
                match me.switch {
                    None => me.hungry = true,
                    Some(k) => {
                        // The loop below joins at the right frame. This is only for an upload too far behind to get there.
                        let due = buf.at(k).at + me.target - now;
                        if due <= -600 { join = true; } else { wait = wait.min(due + 600); }
                    }
                }
            }
        }
        // Upload too slow, or trimmed past us: skip ahead to the newest frame that is due.
        if cursor < buf.first || (cursor < buf.next() && buf.at(cursor).at + me.applied < now - 8000) {
            cursor = match buf.last_key(now - me.applied) { Some(k) if k > cursor => k, _ => cursor.max(buf.first) };
        }
        while (join || cursor < buf.next()) && o.len() < 65536 {
            let pending = me.switch.filter(|k| me.target != me.applied && *k >= buf.first);
            if join && pending.is_none() { join = false; continue; }
            let e = if join { Entry::default() } else { buf.at(cursor) };
            let due = e.at + me.applied - now;
            // While delayed, wake about 25 times a second and send what is due in one write.
            if !join && due > 0 { wait = wait.min(due.max(40)); break; }
            let plain = e.ts + me.applied - l.base;
            let mut ts = plain + ease(l.slip, plain - l.joined_at);
            if let Some(ki) = pending {
                let k = buf.at(ki);
                let step = buf.spacing(9, ki, 16.0);
                let at = k.ts + me.target - l.base;
                if join || ts as f64 >= at as f64 - step / 2.0 {
                    // Join here. If the old position already went past this moment, continue right after it.
                    let over = (l.last_video as f64 + step - at as f64).max(l.last_shown as f64 + step - at as f64 - k.cts as f64).max(0.0);
                    let mut late = if l.last_video < 0 { 0 } else { over.ceil() as i64 };
                    if (late as f64) < step / 2.0 { late = 0; }
                    l.sound_step = buf.spacing(8, ki, 21.333);
                    let step = l.sound_step;
                    for n in 0..2 { l.join_sound[n] = l.last_sound[n] >= 0; l.sound_shift[n] = 0; }
                    l.slip = late;
                    l.joined_at = at;
                    // Sound packets never line up with a frame. Fill the space with the sound from just before the new keyframe.
                    for j in buf.first.max(ki - 400)..ki {
                        let a = buf.at(j);
                        let n = a.track as usize;
                        if a.kind != 8 || n > 0 && !self.vod || l.last_sound[n] < 0 { continue; }
                        let t = a.ts + me.target - l.base + late;
                        let last = l.last_sound[n] as f64;
                        if (t as f64) < last + step / 2.0 { continue; }
                        let off = last + step - t as f64;
                        if l.join_sound[n] && off.abs() <= step * 1.5 { l.sound_shift[n] = off.round_ties_even() as i64; }
                        l.join_sound[n] = false;
                        l.last_sound[n] = l.last_sound[n].max(t + l.sound_shift[n]);
                        frame(o, 4, 8, l.last_sound[n], sid, buf.payload(&a, cache)?, OUT_CHUNK);
                    }
                    cursor = ki;
                    me.applied = me.target;
                    me.switch = None;
                    *switched = true;
                    join = false;
                    l.drop_video = false;
                    continue;
                }
                // With B-frames, a frame shown after the join may be next in line before it. Nothing sent so far needs it.
                if e.kind == 9 && (ts + e.cts as i64) as f64 >= (at + k.cts as i64) as f64 - step / 2.0 { l.drop_video = true; }
            } else if l.drop_video && e.kind == 9 && e.key {
                l.drop_video = false; // changed again halfway: resume at a keyframe
            }
            cursor += 1;
            if e.kind == 9 {
                if l.drop_video { continue; }
                ts = ts.max(l.last_video);
                l.last_video = ts;
                l.last_shown = l.last_shown.max(ts + e.cts as i64);
            } else if e.kind == 8 {
                let n = e.track as usize;
                if n > 0 && !self.vod { continue; }
                if l.join_sound[n] {
                    let off = l.last_sound[n] as f64 + l.sound_step - ts as f64;
                    if off > l.sound_step / 2.0 { continue; } // this moment was already heard
                    l.join_sound[n] = false;
                    if off.abs() <= l.sound_step * 1.5 { l.sound_shift[n] = off.round_ties_even() as i64; }
                }
                ts = l.last_sound[n].max(ts + ease(l.sound_shift[n], plain - l.joined_at));
                l.last_sound[n] = ts;
            }
            frame(o, if e.kind == 9 { 6 } else { 4 }, e.kind, ts, sid, buf.payload(&e, cache)?, OUT_CHUNK);
        }
        l.cursor = Some(cursor);
        if cursor >= buf.next() {
            if ended && o.is_empty() { return Ok(Pass::Done); }
            me.hungry = true;
        }
        Ok(if o.is_empty() { Pass::Wait(wait) } else { Pass::Send })
    }
}

/// Takes a shift back by 1 ms every 200 ms: too little to see or hear.
fn ease(ms: i64, since: i64) -> i64 {
    let back = (since / 200).max(0);
    if ms > 0 { (ms - back).max(0) } else { (ms + back).min(0) }
}

fn closed(e: &io::Error) -> bool { matches!(e.kind(), ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted | ErrorKind::BrokenPipe | ErrorKind::NotConnected) }

fn describe(e: &io::Error) -> String {
    if closed(e) { return "The server closed the connection. Check the stream key.".into(); }
    match e.kind() {
        ErrorKind::InvalidData => e.to_string(),
        ErrorKind::ConnectionRefused => "Connection refused by the server.".into(),
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "The server did not respond.".into(),
        _ => e.to_string(),
    }
}

fn next_command(c: &mut Conn) -> io::Result<Vec<Value>> {
    loop {
        let m = c.read()?;
        let d = match m.kind { 20 => m.data, 17 => m.data.get(1..).unwrap_or(&[]), _ => continue };
        let l = amf(d)?;
        if !l.is_empty() { return Ok(l); }
    }
}

fn await_result(c: &mut Conn, tx: f64, error: &str) -> io::Result<Vec<Value>> {
    loop {
        let m = next_command(c)?;
        if m.get(1) != Some(&Value::Num(tx)) { continue; }
        match name(&m) { "_result" => return Ok(m), "_error" => return Err(bad(&status(&m, error))), _ => {} }
    }
}

fn name(m: &[Value]) -> &str { match m.first() { Some(Value::Str(s)) => s, _ => "" } }
fn field<'a>(m: &'a [Value], k: &str) -> &'a str { match m.get(3) { Some(Value::Obj(o)) => Obj::str(o, k, ""), _ => "" } }

fn status(m: &[Value], def: &str) -> String {
    let s = Some(field(m, "description")).filter(|s| !s.is_empty()).unwrap_or(field(m, "code"));
    if s.is_empty() { def.into() } else { format!("{def}: {}", s.chars().take(160).collect::<String>()) }
}
