//! RTMP framing shared by the server OBS connects to and the outgoing connections.
use crate::json::{Obj, Value};
use crate::{lock, win};
use schannel::tls_stream::TlsStream;
use std::collections::HashMap;
use std::io::{self, Error, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

pub const OUT_CHUNK: usize = 4096;

pub fn bad(m: &str) -> Error { Error::new(ErrorKind::InvalidData, m) }

/// Bytes being put together, with AMF0 helpers.
#[derive(Default)]
pub struct Buf(pub Vec<u8>);

impl Buf {
    pub fn new() -> Self { Buf::default() }
    pub fn u8(mut self, v: u8) -> Self { self.0.push(v); self }
    pub fn u16(mut self, v: u16) -> Self { self.0.extend(v.to_be_bytes()); self }
    pub fn u32(mut self, v: u32) -> Self { self.0.extend(v.to_be_bytes()); self }
    pub fn raw(mut self, b: &[u8]) -> Self { self.0.extend(b); self }
    pub fn num(self, v: f64) -> Self { self.u8(0).raw(&v.to_be_bytes()) }
    pub fn str(self, s: &str) -> Self { self.u8(2).prop(s) }
    pub fn null(self) -> Self { self.u8(5) }
    pub fn obj(self) -> Self { self.u8(3) }
    pub fn prop(self, k: &str) -> Self { let n = k.len().min(65535); self.u16(n as u16).raw(&k.as_bytes()[..n]) }
    pub fn end(self) -> Self { self.raw(&[0, 0, 9]) }
}

struct Amf<'a>(&'a [u8]);

impl<'a> Amf<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if n > self.0.len() { return None; }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn uint(&mut self, n: usize) -> Option<usize> { Some(self.take(n)?.iter().fold(0, |v, b| v << 8 | *b as usize)) }
    fn utf(&mut self, n: usize) -> io::Result<String> {
        let s = self.uint(n).and_then(|n| self.take(n)).ok_or_else(|| bad("Bad AMF string"))?;
        Ok(String::from_utf8_lossy(s).into_owned())
    }

    /// None for a type or an end that a command does not need.
    fn value(&mut self, depth: i32) -> io::Result<Option<Value>> {
        if depth > 16 { return Ok(None); }
        let Some(t) = self.uint(1) else { return Ok(None) };
        Ok(Some(match t {
            0 => match self.take(8) { Some(b) => Value::Num(f64::from_be_bytes(b.try_into().unwrap())), None => return Ok(None) },
            1 => match self.uint(1) { Some(b) => Value::Bool(b != 0), None => return Ok(None) },
            2 => Value::Str(self.utf(2)?),
            12 => Value::Str(self.utf(4)?),
            5 | 6 => Value::Null,
            3 | 8 => {
                if t == 8 && self.take(4).is_none() { return Ok(None); }
                let mut o = Obj::new();
                while self.0.len() >= 3 {
                    if self.0.starts_with(&[0, 0, 9]) { self.take(3); break; }
                    let k = self.utf(2)?;
                    match self.value(depth + 1)? { Some(v) => o.set(&k, v), None => return Ok(None) }
                }
                Value::Obj(o)
            }
            10 => {
                let Some(n) = self.uint(4) else { return Ok(None) };
                let mut l = Vec::new();
                for _ in 0..n { match self.value(depth + 1)? { Some(v) => l.push(v), None => return Ok(None) } }
                Value::List(l)
            }
            11 => match self.take(10) { Some(_) => Value::Null, None => return Ok(None) },
            _ => return Ok(None),
        }))
    }
}

/// An unknown trailing type ends the list; commands only need their leading values.
pub fn amf(d: &[u8]) -> io::Result<Vec<Value>> {
    let (mut a, mut r) = (Amf(d), Vec::new());
    while !a.0.is_empty() { match a.value(0)? { Some(v) => r.push(v), None => break } }
    Ok(r)
}

/// A socket for TLS. After the handshake, reads give up instead of blocking, so sending is never locked out.
pub struct Sock { tcp: Arc<TcpStream>, polite: Arc<AtomicBool> }

impl Read for Sock {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.polite.load(SeqCst) && win::available(&self.tcp) == 0 { return Err(ErrorKind::WouldBlock.into()); }
        (&*self.tcp).read(b)
    }
}
impl Write for Sock {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> { (&*self.tcp).write(b) }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}

#[derive(Clone)]
pub struct Link { tcp: Arc<TcpStream>, tls: Option<Arc<Mutex<TlsStream<Sock>>>> }

impl Link {
    pub fn plain(tcp: Arc<TcpStream>) -> Self { Link { tcp, tls: None } }

    pub fn tls(tcp: Arc<TcpStream>, host: &str) -> io::Result<Self> { Link::secure(tcp, host, schannel::tls_stream::Builder::new()) }

    fn secure(tcp: Arc<TcpStream>, host: &str, mut b: schannel::tls_stream::Builder) -> io::Result<Self> {
        use schannel::schannel_cred::{Direction, Protocol, SchannelCred};
        use schannel::tls_stream::HandshakeError;
        let cred = SchannelCred::builder().enabled_protocols(&[Protocol::Tls12]).acquire(Direction::Outbound)?;
        let polite = Arc::new(AtomicBool::new(false));
        let s = b.domain(host).connect(cred, Sock { tcp: tcp.clone(), polite: polite.clone() }).map_err(|e| match e {
            HandshakeError::Failure(e) => e,
            HandshakeError::Interrupted(_) => ErrorKind::TimedOut.into(),
        })?;
        polite.store(true, SeqCst);
        Ok(Link { tcp, tls: Some(Arc::new(Mutex::new(s))) })
    }

    fn read(&self, b: &mut [u8]) -> io::Result<usize> {
        let Some(tls) = &self.tls else { return (&*self.tcp).read(b) };
        loop {
            match lock(tls).read(b) { Err(e) if e.kind() == ErrorKind::WouldBlock => {} r => return r }
            if self.tcp.peek(&mut [0])? == 0 { return Ok(0); } // waits here, without the lock
        }
    }

    fn write(&self, b: &[u8]) -> io::Result<()> {
        match &self.tls {
            None => (&*self.tcp).write_all(b),
            Some(t) => { let mut t = lock(t); t.write_all(b)?; t.flush() }
        }
    }
}

/// The sending half. Replies to pings and the video come from different threads, one whole write at a time.
pub struct Writer { link: Link, turn: Mutex<()>, chunk: AtomicUsize }

impl Writer {
    pub fn write(&self, b: &[u8]) -> io::Result<()> { let _t = lock(&self.turn); self.link.write(b) }
    fn send(&self, csid: u8, kind: u8, sid: u32, body: Buf) -> io::Result<()> {
        let mut o = Vec::with_capacity(body.0.len() + 64);
        frame(&mut o, csid, kind, 0, sid, &body.0, self.chunk.load(SeqCst));
        self.write(&o)
    }
    pub fn command(&self, sid: u32, body: Buf) -> io::Result<()> { self.send(if sid == 0 { 3 } else { 5 }, 20, sid, body) }
    pub fn control(&self, kind: u8, body: Buf) -> io::Result<()> { self.send(2, kind, 0, body) }
    pub fn large_chunks(&self) -> io::Result<()> {
        self.control(1, Buf::new().u32(OUT_CHUNK as u32))?;
        self.chunk.store(OUT_CHUNK, SeqCst);
        Ok(())
    }
}

/// Appends one complete message, split into chunks.
pub fn frame(o: &mut Vec<u8>, csid: u8, kind: u8, ts: i64, sid: u32, d: &[u8], chunk: usize) {
    let ts = ts as u32; // wraps after 49 days, as the protocol says
    let ext = ts >= 0xFFFFFF;
    o.push(csid);
    o.extend(&ts.min(0xFFFFFF).to_be_bytes()[1..]);
    o.extend(&(d.len() as u32).to_be_bytes()[1..]);
    o.push(kind);
    o.extend(sid.to_le_bytes());
    if ext { o.extend(ts.to_be_bytes()); }
    for (i, part) in d.chunks(chunk).enumerate() {
        if i > 0 {
            o.push(0xC0 | csid);
            if ext { o.extend(ts.to_be_bytes()); }
        }
        o.extend(part);
    }
}

#[derive(Default)]
struct Chunk { ts: i64, delta: i64, len: usize, got: usize, kind: u8, ext: bool, buf: Vec<u8> }

pub struct Msg<'a> { pub kind: u8, pub ts: i64, pub data: &'a [u8] }

pub struct Conn {
    pub out: Arc<Writer>,
    rb: Box<[u8]>,
    rp: usize,
    rn: usize,
    in_chunk: usize,
    total: u64,
    acked: u64,
    window: u64,
    chunks: HashMap<u32, Chunk>,
}

fn noise(b: &mut [u8]) {
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
    for v in b { x ^= x << 13; x ^= x >> 7; x ^= x << 17; *v = x as u8; }
}

impl Conn {
    pub fn new(link: Link) -> Self {
        Conn {
            out: Arc::new(Writer { link, turn: Mutex::new(()), chunk: AtomicUsize::new(128) }),
            rb: vec![0; 32768].into_boxed_slice(), rp: 0, rn: 0, in_chunk: 128, total: 0, acked: 0, window: 2500000, chunks: HashMap::new(),
        }
    }

    fn fill(&mut self) -> io::Result<()> {
        self.rp = 0;
        self.rn = 0;
        self.rn = self.out.link.read(&mut self.rb)?;
        if self.rn == 0 { return Err(ErrorKind::UnexpectedEof.into()); }
        self.total += self.rn as u64;
        if self.total - self.acked >= self.window / 2 {
            self.acked = self.total;
            self.out.control(3, Buf::new().u32(self.total as u32))?;
        }
        Ok(())
    }

    fn byte(&mut self) -> io::Result<u8> {
        if self.rp == self.rn { self.fill()?; }
        self.rp += 1;
        Ok(self.rb[self.rp - 1])
    }

    fn uint(&mut self, n: usize) -> io::Result<u32> { let mut v = 0; for _ in 0..n { v = v << 8 | self.byte()? as u32; } Ok(v) }

    /// Appends the next `n` bytes to `d`.
    fn bytes(&mut self, d: &mut Vec<u8>, mut n: usize) -> io::Result<()> {
        while n > 0 {
            if self.rp == self.rn { self.fill()?; }
            let c = n.min(self.rn - self.rp);
            d.extend_from_slice(&self.rb[self.rp..self.rp + c]);
            self.rp += c;
            n -= c;
        }
        Ok(())
    }

    pub fn server_handshake(&mut self) -> io::Result<()> {
        if self.byte()? != 3 { return Err(bad("Not an RTMP client")); }
        let mut c1 = Vec::new();
        self.bytes(&mut c1, 1536)?;
        let mut o = vec![0; 1537];
        noise(&mut o[9..]);
        o[0] = 3;
        o.extend(&c1);
        self.out.write(&o)?;
        c1.clear();
        self.bytes(&mut c1, 1536)
    }

    pub fn client_handshake(&mut self) -> io::Result<()> {
        let mut c = vec![0; 1537];
        noise(&mut c[9..]);
        c[0] = 3;
        self.out.write(&c)?;
        if self.byte()? != 3 { return Err(bad("The server does not speak RTMP")); }
        let mut s1 = Vec::new();
        self.bytes(&mut s1, 1536)?;
        self.out.write(&s1)?;
        s1.clear();
        self.bytes(&mut s1, 1536)
    }

    /// The next message that is not about the connection itself.
    pub fn read(&mut self) -> io::Result<Msg<'_>> {
        loop {
            let b = self.byte()?;
            let fmt = b >> 6;
            let id = match b & 63 { 0 => self.byte()? as u32 + 64, 1 => { let a = self.byte()? as u32; a + 64 + self.byte()? as u32 * 256 } n => n as u32 };
            let mut c = match self.chunks.remove(&id) {
                Some(c) => c,
                None if fmt > 1 => return Err(bad("RTMP stream is out of sync")),
                None if self.chunks.len() >= 64 => return Err(bad("Too many RTMP chunk streams")),
                None => Chunk::default(),
            };
            if fmt < 3 {
                let mut t = self.uint(3)? as i64;
                if fmt < 2 { c.len = self.uint(3)? as usize; c.kind = self.byte()?; c.got = 0; }
                if fmt == 0 { self.uint(4)?; }
                c.ext = t == 0xFFFFFF;
                if c.ext { t = self.uint(4)? as i64; }
                c.delta = t;
                c.ts = if fmt == 0 { t } else { c.ts + t };
            } else {
                if c.ext { self.uint(4)?; }
                if c.got == 0 { c.ts += c.delta; }
            }
            // The buffer grows with received data, so a bogus length cannot reserve memory by itself.
            if c.got == 0 { c.buf.clear(); }
            let n = self.in_chunk.min(c.len - c.got);
            self.bytes(&mut c.buf, n)?;
            c.got += n;
            let whole = c.got >= c.len;
            if whole { c.got = 0; }
            let kind = c.kind;
            if whole && (1..=6).contains(&kind) { self.control(&c)?; }
            self.chunks.insert(id, c);
            if whole && !(1..=6).contains(&kind) {
                let c = &self.chunks[&id];
                return Ok(Msg { kind, ts: c.ts, data: &c.buf });
            }
        }
    }

    fn control(&mut self, c: &Chunk) -> io::Result<()> {
        let a = &c.buf;
        let v = if a.len() >= 4 { u32::from_be_bytes([a[0], a[1], a[2], a[3]]) } else { 0 };
        match c.kind {
            1 if a.len() >= 4 => {
                if !(1..=0xFFFFFF).contains(&v) { return Err(bad("Bad RTMP chunk size")); }
                self.in_chunk = v as usize;
            }
            2 if a.len() >= 4 => if let Some(x) = self.chunks.get_mut(&v) { x.got = 0; },
            5 if v > 0 => self.window = v as u64,
            4 if a.len() >= 6 && a[..2] == [0, 6] => self.out.control(4, Buf::new().u16(7).raw(&a[2..6]))?, // ping
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dial(a: &str) -> Arc<TcpStream> { Arc::new(TcpStream::connect(a).unwrap()) }

    /// Needs tls-echo.js: cargo test -- --ignored
    #[test]
    #[ignore]
    fn tls_reads_and_writes_at_once() {
        let a = format!("127.0.0.1:{}", std::env::var("TLS_ECHO").unwrap());
        let e = Link::tls(dial(&a), "localhost").err().expect("a certificate nobody trusts is refused");
        println!("untrusted: {e}");
        let mut b = schannel::tls_stream::Builder::new();
        b.verify_callback(|_| Ok(())); // only here: the test server signed its own certificate
        let l = Link::secure(dial(&a), "localhost", b).unwrap();
        let (r, total) = (l.clone(), 24 << 20);
        let got = Arc::new(AtomicUsize::new(0));
        let seen = got.clone();
        let t = std::thread::spawn(move || {
            let (mut n, mut b) = (0usize, vec![0; 50000]);
            while n < total { let c = r.read(&mut b).unwrap(); assert!(c > 0); for (i, x) in b[..c].iter().enumerate() { assert_eq!(*x, ((n + i) % 251) as u8); } n += c; seen.store(n, SeqCst); }
            r.read(&mut b).unwrap_or(0)
        });
        let all: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        // A platform sends back a few bytes at most. More than the sockets can hold would block both sides.
        for (i, c) in all.chunks(16384).enumerate() {
            while i * 16384 - got.load(SeqCst) > 100_000 { std::thread::yield_now(); }
            l.write(c).unwrap();
        }
        while got.load(SeqCst) < total { std::thread::yield_now(); }
        std::thread::sleep(std::time::Duration::from_millis(300));
        l.tcp.shutdown(std::net::Shutdown::Both).unwrap();
        assert_eq!(t.join().unwrap(), 0, "a waiting read ends with the connection");
    }

    #[test]
    #[ignore]
    fn tls_trusts_a_real_certificate() {
        let l = Link::tls(dial("github.com:443"), "github.com").unwrap();
        l.write(b"HEAD / HTTP/1.1\r\nHost: github.com\r\nConnection: close\r\n\r\n").unwrap();
        let mut b = [0; 12];
        assert!(l.read(&mut b).unwrap() > 0 && b.starts_with(b"HTTP/1.1"));
        assert!(Link::tls(dial("github.com:443"), "example.com").is_err(), "a certificate for another name is refused");
    }
}
