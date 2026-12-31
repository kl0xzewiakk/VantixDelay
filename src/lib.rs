//! VantixDelay's engine: takes the stream from OBS, holds it back and sends it on.
pub mod art;
pub mod buffer;
pub mod cli;
pub mod config;
pub mod deck;
pub mod engine;
pub mod gdi;
pub mod http;
pub mod json;
pub mod obsvod;
pub mod output;
pub mod pages;
pub mod paths;
pub mod polish;
pub mod rtmp;
pub mod ui;
pub mod update;
pub mod win;
pub mod zip;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What OBS sends when the real key is saved in VantixDelay. Not a secret: only this PC can connect.
pub const LOCAL_KEY: &str = "vantixdelay-local-key";
/// The same from when the app was called LightDelay; it is still saved in people's OBS.
pub const OLD_LOCAL_KEY: &str = "lightdelay-local-key";

pub const DESIGNER: &str = "https://www.vantixfps.pl";
pub const REPO: &str = "https://github.com/kl0xzewiakk/VantixDelay";

/// Set when this library runs inside OBS as a plugin instead of as the app.
pub struct Plugin {
    pub version: &'static str,
    pub repo: &'static str,
    /// Where its releases are listed, and how their zip files start.
    pub releases: &'static str,
    pub zip: &'static str,
    /// Name in the zip, and where that file belongs.
    pub files: Vec<(&'static str, std::path::PathBuf)>,
    pub home: std::path::PathBuf,
    /// Puts the overlay into the scene that is open in OBS.
    pub add_overlay: fn() -> Result<(), String>,
}
static PLUGIN: OnceLock<Plugin> = OnceLock::new();
/// Call this once, before anything else here.
pub fn embed(p: Plugin) { let _ = PLUGIN.set(p); }
pub fn plugin() -> Option<&'static Plugin> { PLUGIN.get() }
pub fn version() -> &'static str { plugin().map_or(VERSION, |p| p.version) }
pub fn repo() -> &'static str { plugin().map_or(REPO, |p| p.repo) }

use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Locks even after another thread panicked: one broken connection must not take the stream down.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Milliseconds since the program started.
pub fn now() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// Wakes one waiting thread, once per signal.
pub struct Event(Mutex<bool>, Condvar);

impl Event {
    pub fn new(set: bool) -> Self {
        Event(Mutex::new(set), Condvar::new())
    }
    pub fn set(&self) {
        *lock(&self.0) = true;
        self.1.notify_one();
    }
    /// True when signalled, false after `ms`.
    pub fn wait(&self, ms: i64) -> bool {
        let g = lock(&self.0);
        let (mut g, _) = self.1.wait_timeout_while(g, Duration::from_millis(ms.max(0) as u64), |s| !*s).unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *g)
    }
}

pub fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    // Without a thread there is nothing useful to do with one connection; the rest keeps running.
    let _ = std::thread::Builder::new().name(name.into()).stack_size(256 * 1024).spawn(f);
}
