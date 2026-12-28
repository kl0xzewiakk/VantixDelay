//! Just enough ZIP and PNG for the update packages and the Stream Deck plugin.
use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};
use miniz_oxide::inflate::decompress_to_vec_with_limit;

fn crc(parts: &[&[u8]]) -> u32 {
    const T: [u32; 256] = {
        let (mut t, mut i) = ([0u32; 256], 0);
        while i < 256 {
            let (mut c, mut k) = (i as u32, 0);
            while k < 8 { c = if c & 1 != 0 { 0xEDB8_8320 ^ c >> 1 } else { c >> 1 }; k += 1; }
            t[i] = c;
            i += 1;
        }
        t
    };
    !parts.iter().flat_map(|p| p.iter()).fold(!0u32, |c, b| T[(c as u8 ^ b) as usize] ^ c >> 8)
}

#[derive(Default)]
pub struct Writer { out: Vec<u8>, dir: Vec<u8>, n: u16 }

impl Writer {
    pub fn add(&mut self, name: &str, data: &[u8]) {
        let (z, at) = (compress_to_vec(data, 7), self.out.len() as u32);
        let mut h = Vec::new();
        for v in [20u16, 0x800, 8, 0, 0x5C21] { h.extend(v.to_le_bytes()); } // version, UTF-8 names, deflate, time, date (2026-01-01)
        for v in [crc(&[data]), z.len() as u32, data.len() as u32] { h.extend(v.to_le_bytes()); }
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        self.out.extend(b"PK\x03\x04");
        self.out.extend(&h);
        self.out.extend(name.as_bytes());
        self.out.extend(z);
        self.dir.extend(b"PK\x01\x02\x14\x00");
        self.dir.extend(&h);
        self.dir.extend([0; 10]); // comment, disk, attributes
        self.dir.extend(at.to_le_bytes());
        self.dir.extend(name.as_bytes());
        self.n += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let at = self.out.len() as u32;
        self.out.extend(&self.dir);
        self.out.extend(b"PK\x05\x06\0\0\0\0");
        for _ in 0..2 { self.out.extend(self.n.to_le_bytes()); }
        self.out.extend((self.dir.len() as u32).to_le_bytes());
        self.out.extend(at.to_le_bytes());
        self.out.extend([0, 0]);
        self.out
    }
}

/// One file out of an archive. None when it is missing, damaged or larger than `max`.
pub fn read(z: &[u8], name: &str, max: usize) -> Option<Vec<u8>> {
    let u16_at = |p: usize| Some(u16::from_le_bytes(z.get(p..p + 2)?.try_into().ok()?) as usize);
    let u32_at = |p: usize| Some(u32::from_le_bytes(z.get(p..p + 4)?.try_into().ok()?) as usize);
    let end = (0..=z.len().checked_sub(22)?).rev().take(65536).find(|&p| &z[p..p + 4] == b"PK\x05\x06")?;
    let (n, mut p) = (u16_at(end + 10)?, u32_at(end + 16)?);
    for _ in 0..n {
        if z.get(p..p + 4)? != b"PK\x01\x02" { return None; }
        let (method, sum, packed, size) = (u16_at(p + 10)?, u32_at(p + 16)?, u32_at(p + 20)?, u32_at(p + 24)?);
        let (len, skip, at) = (u16_at(p + 28)?, u16_at(p + 30)? + u16_at(p + 32)?, u32_at(p + 42)?);
        if z.get(p + 46..p + 46 + len)? == name.as_bytes() {
            if size > max { return None; }
            let from = at + 30 + u16_at(at + 26)? + u16_at(at + 28)?;
            let d = z.get(from..from.checked_add(packed)?)?;
            let d = match method { 0 => d.to_vec(), 8 => decompress_to_vec_with_limit(d, size).ok()?, _ => return None };
            return (d.len() == size && crc(&[&d]) as usize == sum).then_some(d);
        }
        p += 46 + len + skip;
    }
    None
}

/// `px` is 0xAARRGGBB, row by row.
pub fn png(w: usize, px: &[u32]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in px.chunks(w) {
        raw.push(0);
        for c in row { let [a, r, g, b] = c.to_be_bytes(); raw.extend([r, g, b, a]); }
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut head = Vec::new();
    head.extend((w as u32).to_be_bytes());
    head.extend(((px.len() / w) as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    for (kind, d) in [(b"IHDR", head), (b"IDAT", compress_to_vec_zlib(&raw, 9)), (b"IEND", Vec::new())] {
        out.extend((d.len() as u32).to_be_bytes());
        out.extend(kind);
        out.extend(&d);
        out.extend(crc(&[kind, &d]).to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_packed_comes_back() {
        let big: Vec<u8> = (0..300_000u32).map(|i| (i * i >> 7) as u8).collect();
        let mut w = Writer::default();
        w.add("a/ż.txt", b"hello");
        w.add("big", &big);
        let mut z = w.finish();
        assert_eq!(read(&z, "a/ż.txt", 99).unwrap(), b"hello");
        assert_eq!(read(&z, "big", 1 << 20).unwrap(), big);
        assert!(read(&z, "big", 1000).is_none() && read(&z, "none", 99).is_none());
        for i in [40, 100, 5000] { z[i] ^= 0x55; }
        assert!(read(&z, "big", 1 << 20).is_none());
        for n in 0..z.len().min(400) { read(&z[..n], "big", 1 << 20); } // cut files must not crash
        assert_eq!(crc(&[b"123456789"]), 0xCBF4_3926);
    }
}
