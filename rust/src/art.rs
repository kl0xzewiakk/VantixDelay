//! Draws the overlay's pill inside the app. Keep the look in step with web/overlay.html.
use crate::config::{Config, ACCENTS};
use crate::gdi::*;

const RADIO: &str = "M8.5 3C3 13 3 25 8.5 35M19 9C15 15 15 23 19 29M48 9C52 15 52 23 48 29M58.5 3C64 13 64 25 58.5 35";
const RGB: [u32; 12] = [0xDC524E, 0xE97B34, 0xE2B541, 0x93C941, 0x5DC269, 0x57B5A7, 0x51B3CD, 0x4F81EF, 0x6466E8, 0x8A5CF6, 0xDB5597, 0xF4F4F6];
const fn hex(v: u32) -> Color { 0xFF00_0000 | v }

pub fn accent(name: &str) -> Color { hex(RGB[ACCENTS.iter().position(|a| *a == name).unwrap_or(0)]) }

fn tint(c: &Config, live: bool) -> Color {
    if live && c.live_green { return hex(0x22B573); }
    if c.theme.starts_with("light") && c.accent == "white" { hex(0x1A1A1E) } else { accent(&c.accent) }
}

fn rounded(r: Rect, rad: f32) -> Path { if rad >= 0.5 { Path::round(r, rad) } else { Path::new().rect(r) } }

fn face(p: &Painter, theme: &str, acc: Color, a: Rect, rad: f32, k: f32, solid: f32) -> Color {
    let (mut bg, mut line, mut edge, mut fg, mut b, mut l, mut u) = (rgb(10, 10, 14), NONE, acc, WHITE, 0.0, 0.0, 0.0);
    match theme {
        "light" => { bg = hex(0xF6F6F8); fg = hex(0x18181B); }
        "dark" => { bg = hex(0x101216); l = 8.0; }
        "outline" => { line = acc; b = 4.0; l = 4.0; u = 4.0; }
        "dark-glass" => { bg = rgb(52, 52, 57); line = argb(46, 255, 255, 255); edge = line; b = 3.0; l = 3.0; u = 3.0; }
        "light-glass" => { bg = rgb(225, 225, 230); fg = hex(0x09090B); line = argb(178, 255, 255, 255); edge = line; b = 3.0; l = 3.0; u = 3.0; }
        _ => {}
    }
    let (b, l, u, rad) = (b * k, l * k, u * k, rad * k);
    let st = p.save();
    p.clip_path(&rounded(a, rad));
    p.fill(a, fade(bg, solid));
    if l > 0.0 {
        let ring = Path::new().rect(a);
        ring.add(&rounded(r(a.x + l, a.y + b, a.w - l - b, a.h - b - u), (rad - b).max(0.0)));
        p.fill_path(&ring, line);
        // The left edge carries the accent and ends halfway round the corners, as a CSS border does.
        p.clip(r(a.x, a.y + rad * 0.3, l.max(rad * 0.5), a.h - rad * 0.6));
        p.fill_path(&ring, edge);
    }
    p.restore(st);
    fg
}

/// Where a pill goes: ax and ay (0, 0.5 or 1) say which point of it sits at x, y. k = 1 draws it 100 units high.
pub struct At { pub x: f32, pub y: f32, pub ax: f32, pub ay: f32, pub k: f32 }

pub fn pill(p: &Painter, c: &Config, theme: &str, text: &str, live: bool, radius: f32, at: At) {
    let k = at.k;
    let acc = tint(c, live);
    let icon = if !c.icon { 0.0 } else if c.icon_minimal { 20.0 } else if live { 50.0 } else { 40.0 };
    let gap = if icon > 0.0 { 20.0 } else { 0.0 };
    let (w, h) = ((76.0 + icon + gap) * k + p.measure(text, 42.0 * k, W::Semi), 100.0 * k);
    let a = r(at.x - w * at.ax, at.y - h * at.ay, w, h);
    let fg = face(p, theme, acc, a, radius * 0.5, k, c.opacity as f32 / 100.0);
    let ic = if c.icon_match { fg } else { acc };
    let (ix, cy) = (a.x + 38.0 * k, a.y + h / 2.0);
    if icon == 20.0 { p.dot(ix + 10.0 * k, cy, 10.0 * k, ic); }
    else if icon == 40.0 { p.stroke(icons::CLOCK, ix, cy - 20.0 * k, k * 40.0 / 24.0, 2.4, ic); }
    else if icon > 0.0 {
        let s = k * 50.0 / 67.0;
        p.stroke(RADIO, ix, cy - 19.0 * s, s, 6.0, ic);
        p.dot(ix + 33.5 * s, cy, 6.5 * s, ic);
    }
    p.text(text, ix + (icon + gap) * k, cy, 42.0 * k, W::Semi, fg);
}
