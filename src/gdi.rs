//! Drawing helpers on GDI+, the library the C# version drew with, in design units.
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::*;

pub type Color = u32;
pub const fn argb(a: u32, r: u32, g: u32, b: u32) -> Color { a << 24 | r << 16 | g << 8 | b }
pub const fn rgb(r: u32, g: u32, b: u32) -> Color { argb(255, r, g, b) }
pub const NONE: Color = 0x00FF_FFFF;
pub const WHITE: Color = 0xFFFF_FFFF;

pub mod theme {
    use super::Color;
    pub const SIDEBAR: Color = 0xFF040406;
    pub const MAIN: Color = 0xFF020207;
    pub const LINE: Color = 0xFF17161D;
    pub const FIELD: Color = 0xFF07060C;
    pub const FIELD_LINE: Color = 0xFF211F2A;
    pub const TEXT: Color = 0xFFECE9F7;
    pub const SOFT: Color = 0xFFC5C1D2;
    pub const MUTE: Color = 0xFF8B8798;
    pub const DIM: Color = 0xFF5D5969;
    pub const PURPLE: Color = 0xFF5E3ED3;
    pub const ACCENT: Color = 0xFFAE9FF9;
    pub const SELECT: Color = 0xFF3B326A;
    pub const GREEN: Color = 0xFF5FD6A0;
    pub const RED: Color = 0xFFF08A8A;
    pub const AMBER: Color = 0xFFF0C070;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Rect { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect { Rect { x, y, w, h } }
impl Rect {
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.right() && y >= self.y && y < self.bottom() }
    fn raw(&self) -> RectF { RectF { X: self.x, Y: self.y, Width: self.w, Height: self.h } }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum W { Regular, Semi, Bold }

pub mod icons {
    macro_rules! ring { ($s:literal) => { concat!("M12 3C17 3 21 7 21 12C21 17 17 21 12 21C7 21 3 17 3 12C3 7 7 3 12 3Z", $s) }; }
    pub const DASHBOARD: &str = "M4 4h6v6h-6zM14 4h6v6h-6zM14 14h6v6h-6zM4 14h6v6h-6z";
    pub const GLOBE: &str = ring!("M3 12H21M12 3C8.3 6.5 8.3 17.5 12 21M12 3C15.7 6.5 15.7 17.5 12 21");
    pub const MONITOR: &str = "M3 4h18v13h-18zM8 21h8M12 17v4";
    pub const DECK: &str = "M3 4h18v16h-18zM7 9l3 2.5L7 14M12.5 15h4";
    pub const TOOLS: &str = "M4 4l4.5 1L19 15.5L15.5 19L5 8.5zM20 4l-6 6M10 14l-6 6M17 3.5C20 4 20.5 7 20.5 7";
    pub const HELP: &str = ring!("M9.3 9.8C9.3 6.6 14.7 6.6 14.7 9.8C14.7 11.8 12 11.8 12 13.8M12 16.7v.6");
    pub const GEAR: &str = "M12 2.5L20.2 7.2v9.6L12 21.5L3.8 16.8V7.2zM12 9C13.7 9 15 10.3 15 12C15 13.7 13.7 15 12 15C10.3 15 9 13.7 9 12C9 10.3 10.3 9 12 9z";
    pub const CLOCK: &str = ring!("M12 7v5l3.2 2");
    pub const TRASH: &str = "M4 7h16M9 7V4h6v3M6.5 7l1 13h9l1-13M10 11v5M14 11v5";
    pub const COPY: &str = "M9 9h11v11h-11zM5 15H4V4h11v1";
    pub const BOLT: &str = "M13.6 1.5L3.5 13.8h6.3L8.6 22.5L20.5 9.3h-7.2z";
    pub const PLUS: &str = "M12 5v14M5 12h14";

    /// Platform marks identify where the stream goes.
    pub fn platform(p: &str) -> Option<&'static str> {
        Some(match p {
            "twitch" => "M6 0L1.7 4.3v15.4h5.2V24l4.3-4.3h3.4L22.3 12V0zM20.6 11.1l-3.4 3.5h-3.5l-3 3v-3H6.9V1.7h13.7zM11.6 4.7h1.7v5.2h-1.7zM16.3 4.7h1.7v5.2h-1.7z",
            "kick" => "M1.3 0h8v5.3H12V2.7h2.7V0h8v8H20v2.7h-2.7v2.6H20V16h2.7v8h-8v-2.7H12v-2.6H9.3V24h-8z",
            "tiktok" => "M12.5 0H16.4C16.6 3.3 18.9 5.7 22.3 6V10C20 10 18 9.3 16.4 8.1V16.2C16.4 20.7 13 24 8.9 24C4.700 24 1.500 20.700 1.500 16.600C1.500 12 5.500 8.700 10 9.400V13.500C7.700 12.900 5.600 14.300 5.600 16.500C5.600 18.500 7.100 20 9 20C11.100 20 12.500 18.500 12.500 16.300z",
            "youtube" => "M4 3.500H20C22.500 3.500 24 5.500 24 8V16C24 18.500 22.500 20.500 20 20.500H4C1.500 20.500 0 18.500 0 16V8C0 5.500 1.500 3.500 4 3.500zM9.600 8V16L16.200 12z",
            _ => return None,
        })
    }
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let c = |s: u32| { let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32); ((x + (y - x) * t) as u32 & 255) << s };
    c(24) | c(16) | c(8) | c(0)
}
pub fn fade(c: Color, alpha: f32) -> Color { alpha_of(c, ((c >> 24) as f32 * alpha.clamp(0.0, 1.0)) as u32) }
pub fn alpha_of(c: Color, a: u32) -> Color { a << 24 | c & 0xFF_FFFF }

pub fn startup() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let mut token = 0;
        let i = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        GdiplusStartup(&mut token, &i, null_mut());
    });
}

/// Fonts, parsed icons and the text format. Made once and kept until the program ends.
#[derive(Default)]
struct Kept { families: HashMap<&'static str, Option<usize>>, fonts: HashMap<(u32, W, bool), (usize, usize, i32)>, icons: HashMap<&'static str, usize>, fmt: usize }
thread_local! { static KEPT: RefCell<Kept> = RefCell::default(); }

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

impl Kept {
    fn family(&mut self, n: &'static str) -> Option<usize> {
        *self.families.entry(n).or_insert_with(|| unsafe {
            let mut f = null_mut();
            (GdipCreateFontFamilyFromName(wide(n).as_ptr(), null_mut(), &mut f) == Ok && !f.is_null()).then_some(f as usize)
        })
    }

    /// The font, its family and its style.
    fn font(&mut self, px: f32, w: W, mono: bool) -> (*mut GpFont, *mut GpFontFamily, i32) {
        let k = (px.to_bits(), w, mono);
        if let Some(f) = self.fonts.get(&k) { return (f.0 as _, f.1 as _, f.2); }
        let names: &[&'static str] = if mono { &["JetBrains Mono", "Cascadia Mono", "Consolas"] }
            else if w == W::Semi { &["Inter SemiBold", "Segoe UI Variable Text Semibold", "Segoe UI Semibold"] }
            else if px > 24.0 { &["Inter", "Segoe UI Variable Display"] } else { &["Inter", "Segoe UI Variable Text"] };
        let style = if w == W::Bold { FontStyleBold } else { FontStyleRegular };
        let mut found = (0, 0, 0);
        for (n, st) in names.iter().map(|n| (*n, style)).chain([("Segoe UI", style), ("Segoe UI", FontStyleBold), ("Arial", FontStyleRegular)]) {
            let Some(fam) = self.family(n) else { continue };
            let mut f = null_mut();
            if unsafe { GdipCreateFont(fam as _, px, st, UnitPixel, &mut f) } == Ok { found = (f as usize, fam, st); break; }
        }
        self.fonts.insert(k, found);
        (found.0 as _, found.1 as _, found.2)
    }

    fn format(&mut self) -> *mut GpStringFormat {
        if self.fmt == 0 {
            unsafe {
                let (mut g, mut f, mut flags) = (null_mut(), null_mut(), 0);
                GdipStringFormatGetGenericTypographic(&mut g);
                GdipCloneStringFormat(g, &mut f);
                GdipGetStringFormatFlags(f, &mut flags);
                GdipSetStringFormatFlags(f, flags | StringFormatFlagsMeasureTrailingSpaces | StringFormatFlagsNoWrap);
                GdipSetStringFormatTrimming(f, StringTrimmingEllipsisCharacter);
                self.fmt = f as usize;
            }
        }
        self.fmt as _
    }

    fn icon(&mut self, d: &'static str) -> *mut GpPath { *self.icons.entry(d).or_insert_with(|| parse(d) as usize) as _ }
}

/// Parses the M/L/H/V/C/Z subset of SVG path syntax on a 24-unit grid.
fn parse(d: &str) -> *mut GpPath {
    let b = d.as_bytes();
    let mut p = 0;
    fn more(b: &[u8], p: &mut usize) -> bool { while *p < b.len() && (b[*p] == b' ' || b[*p] == b',') { *p += 1; } *p < b.len() && !b[*p].is_ascii_alphabetic() }
    let num = |p: &mut usize| -> f32 {
        more(b, p);
        let s = *p;
        if b[*p] == b'-' { *p += 1; }
        let mut dot = false;
        while *p < b.len() && (b[*p].is_ascii_digit() || b[*p] == b'.' && !dot) { dot |= b[*p] == b'.'; *p += 1; }
        d[s..*p].parse().unwrap_or(0.0)
    };
    unsafe {
        let mut g = null_mut();
        GdipCreatePath(FillModeAlternate, &mut g);
        let (mut x, mut y, mut sx, mut sy, mut cmd) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, b'M');
        loop {
            if !more(b, &mut p) { if p >= b.len() { return g; } cmd = b[p]; p += 1; }
            let rel = cmd.is_ascii_lowercase();
            let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
            match cmd.to_ascii_uppercase() {
                b'Z' => { GdipClosePathFigure(g); x = sx; y = sy; }
                b'M' => { x = ox + num(&mut p); y = oy + num(&mut p); sx = x; sy = y; GdipStartPathFigure(g); cmd = if rel { b'l' } else { b'L' }; }
                b'H' => { let n = ox + num(&mut p); GdipAddPathLine(g, x, y, n, y); x = n; }
                b'V' => { let n = oy + num(&mut p); GdipAddPathLine(g, x, y, x, n); y = n; }
                b'L' => { let (nx, ny) = (ox + num(&mut p), oy + num(&mut p)); GdipAddPathLine(g, x, y, nx, ny); x = nx; y = ny; }
                b'C' => {
                    let v: [f32; 6] = std::array::from_fn(|i| if i % 2 == 0 { ox } else { oy } + num(&mut p));
                    GdipAddPathBezier(g, x, y, v[0], v[1], v[2], v[3], v[4], v[5]);
                    x = v[4];
                    y = v[5];
                }
                _ => return g,
            }
        }
    }
}

pub struct Path(pub *mut GpPath);
impl Drop for Path { fn drop(&mut self) { unsafe { GdipDeletePath(self.0); } } }

impl Path {
    pub fn new() -> Self { let mut p = null_mut(); unsafe { GdipCreatePath(FillModeAlternate, &mut p); } Path(p) }
    pub fn round(r: Rect, rad: f32) -> Self {
        let p = Path::new();
        let d = (rad * 2.0).min(r.w.min(r.h));
        unsafe {
            GdipAddPathArc(p.0, r.x, r.y, d, d, 180.0, 90.0);
            GdipAddPathArc(p.0, r.right() - d, r.y, d, d, 270.0, 90.0);
            GdipAddPathArc(p.0, r.right() - d, r.bottom() - d, d, d, 0.0, 90.0);
            GdipAddPathArc(p.0, r.x, r.bottom() - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(p.0);
        }
        p
    }
    pub fn rect(self, r: Rect) -> Self { unsafe { GdipAddPathRectangle(self.0, r.x, r.y, r.w, r.h); } self }
    pub fn add(&self, o: &Path) { unsafe { GdipAddPathPath(self.0, o.0, 0); } }
}

struct Brush(*mut GpBrush);
impl Drop for Brush { fn drop(&mut self) { unsafe { GdipDeleteBrush(self.0); } } }
fn solid(c: Color) -> Brush { let mut b = null_mut(); unsafe { GdipCreateSolidFill(c, &mut b); } Brush(b as _) }
fn vertical(r: Rect, a: Color, b: Color, angle: f32) -> *mut GpLineGradient {
    let mut l = null_mut();
    unsafe { GdipCreateLineBrushFromRectWithAngle(&r.raw(), a, b, angle, 0, WrapModeTile, &mut l); }
    l
}
fn between(a: (f32, f32), b: (f32, f32), c: &[Color; 3]) -> *mut GpLineGradient {
    let mut l = null_mut();
    unsafe {
        GdipCreateLineBrush(&PointF { X: a.0, Y: a.1 }, &PointF { X: b.0, Y: b.1 }, WHITE, WHITE, WrapModeTile, &mut l);
        GdipSetLinePresetBlend(l, c.as_ptr(), [0.0f32, 0.5, 1.0].as_ptr(), 3);
    }
    l
}

struct Pen(*mut GpPen);
impl Drop for Pen { fn drop(&mut self) { unsafe { GdipDeletePen(self.0); } } }
fn pen(c: Color, w: f32) -> Pen { let mut p = null_mut(); unsafe { GdipCreatePen1(c, w, UnitWorld, &mut p); } Pen(p) }
fn round_pen(c: Color, w: f32) -> Pen {
    let p = pen(c, w);
    unsafe { GdipSetPenLineJoin(p.0, LineJoinRound); GdipSetPenStartCap(p.0, LineCapRound); GdipSetPenEndCap(p.0, LineCapRound); }
    p
}

/// Pixels to draw into, for the Stream Deck pictures, or to draw from, for the backdrop. ARGB, 4 bytes each.
pub struct Picture { img: *mut GpBitmap, pub w: usize, pub h: usize, pub px: Vec<u32> }
impl Drop for Picture { fn drop(&mut self) { unsafe { GdipDisposeImage(self.img as _); } } }
impl Picture {
    pub fn new(w: usize, h: usize, px: Vec<u32>) -> Self {
        assert_eq!(px.len(), w * h);
        let mut img = null_mut();
        unsafe { GdipCreateBitmapFromScan0(w as i32, h as i32, w as i32 * 4, 0x26200A, px.as_ptr() as *const u8, &mut img); }
        Picture { img, w, h, px }
    }
    /// GDI+ wrote these behind the compiler's back, so they are read one by one. Drop the painter first.
    pub fn pixels(&self) -> &[u32] { std::hint::black_box(&self.px) }
    pub fn painter(&self) -> Painter { let mut g = null_mut(); unsafe { GdipGetImageGraphicsContext(self.img as _, &mut g); } Painter::from(g) }
}

pub struct Painter(*mut GpGraphics);
impl Drop for Painter { fn drop(&mut self) { unsafe { GdipDeleteGraphics(self.0); } } }

impl Painter {
    pub fn new(dc: HDC) -> Self { let mut g = null_mut(); unsafe { GdipCreateFromHDC(dc, &mut g); } Painter::from(g) }

    fn from(g: *mut GpGraphics) -> Self {
        unsafe {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        }
        Painter(g)
    }

    pub fn save(&self) -> u32 { let mut s = 0; unsafe { GdipSaveGraphics(self.0, &mut s); } s }
    pub fn restore(&self, s: u32) { unsafe { GdipRestoreGraphics(self.0, s); } }
    pub fn scale(&self, k: f32) { unsafe { GdipScaleWorldTransform(self.0, k, k, MatrixOrderPrepend); } }
    pub fn shift(&self, x: f32, y: f32) { unsafe { GdipTranslateWorldTransform(self.0, x, y, MatrixOrderPrepend); } }
    pub fn clip(&self, r: Rect) { unsafe { GdipSetClipRect(self.0, r.x, r.y, r.w, r.h, CombineModeIntersect); } }
    pub fn clip_path(&self, p: &Path) { unsafe { GdipSetClipPath(self.0, p.0, CombineModeIntersect); } }
    pub fn clear(&self, c: Color) { unsafe { GdipGraphicsClear(self.0, c); } }
    pub fn picture(&self, b: &Picture, r: Rect) {
        unsafe {
            GdipSetInterpolationMode(self.0, InterpolationModeNearestNeighbor);
            GdipDrawImageRect(self.0, b.img as _, r.x, r.y, r.w, r.h);
            GdipSetInterpolationMode(self.0, InterpolationModeDefault);
        }
    }

    pub fn fill(&self, r: Rect, c: Color) { unsafe { GdipFillRectangle(self.0, solid(c).0, r.x, r.y, r.w, r.h); } }
    pub fn fill_path(&self, p: &Path, c: Color) { unsafe { GdipFillPath(self.0, solid(c).0, p.0); } }
    pub fn fill_down(&self, r: Rect, c1: Color, c2: Color) { unsafe { GdipFillRectangle(self.0, Brush(vertical(rx(r), c1, c2, 90.0) as _).0, r.x, r.y, r.w, r.h); } }

    /// The thin line above the settings entry, fading out at both ends.
    pub fn faded_line(&self, r: Rect, grad: Rect, c: &[Color; 3]) {
        unsafe {
            let l = vertical(grad, 0x00FF_FFFF, c[1], 0.0);
            GdipSetLinePresetBlend(l, c.as_ptr(), [0.0f32, 0.5, 1.0].as_ptr(), 3);
            GdipFillRectangle(self.0, Brush(l as _).0, r.x, r.y, r.w, r.h);
        }
    }

    pub fn round_box(&self, r: Rect, rad: f32, fill: Color, line: Color) {
        let p = Path::round(r, rad);
        unsafe {
            GdipFillPath(self.0, solid(fill).0, p.0);
            if line >> 24 > 0 { GdipDrawPath(self.0, pen(line, 1.0).0, p.0); }
        }
    }

    pub fn gradient(&self, r: Rect, rad: f32, a: Color, b: Color, line: Color) {
        let p = Path::round(r, rad);
        unsafe {
            GdipFillPath(self.0, Brush(vertical(rx(r), a, b, 90.0) as _).0, p.0);
            GdipDrawPath(self.0, pen(line, 1.0).0, p.0);
        }
    }

    /// The VANTIX mark, drawn from the same shapes as logo-mark.svg on vantixfps.pl (64-unit grid).
    pub fn logo(&self, x: f32, y: f32, size: f32) {
        let st = self.save();
        self.shift(x, y);
        self.scale(size / 64.0);
        let c = [rgb(196, 181, 253), rgb(139, 92, 246), rgb(59, 130, 246)];
        let pt = |v: &[(f32, f32)]| v.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect::<Vec<_>>();
        unsafe {
            let b = Brush(between((70.2, 32.0), (-6.2, 32.0), &c) as _);
            let mut p = null_mut();
            GdipCreatePen2(b.0, 4.0, UnitWorld, &mut p);
            let p = Pen(p);
            GdipSetPenStartCap(p.0, LineCapRound);
            GdipSetPenEndCap(p.0, LineCapRound);
            GdipDrawArc(self.0, p.0, 5.0, 5.0, 54.0, 54.0, 135.0, 265.3);
            self.dot(52.7, 49.4, 3.4, rgb(147, 197, 253));
            let l = between((17.0, 19.0), (47.0, 48.0), &c);
            GdipSetLineWrapMode(l, WrapModeTileFlipXY);
            let v = pt(&[(17.0, 19.0), (27.0, 19.0), (32.0, 33.0), (37.0, 19.0), (47.0, 19.0), (35.0, 48.0), (29.0, 48.0)]);
            GdipFillPolygon(self.0, Brush(l as _).0, v.as_ptr(), v.len() as i32, FillModeAlternate);
            let v = pt(&[(32.0, 33.0), (37.0, 19.0), (47.0, 19.0), (35.0, 48.0)]);
            GdipFillPolygon(self.0, solid(argb(36, 255, 255, 255)).0, v.as_ptr(), v.len() as i32, FillModeAlternate);
        }
        self.restore(st);
    }

    pub fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, c: Color) { unsafe { GdipDrawLine(self.0, pen(c, 1.0).0, x1, y1, x2, y2); } }
    pub fn dot(&self, cx: f32, cy: f32, r: f32, c: Color) { unsafe { GdipFillEllipse(self.0, solid(c).0, cx - r, cy - r, r * 2.0, r * 2.0); } }

    pub fn measure(&self, s: &str, px: f32, w: W) -> f32 { self.width(s, px, w, false) }

    fn width(&self, s: &str, px: f32, w: W, mono: bool) -> f32 {
        if s.is_empty() { return 0.0; }
        let (f, fmt) = KEPT.with(|k| { let mut k = k.borrow_mut(); (k.font(px, w, mono).0, k.format()) });
        let (t, mut b) = (wide(s), r(0.0, 0.0, 0.0, 0.0).raw());
        unsafe { GdipMeasureString(self.0, t.as_ptr(), t.len() as i32 - 1, f, &r(0.0, 0.0, 4000.0, 999999.0).raw(), fmt, &mut b, null_mut(), null_mut()); }
        b.Width
    }

    /// One line, vertically centred on cy. align: -1 left of x, 0 centred, 1 right edge at x. Cut with "..." after max when that is above 0.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, s: &str, x: f32, cy: f32, px: f32, w: W, c: Color, align: i32, mono: bool, max: f32) -> f32 {
        if s.is_empty() { return 0.0; }
        let width = self.width(s, px, w, mono);
        let (f, fmt) = KEPT.with(|k| { let mut k = k.borrow_mut(); (k.font(px, w, mono).0, k.format()) });
        let t = wide(s);
        let mut h = 0.0;
        unsafe {
            GdipGetFontHeightGivenDPI(f, 96.0, &mut h);
            let left = match align { -1 => x, 0 => x - width / 2.0, _ => x - width };
            let at = if max > 0.0 && width > max { r(left, cy - h / 2.0, max, h + 2.0) } else { r(left, cy - h / 2.0, 0.0, 0.0) };
            GdipDrawString(self.0, t.as_ptr(), t.len() as i32 - 1, f, &at.raw(), fmt, solid(c).0);
        }
        width
    }
    pub fn text(&self, s: &str, x: f32, cy: f32, px: f32, w: W, c: Color) -> f32 { self.draw(s, x, cy, px, w, c, -1, false, 0.0) }
    pub fn centre(&self, s: &str, x: f32, cy: f32, px: f32, w: W, c: Color) -> f32 { self.draw(s, x, cy, px, w, c, 0, false, 0.0) }
    pub fn right(&self, s: &str, x: f32, cy: f32, px: f32, w: W, c: Color) -> f32 { self.draw(s, x, cy, px, w, c, 1, false, 0.0) }
    #[allow(clippy::too_many_arguments)]
    pub fn cut(&self, s: &str, x: f32, cy: f32, px: f32, w: W, c: Color, max: f32) -> f32 { self.draw(s, x, cy, px, w, c, -1, false, max) }

    #[allow(clippy::too_many_arguments)]
    pub fn spaced(&self, s: &str, cx: f32, cy: f32, px: f32, w: W, c: Color, gap: f32) {
        let l: Vec<String> = s.chars().map(String::from).collect();
        let total = l.iter().fold(-gap, |t, s| t + (self.measure(s, px, w) + gap));
        let mut x = cx - total / 2.0;
        for s in &l { x += self.text(s, x, cy, px, w, c) + gap; }
    }

    /// Wraps text into max width and returns the y below it.
    pub fn para(&self, s: &str, x: f32, mut y: f32, max: f32, px: f32, c: Color) -> f32 {
        let (mut line, lh) = (String::new(), px * 1.5);
        for word in s.split(' ') {
            let t = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && self.measure(&t, px, W::Regular) > max {
                self.text(&line, x, y + lh / 2.0, px, W::Regular, c);
                y += lh;
                line = word.into();
            } else { line = t; }
        }
        self.text(&line, x, y + lh / 2.0, px, W::Regular, c);
        y + lh
    }

    pub fn icon(&self, d: &'static str, cx: f32, cy: f32, size: f32, c: Color, fill: bool) {
        if fill {
            let st = self.save();
            self.shift(cx - size / 2.0, cy - size / 2.0);
            self.scale(size / 24.0);
            unsafe { GdipFillPath(self.0, solid(c).0, KEPT.with(|k| k.borrow_mut().icon(d))); }
            self.restore(st);
        } else {
            self.stroke(d, cx - size / 2.0, cy - size / 2.0, size / 24.0, 1.4 * 24.0 / size, c);
        }
    }

    pub fn stroke(&self, d: &'static str, x: f32, y: f32, k: f32, width: f32, c: Color) {
        let st = self.save();
        self.shift(x, y);
        self.scale(k);
        unsafe { GdipDrawPath(self.0, round_pen(c, width).0, KEPT.with(|k| k.borrow_mut().icon(d))); }
        self.restore(st);
    }

    /// The large delay number. purple and alpha run from 0 to 1. Returns where the unit belongs.
    pub fn big_number(&self, s: &str, cx: f32, cy: f32, purple: f32, alpha: f32) -> (f32, f32) {
        let (_, fam, style) = KEPT.with(|k| k.borrow_mut().font(124.0, W::Bold, false));
        let (p, t) = (Path::new(), wide(s));
        unsafe {
            let (mut fmt, mut b, mut m) = (null_mut(), r(0.0, 0.0, 0.0, 0.0).raw(), null_mut());
            GdipStringFormatGetGenericTypographic(&mut fmt);
            GdipAddPathString(p.0, t.as_ptr(), t.len() as i32 - 1, fam, style, 124.0, &r(0.0, 0.0, 0.0, 0.0).raw(), fmt);
            GdipGetPathWorldBounds(p.0, &mut b, null(), null());
            GdipCreateMatrix2(1.0, 0.0, 0.0, 1.0, cx - b.X - b.Width / 2.0, cy - b.Y - b.Height / 2.0, &mut m);
            GdipTransformPath(p.0, m);
            GdipDeleteMatrix(m);
            GdipGetPathWorldBounds(p.0, &mut b, null(), null());
            let (top, bot) = (mix(WHITE, rgb(226, 218, 255), purple), mix(rgb(196, 194, 204), rgb(126, 98, 214), purple));
            GdipFillPath(self.0, Brush(vertical(rx(r(b.X, b.Y, b.Width, b.Height)), fade(top, alpha), fade(bot, alpha), 90.0) as _).0, p.0);
            (b.X + b.Width + 8.0, cy + b.Height / 2.0 - 15.0)
        }
    }
}

/// One unit taller on both sides, so a gradient never starts over at the edge.
fn rx(a: Rect) -> Rect { r(a.x, a.y - 1.0, a.w, a.h + 2.0) }

/// The dithered backdrop: warped sine ridges thresholded with a Bayer matrix. 2 design px per pixel.
pub fn backdrop(w: usize, h: usize) -> Picture {
    const BAYER: [u8; 64] = [0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
        3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21];
    let mut px = vec![0u32; w * h];
    for cy in (0..h).step_by(2) {
        for cx in (0..w).step_by(2) {
            let (u, v, r) = (cx as f64 / w as f64, cy as f64 / h as f64, h as f64 / w as f64);
            let a = u * 5.0 + 1.4 * (v * r * 5.2 + 1.1).sin() + 0.7 * (u * 7.3 + v * 4.1).sin();
            let b = v * r * 6.0 + 1.3 * (u * 4.4 + 0.6).sin() + 0.6 * (v * 9.0 - u * 3.7).sin();
            let mut n = (0.5 + 0.5 * (a * 1.25 + (b * 1.1).sin() * 1.8).sin()).powf(3.2);
            let (dx, dy) = ((u - 0.5) / 0.52, (v - 0.5) / 0.62);
            n *= (0.06 + (dx * dx + dy * dy).powf(1.3) * 0.95).min(1.0);
            if n * 64.0 <= BAYER[(cy / 2 & 7) * 8 + (cx / 2 & 7)] as f64 + 1.5 { continue; }
            let c = alpha_of(theme::PURPLE, 45 + (70.0 * n.min(1.0)) as u32);
            px[cy * w + cx] = c;
            if n > 0.5 {
                let (r, d) = (cx + 1 < w, cy + 1 < h);
                if r { px[cy * w + cx + 1] = c; }
                if d { px[(cy + 1) * w + cx] = c; }
                if r && d { px[(cy + 1) * w + cx + 1] = c; }
            }
        }
    }
    Picture::new(w, h, px)
}
