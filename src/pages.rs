//! What every page of the window looks like, in design units of 1/96 inch.
use crate::art::{accent, pill, At};
use crate::config::{default_name, ACCENTS, MAIN as FROM_OBS, PLATFORMS, POSITIONS, SIZES, THEMES};
use crate::engine::DestStatus;
use crate::gdi::{icons::*, theme::*, *};
use crate::ui::{App, Do, Done, Kind, Later, BAR, TOP};
use crate::{obsvod, paths, version, win, LOCAL_KEY};
use std::rc::Rc;
use W::*;

const DOTS: &str = "••••••••••••";
/// How tall the dashboard is, without the platforms at the bottom.
const BOARD: f32 = 478.0;

fn mark(p: &Painter, platform: &str, cx: f32, cy: f32, size: f32, c: Color) {
    let i = icons::platform(platform);
    p.icon(i.unwrap_or(GLOBE), cx, cy, size, c, i.is_some());
}

/// Where a page's content starts and how wide it is.
fn column(w: f32) -> (f32, f32) { let bw = (w - 80.0).min(760.0); ((w - bw) / 2.0, bw) }

fn armed_label(n: i32) -> String { if n == 0 { "ARM LIVE".into() } else { format!("ARM {n}s") } }

fn section(p: &Painter, t: &str, y: f32, w: f32) { p.text(t, column(w).0, y, 15.0, Semi, TEXT); }
fn card(p: &Painter, title: &str, x: f32, y: f32, w: f32, h: f32) {
    p.round_box(r(x, y, w, h), 14.0, CARD, NONE);
    p.text(title, x + 14.0, y + 18.0, 12.5, Semi, MUTE);
}

impl App {
    fn is_hot(&self, id: &str) -> bool { self.hot == id }

    pub fn paint(&mut self, p: &Painter, w: f32, h: f32) {
        if self.kind == Kind::Dock { return self.dock(p, w, h); }
        let st = p.save();
        p.clip(r(0.0, TOP, w, h - TOP - BAR));
        match self.page {
            "dashboard" => self.dashboard(p, w, h),
            "multi" => self.multi(p, w),
            "overlay" => self.overlay(p, w),
            "deck" => self.deck(p, w),
            "setup" => self.setup(p, w),
            "help" => self.help(p, w),
            _ => self.settings(p, w),
        }
        if self.page != "dashboard" { // scrolled content fades out at the edges
            if self.scroll > 0.0 { p.fill_down(r(0.0, TOP, w, 24.0), MAIN, alpha_of(MAIN, 0)); }
            if self.bottom - self.scroll > h - BAR { p.fill_down(r(0.0, h - BAR - 36.0, w, 36.0), alpha_of(MAIN, 0), MAIN); }
        }
        p.restore(st);
        // Scrolled content must not be clickable underneath the bars.
        self.hit(r(0.0, 0.0, w, TOP), "", Do::Nothing);
        self.hit(r(0.0, h - BAR, w, BAR), "", Do::Nothing);
        self.tabs(p, w);
        self.status_bar(p, w, h);
        if !self.toast.is_empty() {
            let tw = (p.measure(&self.toast, 13.5, Semi) + 36.0).min(w - 60.0);
            let tx = (w - tw) / 2.0;
            p.round_box(r(tx, h - BAR - 56.0, tw, 40.0), 20.0, TEXT, NONE);
            p.cut(&self.toast, tx + 18.0, h - BAR - 36.0, 13.5, Semi, MAIN, tw - 36.0);
        }
    }

    fn tabs(&mut self, p: &Painter, w: f32) {
        p.fill(r(0.0, 0.0, w, TOP), MAIN);
        p.logo(24.0, 11.0, 26.0);
        let mut x = 66.0;
        let app = self.kind == Kind::Window;
        for (id, label) in [("dashboard", self.t("Dashboard", "Tableau de bord")), ("multi", "Multi-stream"), ("overlay", "Overlay"), ("deck", "Stream Deck"), ("setup", self.t("Setup", "Installation"))] {
            if app || id == "multi" || id == "overlay" { x += self.tab(p, id, label, x); }
        }
        x = w - 14.0;
        for (id, label) in [("help", self.t("Help", "Aide")), ("settings", self.t("Settings", "Paramètres"))] {
            x -= p.measure(label, 13.5, Semi) + 24.0;
            self.tab(p, id, label, x);
        }
    }

    fn tab(&mut self, p: &Painter, id: &'static str, label: &str, x: f32) -> f32 {
        let (tw, on, key) = (p.measure(label, 13.5, Semi) + 24.0, self.page == id, format!("nav{id}"));
        if on { p.round_box(r(x, 9.0, tw, 30.0), 15.0, RAISED, NONE); }
        p.text(label, x + 12.0, 24.0, 13.5, Semi, if on || self.is_hot(&key) { TEXT } else { MUTE });
        self.on(r(x, 0.0, tw, TOP), key, move |a| { a.page = id; a.scroll = 0.0; });
        tw
    }

    /// The colour that stands for what viewers get right now.
    fn state_color(&self) -> Color { match self.snap.state { "live" => GREEN, "offline" => DIM, _ => ACCENT } }

    fn status_bar(&mut self, p: &Painter, w: f32, h: f32) {
        let cy = h - BAR / 2.0 - 3.0;
        p.fill(r(0.0, h - BAR, w, BAR), MAIN);
        let mut x = 26.0;
        if self.snap.state != "offline" {
            if self.page != "dashboard" { p.dot(29.0, cy, 3.5, self.state_color()); x = 41.0; }
            let up = self.snap.uptime;
            x += p.text(&format!("{:02}:{:02}:{:02}", up / 3600, up / 60 % 60, up % 60), x, cy, 12.5, Semi, SOFT) + 18.0;
            if self.snap.bitrate > 0 { x += p.text(&format!("{} kb/s", self.snap.bitrate), x, cy, 12.5, Regular, if self.snap.bitrate_limit > 0 { AMBER } else { MUTE }) + 18.0; }
        }
        if let (Some(n), true) = (self.snap.armed, self.page != "dashboard" && self.kind == Kind::Window) {
            let tw = p.text(&armed_label(n), x, cy, 12.5, Semi, AMBER);
            self.on(r(x - 8.0, h - BAR, tw + 16.0, BAR), "armed", |a| { a.page = "dashboard"; a.scroll = 0.0; });
        }
        let hot = self.is_hot("designer");
        let sw = p.right("www.vantixfps.pl", w - 26.0, cy, 12.5, Regular, if hot { TEXT } else { MUTE });
        self.on(r(w - 26.0 - sw, h - BAR, sw, BAR), "designer", |_| { win::open(crate::DESIGNER); });
    }

    fn problem(&self) -> String {
        if !self.snap.error.is_empty() { return self.problem_text(&self.snap.error); }
        if !self.http_error.is_empty() { return self.problem_text(&self.http_error); }
        self.snap.destinations.iter().find(|d| d.enabled && !d.error.is_empty()).map_or(String::new(), |d| format!("{}: {}", d.name, self.problem_text(&d.error)))
    }

    fn dashboard(&mut self, p: &Painter, w: f32, h: f32) {
        let cx = w / 2.0;
        let y = TOP + ((h - TOP - BAR - 48.0 - BOARD) / 2.0).max(8.0);
        let s = self.sentence();
        let sw = p.centre(&s, cx + 8.0, y + 12.0, 15.5, Semi, SOFT);
        p.dot(cx - sw / 2.0 - 6.0, y + 12.5, 4.0, self.state_color());
        let cur = self.number_now(p, cx, y + 118.0, 188.0);
        self.timeline(p, cx - 290.0, y + 250.0, 580.0, cur);
        self.controls(p, cx - 290.0, y + 332.0);
        self.info(p, cx, y + 456.0, 580.0);
        self.platforms(p, cx, h - BAR - 28.0);
    }

    /// One row: how much, ARM, and the button that does it. Below it the usual values.
    fn controls(&mut self, p: &Painter, x: f32, y: f32) {
        self.stepper(p, r(x, y, 200.0, 54.0));
        self.arm_button(p, r(x + 212.0, y, 116.0, 54.0));
        self.go_button(p, r(x + 340.0, y, 240.0, 54.0));
        self.usual(p, x + 290.0, y + 70.0, 72.0, 6.0);
    }

    fn stepper(&mut self, p: &Painter, b: Rect) {
        let val = self.snap.armed.unwrap_or(self.snap.cfg.last_delay);
        let (cy, side) = (b.y + b.h / 2.0, b.h.min(b.w / 3.4));
        p.round_box(b, 14.0, CARD, NONE);
        for (s, id, bx) in [("−", "minus", b.x), ("+", "plus", b.right() - side)] { p.centre(s, bx + side / 2.0, cy - 1.0, 21.0, Regular, if self.is_hot(id) { TEXT } else { MUTE }); }
        let v = val.to_string();
        let (vw, sw) = (p.measure(&v, 20.0, Num), p.measure("s", 14.0, Num));
        let vx = b.x + (b.w - vw - sw - 3.0) / 2.0;
        p.text(&v, vx, cy, 20.0, Num, TEXT);
        p.text("s", vx + vw + 3.0, cy + 2.5, 14.0, Num, MUTE);
        self.on(r(b.x, b.y, side, b.h), "minus", move |a| a.set_value((val - 1).max(0) / 5 * 5));
        self.on(r(b.right() - side, b.y, side, b.h), "plus", move |a| a.set_value(val / 5 * 5 + 5));
        let mid = r(b.x + side + 2.0, b.y + 2.0, b.w - side * 2.0 - 4.0, b.h - 4.0);
        self.hit(mid, "value", Do::Text(Rc::new(move |a| a.edit(mid, &val.to_string(), false, true, Rc::new(|a, s| if let Ok(n) = s.trim().parse() { a.set_value(n) })))));
    }

    fn arm_button(&mut self, p: &Painter, b: Rect) {
        let on = self.snap.armed.is_some();
        p.round_box(b, 14.0, if self.is_hot("arm") { RAISED } else { CARD }, NONE);
        p.centre(if on { self.t("Cancel", "Annuler") } else { self.t("ARM", "ARMER") }, b.x + b.w / 2.0, b.y + b.h / 2.0, 15.0, Semi, if on { SOFT } else { AMBER });
        self.on(b, "arm", |a| { if a.snap.armed.is_some() { a.engine.disarm() } else { a.engine.arm(None) } a.refresh(); });
    }

    fn go_button(&mut self, p: &Painter, b: Rect) {
        let armed = self.snap.armed;
        let (target, on, hot) = (self.snap.target, armed.is_some(), self.is_hot("go"));
        let lit = self.glide("armed", if on { 1.0 } else { 0.0 });
        p.round_box(b, 14.0, mix(if hot { WHITE } else { rgb(232, 234, 238) }, if hot { rgb(255, 205, 120) } else { AMBER }, lit), NONE);
        let go = match armed {
            Some(0) => self.t("GO: back to live", "GO : direct").into(),
            Some(n) => format!("GO: {n}s"),
            None if target > 0 => self.t("Disable Delay", "Désactiver").into(),
            None => self.t("Enable Delay", "Activer le délai").to_string(),
        };
        let key = if on { "armed" } else if target > 0 { "off" } else { "on" };
        if self.go_before == key { self.retext("go", &go); } // only the number changed
        self.go_before = key;
        for (s, a, dy) in self.rolling("go", &go, on) { p.centre(&s, b.x + b.w / 2.0, b.y + b.h / 2.0 + dy * 9.0, 15.0, Semi, fade(MAIN, a)); }
        self.on(b, "go", |a| { a.engine.toggle(); a.refresh(); });
    }

    /// Live, 15, 30 and 60 seconds, side by side around cx.
    fn usual(&mut self, p: &Painter, cx: f32, y: f32, w: f32, gap: f32) {
        let (armed, target) = (self.snap.armed, self.snap.target);
        let mut bx = cx - w * 2.0 - gap * 1.5;
        for sec in [0, 15, 30, 60] {
            let (b, id, on) = (r(bx, y, w, 32.0), format!("p{sec}"), armed.unwrap_or(target) == sec);
            if on { p.round_box(b, 16.0, RAISED, NONE); }
            let label = if sec == 0 { self.t("Live", "Direct").to_string() } else { format!("{sec}s") };
            p.centre(&label, b.x + w / 2.0, b.y + 16.0, 13.5, Semi, if on || self.is_hot(&id) { TEXT } else { MUTE });
            self.on(b, id, move |a| { if a.snap.armed.is_some() { a.engine.arm(Some(sec)) } else { a.engine.set_delay(sec) }; a.refresh(); });
            bx += w + gap;
        }
    }

    /// What viewers get right now, in a few words.
    fn sentence(&self) -> String {
        let target = self.snap.target;
        match self.snap.state {
            "buffering" => self.tf("{}s delay starts in {}s", "Délai de {} s dans {} s", &[&target, &self.snap.remaining]),
            "switching" => self.t("Switching at the next keyframe", "Bascule à la prochaine image clé").into(),
            "live" => self.t("Viewers see you live", "Les spectateurs vous voient en direct").into(),
            "delayed" => self.t("Viewers are behind you by", "Retard des spectateurs").into(),
            _ if target > 0 => self.t("The next stream starts with a delay of", "Le prochain direct démarre avec").into(),
            _ => self.t("Ready for your next stream", "Prêt pour le prochain direct").to_string(),
        }
    }

    /// The number of seconds, rolling when it changes.
    fn number_now(&mut self, p: &Painter, cx: f32, cy: f32, px: f32) -> i32 {
        let cur = if self.snap.state == "offline" { self.snap.target } else { self.snap.current };
        let up = cur > self.number_before;
        self.number_before = cur;
        let mut end = cx;
        for (s, a, dy) in self.rolling("number", &cur.to_string(), up) { end = p.big_number(&s, cx, cy + dy * px * 0.18, px, fade(TEXT, a)); }
        let ux = self.glide("unitx", end.round_ties_even());
        p.text("s", ux + px * 0.0425, cy + px * 0.245, px * 0.2128, Num, DIM);
        cur
    }

    /// The panel inside OBS: the dashboard in one narrow column. Low panels leave out the timeline, then the usual values.
    fn dock(&mut self, p: &Painter, w: f32, h: f32) {
        let iw = (w - 28.0).min(440.0);
        let (x, cx) = ((w - iw) / 2.0, w / 2.0);
        let (line, usual) = (h >= 440.0, h >= 372.0);
        let need = 316.0 + if line { 72.0 } else { 0.0 } + if usual { 40.0 } else { 0.0 };
        let mut y = ((h - need) / 3.0).clamp(0.0, 60.0);

        let s = self.sentence();
        let sw = p.measure(&s, 13.5, Semi).min(iw - 16.0);
        p.dot(cx - sw / 2.0 - 5.0, y + 22.5, 3.5, self.state_color());
        p.cut(&s, cx - sw / 2.0 + 7.0, y + 22.0, 13.5, Semi, SOFT, iw - 16.0);
        let cur = self.number_now(p, cx, y + 82.0, 104.0);
        y += 140.0;
        if line { self.timeline(p, x + 8.0, y + 34.0, iw - 16.0, cur); y += 72.0; }
        let arm = (iw * 0.36).max(84.0);
        self.stepper(p, r(x, y, iw - arm - 8.0, 44.0));
        self.arm_button(p, r(x + iw - arm, y, arm, 44.0));
        self.go_button(p, r(x, y + 52.0, iw, 46.0));
        y += 106.0;
        if usual { self.usual(p, cx, y, (iw - 6.0) / 4.0, 2.0); y += 40.0; }
        self.info(p, cx, y + 4.0, iw);

        let fy = h - 18.0;
        p.fill(r(0.0, h - 36.0, w, 36.0), MAIN);
        let label = self.t("Settings", "Paramètres");
        let lw = p.right(label, x + iw, fy, 12.5, Semi, if self.is_hot("panel") { TEXT } else { MUTE });
        self.on(r(x + iw - lw - 10.0, h - 36.0, lw + 20.0, 36.0), "panel", |a| a.open_panel("multi"));
        let l = std::mem::take(&mut self.snap.destinations);
        let mut mx = x + 8.0;
        for (i, d) in l.iter().filter(|d| d.enabled).enumerate() {
            if mx > x + iw - lw - 40.0 { break; }
            let id = format!("card{i}");
            mark(p, &d.platform, mx, fy, 14.0, if self.is_hot(&id) { TEXT } else if d.state == "live" { SOFT } else { MUTE });
            p.dot(mx + 14.0, fy + 0.5, 3.0, self.state_of(d).0);
            self.on(r(mx - 10.0, h - 36.0, 32.0, 36.0), id, |a| a.open_panel("multi"));
            mx += 36.0;
        }
        self.snap.destinations = l;
        if !self.toast.is_empty() {
            p.round_box(r(x, h - 80.0, iw, 40.0), 14.0, TEXT, NONE);
            p.cut(&self.toast, x + 12.0, h - 60.0, 12.5, Semi, MAIN, iw - 24.0);
        }
    }

    /// The only line of small print: a problem, or what the thing under the pointer does.
    fn info(&mut self, p: &Painter, cx: f32, y: f32, w: f32) {
        let app = self.kind == Kind::Window;
        let (target, lag, armed_in) = (self.snap.target, self.snap.cfg.stream_lag, self.snap.armed_in);
        let problem = self.problem();
        let (text, c, setup) = if !problem.is_empty() { (problem, RED, false) }
            else if self.snap.bitrate_limit > 0 { (self.tf("OBS sends {} kb/s, Kick allows {} and cuts the stream. Lower the bitrate in OBS.", "OBS envoie {} kb/s, Kick en accepte {} et coupe le direct. Baissez le débit dans OBS.", &[&self.snap.bitrate, &self.snap.bitrate_limit]), AMBER, false) }
            else if self.snap.keyframe_gap > 0 {
                let g = format!("{:.1}", self.snap.keyframe_gap as f64 / 1000.0);
                if !app { (self.tf("OBS sends a keyframe every {}s, platforms want 2s. Set Keyframe Interval to 2 s in OBS, under Output.", "OBS envoie une image clé toutes les {} s au lieu de 2 s. Réglez-la à 2 s dans OBS, sous Sortie.", &[&g]), AMBER, false) }
                else { (self.tf("OBS sends a keyframe every {}s, platforms want 2s. Click to see how to fix it.", "OBS envoie une image clé toutes les {} s au lieu de 2 s. Cliquez pour corriger.", &[&g]), AMBER, true) }
            }
            else if self.snap.armed.is_some() && armed_in > 0 { (self.tf("Ready in {}s", "Prêt dans {} s", &[&armed_in]), MUTE, false) }
            else if self.snap.armed.is_some() { (self.t("Ready. Nothing changes for viewers until you press GO.", "Prêt. Rien ne change pour les spectateurs avant GO.").into(), MUTE, false) }
            else if self.is_hot("arm") { (self.t("ARM prepares a delay first. You apply it later with GO.", "ARMER prépare un délai. Vous l'appliquez ensuite avec GO.").into(), MUTE, false) }
            else if self.is_hot("line") { (self.t("Drag the line to prepare a delay", "Glissez sur la ligne pour préparer un délai").into(), MUTE, false) }
            else if self.snap.state == "offline" && !app { (self.t("Just press Start Streaming in OBS.", "Lancez simplement le direct dans OBS.").into(), MUTE, false) }
            else if self.snap.state == "offline" { (self.t("Waiting for OBS. See Setup if this is your first time.", "En attente d'OBS. Voir Installation pour la première utilisation.").into(), MUTE, false) }
            else if target > 0 && lag > 0 { (self.tf("VantixDelay adds {}s to your normal {}s of stream lag.", "VantixDelay ajoute {} s à votre latence habituelle de {} s.", &[&(target - lag), &lag]), MUTE, false) }
            else { return };
        let end = p.para_centre(&text, cx, y, w, if app { 13.5 } else { 12.5 }, if setup && self.is_hot("keygap") { TEXT } else { c });
        if setup { self.on(r(cx - w / 2.0, y, w, end - y), "keygap", |a| { a.page = "setup"; a.scroll = 0.0; }); }
    }

    /// The last seconds of the stream: right is OBS now, further left is longer ago. Drag on it to prepare a delay.
    fn timeline(&mut self, p: &Painter, x: f32, y: f32, w: f32, cur: i32) {
        let (inst, armed, lag) = (self.snap.cfg.mode == "instant", self.snap.armed, self.snap.cfg.stream_lag);
        if self.drag_id != "line" { // the scale must not move under the pointer
            let need = [60, cur, self.snap.target, armed.unwrap_or(0), if inst { self.snap.cfg.buffer_seconds } else { 0 }].into_iter().max().unwrap_or(60);
            let step = match need { ..=60 => 10, ..=120 => 20, ..=300 => 50, _ => 100 };
            self.span = (need + step - 1) / step * step;
        }
        let span = self.span;
        let at = |s: f32| x + w - (s / span as f32).clamp(0.0, 1.0) * w;
        let bar = |l: f32, c: Color| if x + w - l > 1.0 { p.round_box(r(l, y - 2.0, x + w - l, 4.0), 2.0, c, NONE); };
        bar(x, RAISED);
        if self.snap.streaming { bar(at((self.snap.buffered + lag) as f32), BUFFER); }
        let seen = self.glide("seen", cur as f32);
        bar(at(seen), if self.snap.state == "offline" { BUFFER } else { BLUE });
        p.text(&format!("-{span}s"), x, y + 24.0, 12.0, Regular, DIM);
        p.right(self.t("OBS now", "OBS"), x + w, y + 24.0, 12.0, Regular, DIM);

        let label = |s: &str, fx: f32, c: Color| { let lw = p.measure(s, 12.5, Semi); p.text(s, (fx - lw / 2.0).clamp(x, x + w - lw), y - 24.0, 12.5, Semi, c); lw };
        let (sx, viewers) = (at(seen), self.t("Viewers", "Spectateurs"));
        p.dot(sx, y, 9.0, MAIN);
        p.dot(sx, y, 6.5, TEXT);
        let mut free = true;
        if let Some(n) = armed {
            let fx = at(n as f32);
            p.dot(fx, y, if self.drag_id == "line" { 13.0 } else { 11.0 }, MAIN);
            p.dot(fx, y, if self.drag_id == "line" { 10.0 } else { 8.5 }, AMBER);
            let lw = label(&armed_label(n), fx, AMBER);
            // The prepared delay matters more than the word next to it.
            free = (fx - sx).abs() > lw + p.measure(viewers, 12.5, Semi);
        }
        if free { label(viewers, sx, MUTE); }
        let mut last = armed.unwrap_or(-1);
        self.hit(r(x - 12.0, y - 32.0, w + 24.0, 64.0), "line", Do::Drag(Box::new(move |a, px| {
            let v = (((x + w - px) / w * span as f32).round() as i32).clamp(0, span);
            let v = if v <= lag { 0 } else { v };
            if v != last { last = v; a.engine.arm(Some(v)); a.refresh(); }
        })));
    }

    /// What a platform is doing, as a dot and a word.
    fn state_of(&self, d: &DestStatus) -> (Color, &'static str) {
        match d.state {
            "live" => (GREEN, "Live"),
            "connecting" => (ACCENT, self.t("Connecting", "Connexion")),
            "error" => (RED, self.t("Error", "Erreur")),
            "off" => (DIM, self.t("Off", "Désactivé")),
            _ => (DIM, self.t("Waiting for stream", "En attente du flux")),
        }
    }

    /// The platforms in use, in one quiet row.
    fn platforms(&mut self, p: &Painter, cx: f32, cy: f32) {
        let l = std::mem::take(&mut self.snap.destinations);
        let used: Vec<_> = l.iter().filter(|d| d.enabled).take(6).collect();
        let cur = self.snap.current;
        let names: Vec<_> = used.iter().map(|d| if d.state == "live" && d.current != cur { format!("{}  {}s", d.name, d.current) } else { d.name.clone() }).collect();
        let wide = |s: &str| 22.0 + p.measure(s, 13.0, Semi).min(140.0) + 13.0;
        let mut x = cx - (names.iter().map(|n| wide(n)).sum::<f32>() + 30.0 * (names.len().max(1) - 1) as f32) / 2.0;
        for (i, (d, n)) in used.iter().zip(&names).enumerate() {
            let (id, w) = (format!("card{i}"), wide(n));
            let c = if self.is_hot(&id) { TEXT } else if d.state == "live" { SOFT } else { MUTE };
            mark(p, &d.platform, x + 7.0, cy, 14.0, c);
            p.cut(n, x + 22.0, cy, 13.0, Semi, c, 140.0);
            p.dot(x + w - 3.0, cy + 0.5, 3.0, self.state_of(d).0);
            self.on(r(x - 10.0, cy - 16.0, w + 20.0, 32.0), id, |a| { a.page = "multi"; a.scroll = 0.0; });
            x += w + 30.0;
        }
        self.snap.destinations = l;
    }

    // ---- parts shared by the other pages ----

    fn header(&self, p: &Painter, t: &str, sub: &str, w: f32) -> f32 {
        let y = TOP + 30.0 - self.scroll;
        let (x, bw) = column(w);
        p.text(t, x, y + 14.0, 26.0, Bold, TEXT);
        p.para(sub, x, y + 38.0, bw.min(700.0), 14.0, MUTE) + 20.0
    }

    fn copyable(&mut self, p: &Painter, id: &str, label: &str, value: String, y: f32, w: f32, shown: Option<&str>) -> f32 {
        let ((x, bw), hot) = (column(w), self.is_hot(id));
        p.text(label, x, y + 9.0, 12.5, Semi, MUTE);
        let b = r(x, y + 22.0, bw, 42.0);
        p.round_box(b, 12.0, if hot { RAISED } else { FIELD }, NONE);
        p.draw(shown.unwrap_or(&value), x + 14.0, y + 43.0, 13.5, Regular, TEXT, -1, true, bw - 60.0);
        p.icon(COPY, b.right() - 22.0, y + 43.0, 16.0, if hot { ACCENT } else { MUTE }, false);
        self.on(b, id, move |a| a.copy(&value));
        y + 80.0
    }

    fn switch(&mut self, p: &Painter, id: &str, on: bool, x: f32, cy: f32, click: impl Fn(&mut App) + 'static) {
        let b = r(x, cy - 11.0, 40.0, 22.0);
        p.round_box(b, 11.0, if on { BLUE } else if self.is_hot(id) { KNOB } else { BUFFER }, NONE);
        p.dot(if on { x + 29.0 } else { x + 11.0 }, cy, 7.5, if on { WHITE } else { SOFT });
        self.on(b, id, click);
    }

    #[allow(clippy::too_many_arguments)]
    fn option(&mut self, p: &Painter, id: &str, label: &str, sub: &str, on: bool, y: f32, w: f32, click: impl Fn(&mut App) + 'static) -> f32 {
        let (x, bw) = column(w);
        p.text(label, x, y + 11.0, 14.0, Semi, TEXT);
        p.cut(sub, x, y + 31.0, 12.5, Regular, MUTE, bw - 60.0);
        self.switch(p, id, on, x + bw - 40.0, y + 20.0, click);
        y + 56.0
    }

    /// A row of buttons, each a value and its label.
    fn choices(&mut self, p: &Painter, id: &str, l: &[(&'static str, String)], mut x: f32, y: f32, pick: impl Fn(&mut App, &'static str) + 'static) -> f32 {
        let pick = Rc::new(pick);
        for (v, label) in l {
            let (v, w, key) = (*v, p.measure(label, 13.0, Semi) + 30.0, format!("{id}{v}"));
            p.round_box(r(x, y, w, 36.0), 18.0, if self.is_hot(&key) { BUFFER } else { RAISED }, NONE);
            p.centre(label, x + w / 2.0, y + 18.0, 13.0, Semi, SOFT);
            let f = pick.clone();
            self.on(r(x, y, w, 36.0), key, move |a| f(a, v));
            x += w + 8.0;
        }
        y + 36.0
    }

    /// A box that turns into a text box when clicked. `shown` is what it says until then.
    #[allow(clippy::too_many_arguments)]
    fn field(&mut self, p: &Painter, id: &str, shown: &str, empty: bool, value: String, secret: bool, b: Rect, done: Done) {
        p.round_box(b, 10.0, FIELD, if self.is_hot(id) { BUFFER } else { NONE });
        p.cut(shown, b.x + 12.0, b.y + b.h / 2.0, 13.0, Regular, if empty { MUTE } else { TEXT }, b.w - 24.0);
        self.hit(b, id, Do::Text(Rc::new(move |a| a.edit(r(b.x + 12.0, b.y, b.w - 24.0, b.h), &value, secret, false, done.clone()))));
    }

    fn main_button(&mut self, p: &Painter, id: &str, label: &str, b: Rect, px: f32, click: impl Fn(&mut App) + 'static) {
        p.round_box(b, b.h / 2.0, if self.is_hot(id) { WHITE } else { rgb(232, 234, 238) }, NONE);
        p.centre(label, b.x + b.w / 2.0, b.y + b.h / 2.0, px, Semi, MAIN);
        self.on(b, id, click);
    }

    /// A slider with steps. Press anywhere on it and drag; every new step applies at once.
    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, p: &Painter, id: &str, shown: &str, steps: i32, cur: i32, x: f32, y: f32, w: f32, pick: impl Fn(&mut App, i32) + 'static) {
        let (left, len, cy) = (x + 9.0, w - 18.0 - 52.0, y + 15.0);
        let (at, held) = (left + len * cur as f32 / (steps - 1) as f32, self.drag_id == id);
        p.round_box(r(left - 3.0, cy - 2.0, len + 6.0, 4.0), 2.0, BUFFER, NONE);
        if cur > 0 { p.round_box(r(left - 3.0, cy - 2.0, at - left + 3.0, 4.0), 2.0, BLUE, NONE); }
        p.dot(at, cy, if held { 9.0 } else if self.is_hot(id) { 8.0 } else { 7.0 }, WHITE);
        p.right(shown, x + w, cy, 13.0, Semi, TEXT);
        let mut last = cur;
        self.hit(r(x - 4.0, y, len + 26.0, 30.0), id, Do::Drag(Box::new(move |a, px| {
            let v = (((px - left) / len * (steps - 1) as f32).round_ties_even() as i32).clamp(0, steps - 1);
            if v != last { last = v; pick(a, v); a.invalidate(); }
        })));
    }

    fn tile(&mut self, p: &Painter, id: String, on: bool, b: Rect, click: impl Fn(&mut App) + 'static) {
        p.round_box(b, 10.0, if on { BUFFER } else if self.is_hot(&id) { RAISED } else { CARD }, NONE);
        self.on(b, id, click);
    }

    // ---- pages ----

    fn multi(&mut self, p: &Painter, w: f32) {
        let mut y = self.header(p, "Multi-stream", self.t("Send one OBS stream to several platforms. Delay changes apply to all of them, or keep one always live.", "Envoyez un flux OBS vers plusieurs plateformes. Le délai s'applique à toutes, ou gardez-en une toujours en direct."), w);
        let (x, bw) = column(w);
        let l = std::mem::take(&mut self.snap.destinations);
        for d in &l {
            let key = |k: &str| format!("{k}{}", d.id);
            let edit = |k: &'static str, v: bool| { let id = d.id.clone(); move |a: &mut App| { a.change(&[("op", "edit".into()), ("id", id.clone().into()), (k, v.into())]); } };
            let text = |k: &'static str| { let id = d.id.clone(); move |a: &mut App, s: String| { a.change(&[("op", "edit".into()), ("id", id.clone().into()), (k, s.into())]); } };
            let bad = !d.error.is_empty();
            if d.id == FROM_OBS { // chosen in OBS, so there is nothing to set here
                mark(p, &d.platform, x + 14.0, y + 24.0, 24.0, TEXT);
                p.cut(&d.name, x + 40.0, y + 24.0, 15.0, Semi, TEXT, 260.0);
                let ((c, state), sx) = (self.state_of(d), x + 56.0 + p.measure(&d.name, 15.0, Semi).min(260.0));
                p.dot(sx, y + 24.5, 3.5, c);
                let e = self.problem_text(&d.error);
                p.cut(if bad { &e } else { state }, sx + 10.0, y + 24.0, 12.5, Regular, if bad { RED } else { MUTE }, x + bw - 130.0 - sx);
                p.right(self.t("Set in OBS", "Réglé dans OBS"), x + bw, y + 24.0, 12.5, Regular, DIM);
                y += 56.0;
                p.line(x, y - 3.0, x + bw, y - 3.0, RAISED);
                continue;
            }
            let tall = if bad || d.has_key { 134.0 } else { 114.0 };
            let (x, bw) = (x - 18.0, bw + 36.0); // the rows stand free, in line with the title
            mark(p, &d.platform, x + 32.0, y + 32.0, 24.0, if d.enabled { TEXT } else { DIM });
            p.cut(&d.name, x + 58.0, y + 32.0, 15.0, Semi, TEXT, 150.0);
            let (c, state) = self.state_of(d);
            let sx = x + 74.0 + p.measure(&d.name, 15.0, Semi).min(150.0);
            p.dot(sx, y + 32.5, 3.5, c);
            p.text(state, sx + 10.0, y + 32.0, 12.5, Regular, if bad { RED } else { MUTE });
            let rx = x + bw - 22.0;
            p.icon(TRASH, rx, y + 32.0, 17.0, if self.is_hot(&key("del")) { RED } else { MUTE }, false);
            let ask = self.tf("Remove {} and its saved stream key?", "Supprimer {} et sa clé de stream ?", &[&d.name]);
            let id = d.id.clone();
            self.on(r(rx - 14.0, y + 18.0, 28.0, 28.0), key("del"), move |a| a.later(Later::Remove(id.clone(), ask.clone())));
            self.switch(p, &key("en"), d.enabled, rx - 68.0, y + 32.0, edit("enabled", !d.enabled));
            p.right(self.t("On", "Activé"), rx - 76.0, y + 32.0, 12.5, Semi, MUTE);
            self.switch(p, &key("dl"), d.delayed, rx - 176.0, y + 32.0, edit("delayed", !d.delayed));
            p.right(self.t("Use delay", "Délai"), rx - 184.0, y + 32.0, 12.5, Semi, MUTE);

            let fw = (bw - 48.0) / 2.0;
            let (none, old, f) = (d.url.is_empty(), d.url.clone(), text("url"));
            self.field(p, &key("url"), if none { self.t("Paste the server URL (rtmp:// or rtmps://)", "Collez l'URL du serveur (rtmp:// ou rtmps://)") } else { &d.url }, none, d.url.clone(), false,
                r(x + 18.0, y + 60.0, fw, 36.0), Rc::new(move |a, s| if s.trim() != old { f(a, s) }));
            // A saved key is never shown again; leaving the box empty keeps it.
            let f = text("key");
            self.field(p, &key("key"), if d.has_key { DOTS } else { if self.kind == Kind::Window { self.t("Uses the stream key from OBS", "Utilise la clé de stream d'OBS") } else { self.t("Paste the stream key", "Collez la clé de stream") } }, !d.has_key, String::new(), true,
                r(x + 30.0 + fw, y + 60.0, fw, 36.0), Rc::new(move |a, s| if !s.trim().is_empty() { f(a, s) }));
            let e = self.problem_text(&d.error);
            if bad { p.cut(&e, x + 18.0, y + 114.0, 12.0, Regular, RED, if d.has_key { bw - 200.0 } else { bw - 36.0 }); }
            if d.has_key {
                let cl = self.t("Use OBS key instead", "Utiliser la clé d'OBS");
                let cw = p.measure(cl, 12.0, Regular);
                p.right(cl, x + bw - 18.0, y + 114.0, 12.0, Regular, if self.is_hot(&key("clr")) { TEXT } else { MUTE });
                let f = text("key");
                self.on(r(x + bw - 18.0 - cw, y + 104.0, cw, 20.0), key("clr"), move |a| f(a, String::new()));
            }
            y += tall + 6.0;
            p.line(x + 18.0, y - 3.0, x + bw - 18.0, y - 3.0, RAISED);
        }
        self.snap.destinations = l;
        y += 14.0;
        p.text(self.t("Add a platform", "Ajouter une plateforme"), x, y + 12.0, 13.0, Semi, MUTE);
        let names: Vec<_> = PLATFORMS.iter().map(|n| (*n, format!("+ {}", default_name(n)))).collect();
        y = self.choices(p, "add", &names, x, y + 28.0, |a, v| if a.change(&[("op", "add".into()), ("platform", v.into())]) { a.to_end = true; });
        self.bottom = y + self.scroll;
    }

    fn base(&self) -> String { format!("http://127.0.0.1:{}", self.snap.cfg.http_port) }

    fn overlay(&mut self, p: &Painter, w: f32) {
        let (x, bw) = column(w);
        let lw = (bw * 0.53).round_ties_even();
        let (rx, rw, iw) = (x + lw + 12.0, bw - lw - 12.0, lw - 28.0);
        let top = self.header(p, "Overlay", self.t("Show your delay on stream. Changes appear in OBS right away.", "Affichez votre délai à l'écran. Les changements apparaissent aussitôt dans OBS."), w);
        let mut y = top;
        let c = self.snap.cfg.clone();

        card(p, self.t("Style", "Style"), x, y, lw, 192.0);
        let names = [("Clean", "Épuré"), ("Light", "Clair"), ("Outline", "Contour"), ("Side bar", "Barre"), ("Dark Glass", "Verre sombre"), ("Light Glass", "Verre clair")];
        let tw = (iw - 16.0) / 3.0;
        for (i, v) in THEMES.iter().copied().enumerate() {
            let b = r(x + 14.0 + (i % 3) as f32 * (tw + 8.0), y + 32.0 + (i / 3) as f32 * 76.0, tw, 68.0);
            let (on, radius) = (c.theme == v, if v == "dark" { 20 } else { 100 });
            self.tile(p, format!("th{v}"), on, b, move |a| { a.change(&[("op", "set".into()), ("overlayTheme", v.into()), ("overlayRadius", radius.into())]); });
            pill(p, &c, v, self.t("LIVE", "DIRECT"), true, if on { c.radius } else { radius } as f32, At { x: b.x + tw / 2.0, y: b.y + 26.0, ax: 0.5, ay: 0.5, k: 0.27 });
            p.centre(self.t(names[i].0, names[i].1), b.x + tw / 2.0, b.y + 55.0, 11.5, Semi, if on { TEXT } else { MUTE });
        }
        y += 202.0;

        card(p, self.t("Position", "Position"), x, y, lw, 122.0);
        let places = [("Top left", "Haut gauche"), ("Top center", "Haut centre"), ("Top right", "Haut droite"), ("Bottom left", "Bas gauche"), ("Bottom center", "Bas centre"), ("Bottom right", "Bas droite")];
        for (i, v) in POSITIONS.iter().copied().enumerate() {
            let (b, on) = (r(x + 14.0 + (i % 3) as f32 * (tw + 8.0), y + 32.0 + (i / 3) as f32 * 42.0, tw, 34.0), c.position == v);
            self.tile(p, format!("ps{v}"), on, b, move |a| a.set("overlayPosition", v));
            p.centre(self.t(places[i].0, places[i].1), b.x + tw / 2.0, b.y + 17.0, 12.0, Semi, if on { TEXT } else { MUTE });
        }
        y += 132.0;

        card(p, self.t("Size", "Taille"), x, y, lw, 76.0);
        let size = SIZES.iter().position(|s| *s == c.size).unwrap_or(1);
        self.slider(p, "bs", &c.size.to_uppercase(), 4, size as i32, x + 14.0, y + 32.0, iw, |a, i| a.set("overlayBadgeSize", SIZES[i as usize]));
        y += 86.0;

        card(p, self.t("Color", "Couleur"), x, y, lw, 108.0);
        for (i, v) in ACCENTS.iter().copied().enumerate() {
            let (b, col, on, id) = (r(x + 14.0 + (i % 6) as f32 * 38.0, y + 32.0 + (i / 6) as f32 * 35.0, 28.0, 28.0), accent(v), c.accent == v, format!("ac{v}"));
            p.dot(b.x + 14.0, b.y + 14.0, if on { 9.0 } else if self.is_hot(&id) { 12.5 } else { 11.0 }, col);
            if on { p.round_box(r(b.x + 0.5, b.y + 0.5, 27.0, 27.0), 13.5, NONE, WHITE); }
            self.on(b, id, move |a| a.set("overlayAccent", v));
        }
        y += 118.0;

        card(p, self.t("Corner radius", "Arrondi des coins"), x, y, lw, 76.0);
        self.slider(p, "rd", &format!("{}%", c.radius), 21, c.radius / 5, x + 14.0, y + 32.0, iw, |a, i| a.set("overlayRadius", i * 5));
        y += 86.0;
        card(p, self.t("Background opacity", "Opacité du fond"), x, y, lw, 76.0);
        self.slider(p, "op", &format!("{}%", c.opacity), 21, c.opacity / 5, x + 14.0, y + 32.0, iw, |a, i| a.set("overlayOpacity", i * 5));
        let left = y + 76.0;

        y = top;
        card(p, self.t("Options", "Options"), rx, y, rw, 32.0 + 8.0 * 29.0 + 8.0);
        y += 32.0;
        for (key, en, fr, on, usable, indent, inverted) in [
            ("overlayBadge", "Always visible", "Toujours visible", c.badge, true, 0.0, false),
            ("overlayPopup", "Announce changes", "Annoncer les changements", c.popup, true, 0.0, false),
            ("overlayIcon", "Icon", "Icône", c.icon, true, 0.0, false),
            ("overlayIconMinimal", "Simple dot", "Simple point", c.icon_minimal, c.icon, 10.0, false),
            ("overlayIconMatch", "Icon color matches text", "Icône de la couleur du texte", c.icon_match, c.icon, 10.0, false),
            ("overlayShowLive", "Hide while live", "Masquer en direct", !c.show_live, c.badge, 0.0, true),
            ("overlayLiveGreen", "Live stays green", "Direct toujours vert", c.live_green, true, 0.0, false),
            ("overlayMotion", "Soft motion", "Animations douces", c.motion, true, 0.0, false),
        ] {
            p.cut(self.t(en, fr), rx + indent + 14.0, y + 14.0, 13.0, Semi, if usable { TEXT } else { DIM }, rw - indent - 78.0);
            self.switch(p, key, on, rx + rw - 54.0, y + 14.0, move |a| a.set(key, on == inverted));
            y += 29.0;
        }
        y += 18.0;

        let sw = rw - 24.0;
        let sh = sw * 9.0 / 16.0;
        p.round_box(r(rx, y, rw, sh + 92.0), 14.0, CARD, NONE);
        p.text(self.t("Preview", "Aperçu"), rx + 14.0, y + 22.0, 12.5, Semi, MUTE);
        let mut tx = rx + rw - 12.0;
        for (v, en, fr) in [("delayed", "Delayed", "Différé"), ("adding", "Adding Delay", "Ajout"), ("live", "Live", "Direct")] {
            let (tab, on, id) = (self.t(en, fr), self.preview == v, format!("pv{v}"));
            let cw = p.measure(tab, 11.5, Semi) + 18.0;
            tx -= cw;
            let b = r(tx, y + 10.0, cw, 24.0);
            if on { p.round_box(b, 12.0, BUFFER, NONE); }
            p.centre(tab, tx + cw / 2.0, y + 22.0, 11.5, Semi, if on || self.is_hot(&id) { TEXT } else { MUTE });
            self.on(b, id, move |a| { a.preview = v; if !a.snap.preview.is_empty() { a.in_obs(v); } });
        }
        let s = r(rx + 12.0, y + 44.0, sw, sh);
        p.round_box(s, 10.0, rgb(44, 47, 53), NONE);
        self.preview_overlay(p, s, size);
        let (idle, shown) = (self.snap.state == "offline", !self.snap.preview.is_empty());
        p.cut(if idle { self.t("Show in OBS without a stream", "Afficher dans OBS sans direct") } else { self.t("Show in OBS: off while streaming", "Afficher dans OBS : inactif en direct") },
            rx + 14.0, s.bottom() + 24.0, 13.0, Semi, if idle { TEXT } else { DIM }, rw - 78.0);
        self.switch(p, "pvobs", shown, rx + rw - 54.0, s.bottom() + 24.0, move |a| { let v = if shown { "" } else { a.preview }; a.in_obs(v); });
        y += sh + 92.0;

        y = left.max(y) + 6.0;
        if let Some(plugin) = crate::plugin() {
            let label = self.t("Add to the current scene", "Ajouter à la scène actuelle");
            let cw = p.measure(label, 14.0, Semi) + 40.0;
            self.main_button(p, "addov", label, r(x, y + 10.0, cw, 40.0), 14.0, move |a| match (plugin.add_overlay)() {
                Ok(()) => a.say(a.t("The overlay is in your scene.", "L'overlay est dans votre scène.")),
                Err(e) => { let e = a.problem_text(&e); a.say(&e); }
            });
            y += 66.0;
        }
        y = self.copyable(p, "ovurl", self.t("Overlay URL: add it in OBS as a Browser Source, 1920 x 1080", "URL de l'overlay : à ajouter dans OBS comme source navigateur, 1920 x 1080"), self.base() + "/overlay", y, w, None);
        if self.kind == Kind::Window { y = self.copyable(p, "dockurl", self.t("Control panel: add in OBS under Docks > Custom Browser Docks", "Panneau de contrôle : dans OBS, Docks > Docks navigateur personnalisés"), self.base() + "/", y, w, None); }
        self.bottom = y + self.scroll;
    }

    fn in_obs(&mut self, state: &str) {
        if self.engine.set_preview(state).is_err() { self.say(self.t("The preview only works while no stream is running.", "L'aperçu ne fonctionne que sans direct en cours.")); }
        self.refresh();
    }

    fn preview_overlay(&self, p: &Painter, s: Rect, size: usize) {
        // Enlarged, so the pill can be read: on a 1080p stream the medium size is 32 px high.
        let c = &self.snap.cfg;
        let (live, adding) = (self.preview != "delayed", self.preview == "adding");
        if if adding { !c.popup } else { !c.badge || live && !c.show_live } { return; }
        let (down, side) = c.position.split_once('-').unwrap_or(("top", "right"));
        let (ax, ay) = (match side { "left" => 0.0, "right" => 1.0, _ => 0.5 }, if down == "top" { 0.0 } else { 1.0 });
        let n = c.last_delay;
        let text = if adding { self.tf("-{}S DELAY in 12s", "DÉLAI -{}S dans 12s", &[&n]) }
            else if live { self.t("LIVE", "EN DIRECT").into() } else { self.tf("-{}S DELAY", "DÉLAI -{}S", &[&n]) };
        pill(p, c, &c.theme, &text, live, c.radius as f32, At { x: s.x + 14.0 + (s.w - 28.0) * ax, y: s.y + 14.0 + (s.h - 28.0) * ay, ax, ay, k: [0.26, 0.32, 0.42, 0.56][size] * s.w / 332.0 });
    }

    fn deck(&mut self, p: &Painter, w: f32) {
        let mut y = self.header(p, "Stream Deck", self.t("One file adds VantixDelay buttons to your Stream Deck.", "Un seul fichier ajoute les boutons VantixDelay à votre Stream Deck."), w);
        let (x, bw) = column(w);
        p.round_box(r(x, y, bw, 132.0), 14.0, CARD, NONE);
        p.logo(x + 16.0, y + 16.0, 44.0);
        p.text(self.t("Stream Deck plugin", "Plugin Stream Deck"), x + 74.0, y + 28.0, 16.0, Bold, TEXT);
        p.cut(self.t("Delay on/off, Set, Arm, GO, Add seconds, Back to live", "Délai on/off, Régler, Armer, GO, Ajouter, Direct"), x + 74.0, y + 50.0, 12.5, Regular, MUTE, bw - 290.0);
        let label = self.t("Download plugin", "Télécharger");
        let cw = p.measure(label, 14.0, Semi) + 36.0;
        self.main_button(p, "sdplugin", label, r(x + bw - cw - 16.0, y + 18.0, cw, 40.0), 14.0, App::save_plugin);
        let (s, c) = match self.plugin {
            "ok" => (self.t("Saved in Downloads. Double-click it on the PC where the Stream Deck software is installed.", "Enregistré dans Téléchargements. Double-cliquez dessus sur le PC où Stream Deck est installé."), GREEN),
            "open" => (self.t("Saved in Downloads. Confirm the installation in Stream Deck, then drag the buttons onto your keys.", "Enregistré dans Téléchargements. Confirmez l'installation dans Stream Deck, puis placez les boutons."), GREEN),
            "failed" => (self.t("Could not save the file in Downloads.", "Impossible d'enregistrer le fichier dans Téléchargements."), RED),
            _ => (self.t("The on/off button shows your current delay. Download the file, open it, and Stream Deck installs it.", "Le bouton on/off affiche votre délai. Téléchargez le fichier, ouvrez-le et Stream Deck l'installe."), SOFT),
        };
        p.line(x + 16.0, y + 78.0, x + bw - 16.0, y + 78.0, RAISED);
        p.cut(s, x + 16.0, y + 105.0, 13.0, Regular, c, bw - 32.0);
        y += 150.0;

        section(p, self.t("Without the plugin", "Sans le plugin"), y + 10.0, w);
        y = p.para(self.t("Add a System > Open action in Stream Deck and paste one of these. Copying includes the full path.", "Ajoutez une action Système > Ouvrir dans Stream Deck et collez une de ces commandes. La copie inclut le chemin complet."), x, y + 24.0, column(w).1.min(760.0), 13.5, MUTE) + 8.0;
        let exe = paths::window_exe();
        for (id, en, fr, cmd) in [("d1", "Toggle delay", "Activer / désactiver le délai", "toggle"), ("d2", "Back to live", "Retour au direct", "live"),
            ("d3", "Set 30 seconds (change the number to taste)", "Régler 30 secondes (changez le nombre)", "set 30"), ("d5", "Prepare 30 seconds without applying", "Préparer 30 secondes sans appliquer", "arm 30"), ("d6", "Apply the prepared delay", "Appliquer le délai préparé", "go"), ("d4", "Add 5 seconds", "Ajouter 5 secondes", "add 5")] {
            y = self.copyable(p, id, self.t(en, fr), format!("\"{}\" {cmd}", exe.display()), y, w, Some(&format!("VantixDelay.exe {cmd}")));
        }
        y = self.hotkeys(p, y + 10.0, w);
        self.bottom = y + self.scroll;
    }

    fn hotkeys(&mut self, p: &Painter, y: f32, w: f32) -> f32 {
        let sub = if self.hotkey_failed { self.t("Another program already uses one of these shortcuts.", "Un autre programme utilise déjà un de ces raccourcis.") }
            else { self.t("Ctrl+Alt+D: delay on/off or GO. Ctrl+Alt+R: ARM or cancel. Ctrl+Alt+B: back to live.", "Ctrl+Alt+D : délai on/off ou GO. Ctrl+Alt+R : armer ou annuler. Ctrl+Alt+B : direct.") };
        self.option(p, "hk", self.t("Global hotkeys", "Raccourcis globaux"), sub, self.snap.cfg.hotkeys, y, w, |a| { a.set("hotkeys", !a.snap.cfg.hotkeys); a.apply_hotkeys(); })
    }

    fn setup(&mut self, p: &Painter, w: f32) {
        let ((x, full), pw) = (column(w), column(w).1.min(760.0));
        let para = |s: &str, y: f32| p.para(s, x, y, pw, 13.5, MUTE);
        let mut y = self.header(p, self.t("Setup", "Installation"), self.t("You only do this once.", "À faire une seule fois."), w);
        section(p, self.t("1. Point OBS at VantixDelay", "1. Dirigez OBS vers VantixDelay"), y, w);
        y = para(self.t("In OBS open Settings > Stream, set Service to Custom, and copy in this server and key.", "Dans OBS, ouvrez Paramètres > Flux, choisissez Personnalisé et copiez ce serveur et cette clé."), y + 16.0) + 6.0;
        y = self.copyable(p, "srv", self.t("Server", "Serveur"), format!("rtmp://127.0.0.1:{}/live", self.snap.cfg.rtmp_port), y, w, None);
        y = self.copyable(p, "lkey", self.t("Stream key", "Clé de stream"), LOCAL_KEY.into(), y, w, None) + 12.0;
        let l = &self.snap.destinations;
        if let Some((id, name, twitch, has_key)) = l.iter().find(|d| d.platform == "twitch" && d.enabled).or_else(|| l.iter().find(|d| d.enabled)).map(|d| (d.id.clone(), d.name.clone(), d.platform == "twitch", d.has_key)) {
            section(p, &self.tf("2. Paste your {} stream key", "2. Collez votre clé de stream {}", &[&name]), y, w);
            y = para(if has_key { self.t("Saved and encrypted on this PC. Click the box to replace it.", "Enregistrée et chiffrée sur ce PC. Cliquez pour la remplacer.") }
                else { self.t("VantixDelay needs your real key to send the stream on. It is encrypted and stays on this PC.", "VantixDelay a besoin de votre vraie clé pour transmettre le flux. Elle est chiffrée et reste sur ce PC.") }, y + 16.0) + 10.0;
            let get = self.t("Get my Twitch key", "Obtenir ma clé Twitch");
            let gw = if twitch { p.measure(get, 13.0, Semi) + 30.0 } else { -10.0 };
            self.field(p, "setupkey", if has_key { DOTS } else { self.t("Click to paste your stream key", "Cliquez pour coller votre clé de stream") }, !has_key, String::new(), true, r(x, y, full - gw - 10.0, 42.0), Rc::new(move |a, s| {
                if !s.trim().is_empty() && a.change(&[("op", "edit".into()), ("id", id.clone().into()), ("key", s.into())]) { a.say(a.t("Stream key saved", "Clé de stream enregistrée")); }
            }));
            if twitch {
                let b = r(x + full - gw, y, gw, 42.0);
                p.round_box(b, 12.0, if self.is_hot("getkey") { BUFFER } else { RAISED }, NONE);
                p.centre(get, b.x + gw / 2.0, y + 21.0, 13.0, Semi, TEXT);
                self.on(b, "getkey", |_| { win::open("https://dashboard.twitch.tv/settings/stream"); });
            }
            y += 42.0 + 26.0;
        }
        section(p, self.t("3. Other platforms (optional)", "3. Autres plateformes (facultatif)"), y, w);
        y = para(self.t("For YouTube, Kick or TikTok, open Multi-stream and paste their server URL and key.", "Pour YouTube, Kick ou TikTok, ouvrez Multi-stream et collez leur URL et leur clé."), y + 16.0) + 22.0;
        section(p, self.t("4. Set a keyframe interval of 2 seconds", "4. Réglez l'intervalle d'images clés à 2 secondes"), y, w);
        y = para(self.t("In OBS open Settings > Output, set Output Mode to Advanced, and on the Streaming tab set Keyframe Interval to 2 s. Advanced has its own settings, so choose your encoder and bitrate there again.", "Dans OBS, ouvrez Paramètres > Sortie, mode Avancé, onglet Streaming, et réglez l'intervalle d'images clés à 2 s. Ce mode a ses propres réglages : choisissez-y à nouveau l'encodeur et le débit."), y + 16.0) + 6.0;
        y = para(self.t("Simple mode has no such setting, and with a custom server OBS then uses about 4 s at 60 fps. Twitch can show that as unstable, and a delay takes longer to switch.", "Le mode Simple n'a pas ce réglage : avec un serveur personnalisé, OBS utilise alors environ 4 s à 60 i/s. Twitch peut l'afficher comme instable et le délai met plus de temps à changer."), y) + 6.0;
        if self.snap.keyframe_gap > 0 {
            let g = format!("{:.1}", self.snap.keyframe_gap as f64 / 1000.0);
            p.text(&self.tf("Now: a keyframe every {}s. Stop the stream to change it.", "Actuellement : une image clé toutes les {} s. Arrêtez le direct pour changer.", &[&g]), x, y + 14.0, 13.5, Semi, AMBER);
            y += 30.0;
        }
        y += 16.0;
        section(p, self.t("5. Go live as usual", "5. Lancez le direct comme d'habitude"), y, w);
        y = para(self.t("Keep VantixDelay open while you stream. When you turn a delay on, viewers see the last seconds again. When you turn it off, they skip ahead to live.", "Laissez VantixDelay ouvert pendant le direct. À l'activation, les spectateurs revoient les dernières secondes. À la désactivation, ils reviennent au direct."), y + 16.0) + 22.0;
        section(p, self.t("Optional: music live, but not in the Twitch VOD", "Facultatif : musique en direct, mais pas dans la VOD Twitch"), y, w);
        y = para(self.t("Twitch mutes copyrighted music in VODs. OBS can send Twitch a second sound track without the music, only for the VOD. Viewers still hear everything live.", "Twitch coupe la musique protégée dans les VOD. OBS peut envoyer à Twitch une seconde piste sans musique, uniquement pour la VOD. Les spectateurs entendent toujours tout en direct."), y + 16.0) + 10.0;
        if self.snap.vod_track { p.text(self.t("Working: OBS is sending the VOD track.", "Actif : OBS envoie la piste VOD."), x, y + 14.0, 13.5, Semi, GREEN); y += 36.0; }
        else if obsvod::enabled() { p.text(self.t("Unlocked in OBS. Now follow the steps below.", "Débloqué dans OBS. Suivez les étapes ci-dessous."), x, y + 14.0, 13.5, Semi, ACCENT); y += 36.0; }
        else { y = self.choices(p, "vod", &[("", self.t("Unlock it in OBS (close OBS first)", "Débloquer dans OBS (fermez OBS d'abord)").into())], x, y, |a, _| a.unlock_vod()) + 10.0; }
        y = para(self.t("In OBS open Settings > Output, set Output Mode to Advanced, and on the Streaming tab tick Twitch VOD Track and choose 2.", "Dans OBS, ouvrez Paramètres > Sortie, mode Avancé, onglet Streaming, cochez Piste VOD Twitch et choisissez 2."), y) + 6.0;
        y = para(self.t("Then open Advanced Audio Properties in the Audio Mixer. Untick track 2 for your music only. Everything else keeps tracks 1 and 2.", "Ouvrez ensuite les Propriétés audio avancées. Décochez la piste 2 uniquement pour la musique. Tout le reste garde les pistes 1 et 2."), y);
        self.bottom = y + self.scroll;
    }

    fn unlock_vod(&mut self) {
        let m = match obsvod::enable() {
            Ok(()) => self.t("Unlocked. Start OBS and follow the steps.", "Débloqué. Lancez OBS et suivez les étapes.").to_string(),
            Err(e) if self.snap.cfg.lang == "pl" => self.problem_text(&e),
            Err(e) => self.t(&e, if obsvod::found() { "Fermez OBS, puis réessayez." } else { "Paramètres d'OBS introuvables. Lancez OBS une fois." }).to_string(),
        };
        self.say(&m);
    }

    fn help(&mut self, p: &Painter, w: f32) {
        let mut y = self.header(p, self.t("Help", "Aide"), self.t("Short answers to the usual questions.", "Réponses courtes aux questions fréquentes."), w);
        let stop = if self.kind == Kind::Window { ("The delayed part still plays out for viewers, then the stream ends. Go back to live first to end right away.", "La partie différée est diffusée jusqu'au bout, puis le direct s'arrête. Revenez au direct d'abord pour terminer tout de suite.") }
            else { ("The delayed part still plays out for viewers, then the stream ends. Keep OBS open until then. Go back to live first to end right away.", "La partie différée est diffusée jusqu'au bout, puis le direct s'arrête. Gardez OBS ouvert d'ici là. Revenez au direct d'abord pour terminer tout de suite.") };
        for (q, qf, a, af) in [
            ("What is the difference between the two modes?", "Quelle est la différence entre les deux modes ?", "Instant mode always keeps the last seconds ready, so a delay starts right away. Overlay mode only starts buffering when you ask, so it uses less memory but you stay live until the buffer is full.", "Le mode instantané garde toujours les dernières secondes prêtes : le délai démarre aussitôt. Le mode overlay ne met en tampon qu'à la demande : moins de mémoire, mais vous restez en direct le temps du remplissage."),
            ("What does ARM do?", "À quoi sert ARMER ?", "It prepares a delay while viewers keep seeing the same thing. The buffer fills in the background, and GO applies the delay at the next keyframe. You can prepare going back to live the same way.", "Il prépare un délai sans rien changer pour les spectateurs. Le tampon se remplit en arrière-plan et GO applique le délai à la prochaine image clé. Le retour au direct se prépare de la même façon."),
            ("Can I start a stream with the delay already on?", "Puis-je démarrer avec le délai déjà actif ?", "Yes. Set the delay before you press Start Streaming in OBS. Your channel goes live once the delay has passed, so nothing is shown early.", "Oui. Réglez le délai avant de lancer le direct dans OBS. Votre chaîne passe en ligne une fois le délai écoulé."),
            ("What happens when I stop streaming?", "Que se passe-t-il à l'arrêt du direct ?", stop.0, stop.1),
            ("Where are my stream keys?", "Où sont mes clés de stream ?", "On this PC only, encrypted for your Windows account. They are sent only to the platform they belong to.", "Uniquement sur ce PC, chiffrées pour votre compte Windows. Elles ne sont envoyées qu'à leur plateforme."),
        ] {
            section(p, self.t(q, qf), y + 8.0, w);
            y = p.para(self.t(a, af), column(w).0, y + 24.0, column(w).1.min(760.0), 13.5, MUTE) + 22.0;
        }
        y = self.choices(p, "gh", &[(crate::repo(), self.t("Open on GitHub", "Ouvrir sur GitHub").into())], column(w).0, y + 4.0, |_, u| { win::open(u); });
        self.bottom = y + self.scroll;
    }

    #[allow(clippy::too_many_arguments)]
    fn number(&mut self, p: &Painter, key: &'static str, label: &str, sub: &str, value: i32, y: f32, w: f32) -> f32 {
        let (x, bw) = column(w);
        p.text(label, x, y + 11.0, 14.0, Semi, TEXT);
        p.cut(sub, x, y + 31.0, 12.5, Regular, MUTE, bw - 120.0);
        self.field(p, key, &value.to_string(), false, value.to_string(), false, r(x + bw - 90.0, y + 2.0, 90.0, 36.0), Rc::new(move |a, s| match s.trim().parse::<i32>() {
            Err(_) => a.say(a.t("Enter a number.", "Entrez un nombre.")),
            Ok(v) => if v != value { a.set(key, v) },
        }));
        y + 58.0
    }

    /// One of a few values, side by side.
    #[allow(clippy::too_many_arguments)]
    fn pick(&mut self, p: &Painter, key: &'static str, label: &str, sub: &str, l: &[(&'static str, &str)], cur: &str, y: f32, w: f32) -> f32 {
        let (x, bw) = column(w);
        p.text(label, x, y + 11.0, 14.0, Semi, TEXT);
        let wide: Vec<f32> = l.iter().map(|(_, n)| p.measure(n, 12.5, Semi) + 26.0).collect();
        let mut bx = x + bw - 3.0 - wide.iter().sum::<f32>();
        p.cut(sub, x, y + 31.0, 12.5, Regular, MUTE, bx - x - 20.0);
        p.round_box(r(bx - 3.0, y + 3.0, x + bw - bx + 3.0, 34.0), 17.0, CARD, NONE);
        for ((v, name), tw) in l.iter().zip(wide) {
            let (v, on, id) = (*v, cur == *v, format!("{key}{v}"));
            if on { p.round_box(r(bx, y + 6.0, tw, 28.0), 14.0, BUFFER, NONE); }
            p.centre(name, bx + tw / 2.0, y + 20.0, 12.5, Semi, if on || self.is_hot(&id) { TEXT } else { MUTE });
            self.on(r(bx, y + 3.0, tw, 34.0), id, move |a| a.set(key, v));
            bx += tw;
        }
        y + 58.0
    }

    fn update_row(&mut self, p: &Painter, y: f32, w: f32) -> f32 {
        let ((x, bw), (s, v)) = (column(w), self.updater.status());
        let sub = match s {
            "checking" => self.t("Checking...", "Vérification...").to_string(),
            "latest" => self.t("You have the newest version.", "Vous avez la dernière version.").into(),
            "available" => self.tf("Version {} is available.", "La version {} est disponible.", &[&v]),
            "waiting" => self.tf("Version {} installs when no stream is running and no delay is set.", "La version {} s'installera sans direct en cours ni délai réglé.", &[&v]),
            "installing" => self.tf("Installing version {}...", "Installation de la version {}...", &[&v]),
            "failed" => self.t("The update did not work. Check your internet connection and try again.", "La mise à jour a échoué. Vérifiez votre connexion et réessayez.").into(),
            "restart" => self.tf("Version {} is installed. It starts the next time you open OBS.", "La version {} est installée. Elle démarrera au prochain lancement d'OBS.", &[&v]),
            _ => format!("{}{}", self.t("Installed version: ", "Version installée : "), version()),
        };
        let label = if s == "available" { self.tf("Update to {}", "Installer la {}", &[&v]) } else { self.t("Check for updates", "Rechercher").into() };
        let cw = p.measure(&label, 13.0, Semi) + 30.0;
        p.text(self.t("Updates", "Mises à jour"), x, y + 11.0, 14.0, Semi, TEXT);
        p.cut(&sub, x, y + 31.0, 12.5, Regular, match s { "failed" => RED, "latest" | "restart" => GREEN, _ => MUTE }, bw - cw - 20.0);
        if s == "available" { self.main_button(p, "update", &label, r(x + bw - cw, y + 2.0, cw, 36.0), 13.0, |a| a.updater.check_now()); }
        else if !["checking", "installing", "waiting", "restart"].contains(&s) { self.choices(p, "upd", &[("", label)], x + bw - cw, y + 2.0, |a, _| a.updater.check_now()); }
        y + 56.0
    }

    fn settings(&mut self, p: &Painter, w: f32) {
        let mut y = self.header(p, self.t("Settings", "Paramètres"), self.t("Changes are saved right away.", "Les modifications sont enregistrées immédiatement."), w);
        let (x, bw) = column(w);
        let restart = if self.kind == Kind::Window { self.t("Applies after VantixDelay restarts.", "S'applique après redémarrage de VantixDelay.") } else { self.t("Applies after OBS restarts.", "Appliqué au redémarrage d'OBS.") };
        let c = self.snap.cfg.clone();
        y = self.pick(p, "lang", self.t("Language", "Langue"), "English, Français, Polski", &[("en", "EN"), ("fr", "FR"), ("pl", "PL")], &c.lang, y, w);
        y = self.pick(p, "mode", self.t("Buffer", "Tampon"), self.t("Instant always keeps the last seconds ready. Overlay starts when you ask.", "Instant garde les dernières secondes prêtes. Overlay démarre à la demande."), &[("instant", self.t("Instant", "Instant")), ("overlay", "Overlay")], &c.mode, y, w);
        y = self.number(p, "streamLag", self.t("Your normal stream lag, in seconds", "Votre latence habituelle, en secondes"), self.t("How far behind viewers are with no delay (0 to 60). The delay you pick then includes it.", "Le retard des spectateurs sans délai (0 à 60). Le délai choisi l'inclut alors."), c.stream_lag, y, w);
        y = self.number(p, "bufferSeconds", self.t("Instant buffer, in seconds", "Tampon instantané, en secondes"), self.t("The longest delay you can switch on without waiting (5 to 600).", "Le délai maximal disponible sans attente (5 à 600)."), c.buffer_seconds, y, w);
        let app = self.kind == Kind::Window;
        if !app {
            p.text(self.t("Hotkeys", "Raccourcis"), x, y + 11.0, 14.0, Semi, TEXT);
            p.cut(self.t("In OBS: Settings > Hotkeys, search for VantixDelay.", "Dans OBS : Paramètres > Raccourcis clavier, cherchez VantixDelay."), x, y + 31.0, 12.5, Regular, MUTE, bw);
            y += 56.0;
        }
        if app { y = self.hotkeys(p, y, w); }
        let auto = win::autostart();
        if app { y = self.option(p, "as", self.t("Start with Windows", "Démarrer avec Windows"), self.t("VantixDelay waits in the notification area, ready for OBS.", "VantixDelay attend dans la zone de notification, prêt pour OBS."), auto, y, w, move |a| {
            if !win::set_autostart(!auto) { a.say(a.t("Windows did not accept the change.", "Windows a refusé la modification.")); }
        }); }
        if app { y = self.option(p, "ct", self.t("Keep running when the window is closed", "Continuer quand la fenêtre est fermée"), self.t("VantixDelay stays in the notification area.", "VantixDelay reste dans la zone de notification."), c.close_to_tray, y, w, |a| a.set("closeToTray", !a.snap.cfg.close_to_tray)); }
        y = self.option(p, "au", self.t("Update automatically", "Mises à jour automatiques"), self.t("New versions install by themselves, never while you are streaming.", "Les nouvelles versions s'installent seules, jamais pendant un direct."), c.auto_update, y, w, |a| {
            a.set("autoUpdate", !a.snap.cfg.auto_update);
            if a.snap.cfg.auto_update { a.updater.poke(); }
        });
        y = self.update_row(p, y, w);
        if app { y = self.number(p, "rtmpPort", self.t("RTMP port", "Port RTMP"), restart, c.rtmp_port, y, w); }
        y = self.number(p, "httpPort", self.t("Control port, for the overlay, dock and CLI", "Port de contrôle, pour l'overlay, le dock et la CLI"), restart, c.http_port, y, w) + 8.0;
        if !app { p.text(&format!("VantixDelay OBS {}", version()), x, y + 8.0, 12.5, Regular, DIM); self.bottom = y + 20.0 + self.scroll; return; } // memory and time would be those of OBS
        let (mb, cpu) = win::usage();
        p.text(&format!("VantixDelay {}   ·   {}{mb} MB   ·   {}{cpu:.1} s", version(), self.t("Memory ", "Mémoire "), self.t("CPU time ", "Temps CPU ")), column(w).0, y + 8.0, 12.5, Regular, DIM);
        self.bottom = y + 20.0 + self.scroll;
    }
}
