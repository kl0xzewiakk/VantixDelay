//! The few places that talk to Windows directly.
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::{AsRawSocket, FromRawSocket};
use std::path::{Path, PathBuf};
use std::{io, ptr};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Networking::WinSock::*;
use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows_sys::Win32::System::Console::*;

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

/// Listens on this PC only, and refuses to share the port with another program.
pub fn listen(port: u16, backlog: i32) -> io::Result<TcpListener> {
    unsafe {
        let mut d: WSADATA = std::mem::zeroed();
        WSAStartup(0x202, &mut d);
        let s = WSASocketW(AF_INET as i32, SOCK_STREAM, IPPROTO_TCP, ptr::null(), 0, WSA_FLAG_OVERLAPPED | WSA_FLAG_NO_HANDLE_INHERIT);
        if s == INVALID_SOCKET { return Err(io::Error::last_os_error()); }
        let l = TcpListener::from_raw_socket(s as _); // closes the socket on every path below
        let on = 1i32;
        let mut a: SOCKADDR_IN = std::mem::zeroed();
        a.sin_family = AF_INET;
        a.sin_port = port.to_be();
        a.sin_addr.S_un.S_addr = u32::from_ne_bytes([127, 0, 0, 1]);
        if setsockopt(s, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &on as *const i32 as _, 4) != 0
            || bind(s, &a as *const SOCKADDR_IN as _, std::mem::size_of::<SOCKADDR_IN>() as i32) != 0
            || self::WinListen(s, backlog) != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(l)
    }
}
use windows_sys::Win32::Networking::WinSock::listen as WinListen;

pub fn receive_buffer(t: &TcpStream, bytes: i32) {
    unsafe { setsockopt(t.as_raw_socket() as _, SOL_SOCKET, SO_RCVBUF, &bytes as *const i32 as _, 4); }
}

/// Bytes that can be read right now without waiting.
pub fn available(t: &TcpStream) -> usize {
    let mut n = 0u32;
    unsafe { ioctlsocket(t.as_raw_socket() as _, FIONREAD, &mut n); }
    n as usize
}

/// Encrypts or decrypts with the Windows account of this user, as the .NET version did.
fn dpapi(data: &[u8], entropy: &[u8], protect: bool) -> Option<Vec<u8>> {
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
    let (i, e) = (blob(data), blob(entropy));
    let mut o = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
    unsafe {
        let ok = if protect { CryptProtectData(&i, ptr::null(), &e, ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut o) }
            else { CryptUnprotectData(&i, ptr::null_mut(), &e, ptr::null(), ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut o) };
        if ok == 0 || o.pbData.is_null() { return None; }
        let r = std::slice::from_raw_parts(o.pbData, o.cbData as usize).to_vec();
        LocalFree(o.pbData as _);
        Some(r)
    }
}
pub fn protect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> { dpapi(data, entropy, true) }
pub fn unprotect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> { dpapi(data, entropy, false) }

/// Runs `f` when the user presses Ctrl+C or closes the console.
pub fn on_ctrl_c(f: fn()) {
    static F: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();
    unsafe extern "system" fn handler(_: u32) -> i32 { if let Some(f) = F.get() { f(); } 1 }
    let _ = F.set(f);
    unsafe { SetConsoleCtrlHandler(Some(handler), 1); }
}

/// Reads one line from the console without showing it.
pub fn read_hidden() -> io::Result<String> {
    let mut s = String::new();
    unsafe {
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0;
        GetConsoleMode(h, &mut mode);
        SetConsoleMode(h, (mode & !ENABLE_ECHO_INPUT) | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT);
        let r = io::stdin().read_line(&mut s);
        SetConsoleMode(h, mode);
        r?;
    }
    Ok(s.trim_end_matches(['\r', '\n']).to_string())
}

pub fn local_time() -> String {
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
}

pub fn running(exe: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE { return false; }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let (mut found, mut more) = (false, Process32FirstW(h, &mut e) != 0);
        while more && !found {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            found = String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case(exe);
            more = Process32NextW(h, &mut e) != 0;
        }
        CloseHandle(h);
        found
    }
}

/// Keeps the PC from going to sleep for as long as the calling thread runs.
pub fn stay_awake() {
    use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED); }
}

/// The language of the window on a PC where VantixDelay is new.
pub fn language() -> &'static str {
    match unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF { 0x15 => "pl", 0x0C => "fr", _ => "en" }
}

/// Opens a program or a web page the way a double click does.
pub fn open(target: &str) -> bool { open_with(target, "", 1) }

pub fn open_with(target: &str, args: &str, show: i32) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    unsafe { ShellExecuteW(ptr::null_mut(), ptr::null(), wide(target).as_ptr(), wide(args).as_ptr(), ptr::null(), show) as usize > 32 }
}

fn wide_path(p: &Path) -> Vec<u16> { use std::os::windows::ffi::OsStrExt; p.as_os_str().encode_wide().chain(Some(0)).collect() }

/// The first three numbers of a program's file version.
pub fn file_version(p: &Path) -> Option<[u16; 3]> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let f = wide_path(p);
    unsafe {
        let n = GetFileVersionInfoSizeW(f.as_ptr(), &mut 0);
        if n == 0 { return None; }
        let mut d = vec![0u32; n as usize / 4 + 1];
        let (mut v, mut len) = (ptr::null_mut(), 0);
        if GetFileVersionInfoW(f.as_ptr(), 0, n, d.as_mut_ptr() as _) == 0 || VerQueryValueW(d.as_ptr() as _, wide("\\").as_ptr(), &mut v, &mut len) == 0 { return None; }
        if (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>() { return None; }
        let i = &*(v as *const VS_FIXEDFILEINFO);
        Some([(i.dwFileVersionMS >> 16) as u16, i.dwFileVersionMS as u16, (i.dwFileVersionLS >> 16) as u16])
    }
}

pub fn sha256(d: &[u8]) -> [u8; 32] {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut h = [0; 32];
    let r = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, ptr::null(), 0, d.as_ptr(), d.len() as u32, h.as_mut_ptr(), 32) };
    assert_eq!(r, 0, "SHA-256 is part of Windows");
    h
}

struct Web(*mut core::ffi::c_void);
impl Drop for Web { fn drop(&mut self) { unsafe { windows_sys::Win32::Networking::WinHttp::WinHttpCloseHandle(self.0); } } }

/// Downloads a web address through Windows, with its proxy settings and certificate checks.
pub fn download(url: &str, max: usize) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::*;
    let (secure, rest) = match url.split_once("://") { Some(("https", r)) => (true, r), Some(("http", r)) => (false, r), _ => return Err("Bad address".into()) };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (host, port) = host.split_once(':').map_or((host, if secure { 443 } else { 80 }), |(h, p)| (h, p.parse().unwrap_or(0)));
    let ok = |h: *mut core::ffi::c_void| if h.is_null() { Err(io::Error::last_os_error().to_string()) } else { Ok(Web(h)) };
    let yes = |b: i32| if b == 0 { Err(io::Error::last_os_error().to_string()) } else { Ok(()) };
    unsafe {
        let s = ok(WinHttpOpen(wide("VantixDelay").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, ptr::null(), ptr::null(), 0))?;
        yes(WinHttpSetTimeouts(s.0, 20000, 20000, 20000, 20000))?;
        let c = ok(WinHttpConnect(s.0, wide(host).as_ptr(), port, 0))?;
        let q = ok(WinHttpOpenRequest(c.0, wide("GET").as_ptr(), wide(path).as_ptr(), ptr::null(), ptr::null(), ptr::null(), if secure { WINHTTP_FLAG_SECURE } else { 0 }))?;
        yes(WinHttpSendRequest(q.0, ptr::null(), 0, ptr::null(), 0, 0, 0))?;
        yes(WinHttpReceiveResponse(q.0, ptr::null_mut()))?;
        let (mut code, mut n) = (0u32, 4u32);
        yes(WinHttpQueryHeaders(q.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, ptr::null(), &mut code as *mut u32 as _, &mut n, ptr::null_mut()))?;
        if code != 200 { return Err(format!("The server answered {code}")); }
        let (mut all, mut b) = (Vec::new(), vec![0u8; 16384]);
        loop {
            yes(WinHttpReadData(q.0, b.as_mut_ptr() as _, b.len() as u32, &mut n))?;
            if n == 0 { return Ok(all); }
            all.extend(&b[..n as usize]);
            if all.len() > max { return Err("Download is too large".into()); }
        }
    }
}

// ---- Start menu shortcuts, through the shell's own COM object ----

type Unknown = *mut core::ffi::c_void;
/// The function at one position of a COM object's table.
unsafe fn method<F: Copy>(o: Unknown, i: usize) -> F { std::mem::transmute_copy::<*const (), F>(&*(*(o as *const *const *const ())).add(i)) }
struct Com(Unknown);
impl Drop for Com { fn drop(&mut self) { unsafe { method::<unsafe extern "system" fn(Unknown) -> u32>(self.0, 2)(self.0); } } }

/// IShellLinkW and its IPersistFile.
unsafe fn link() -> Option<(Com, Com)> {
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::*;
    const fn id(a: u32, b: u16) -> GUID { GUID { data1: a, data2: b, data3: 0, data4: [0xC0, 0, 0, 0, 0, 0, 0, 0x46] } }
    CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32);
    let (mut l, mut f) = (ptr::null_mut(), ptr::null_mut());
    if CoCreateInstance(&id(0x00021401, 0), ptr::null_mut(), CLSCTX_INPROC_SERVER, &id(0x000214F9, 0), &mut l) < 0 { return None; }
    let l = Com(l);
    if method::<unsafe extern "system" fn(Unknown, *const GUID, *mut Unknown) -> i32>(l.0, 0)(l.0, &id(0x0000010B, 0), &mut f) < 0 { return None; }
    Some((l, Com(f)))
}

pub fn shortcut_target(p: &Path) -> Option<String> {
    unsafe {
        let (l, f) = link()?;
        if method::<unsafe extern "system" fn(Unknown, *const u16, u32) -> i32>(f.0, 5)(f.0, wide_path(p).as_ptr(), 0) < 0 { return None; }
        let mut b = [0u16; 1024];
        if method::<unsafe extern "system" fn(Unknown, *mut u16, i32, Unknown, u32) -> i32>(l.0, 3)(l.0, b.as_mut_ptr(), 1024, ptr::null_mut(), 0) != 0 { return None; }
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))
    }
}

pub fn make_shortcut(p: &Path, target: &Path, dir: &Path) -> bool {
    type Set = unsafe extern "system" fn(Unknown, *const u16) -> i32;
    unsafe {
        let Some((l, f)) = link() else { return false };
        method::<Set>(l.0, 20)(l.0, wide_path(target).as_ptr()) >= 0
            && method::<Set>(l.0, 9)(l.0, wide_path(dir).as_ptr()) >= 0
            && method::<unsafe extern "system" fn(Unknown, *const u16, i32) -> i32>(f.0, 6)(f.0, wide_path(p).as_ptr(), 1) >= 0
    }
}

// ---- for the window ----

/// Private memory in MB and processor time in seconds, as shown in Settings.
pub fn usage() -> (usize, f64) {
    use windows_sys::Win32::System::ProcessStatus::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as _, std::mem::size_of_val(&m) as u32);
        let mut t = [std::mem::zeroed(); 4];
        let [a, b, k, u] = &mut t;
        GetProcessTimes(GetCurrentProcess(), a, b, k, u);
        let s = |f: &windows_sys::Win32::Foundation::FILETIME| ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as f64 / 1e7;
        (m.PrivateUsage >> 20, s(k) + s(u))
    }
}

pub fn copy_text(s: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    let w = wide(s);
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 { return false; }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        let mut ok = false;
        if !h.is_null() {
            let p = GlobalLock(h);
            if !p.is_null() { ptr::copy_nonoverlapping(w.as_ptr(), p as _, w.len()); GlobalUnlock(h); ok = !SetClipboardData(13, h).is_null(); }
            if !ok { GlobalFree(h); }
        }
        CloseClipboard();
        ok
    }
}

pub fn downloads() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    unsafe {
        let mut p = ptr::null_mut();
        let r = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, ptr::null_mut(), &mut p);
        let s = (r >= 0).then(|| std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, (0..).take_while(|i| *p.add(*i) != 0).count())).into());
        windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
        s
    }
}

// ---- start with Windows: one value in the user's own Run key ----

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
fn run_name() -> Vec<u16> { wide(if crate::paths::env("HOME").is_some() { "VantixDelay test" } else { "VantixDelay" }) }
fn run_command() -> String { format!("\"{}\" --tray", crate::paths::window_exe().display()) }

/// True when Windows starts this copy of the app.
pub fn autostart() -> bool {
    use windows_sys::Win32::System::Registry::*;
    let (mut b, mut n) = ([0u16; 1024], 2048u32);
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), run_name().as_ptr(), RRF_RT_REG_SZ, ptr::null_mut(), b.as_mut_ptr() as _, &mut n) } == 0;
    ok && String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]).eq_ignore_ascii_case(&run_command())
}

pub fn set_autostart(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::*;
    let c = wide(&run_command());
    unsafe {
        if on { RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), run_name().as_ptr(), REG_SZ, c.as_ptr() as _, c.len() as u32 * 2) == 0 }
        else { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), run_name().as_ptr()) == 0 }
    }
}

/// Whether some program opens files with this extension.
pub fn opens(ext: &str) -> bool {
    use windows_sys::Win32::System::Registry::*;
    unsafe {
        let mut k = ptr::null_mut();
        let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, wide(ext).as_ptr(), 0, KEY_READ, &mut k) == 0;
        if ok { RegCloseKey(k); }
        ok
    }
}
