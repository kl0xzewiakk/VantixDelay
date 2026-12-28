//! Reads the version, and gives both programs their icon, version details and manifest. Windows' own resource compiler is
//! not needed: the resources are written straight into an object file for the linker.
use std::{env, fs, path::PathBuf};

fn le16(o: &mut Vec<u8>, v: usize) { o.extend((v as u16).to_le_bytes()); }
fn le32(o: &mut Vec<u8>, v: usize) { o.extend((v as u32).to_le_bytes()); }
fn pad(o: &mut Vec<u8>) { while o.len() % 4 != 0 { o.push(0); } }

/// One block of a version resource: length, value length, type, name, value, then the blocks inside it.
fn block(key: &str, text: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut o = vec![0, 0];
    le16(&mut o, if text { value.len() / 2 } else { value.len() });
    le16(&mut o, text as usize);
    for c in key.encode_utf16().chain(Some(0)) { le16(&mut o, c as usize); }
    pad(&mut o);
    o.extend(value);
    for b in inside { pad(&mut o); o.extend(b); }
    let n = (o.len() as u16).to_le_bytes();
    o[..2].copy_from_slice(&n);
    o
}

fn version_info(v: &str, file: &str, about: &str) -> Vec<u8> {
    let n: Vec<usize> = v.split('.').map(|p| p.parse().expect("version")).collect();
    let mut f = Vec::new();
    for x in [0xFEEF04BD, 0x10000, n[0] << 16 | n[1], n[2] << 16, n[0] << 16 | n[1], n[2] << 16, 0x3F, 0, 0x40004, 1, 0, 0, 0] { le32(&mut f, x); }
    let text = |k: &str, s: &str| block(k, true, &s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect::<Vec<_>>(), &[]);
    let full = format!("{v}.0");
    let l = [("CompanyName", "VANTIX"), ("FileDescription", about), ("FileVersion", &full[..]), ("OriginalFilename", file), ("ProductName", "VantixDelay"), ("ProductVersion", &full[..])];
    let strings = block("StringFileInfo", true, &[], &[block("000004b0", true, &[], &l.map(|(k, s)| text(k, s)))]);
    let lang = block("VarFileInfo", true, &[], &[block("Translation", false, &[0, 0, 0xB0, 4], &[])]);
    block("VS_VERSION_INFO", false, &f, &[strings, lang])
}

/// `res` is (type, id, data), sorted.
fn object(res: &[(usize, usize, Vec<u8>)]) -> Vec<u8> {
    let mut kinds: Vec<usize> = res.iter().map(|r| r.0).collect();
    kinds.dedup();
    let dir = |o: &mut Vec<u8>, n: usize| { o.extend([0; 14]); le16(o, n); };
    // Three levels of directories, then one description per item, then the data.
    let (names, langs) = (16 + 8 * kinds.len(), 16 + 8 * kinds.len() + 16 * kinds.len() + 8 * res.len());
    let (items, data) = (langs + 24 * res.len(), langs + 40 * res.len());
    let mut s = Vec::new();
    dir(&mut s, kinds.len());
    let mut at = names;
    for k in &kinds { le32(&mut s, *k); le32(&mut s, at | 1 << 31); at += 16 + 8 * res.iter().filter(|r| r.0 == *k).count(); }
    for k in &kinds {
        dir(&mut s, res.iter().filter(|r| r.0 == *k).count());
        for (i, r) in res.iter().enumerate().filter(|(_, r)| r.0 == *k) { le32(&mut s, r.1); le32(&mut s, (langs + 24 * i) | 1 << 31); }
    }
    for i in 0..res.len() { dir(&mut s, 1); le32(&mut s, 0); le32(&mut s, items + 16 * i); }
    let mut at = data;
    for r in res { le32(&mut s, at); le32(&mut s, r.2.len()); le32(&mut s, 0); le32(&mut s, 0); at += (r.2.len() + 3) / 4 * 4; }
    for r in res { s.extend(&r.2); pad(&mut s); }

    let mut o = Vec::new();
    le16(&mut o, 0x8664); le16(&mut o, 1); le32(&mut o, 0); le32(&mut o, 60 + s.len() + 10 * res.len()); le32(&mut o, 1); le32(&mut o, 0);
    o.extend(b".rsrc\0\0\0");
    for v in [0, 0, s.len(), 60, 60 + s.len(), 0, res.len(), 0x40300040] { le32(&mut o, v); }
    o.extend(s);
    for i in 0..res.len() { le32(&mut o, items + 16 * i); le32(&mut o, 0); le16(&mut o, 3); } // addresses the linker fills in
    o.extend(b".rsrc\0\0\0"); le32(&mut o, 0); le16(&mut o, 1); le16(&mut o, 0); o.extend([3, 0]); le32(&mut o, 4);
    o
}

fn main() {
    for f in ["build.rs", "../src/Version.cs", "../src/app.manifest", "../assets/vantixdelay.ico"] { println!("cargo:rerun-if-changed={f}"); }
    let s = fs::read_to_string("../src/Version.cs").expect("src/Version.cs");
    let v = s.split("Version = \"").nth(1).and_then(|r| r.split('"').next()).expect("no version in src/Version.cs");
    println!("cargo:rustc-env=VANTIX_VERSION={v}");

    let ico = fs::read("../assets/vantixdelay.ico").expect("icon");
    let u16_at = |p: usize| u16::from_le_bytes([ico[p], ico[p + 1]]) as usize;
    let u32_at = |p: usize| u16_at(p) | u16_at(p + 2) << 16;
    let (mut res, mut group) = (Vec::new(), ico[..6].to_vec());
    for i in 0..u16_at(4) {
        let e = 6 + 16 * i;
        group.extend(&ico[e..e + 12]);
        le16(&mut group, i + 1);
        res.push((3, i + 1, ico[u32_at(e + 12)..u32_at(e + 12) + u32_at(e + 8)].to_vec()));
    }
    res.push((14, 1, group));
    let manifest = fs::read("../src/app.manifest").expect("manifest");
    for (bin, about) in [("VantixDelay", "VantixDelay"), ("vdelay", "VantixDelay command line")] {
        let mut r = res.clone();
        r.push((16, 1, version_info(v, &format!("{bin}.exe"), about)));
        r.push((24, 1, manifest.clone()));
        let f = PathBuf::from(env::var("OUT_DIR").unwrap()).join(format!("{bin}.o"));
        fs::write(&f, object(&r)).unwrap();
        println!("cargo:rustc-link-arg-bin={bin}={}", f.display());
    }
}
