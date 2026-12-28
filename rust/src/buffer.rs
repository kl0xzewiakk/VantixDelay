//! Time-ordered queue of media messages with a hard RAM cap. Anything above it goes to a delete-on-close file.
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::OpenOptionsExt;

const SEG: usize = 1 << 20;

/// 1 MB block of packed payloads, in RAM or in a slot of the spill file.
struct Segment { data: Option<Box<[u8]>>, used: usize, refs: usize, slot: Option<u64> }

#[derive(Clone, Copy, Default)]
pub struct Entry {
    pub kind: u8,
    /// 0, or 1 for the Twitch VOD sound.
    pub track: u8,
    pub key: bool,
    pub ts: i64,
    pub at: i64,
    /// How much later than `ts` a video frame is shown (B-frames).
    pub cts: i32,
    seg: u64,
    off: u32,
    len: u32,
}

/// Holds the one spilled segment a reader is currently in.
#[derive(Default)]
pub struct Cache { seg: Option<u64>, data: Vec<u8> }

pub struct MediaBuffer {
    max_ram: usize,
    entries: VecDeque<Entry>,
    /// Index of the oldest entry. Indexes keep counting up for the whole stream.
    pub first: i64,
    segs: VecDeque<Segment>,
    seg0: u64,
    pool: Vec<Box<[u8]>>,
    free: Vec<u64>,
    slots: u64,
    spill: Option<File>,
    broken: bool,
    ram: usize,
}

impl MediaBuffer {
    pub fn new(ram_mb: usize) -> Self {
        MediaBuffer { max_ram: ram_mb.max(4), entries: VecDeque::new(), first: 0, segs: VecDeque::new(), seg0: 0, pool: Vec::new(), free: Vec::new(), slots: 0, spill: None, broken: false, ram: 0 }
    }

    pub fn next(&self) -> i64 { self.first + self.entries.len() as i64 }
    pub fn at(&self, i: i64) -> Entry { self.entries[(i - self.first) as usize] }

    #[allow(clippy::too_many_arguments)]
    pub fn append(&mut self, kind: u8, key: bool, ts: i64, at: i64, src: &[u8], cts: i32, track: u8) {
        if self.segs.back().map_or(true, |h| h.data.as_ref().map_or(true, |d| h.used + src.len() > d.len())) {
            self.seal();
            let data = if src.len() <= SEG { self.pool.pop() } else { None }.unwrap_or_else(|| vec![0u8; SEG.max(src.len())].into_boxed_slice());
            self.segs.push_back(Segment { data: Some(data), used: 0, refs: 0, slot: None });
            self.ram += 1;
        }
        let seg = self.seg0 + self.segs.len() as u64 - 1;
        let h = self.segs.back_mut().unwrap();
        h.data.as_mut().unwrap()[h.used..h.used + src.len()].copy_from_slice(src);
        self.entries.push_back(Entry { kind, track, key, ts, at, cts, seg, off: h.used as u32, len: src.len() as u32 });
        h.used += src.len();
        h.refs += 1;
    }

    /// Finishes the newest segment. Over the cap it moves to the file.
    fn seal(&mut self) {
        match self.segs.back() {
            None => return,
            Some(h) if h.refs == 0 => { let h = self.segs.pop_back().unwrap(); self.release(h); return; }
            Some(h) if self.ram < self.max_ram || self.broken || h.data.as_ref().unwrap().len() != SEG => return,
            _ => {}
        }
        match self.write_out() {
            Ok(slot) => {
                let h = self.segs.back_mut().unwrap();
                h.slot = Some(slot);
                let d = h.data.take().unwrap();
                self.recycle(d);
            }
            Err(_) => self.broken = true, // disk full: keep going from RAM
        }
    }

    fn write_out(&mut self) -> io::Result<u64> {
        if self.spill.is_none() {
            // Next to the config, not in %TEMP%, so cleanup tools leave a running stream alone.
            let dir = crate::paths::home().join("buffer");
            std::fs::create_dir_all(&dir)?;
            let name = format!("vantixdelay-{}-{:x}.buf", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
            use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_RANDOM_ACCESS};
            self.spill = Some(OpenOptions::new().read(true).write(true).create_new(true).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_RANDOM_ACCESS).open(dir.join(name))?);
        }
        let slot = self.free.pop().unwrap_or_else(|| { self.slots += 1; self.slots - 1 });
        let h = self.segs.back().unwrap();
        let f = self.spill.as_mut().unwrap();
        f.seek(SeekFrom::Start(slot * SEG as u64))?;
        f.write_all(&h.data.as_ref().unwrap()[..h.used])?;
        Ok(slot)
    }

    fn recycle(&mut self, d: Box<[u8]>) {
        if d.len() == SEG && self.pool.len() < 2 { self.pool.push(d); }
        self.ram -= 1;
    }

    fn release(&mut self, s: Segment) {
        if let Some(d) = s.data { self.recycle(d); }
        if let Some(n) = s.slot { self.free.push(n); }
    }

    /// The bytes of one entry, read back from the file when needed.
    pub fn payload<'a>(&'a mut self, e: &Entry, cache: &'a mut Cache) -> io::Result<&'a [u8]> {
        let (a, b) = (e.off as usize, (e.off + e.len) as usize);
        let s = &self.segs[(e.seg - self.seg0) as usize];
        if let Some(d) = &s.data { return Ok(&d[a..b]); }
        if cache.seg != Some(e.seg) {
            cache.seg = None;
            cache.data.resize(SEG, 0);
            let f = self.spill.as_mut().ok_or(io::ErrorKind::NotFound)?;
            f.seek(SeekFrom::Start(s.slot.unwrap_or(0) * SEG as u64))?;
            f.read_exact(&mut cache.data[..s.used])?;
            cache.seg = Some(e.seg);
        }
        Ok(&cache.data[a..b])
    }

    /// Average time between messages of one type shortly before index `i`, in milliseconds.
    pub fn spacing(&self, kind: u8, i: i64, normal: f64) -> f64 {
        let (mut newest, mut oldest, mut n) = (0, 0, 0);
        let mut k = i.min(self.next() - 1);
        let end = self.first.max(i - 200);
        while k >= end && n < 31 {
            let e = self.at(k);
            k -= 1;
            if e.kind != kind || e.track != 0 { continue; }
            if n == 0 { newest = e.ts; }
            n += 1;
            oldest = e.ts;
        }
        let d = if n > 1 { (newest - oldest) as f64 / (n - 1) as f64 } else { 0.0 };
        if (2.0..=200.0).contains(&d) { d } else { normal }
    }

    /// First keyframe at or after index `from` that arrived no earlier than `min_at`.
    pub fn find_key(&self, from: i64, min_at: i64) -> Option<i64> {
        (from.max(self.first)..self.next()).find(|&i| { let e = self.at(i); e.key && e.at >= min_at })
    }

    /// Newest keyframe that arrived at or before `max_at`.
    pub fn last_key(&self, max_at: i64) -> Option<i64> {
        (self.first..self.next()).rev().find(|&i| { let e = self.at(i); e.key && e.at <= max_at })
    }

    /// Drops everything older than `floor`, but keeps the keyframe needed to decode from there onwards.
    pub fn trim(&mut self, floor: i64) {
        let mut keep = self.last_key(floor).unwrap_or(self.first);
        // Streams with no usable keyframes must still not grow forever.
        while keep < self.next() && self.at(keep).at < floor - 60000 { keep += 1; }
        while self.first < keep {
            let e = self.entries.pop_front().unwrap();
            self.first += 1;
            self.segs[(e.seg - self.seg0) as usize].refs -= 1;
            while self.segs.len() > 1 && self.segs[0].refs == 0 {
                let s = self.segs.pop_front().unwrap();
                self.seg0 += 1;
                self.release(s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_every_byte_through_the_file() {
        let home = std::env::current_dir().unwrap().join("target").join("buffer-test");
        std::env::set_var("VANTIXDELAY_HOME", &home);
        let mut b = MediaBuffer::new(4);
        let (mut c1, mut c2) = (Cache::default(), Cache::default());
        let body = |n: i64| vec![(n * 7 % 251) as u8; if n % 97 == 0 { SEG + 5000 } else { 9000 + (n % 13) as usize }];
        for n in 0..6000 {
            b.append(9, n % 60 == 0, n * 16, n * 16, &body(n), 0, 0);
            if n % 64 == 0 { b.trim(n * 16 - 20000); }
            for (back, c) in [(3, &mut c1), (1000, &mut c2)] {
                let i = n - back;
                if i >= b.first { let e = b.at(i); assert_eq!(b.payload(&e, c).unwrap(), &body(i)[..], "{i}"); }
            }
        }
        assert!(b.spill.is_some() && !b.broken);
        assert!(b.first > 4000 && b.at(b.first).key);
        assert!(b.slots < 25, "slots are reused: {}", b.slots);
        assert_eq!(b.find_key(b.first + 1, 0), Some(b.first + 60));
        drop(b);
        assert_eq!(std::fs::read_dir(home.join("buffer")).unwrap().count(), 0, "the file is gone");
    }
}
