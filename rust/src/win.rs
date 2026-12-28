//! The few places that talk to Windows directly.
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::{AsRawSocket, FromRawSocket};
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

/// Opens a program or a web page the way a double click does.
pub fn open(target: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    unsafe { ShellExecuteW(ptr::null_mut(), ptr::null(), wide(target).as_ptr(), ptr::null(), ptr::null(), 1) as usize > 32 }
}
