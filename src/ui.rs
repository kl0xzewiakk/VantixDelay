//! The window: its messages, input, tray icon and motion. What the pages look like is in pages.rs.
use crate::config::{Config, MAX_DELAY};
use crate::engine::{Engine, Snapshot};
use crate::gdi::*;
use crate::json::{Obj, Value};
use crate::update::{Hooks, Updater};
use crate::win::{self, wide};
use crate::{cli, deck, http, now, paths, version};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::Arc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::Win32::UI::Controls::{SetWindowThemeAttribute, EM_SETSEL, WM_MOUSELEAVE, WTA_NONCLIENT, WTA_OPTIONS, WTNCA_NODRAWCAPTION, WTNCA_NODRAWICON};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Heights of the tabs at the top and the status bar at the bottom.
pub const TOP: f32 = 50.0;
pub const BAR: f32 = 38.0;
const GLIDE: i64 = 480;

const REFRESH: u32 = WM_APP + 1;
const REPAINT: u32 = WM_APP + 2;
const REVEAL: u32 = WM_APP + 3;
const QUIT: u32 = WM_APP + 4;
const RELAUNCH: u32 = WM_APP + 5;
const TRAY: u32 = WM_APP + 6;
const END_EDIT: u32 = WM_APP + 7;
const TICK: usize = 1;
const FRAME: usize = 2;

pub type Act = Rc<dyn Fn(&mut App)>;
pub type Done = Rc<dyn Fn(&mut App, String)>;
type Dragging = Box<dyn FnMut(&mut App, f32)>;
pub enum Do { Click(Act), Text(Act), Drag(Dragging), Nothing }
struct Hit { r: Rect, id: String, act: Do }

/// Things that make Windows call back into the window. They run once the app is no longer borrowed.
pub enum Later { Remove(String, String), Reveal, Hide, Menu, Relaunch, Ask, Quit }

struct Glide { from: f32, to: f32, at: i64 }
struct Roll { old: Option<String>, text: String, at: i64, up: bool }
struct Canvas { dc: HDC, bmp: HBITMAP, old: HGDIOBJ, w: i32, h: i32 }
impl Drop for Canvas { fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); DeleteObject(self.bmp); DeleteDC(self.dc); } } }

/// The app's own window, the panel inside OBS, or the settings that panel opens.
#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Window, Dock, Panel }

static DOCK: AtomicIsize = AtomicIsize::new(0);
static PANEL: AtomicIsize = AtomicIsize::new(0);

pub struct App {
    pub kind: Kind,
    hwnd: HWND,
    pub engine: Arc<Engine>,
    pub updater: Arc<Updater>,
    pub http_error: String,
    pub snap: Snapshot,
    hits: Vec<Hit>,
    drag: Option<Dragging>,
    pub drag_id: String,
    pub page: &'static str,
    pub hot: String,
    pub toast: String,
    toast_until: i64,
    scale: f32,
    pub scroll: f32,
    /// Where the content of the page ends, for scrolling.
    pub bottom: f32,
    pub to_end: bool,
    editor: Option<(HWND, HFONT, Done)>,
    quitting: bool,
    by_user: bool,
    hotkeys_on: bool,
    pub hotkey_failed: bool,
    in_use: Arc<AtomicBool>,
    queued: Arc<AtomicBool>,
    canvas: Option<Canvas>,
    moving_until: i64,
    frame_on: bool,
    tick_on: bool,
    tray_on: bool,
    leaving: bool,
    glides: HashMap<String, Glide>,
    rolls: HashMap<String, Roll>,
    pub number_before: i32,
    pub go_before: &'static str,
    /// Seconds the timeline shows.
    pub span: i32,
    pub preview: &'static str,
    pub plugin: &'static str,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static LATER: RefCell<Vec<Later>> = const { RefCell::new(Vec::new()) };
    // Asked for by Windows while the app may be borrowed.
    static SMALLEST: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static FIELD: Cell<HBRUSH> = const { Cell::new(null_mut()) };
    static EDIT: Cell<HWND> = const { Cell::new(null_mut()) };
    static POINTER: Cell<bool> = const { Cell::new(false) };
    static TASKBAR: Cell<u32> = const { Cell::new(0) };
}

/// GDI's colours are stored the other way round.
fn bgr(c: Color) -> u32 { (c & 0xFF) << 16 | c & 0xFF00 | c >> 16 & 0xFF }

fn post(h: isize, m: u32, w: usize, l: isize) { unsafe { PostMessageW(h as HWND, m, w, l); } }

/// One instance per settings folder. The old name stays, so this and an older version can never run at once.
fn mutex_name() -> String {
    let Some(h) = paths::env("HOME") else { return "LightDelay.SingleInstance".into() };
    // The number 64-bit .NET gives this text, as the C# version used it.
    let (mut a, mut b) = (5381i32, 5381i32);
    for (i, c) in h.to_lowercase().encode_utf16().enumerate() {
        let x = if i % 2 == 0 { &mut a } else { &mut b };
        *x = (x.wrapping_shl(5).wrapping_add(*x)) ^ c as i32;
    }
    format!("LightDelay.SingleInstance.{}", a.wrapping_add(b.wrapping_mul(1566083941)))
}

fn message(owner: HWND, text: &str, flags: u32) -> i32 { unsafe { MessageBoxW(owner, wide(text).as_ptr(), wide("VantixDelay").as_ptr(), flags) } }

pub fn main(args: Vec<String>) -> i32 {
    // "VantixDelay.exe toggle" runs a CLI command without a console window: handy for Stream Deck and shortcuts.
    if args.len() > 1 && args[0] == "-port" { let _ = deck::run(&args); return 0; } // started by the Stream Deck software
    if args.len() == 2 && args[0] == "--streamdeck-plugin" { return deck::save(args[1].as_ref()).is_err() as i32; }
    let has = |x: &str| args.iter().any(|a| a == x);
    let (tray, updated) = (has("--tray"), has("--updated"));
    if !args.is_empty() && !tray && !updated { return cli::run(args); }
    unsafe {
        let m = CreateMutexW(null(), 1, wide(&mutex_name()).as_ptr());
        let mut first = GetLastError() != ERROR_ALREADY_EXISTS;
        // After an update the previous version needs a moment to close.
        if !first && updated { first = matches!(WaitForSingleObject(m, 20000), WAIT_OBJECT_0 | WAIT_ABANDONED); }
        let cfg = match Config::load() { Ok(c) => c, Err(e) => { message(null_mut(), &e, MB_ICONERROR); return 1; } };
        if !first { let _ = cli::send(cfg.http_port, "POST", "/api/show", ""); return 0; }
        Config::keep_copy();
        paths::adopt();
        startup();
        run(cfg, tray, updated)
    }
}

unsafe fn run(cfg: Config, tray: bool, updated: bool) -> i32 {
    let inst = GetModuleHandleW(null());
    let icon = |x, y| LoadImageW(inst, 1 as _, IMAGE_ICON, GetSystemMetrics(x), GetSystemMetrics(y), 0) as HICON;
    let class = wide("VantixDelay");
    let c = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32, style: 0, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0, hInstance: inst,
        hIcon: icon(SM_CXICON, SM_CYICON), hCursor: null_mut(), hbrBackground: null_mut(), lpszMenuName: null(), lpszClassName: class.as_ptr(), hIconSm: icon(SM_CXSMICON, SM_CYSMICON),
    };
    RegisterClassExW(&c);
    FIELD.set(CreateSolidBrush(bgr(theme::FIELD)));
    TASKBAR.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    let h = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1060, 804, null_mut(), null_mut(), inst, null());
    if h.is_null() { return 1; }
    let scale = dress(h, (1060.0, 804.0), (960.0, 740.0));
    let id = h as isize;
    let (in_use, queued) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let engine = Engine::new(cfg);
    let q = queued.clone();
    engine.on_change(move || if !q.swap(true, SeqCst) { post(id, REFRESH, 0, 0) });
    let u = in_use.clone();
    let updater = Updater::new(engine.clone(), Hooks {
        // Don't pull the window away from someone using it, except right after they opened it.
        ready: Box::new(move || !u.load(SeqCst) || now() < 25000),
        restart: Box::new(move || post(id, RELAUNCH, 0, 0)),
        changed: Box::new(move || post(id, REPAINT, 0, 0)),
    });
    let _ = engine.start(); // the dashboard shows why when this fails
    let http_error = http::start(engine.clone(), Box::new(move || post(id, REVEAL, 0, 0)), Box::new(move || post(id, QUIT, 0, 0))).err().unwrap_or_default();
    let mut app = App::new(Kind::Window, h, engine, updater, scale);
    (app.http_error, app.in_use, app.queued) = (http_error, in_use, queued);
    app.apply_hotkeys();
    app.updater.start();
    if tray { app.tray(true); }
    if updated { let s = format!("{}{}", app.t("Updated to version ", "Mis à jour vers la version "), version()); app.say(&s); }
    APP.with(|a| *a.borrow_mut() = Some(app));
    if !tray { ShowWindow(h, SW_SHOWDEFAULT); UpdateWindow(h); post(id, REFRESH, 0, 0); }
    pump(id);
    0
}

/// Dark frame, size and place. Returns the scale of the content.
unsafe fn dress(h: HWND, size: (f32, f32), least: (f32, f32)) -> f32 {
    let (on, col) = (1i32, 0x110F0Ei32);
    DwmSetWindowAttribute(h, 20, &on as *const i32 as _, 4); // dark title bar
    DwmSetWindowAttribute(h, 35, &col as *const i32 as _, 4); // matching caption colour (Windows 11)
    // The title bar stays empty: the logo is right below it. The taskbar still shows the name.
    let plain = WTA_OPTIONS { dwFlags: WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON, dwMask: WTNCA_NODRAWCAPTION | WTNCA_NODRAWICON };
    SetWindowThemeAttribute(h, WTA_NONCLIENT, &plain as *const WTA_OPTIONS as _, size_of::<WTA_OPTIONS>() as u32);

    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi);
    let wa = mi.rcWork;
    let (ww, wh) = (wa.right - wa.left, wa.bottom - wa.top);
    // Shrink the whole layout on small screens so nothing is cut off.
    let scale = (GetDpiForWindow(h) as f32 / 96.0).min((ww - 40) as f32 / size.0).min((wh - 60) as f32 / size.1);
    let outer = |w: f32, t: f32| {
        let mut r = RECT { left: 0, top: 0, right: (w * scale) as i32, bottom: (t * scale) as i32 };
        AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, 0, GetDpiForWindow(h));
        (r.right - r.left, r.bottom - r.top)
    };
    let (w, t) = outer(size.0, size.1);
    SMALLEST.set(outer(least.0, least.1));
    SetWindowPos(h, null_mut(), wa.left + (ww - w) / 2, wa.top + (wh - t) / 2, w, t, SWP_NOZORDER | SWP_NOACTIVATE);
    scale
}

unsafe fn pump(id: isize) {
    let mut m: MSG = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if m.message == WM_KEYDOWN && !EDIT.get().is_null() && m.hwnd == EDIT.get() {
            let k = m.wParam as u16;
            if k == VK_RETURN || k == VK_ESCAPE { post(id, END_EDIT, (k == VK_RETURN) as usize, m.hwnd as isize); continue; }
            if k == b'A' as u16 && GetKeyState(VK_CONTROL as i32) < 0 { SendMessageW(m.hwnd, EM_SETSEL, 0, -1); continue; }
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}

/// Makes a window of the given class. The one from run() above has the icon of the program.
unsafe fn plain_window(class: &str, title: &str, style: u32, w: i32, h: i32) -> HWND {
    let (inst, class) = (GetModuleHandleW(null()), wide(class));
    let mut c: WNDCLASSEXW = zeroed();
    (c.cbSize, c.hInstance, c.lpszClassName) = (size_of::<WNDCLASSEXW>() as u32, inst, class.as_ptr());
    c.lpfnWndProc = Some(wndproc);
    RegisterClassExW(&c);
    FIELD.set(CreateSolidBrush(bgr(theme::FIELD)));
    CreateWindowExW(0, class.as_ptr(), wide(title).as_ptr(), style | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, w, h, null_mut(), null_mut(), inst, null())
}

/// Tells the windows inside OBS that something changed.
pub fn notify() { for w in [&DOCK, &PANEL] { let h = w.load(SeqCst); if h != 0 { post(h, REFRESH, 0, 0); } } }

/// The panel for OBS. It belongs to the calling thread, which has to be the one that runs the OBS window.
pub fn dock(engine: Arc<Engine>, updater: Arc<Updater>, http_error: String) -> isize {
    startup();
    unsafe {
        let h = plain_window("VantixDelayDock", "", WS_POPUP, 300, 460);
        if h.is_null() { return 0; }
        let mut app = App::new(Kind::Dock, h, engine, updater, GetDpiForWindow(h) as f32 / 96.0);
        app.http_error = http_error;
        APP.with(|a| *a.borrow_mut() = Some(app));
        DOCK.store(h as isize, SeqCst);
        h as isize
    }
}

/// The settings window, on a thread of its own. Only one at a time.
fn open_panel(engine: Arc<Engine>, updater: Arc<Updater>, page: &'static str) {
    static OPENING: AtomicBool = AtomicBool::new(false);
    if PANEL.load(SeqCst) != 0 { return post(PANEL.load(SeqCst), REVEAL, 0, 0); }
    if OPENING.swap(true, SeqCst) { return; }
    let made = std::thread::Builder::new().name("panel".into()).spawn(move || unsafe {
        let h = plain_window("VantixDelayPanel", "VantixDelay", WS_OVERLAPPEDWINDOW, 960, 740);
        if !h.is_null() {
            let scale = dress(h, (960.0, 740.0), (900.0, 560.0));
            let mut app = App::new(Kind::Panel, h, engine, updater, scale);
            app.page = page;
            APP.with(|a| *a.borrow_mut() = Some(app));
            PANEL.store(h as isize, SeqCst);
            post(h as isize, REVEAL, 0, 0);
        }
        OPENING.store(false, SeqCst);
        if !h.is_null() { pump(h as isize); }
        PANEL.store(0, SeqCst);
        APP.with(|a| *a.borrow_mut() = None);
    });
    if made.is_err() { OPENING.store(false, SeqCst); }
}

/// Enter and Escape in a text box. In OBS the messages do not pass through pump().
unsafe extern "system" fn edit_keys(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    match m {
        WM_KEYDOWN if w == VK_RETURN as usize || w == VK_ESCAPE as usize => { post(GetParent(h) as isize, END_EDIT, (w == VK_RETURN as usize) as usize, h as isize); 0 }
        WM_CHAR if w == 13 || w == 27 => 0, // or Windows beeps
        _ => DefSubclassProc(h, m, w, l),
    }
}

/// Runs with the app, unless it is already in use further up the stack.
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_GETMINMAXINFO => { let (x, y) = SMALLEST.get(); (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT { x, y }; return 0; }
        WM_ERASEBKGND => return 1,
        WM_CTLCOLOREDIT => { SetTextColor(w as HDC, bgr(theme::TEXT)); SetBkColor(w as HDC, bgr(theme::FIELD)); return FIELD.get() as LRESULT; }
        WM_COMMAND => { if w >> 16 & 0xFFFF == EN_KILLFOCUS as usize { post(h as isize, END_EDIT, 1, l); } return 0; }
        WM_SETCURSOR if l & 0xFFFF == HTCLIENT as isize && w as HWND == h => { SetCursor(LoadCursorW(null_mut(), if POINTER.get() { IDC_HAND } else { IDC_ARROW })); return 1; }
        WM_DESTROY => { if with(|a| { a.tray(false); a.kind }) != Some(Kind::Dock) && h as isize != DOCK.load(SeqCst) { PostQuitMessage(0); } return 0; }
        _ => {}
    }
    let r = with(|a| a.message(m, w, l)).flatten();
    while let Some(x) = LATER.with(|q| { let mut q = q.borrow_mut(); if q.is_empty() { None } else { Some(q.remove(0)) } }) { x.run(h); }
    r.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}

impl Later {
    unsafe fn run(self, h: HWND) {
        match self {
            Later::Remove(id, text) => if message(h, &text, MB_OKCANCEL | MB_ICONQUESTION) == IDOK { with(|a| a.change(&[("op", "remove".into()), ("id", id.into())])); },
            Later::Reveal => {
                ShowWindow(h, SW_SHOW);
                if IsIconic(h) != 0 { ShowWindow(h, SW_RESTORE); }
                SetForegroundWindow(h);
                with(|a| { a.tray(false); a.refresh(); });
            }
            Later::Hide => { ShowWindow(h, SW_HIDE); with(|a| { a.tray(true); a.canvas = None; a.update_timer(); }); }
            Later::Ask => {
                let Some(text) = with(|a| a.t("You are streaming. Closing VantixDelay ends the stream. Close it anyway?", "Un direct est en cours. Fermer VantixDelay y met fin. Fermer quand même ?")) else { return };
                if message(h, text, MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) == IDOK { DestroyWindow(h); }
            }
            Later::Quit => { DestroyWindow(h); }
            Later::Relaunch => {
                let args = if IsWindowVisible(h) != 0 { "--updated" } else { "--updated --tray" };
                win::open_with(&paths::window_exe().to_string_lossy(), args, if IsIconic(h) != 0 { SW_SHOWMINIMIZED } else { SW_SHOWNORMAL });
                with(|a| a.quitting = true);
                DestroyWindow(h);
            }
            Later::Menu => {
                let Some(names) = with(|a| [a.t("Open VantixDelay", "Ouvrir VantixDelay"), a.t("Toggle delay", "Activer / désactiver le délai"), a.t("Quit", "Quitter")]) else { return };
                let (menu, mut p) = (CreatePopupMenu(), POINT { x: 0, y: 0 });
                for (i, n) in names.iter().enumerate() {
                    if i == 2 { AppendMenuW(menu, MF_SEPARATOR, 0, null()); }
                    AppendMenuW(menu, MF_STRING, i + 1, wide(n).as_ptr());
                }
                GetCursorPos(&mut p);
                SetForegroundWindow(h); // or the menu would stay open after a click elsewhere
                let pick = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
                DestroyMenu(menu);
                match pick { 1 => post(h as isize, REVEAL, 0, 0), 2 => { with(|a| a.engine.clone()).inspect(|e| e.toggle()); } 3 => { with(|a| { let l = a.leave(); a.later(l) }); } _ => {} }
            }
        }
    }
}

impl App {
    fn new(kind: Kind, hwnd: HWND, engine: Arc<Engine>, updater: Arc<Updater>, scale: f32) -> App {
        App {
            kind, hwnd, snap: engine.snap(), engine, updater, http_error: String::new(), hits: Vec::new(), drag: None, drag_id: String::new(), page: "dashboard", hot: String::new(),
            toast: String::new(), toast_until: 0, scale, scroll: 0.0, bottom: 0.0, to_end: false, editor: None, quitting: false, by_user: false, hotkeys_on: false, hotkey_failed: false,
            in_use: Arc::default(), queued: Arc::default(), canvas: None, moving_until: 0, frame_on: false, tick_on: false, tray_on: false, leaving: false,
            glides: HashMap::new(), rolls: HashMap::new(), number_before: 0, go_before: "on", span: 60, preview: "live", plugin: "",
        }
    }
    /// The settings, opened from the panel in OBS.
    pub fn open_panel(&self, page: &'static str) { open_panel(self.engine.clone(), self.updater.clone(), page); }

    pub fn t<'a>(&self, en: &'a str, fr: &'a str) -> &'a str { match &self.snap.cfg.lang[..] { "fr" => fr, "pl" => crate::polish::text(en).unwrap_or(en), _ => en } }
    /// The same for a text with values: each `{}` stands for the next one.
    pub fn tf(&self, en: &str, fr: &str, values: &[&dyn std::fmt::Display]) -> String {
        let v: Vec<String> = values.iter().map(|x| x.to_string()).collect();
        crate::polish::fill(self.t(en, fr), &v.iter().map(|x| &x[..]).collect::<Vec<_>>())
    }
    /// An error message from the engine.
    pub fn problem_text(&self, s: &str) -> String {
        let s = if self.kind != Kind::Window && s.starts_with("No stream key.") { "No stream key. Paste it in the settings, under Multi-stream." } else { s };
        if self.snap.cfg.lang == "pl" { crate::polish::error(s) } else { None }.unwrap_or_else(|| s.into())
    }
    pub fn later(&self, l: Later) { LATER.with(|q| q.borrow_mut().push(l)); }
    /// The user wants to quit. That would end a stream, so ask first.
    fn leave(&self) -> Later { if self.engine.snap().state == "offline" { Later::Quit } else { Later::Ask } }
    pub fn invalidate(&self) { unsafe { InvalidateRect(self.hwnd, null(), 0); } }
    fn showing(&self) -> bool { unsafe { IsWindowVisible(self.hwnd) != 0 && IsIconic(GetAncestor(self.hwnd, GA_ROOT)) == 0 } }

    /// The size of the content in design units.
    fn size(&self) -> (f32, f32) {
        let mut r: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(self.hwnd, &mut r); }
        (r.right as f32 / self.scale, r.bottom as f32 / self.scale)
    }

    unsafe fn message(&mut self, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let (px, py) = ((l & 0xFFFF) as i16 as f32 / self.scale, (l >> 16 & 0xFFFF) as i16 as f32 / self.scale);
        match m {
            WM_PAINT => self.paint_window(),
            WM_MOUSEMOVE => {
                if let Some(mut d) = self.drag.take() { d(self, px); if self.drag_id.is_empty() { return Some(0); } self.drag = Some(d); return Some(0); }
                if !self.leaving {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 });
                    self.leaving = true;
                }
                let (id, hand) = self.hits.iter().rev().find(|h| h.r.has(px, py)).map_or((String::new(), false), |h| (h.id.clone(), !matches!(h.act, Do::Nothing)));
                if id != self.hot { self.hot = id; POINTER.set(hand); self.invalidate(); }
            }
            WM_MOUSELEAVE => { self.leaving = false; POINTER.set(false); if !self.hot.is_empty() { self.hot.clear(); self.invalidate(); } }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.end_edit(true);
                let Some(i) = self.hits.iter().rposition(|h| h.r.has(px, py)) else { return Some(0) };
                match &self.hits[i].act {
                    Do::Click(f) | Do::Text(f) => { let f = f.clone(); f(self); }
                    Do::Drag(_) => {
                        let h = self.hits.remove(i);
                        if let Do::Drag(mut d) = h.act {
                            SetCapture(self.hwnd);
                            self.drag_id = h.id;
                            d(self, px);
                            self.drag = Some(d);
                        }
                    }
                    Do::Nothing => {}
                }
                self.invalidate();
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN => { self.end_edit(true); return None; }
            WM_LBUTTONUP => { if self.drag.is_some() { ReleaseCapture(); } self.drop_slider(); }
            WM_CAPTURECHANGED => self.drop_slider(),
            WM_MOUSEWHEEL => { self.end_edit(true); self.scroll_to(self.scroll - (w >> 16 & 0xFFFF) as i16 as f32 / 2.0); }
            WM_SIZE => {
                self.end_edit(true);
                if w == SIZE_MINIMIZED as usize { self.canvas = None; }
                if self.kind == Kind::Dock { self.scale = GetDpiForWindow(self.hwnd).max(96) as f32 / 96.0; } // OBS may have moved to another monitor
                self.update_timer();
                self.invalidate();
            }
            WM_SHOWWINDOW => return None,
            WM_ACTIVATE => { self.in_use.store(w & 0xFFFF != 0, SeqCst); return None; }
            WM_TIMER if w == TICK => self.tick(),
            WM_TIMER if w == FRAME => self.frame(),
            WM_HOTKEY => match w { 1 => self.engine.toggle(), 2 => self.engine.set_delay(0), _ => if self.snap.armed.is_some() { self.engine.disarm() } else { self.engine.arm(None) } },
            WM_DPICHANGED => { // moved to a monitor with a different DPI
                self.scale = (w & 0xFFFF) as f32 / 96.0;
                SMALLEST.set((0, 0));
                let r = &*(l as *const RECT);
                SetWindowPos(self.hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                self.canvas = None;
                self.invalidate();
            }
            // The close button, Alt+F4 or the taskbar. When another program or Windows asks, the app really closes.
            WM_SYSCOMMAND => { self.by_user = w & 0xFFF0 == SC_CLOSE as usize; return None; }
            WM_CLOSE => {
                let user = std::mem::take(&mut self.by_user);
                self.end_edit(false);
                let l = if !user || self.quitting || self.kind == Kind::Panel { Later::Quit } else if self.snap.cfg.close_to_tray { Later::Hide } else { self.leave() };
                self.later(l);
            }
            REFRESH => { self.queued.store(false, SeqCst); self.refresh(); }
            REPAINT => self.invalidate(),
            REVEAL => self.later(Later::Reveal),
            QUIT => self.later(Later::Quit),
            RELAUNCH => self.later(Later::Relaunch),
            END_EDIT => if self.editor.as_ref().is_some_and(|e| e.0 as isize == l) { self.end_edit(w != 0); },
            TRAY => match l as u32 { WM_LBUTTONUP => self.later(Later::Reveal), WM_RBUTTONUP => self.later(Later::Menu), _ => {} },
            _ if m == TASKBAR.get() => if self.tray_on { self.tray_on = false; self.tray(true); }, // Explorer restarted
            _ => return None,
        }
        Some(0)
    }

    unsafe fn paint_window(&mut self) {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(self.hwnd, &mut ps);
        // Nothing tells a panel in OBS that it can be seen again, except that it has to paint.
        if self.kind == Kind::Dock && !self.tick_on { self.snap = self.engine.snap(); self.update_timer(); }
        let mut rc: RECT = zeroed();
        GetClientRect(self.hwnd, &mut rc);
        let c = ps.rcPaint;
        if rc.right > 0 && rc.bottom > 0 && c.right > c.left && c.bottom > c.top {
            if !self.canvas.as_ref().is_some_and(|x| x.w == rc.right && x.h == rc.bottom) {
                self.canvas = None;
                let mem = CreateCompatibleDC(dc);
                let mut i: BITMAPINFO = zeroed();
                i.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: rc.right, biHeight: -rc.bottom, biPlanes: 1, biBitCount: 32, ..zeroed() };
                let bmp = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut null_mut(), null_mut(), 0);
                self.canvas = Some(Canvas { dc: mem, bmp, old: SelectObject(mem, bmp), w: rc.right, h: rc.bottom });
            }
            let mem = self.canvas.as_ref().unwrap().dc;
            {
                let p = Painter::new(mem);
                p.clip(r(c.left as f32, c.top as f32, (c.right - c.left) as f32, (c.bottom - c.top) as f32));
                p.clear(theme::MAIN);
                p.scale(self.scale);
                self.hits.clear();
                if self.page != "dashboard" { self.glides.clear(); self.rolls.clear(); } // start from the current state when coming back
                let (w, h) = self.size();
                self.paint(&p, w, h);
            }
            BitBlt(dc, c.left, c.top, c.right - c.left, c.bottom - c.top, mem, c.left, c.top, SRCCOPY);
        }
        EndPaint(self.hwnd, &ps);
        if std::mem::take(&mut self.to_end) { self.scroll_to(99999.0); }
    }

    // ---- refresh: only on change, or once a second while a stream is running and the window can be seen ----

    pub fn refresh(&mut self) {
        self.snap = self.engine.snap();
        self.update_timer();
        if self.showing() { self.invalidate(); }
    }

    fn update_timer(&mut self) {
        let want = self.showing() && (self.snap.state != "offline" || !self.toast.is_empty());
        if want == self.tick_on { return; }
        self.tick_on = want;
        unsafe { if want { SetTimer(self.hwnd, TICK, 1000, None); } else { KillTimer(self.hwnd, TICK); } }
    }

    fn tick(&mut self) {
        let seen = |s: &Snapshot| (s.keyframe_gap, s.bitrate_limit, s.armed_in, s.buffered.min(if s.cfg.mode == "instant" { s.cfg.buffer_seconds } else { 0 }));
        let before = seen(&self.snap);
        self.snap = self.engine.snap();
        if !self.toast.is_empty() && now() > self.toast_until { self.toast.clear(); self.invalidate(); }
        else if self.snap.state == "buffering" || self.page == "settings" || self.kind == Kind::Dock && !self.toast.is_empty() || self.page == "dashboard" && before != seen(&self.snap) { self.invalidate(); }
        else if self.kind != Kind::Dock {
            let ((w, h), k) = (self.size(), self.scale);
            unsafe { InvalidateRect(self.hwnd, &RECT { left: 0, top: ((h - BAR) * k) as i32, right: (w * k).ceil() as i32, bottom: (h * k).ceil() as i32 }, 0); }
        }
        self.update_timer();
    }

    pub fn say(&mut self, s: &str) { self.toast = s.into(); self.toast_until = now() + 2500; self.invalidate(); self.update_timer(); }

    // ---- changes ----

    pub fn change(&mut self, kv: &[(&str, Value)]) -> bool {
        let mut d = Obj::new();
        for (k, v) in kv { d.set(k, v.clone()); }
        let r = self.engine.apply(&d);
        self.snap = self.engine.snap();
        if let Err(e) = &r { let e = self.problem_text(e); self.say(&e); }
        r.is_ok()
    }
    pub fn set(&mut self, k: &str, v: impl Into<Value>) { self.change(&[("op", "set".into()), (k, v.into())]); }

    pub fn set_value(&mut self, s: i32) {
        if self.snap.armed.is_some() { self.engine.arm(Some(s)); return self.refresh(); }
        let s = s.clamp(self.snap.cfg.stream_lag + 1, MAX_DELAY);
        if self.snap.target > 0 { self.engine.set_delay(s); } else { self.engine.set_last_delay(s); }
        self.refresh();
    }

    pub fn copy(&mut self, s: &str) {
        let m = if win::copy_text(s) { self.t("Copied", "Copié") } else { self.t("The clipboard is busy. Try again.", "Le presse-papiers est occupé. Réessayez.") };
        self.say(m);
    }

    pub fn apply_hotkeys(&mut self) {
        unsafe {
            // Ctrl+Alt is AltGr, so no letter that types something with it: Ctrl+Alt+L would block the Polish l with stroke.
            const KEYS: [u8; 3] = [b'D', b'B', b'R'];
            if self.hotkeys_on { for i in 1..=3 { UnregisterHotKey(self.hwnd, i); } }
            self.hotkeys_on = self.snap.cfg.hotkeys;
            self.hotkey_failed = false;
            if !self.hotkeys_on { return; }
            let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            for (i, k) in KEYS.iter().enumerate() { self.hotkey_failed |= RegisterHotKey(self.hwnd, i as i32 + 1, keys, *k as u32) == 0; }
        }
    }

    fn tray(&mut self, on: bool) {
        if on == self.tray_on { return; }
        self.tray_on = on;
        unsafe {
            let mut d: NOTIFYICONDATAW = zeroed();
            d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            d.hWnd = self.hwnd;
            d.uID = 1;
            d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            d.uCallbackMessage = TRAY;
            d.hIcon = GetClassLongPtrW(self.hwnd, GCLP_HICONSM) as HICON;
            for (a, b) in d.szTip.iter_mut().zip(wide("VantixDelay")) { *a = b; }
            Shell_NotifyIconW(if on { NIM_ADD } else { NIM_DELETE }, &d);
        }
    }

    // ---- input ----

    pub fn on(&mut self, r: Rect, id: impl Into<String>, f: impl Fn(&mut App) + 'static) { self.hits.push(Hit { r, id: id.into(), act: Do::Click(Rc::new(f)) }); }
    pub fn hit(&mut self, r: Rect, id: impl Into<String>, act: Do) { self.hits.push(Hit { r, id: id.into(), act }); }

    fn drop_slider(&mut self) {
        if self.drag_id.is_empty() { return; }
        self.drag = None;
        self.drag_id.clear();
        self.invalidate();
    }

    pub fn scroll_to(&mut self, v: f32) {
        self.scroll = v.min((self.bottom - self.size().1 + BAR + 24.0).max(0.0)).max(0.0);
        self.invalidate();
    }

    /// Puts a text box over a field. `done` gets the text unless Escape was pressed.
    pub fn edit(&mut self, r: Rect, value: &str, secret: bool, center: bool, done: Done) {
        self.end_edit(true);
        let k = self.scale;
        unsafe {
            let font = CreateFontW(-(14.0 * k).round() as i32, 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr());
            let dc = GetDC(self.hwnd);
            let old = SelectObject(dc, font);
            let mut t: TEXTMETRICW = zeroed();
            GetTextMetricsW(dc, &mut t);
            SelectObject(dc, old);
            ReleaseDC(self.hwnd, dc);
            let h = t.tmHeight;
            let style = WS_CHILD | WS_VISIBLE | (ES_AUTOHSCROLL | if secret { ES_PASSWORD } else { 0 } | if center { ES_CENTER } else { 0 }) as u32;
            let e = CreateWindowExW(WS_EX_NOPARENTNOTIFY, wide("EDIT").as_ptr(), wide(value).as_ptr(), style, (r.x * k) as i32, ((r.y + r.h / 2.0) * k) as i32 - h / 2, (r.w * k) as i32, h,
                self.hwnd, null_mut(), GetModuleHandleW(null()), null());
            if e.is_null() { DeleteObject(font); return; }
            SendMessageW(e, WM_SETFONT, font as usize, 1);
            SetWindowSubclass(e, Some(edit_keys), 1, 0);
            self.editor = Some((e, font, done));
            EDIT.set(e);
            SetFocus(e);
            SendMessageW(e, EM_SETSEL, 0, -1);
        }
    }

    pub fn end_edit(&mut self, save: bool) {
        let Some((e, font, done)) = self.editor.take() else { return };
        EDIT.set(null_mut());
        let mut b = vec![0u16; unsafe { GetWindowTextLengthW(e) } as usize + 1];
        unsafe {
            let n = GetWindowTextW(e, b.as_mut_ptr(), b.len() as i32);
            b.truncate(n as usize);
            if GetFocus() == e { SetFocus(self.hwnd); }
            DestroyWindow(e);
            DeleteObject(font);
        }
        if save { done(self, String::from_utf16_lossy(&b)); }
        self.invalidate();
    }

    // ---- motion: the timer below runs only while something on the dashboard is changing ----

    fn frame(&mut self) {
        if now() > self.moving_until || !self.showing() { self.frame_on = false; unsafe { KillTimer(self.hwnd, FRAME); } }
        if !self.showing() { return; }
        if self.kind == Kind::Dock { return self.invalidate(); }
        // Everything between the two bars.
        let ((w, h), k) = (self.size(), self.scale);
        unsafe { InvalidateRect(self.hwnd, &RECT { left: 0, top: (TOP * k) as i32, right: (w * k).ceil() as i32, bottom: ((h - BAR) * k) as i32 }, 0); }
    }

    /// Starts the motion, unless animations are turned off in Windows.
    fn animate(&mut self) -> bool {
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(SPI_GETUIEFFECTS, 0, &mut on as *mut i32 as _, 0); }
        if on == 0 { return false; }
        self.moving_until = now() + GLIDE + 30;
        if !self.frame_on { self.frame_on = true; unsafe { SetTimer(self.hwnd, FRAME, 15, None); } }
        true
    }

    /// Moves a value to its new target instead of jumping. A change on the way continues from where it is.
    pub fn glide(&mut self, key: &str, target: f32) -> f32 {
        let g = self.glides.entry(key.into()).or_insert(Glide { from: target, to: target, at: -GLIDE });
        let v = g.from + (g.to - g.from) * settle(g.at);
        if g.to == target { return if g.from == target { target } else { v }; }
        *g = Glide { from: v, to: target, at: now() };
        if self.animate() { return v; }
        self.glides.insert(key.into(), Glide { from: target, to: target, at: -GLIDE });
        target
    }

    /// Changes a text by rolling the old one out and the new one in. Returns what to draw: text, opacity and offset (-1 to 1).
    pub fn rolling(&mut self, key: &str, text: &str, up: bool) -> Vec<(String, f32, f32)> {
        let l = self.rolls.entry(key.into()).or_insert_with(|| Roll { old: None, text: text.into(), at: -GLIDE, up });
        if l.text != text {
            *l = Roll { old: Some(std::mem::replace(&mut l.text, text.into())), text: text.into(), at: now(), up };
            if !self.animate() { if let Some(l) = self.rolls.get_mut(key) { l.at = -GLIDE; } }
        }
        let l = &self.rolls[key];
        let (t, way) = (settle(l.at), if l.up { 1.0 } else { -1.0 });
        let mut out = Vec::new();
        if let (true, Some(o)) = (t < 1.0, &l.old) { out.push((o.clone(), 1.0 - t * 1.6, -t * way)); }
        out.push((text.into(), t, (1.0 - t) * way));
        out
    }

    /// Changes a rolling text at once.
    pub fn retext(&mut self, key: &str, text: &str) { if let Some(l) = self.rolls.get_mut(key) { l.text = text.into(); } }

    pub fn save_plugin(&mut self) {
        let test = paths::env("DOWNLOADS").map(std::path::PathBuf::from);
        let real = test.is_none();
        let file = test.or_else(win::downloads).map(|d| d.join(deck::FILE));
        self.plugin = match file {
            Some(f) if deck::save(&f).is_ok() => {
                let known = win::opens(".streamDeckPlugin");
                // With the Stream Deck software installed, opening the file makes it ask to install the plugin.
                if real { if known { win::open(&f.to_string_lossy()); } else { win::open_with("explorer.exe", &format!("/select,\"{}\"", f.display()), 1); } }
                if known { "open" } else { "ok" }
            }
            _ => "failed",
        };
        self.invalidate();
    }
}

/// 0 to 1, fast at first and then settling softly.
fn settle(since: i64) -> f32 {
    let t = 1.0 - ((now() - since) as f32 / GLIDE as f32).min(1.0);
    1.0 - t * t * t * t
}
