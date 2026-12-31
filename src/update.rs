//! Installs new GitHub releases by itself. It does nothing at all while a stream is running, while a delayed ending is
//! still playing out, or while a delay is set for the next stream.
use crate::engine::Engine;
use crate::json::{parse_object, Value};
use crate::paths::{self, parse_version};
use crate::{lock, now, spawn, win, zip, Event};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use std::path::PathBuf;

const API: &str = "https://api.github.com/repos/kl0xzewiakk/VantixDelay/releases/latest";
const FILES: [&str; 2] = ["VantixDelay.exe", "vdelay.exe"];
const PERIOD: i64 = 6 * 3600 * 1000;
const NEVER: i64 = i64::MAX;

pub struct Hooks {
    /// False while someone is using the window.
    pub ready: Box<dyn Fn() -> bool + Send + Sync>,
    pub restart: Box<dyn Fn() + Send + Sync>,
    pub changed: Box<dyn Fn() + Send + Sync>,
}

pub struct Updater {
    engine: Arc<Engine>,
    hooks: Hooks,
    api: String,
    first: i64,
    retry: i64,
    grace: i64,
    due: AtomicI64,
    wake: Event,
    asked: AtomicBool,
    /// The Update button asked for the install, so an open window is no reason to wait.
    wanted: AtomicBool,
    shown: Mutex<(&'static str, String)>,
}

struct Release { version: String, url: String, digest: String }
type R<T> = Result<T, String>;

impl Updater {
    pub fn new(engine: Arc<Engine>, hooks: Hooks) -> Arc<Self> {
        // For the tests. Only this PC is accepted, so the variable cannot redirect updates elsewhere.
        let test = paths::env("UPDATE_URL").filter(|u| u.starts_with("http://127.0.0.1:"));
        let (first, retry, grace) = if test.is_some() { (3000, 1000, 2000) } else { (10000, 60000, 60000) };
        Arc::new(Updater {
            engine, hooks, api: test.unwrap_or_else(|| crate::plugin().map_or(API, |p| p.releases).into()), first, retry, grace, due: NEVER.into(), wake: Event::new(false),
            asked: false.into(), wanted: false.into(), shown: Mutex::new(("", String::new())),
        })
    }

    pub fn start(self: &Arc<Self>) {
        // One still closing is removed next time.
        for (f, _) in targets() { let _ = fs::remove_file(old(&f)); }
        self.due.store(now() + self.first, SeqCst);
        let u = self.clone();
        spawn("update", move || {
            let mut staged = None;
            loop {
                let wait = u.due.load(SeqCst).saturating_sub(now());
                if wait > 0 { u.wake.wait(wait.min(PERIOD)); continue; }
                u.due.store(NEVER, SeqCst);
                let Some(next) = u.tick(&mut staged) else { return };
                u.due.fetch_min(now() + next, SeqCst); // a press of the button meanwhile comes first
            }
        });
    }

    fn at(&self, ms: i64) { self.due.fetch_min(now() + ms, SeqCst); self.wake.set(); }

    /// Checks soon, for example after the setting was switched on.
    pub fn poke(&self) { self.at(1000); }

    /// What the Settings page shows: "", checking, latest, available, waiting, installing or failed, and the version found.
    pub fn status(&self) -> (&'static str, String) { lock(&self.shown).clone() }
    fn say(&self, s: &'static str) { lock(&self.shown).0 = s; (self.hooks.changed)(); }

    /// The button in Settings. The first press only checks; when that finds a version, the button installs it.
    /// A stream is never interrupted: the update waits until it is over.
    pub fn check_now(&self) {
        let s = self.status().0;
        if ["checking", "installing", "restart"].contains(&s) { return; }
        if s == "available" { self.wanted.store(true, SeqCst); }
        self.asked.store(true, SeqCst);
        self.say(if self.wanted.load(SeqCst) { "installing" } else { "checking" });
        self.at(0);
    }

    /// Returns when to look again, or None when the new version takes over.
    fn tick(&self, staged: &mut Option<String>) -> Option<i64> {
        let asked = self.asked.swap(false, SeqCst);
        match self.step(asked, staged) {
            Ok(next) => next,
            Err(_) => { // offline, read-only folder, bad download: keep running, try again later
                *staged = None;
                if asked || self.wanted.load(SeqCst) || self.status().0 == "installing" { self.say("failed"); }
                self.wanted.store(false, SeqCst);
                Some(PERIOD)
            }
        }
    }

    fn step(&self, asked: bool, staged: &mut Option<String>) -> R<Option<i64>> {
        let wanted = || self.wanted.load(SeqCst);
        let install = wanted() || self.engine.auto_update() && !asked;
        if asked && (!install || !self.engine.idle_for(0)) {
            let r = self.newest()?;
            lock(&self.shown).1 = r.as_ref().map_or(String::new(), |r| r.version.clone());
            if r.is_none() { self.wanted.store(false, SeqCst); }
            self.say(if r.is_none() { "latest" } else if install { "waiting" } else { "available" });
            return Ok(Some(if r.is_some() && (install || self.engine.auto_update()) { self.retry } else { PERIOD }));
        }
        if !install { return Ok(Some(PERIOD)); }
        if !asked && !self.engine.idle_for(self.grace) { return Ok(Some(self.retry)); }
        if staged.is_none() || asked { *staged = self.download()?; }
        lock(&self.shown).1 = staged.clone().unwrap_or_default();
        if staged.is_none() {
            self.wanted.store(false, SeqCst);
            if asked { self.say("latest"); }
            return Ok(Some(PERIOD));
        }
        if (wanted() || (self.hooks.ready)()) && self.engine.hold_for_update(if asked { 0 } else { self.grace }) {
            self.say("installing");
            if let Err(e) = put_in_place() { self.engine.release_hold(); return Err(e); }
            if crate::plugin().is_some() { // OBS keeps running with the version it has loaded
                self.engine.release_hold();
                self.say("restart");
                return Ok(None);
            }
            (self.hooks.restart)();
            return Ok(None);
        }
        if wanted() { self.say("waiting"); } // otherwise the Update button stays
        Ok(Some(self.retry))
    }

    /// The latest release when it is newer than this copy.
    fn newest(&self) -> R<Option<Release>> {
        let rel = parse_object(&String::from_utf8_lossy(&win::download(&self.api, 1 << 20)?))?;
        let Some(v) = parse_version(rel.str("tag_name", "").trim_start_matches('v')) else { return Ok(None) };
        if v <= parse_version(crate::version()).unwrap_or_default() { return Ok(None); }
        let version = format!("{}.{}.{}", v[0], v[1], v[2]);
        let Some(Value::List(l)) = rel.get("assets") else { return Ok(None) };
        Ok(l.iter().find_map(|a| match a {
            Value::Obj(a) if a.str("name", "") == format!("{}-{version}-win64.zip", crate::plugin().map_or("VantixDelay", |p| p.zip)) =>
                Some(Release { version: version.clone(), url: a.str("browser_download_url", "").into(), digest: a.str("digest", "").into() }),
            _ => None,
        }))
    }

    /// Fetches and verifies a newer release. Returns its version.
    fn download(&self) -> R<Option<String>> {
        let Some(r) = self.newest()? else { return Ok(None) };
        let z = win::download(&r.url, 50 << 20)?;
        let hash: String = win::sha256(&z).iter().map(|b| format!("{b:02x}")).collect();
        if !format!("sha256:{hash}").eq_ignore_ascii_case(&r.digest) { return Err("Checksum mismatch".into()); }
        fs::create_dir_all(staging()).map_err(|e| e.to_string())?;
        for f in crate::plugin().map_or(FILES.to_vec(), |p| p.files.iter().map(|f| f.0).collect()) {
            let d = zip::read(&z, f, 50 << 20).ok_or(format!("{f} is missing from the release"))?;
            let to = staged_file(f);
            fs::write(&to, d).map_err(|e| e.to_string())?;
            // A release whose files carry another version would update itself forever.
            if win::file_version(&to) != parse_version(&r.version) { return Err("The release contains the wrong version".into()); }
        }
        Ok(Some(r.version))
    }
}

fn staging() -> PathBuf { paths::home().join("update") }
fn staged_file(f: &str) -> PathBuf { staging().join(f.rsplit('/').next().unwrap_or(f)) }
fn old(f: &std::path::Path) -> PathBuf { let mut o = f.as_os_str().to_owned(); o.push(".old"); o.into() }
/// The files an update replaces, each with its name in the release.
fn targets() -> Vec<(PathBuf, &'static str)> {
    if let Some(p) = crate::plugin() { return p.files.iter().map(|(from, to)| (to.clone(), *from)).collect(); }
    paths::targets().into_iter().map(|(f, from)| (paths::dir().join(f), from)).collect()
}

/// Windows lets a running exe be renamed but not overwritten. Puts everything back if any step fails.
fn put_in_place() -> R<()> {
    let mut done = Vec::new();
    let mut all = || -> std::io::Result<()> {
        for (cur, from) in targets() {
            let old = old(&cur);
            if old.exists() { fs::remove_file(&old)?; }
            if cur.exists() { fs::rename(&cur, &old)?; }
            done.push((cur.clone(), old));
            fs::copy(staged_file(from), cur)?;
        }
        Ok(())
    };
    if let Err(e) = all() {
        for (cur, old) in done { if old.exists() { let _ = fs::remove_file(&cur); let _ = fs::rename(&old, &cur); } }
        return Err(e.to_string());
    }
    let _ = fs::remove_dir_all(staging());
    Ok(())
}
