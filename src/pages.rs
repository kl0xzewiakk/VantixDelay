//! What every page of the window looks like, in design units of 1/96 inch.
use crate::art::{accent, pill, At};
use crate::config::{default_name, ACCENTS, PLATFORMS, POSITIONS, SIZES, THEMES};
use crate::engine::DestStatus;
use crate::gdi::{icons::*, theme::*, *};
use crate::ui::{App, Do, Done, Later, BAR, TOP};
use crate::{obsvod, paths, win, LOCAL_KEY, VERSION};
use std::rc::Rc;
use W::*;

const DOTS: &str = "••••••••••••";
/// How tall the dashboard is, and where its timeline starts.
const BOARD: f32 = 590.0;
const LINE_AT: f32 = 316.0;

fn human(b: i64) -> String {
    if b < 1000 { return format!("{b} B"); }
    let (mut v, mut i) = (b as f64 / 1000.0, 0);
    while v >= 1000.0 && i < 3 { v /= 1000.0; i += 1; }
    let u = ["KB", "MB", "GB", "TB"][i];
    if v < 100.0 { format!("{v:.1} {u}") } else { format!("{v:.0} {u}") }
}

fn mark(p: &Painter, platform: &str, cx: f32, cy: f32, size: f32, c: Color) {
    let i = icons::platform(platform);
    p.icon(i.unwrap_or(GLOBE), cx, cy, size, c, i.is_some());
}

/// Where a page's content starts and how wide it is.
fn column(w: f32) -> (f32, f32) { let bw = (w - 80.0).min(820.0); ((w - bw) / 2.0, bw) }
fn board(w: f32) -> (f32, f32) { let bw = (w - 80.0).min(1120.0); ((w - bw) / 2.0, bw) }

fn armed_label(n: i32) -> String { if n == 0 { "ARM LIVE".into() } else { format!("ARM {n}s") } }

fn section(p: &Painter, t: &str, y: f32, w: f32) { p.text(t, column(w).0, y, 15.0, Semi, TEXT); }
fn card(p: &Painter, title: &str, x: f32, y: f32, w: f32, h: f32) {
    p.round_box(r(x, y, w, h), 8.0, CARD, NONE);
    p.text(title, x + 14.0, y + 18.0, 12.5, Semi, SOFT);
}

impl App {
    fn is_hot(&self, id: &str) -> bool { self.hot == id }

    pub fn paint(&mut self, p: &Painter, w: f32, h: f32) {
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
        p.restore(st);
        // Scrolled content must not be clickable underneath the bars.
        self.hit(r(0.0, 0.0, w, TOP), "", Do::Nothing);
        self.hit(r(0.0, h - BAR, w, BAR), "", Do::Nothing);
        self.tabs(p, w);
        self.status_bar(p, w, h);
        if !self.toast.is_empty() {
            let tw = (p.measure(&self.toast, 13.5, Semi) + 36.0).min(w - 60.0);
            let tx = (w - tw) / 2.0;
            p.round_box(r(tx, h - BAR - 56.0, tw, 40.0), 8.0, TEXT, NONE);
            p.cut(&self.toast, tx + 18.0, h - BAR - 36.0, 13.5, Semi, MAIN, tw - 36.0);
        }
    }

    fn tabs(&mut self, p: &Painter, w: f32) {
        p.fill(r(0.0, 0.0, w, TOP), BARS);
        p.line(0.0, TOP - 0.5, w, TOP - 0.5, LINE);
        p.logo(20.0, 14.0, 28.0);
        p.text("VantixDelay", 57.0, 28.0, 16.0, Bold, TEXT);
        let mut x = 178.0;
        for (id, label) in [("dashboard", self.t("Dashboard", "Tableau de bord")), ("multi", "Multi-stream"), ("overlay", "Overlay"), ("deck", "Stream Deck"), ("setup", self.t("Setup", "Installation"))] { x += self.tab(p, id, label, x); }
        x = w - 12.0;
        for (id, label) in [("help", self.t("Help", "Aide")), ("settings", self.t("Settings", "Paramètres"))] {
            x -= p.measure(label, 13.5, Semi) + 24.0;
            self.tab(p, id, label, x);
        }
    }

    fn tab(&mut self, p: &Painter, id: &'static str, label: &str, x: f32) -> f32 {
        let (tw, on, key) = (p.measure(label, 13.5, Semi) + 24.0, self.page == id, format!("nav{id}"));
        p.text(label, x + 12.0, 28.0, 13.5, Semi, if on || self.is_hot(&key) { TEXT } else { MUTE });
        if on { p.fill(r(x + 12.0, TOP - 3.0, tw - 24.0, 3.0), ACCENT); }
        self.on(r(x, 0.0, tw, TOP), key, move |a| { a.page = id; a.scroll = 0.0; });
        tw
    }

    /// The colour that stands for what viewers get right now.
    fn state_color(&self) -> Color { match self.snap.state { "live" => GREEN, "offline" => MUTE, _ => ACCENT } }

    fn status_bar(&mut self, p: &Painter, w: f32, h: f32) {
        let cy = h - BAR / 2.0;
        p.fill(r(0.0, h - BAR, w, BAR), BARS);
        p.line(0.0, h - BAR + 0.5, w, h - BAR + 0.5, LINE);
        let s = match self.snap.state {
            "live" => "LIVE",
            "delayed" => self.t("DELAYED", "DIFFÉRÉ"),
            "buffering" => self.t("BUFFERING", "MISE EN TAMPON"),
            "switching" => self.t("SWITCHING", "BASCULE"),
            _ => self.t("OFFLINE", "HORS LIGNE"),
        };
        p.dot(24.0, cy, 4.0, self.state_color());
        let mut x = 35.0 + p.text(s, 35.0, cy, 12.0, Bold, self.state_color()) + 20.0;
        if self.snap.state != "offline" {
            let up = self.snap.uptime;
            x += p.text(&format!("{:02}:{:02}:{:02}", up / 3600, up / 60 % 60, up % 60), x, cy, 13.0, Num, SOFT) + 20.0;
            if self.snap.bitrate > 0 { x += p.text(&format!("OBS {} kb/s", self.snap.bitrate), x, cy, 12.0, Regular, if self.snap.bitrate_limit > 0 { AMBER } else { MUTE }) + 20.0; }
            x += p.text(&self.tf("Sent {}", "Envoyé {}", &[&human(self.snap.bytes_out)]), x, cy, 12.0, Regular, MUTE) + 20.0;
        }
        if let (Some(n), true) = (self.snap.armed, self.page != "dashboard") {
            let s = armed_label(n);
            let tw = p.text(&s, x, cy, 12.0, Bold, AMBER);
            self.on(r(x - 8.0, h - BAR, tw + 16.0, BAR), "armed", |a| { a.page = "dashboard"; a.scroll = 0.0; });
        }

        let mut x = w - 14.0;
        for (l, name) in [("fr", "FR"), ("en", "EN"), ("pl", "PL")] {
            let (on, id) = (self.snap.cfg.lang == l, format!("lang{l}"));
            x -= 30.0;
            if on { p.round_box(r(x, cy - 10.0, 30.0, 20.0), 5.0, SELECT, NONE); }
            p.centre(name, x + 15.0, cy, 11.5, Bold, if on || self.is_hot(&id) { TEXT } else { MUTE });
            self.on(r(x, h - BAR, 30.0, BAR), id, move |a| a.set("lang", l));
        }
        let (by, site, hot) = (self.t("Designed by ", "Conçu par "), "www.vantixfps.pl", self.is_hot("designer"));
        x -= 18.0;
        let sw = p.right(site, x, cy, 12.0, Semi, if hot { TEXT } else { ACCENT });
        let bw = p.right(by, x - sw, cy, 12.0, Regular, MUTE);
        self.on(r(x - sw - bw, h - BAR, sw + bw, BAR), "designer", |_| { win::open(crate::DESIGNER); });
    }

    fn problem(&self) -> String {
        if !self.snap.error.is_empty() { return self.problem_text(&self.snap.error); }
        if !self.http_error.is_empty() { return self.problem_text(&self.http_error); }
        self.snap.destinations.iter().find(|d| d.enabled && !d.error.is_empty()).map_or(String::new(), |d| format!("{}: {}", d.name, self.problem_text(&d.error)))
    }

    fn dashboard(&mut self, p: &Painter, w: f32, h: f32) {
        let (x, bw) = board(w);
        let y = TOP + ((h - TOP - BAR - BOARD) / 2.0).max(14.0);
        let cur = if self.snap.state == "offline" { self.snap.target } else { self.snap.current };
        let up = cur > self.number_before;
        self.number_before = cur;
        self.now_showing(p, x, y, bw - 392.0 - 36.0, cur, up);
        self.chooser(p, x + bw - 392.0, y);
        self.timeline(p, x, y + LINE_AT, bw, cur);
        self.platforms(p, x, y + LINE_AT + 140.0, bw, up);
    }

    /// What viewers get right now, in one sentence and one number.
    fn now_showing(&mut self, p: &Painter, x: f32, y: f32, w: f32, cur: i32, up: bool) {
        let (target, lag) = (self.snap.target, self.snap.cfg.stream_lag);
        let s = match self.snap.state {
            "buffering" => self.tf("{}s delay starts in {}s", "Délai de {} s dans {} s", &[&target, &self.snap.remaining]),
            "switching" => self.t("Switching at the next keyframe", "Bascule à la prochaine image clé").into(),
            "live" => self.t("Viewers see you live", "Les spectateurs vous voient en direct").into(),
            "delayed" => self.t("Viewers are behind you by", "Retard des spectateurs").into(),
            _ if target > 0 => self.t("The next stream starts with a delay of", "Le prochain direct démarre avec").into(),
            _ => self.t("Ready for your next stream", "Prêt pour le prochain direct").to_string(),
        };
        p.cut(&s, x, y + 22.0, 17.0, Semi, self.state_color(), w);
        let tint = self.glide("tint", if cur > 0 { 1.0 } else { 0.0 });
        let c = mix(TEXT, ACCENT, tint);
        let mut end = x;
        for (s, a, dy) in self.rolling("number", &cur.to_string(), up) { end = p.big_number(&s, x, y + 122.0 + dy * 34.0, 176.0, fade(c, a)); }
        let ux = self.glide("unitx", end.round_ties_even());
        p.text("s", ux + 10.0, y + 166.0, 44.0, Num, MUTE);

        let problem = self.problem();
        let (text, c, setup) = if !problem.is_empty() { (problem, RED, false) }
            else if self.snap.bitrate_limit > 0 { (self.tf("OBS sends {} kb/s, Kick allows {} and cuts the stream. Lower the bitrate in OBS.", "OBS envoie {} kb/s, Kick en accepte {} et coupe le direct. Baissez le débit dans OBS.", &[&self.snap.bitrate, &self.snap.bitrate_limit]), AMBER, false) }
            else if self.snap.keyframe_gap > 0 {
                let g = format!("{:.1}", self.snap.keyframe_gap as f64 / 1000.0);
                (self.tf("OBS sends a keyframe every {}s, platforms want 2s. Click to see how to fix it.", "OBS envoie une image clé toutes les {} s au lieu de 2 s. Cliquez pour corriger.", &[&g]), AMBER, true)
            }
            else if self.snap.state == "offline" { (self.t("Waiting for OBS. See Setup if this is your first time.", "En attente d'OBS. Voir Installation pour la première utilisation.").into(), MUTE, false) }
            else if target > 0 && lag > 0 { (self.tf("VantixDelay adds {}s to your normal {}s of stream lag.", "VantixDelay ajoute {} s à votre latence habituelle de {} s.", &[&(target - lag), &lag]), MUTE, false) }
            else { return };
        let end = p.para(&text, x, y + 214.0, w, 13.5, if setup && self.is_hot("keygap") { TEXT } else { c });
        if setup { self.on(r(x, y + 212.0, w, end - y - 210.0), "keygap", |a| { a.page = "setup"; a.scroll = 0.0; }); }
    }

    /// Picks a delay. It applies right away, or waits for GO once ARM was pressed.
    fn chooser(&mut self, p: &Painter, x: f32, y: f32) {
        let armed = self.snap.armed;
        let (target, last) = (self.snap.target, self.snap.cfg.last_delay);
        let lit = self.glide("armed", if armed.is_some() { 1.0 } else { 0.0 });
        p.round_box(r(x, y, 392.0, 292.0), 10.0, CARD, mix(CARD, AMBER, lit));
        let (x, w) = (x + 20.0, 352.0);
        p.text(if armed.is_some() { self.t("Prepared, not applied yet", "Préparé, pas encore appliqué") } else { self.t("Choose a delay", "Choisissez un délai") }, x, y + 26.0, 14.0, Semi, mix(SOFT, AMBER, lit));
        if armed.is_some() {
            let n = self.snap.armed_in;
            if n > 0 { p.right(&self.tf("Ready in {}s", "Prêt dans {} s", &[&n]), x + w, y + 26.0, 12.5, Semi, MUTE); }
            else { p.right(self.t("Ready", "Prêt"), x + w, y + 26.0, 12.5, Semi, GREEN); }
        }

        let (b, val) = (r(x, y + 46.0, w, 56.0), armed.unwrap_or(last));
        p.round_box(b, 7.0, FIELD, FIELD_LINE);
        for (s, id, bx) in [("−", "minus", b.x), ("+", "plus", b.right() - 56.0)] {
            if self.is_hot(id) { p.round_box(r(bx + 4.0, b.y + 4.0, 48.0, 48.0), 5.0, RAISED, NONE); }
            p.centre(s, bx + 28.0, b.y + 27.0, 22.0, Regular, TEXT);
        }
        let v = val.to_string();
        let (vw, sw) = (p.measure(&v, 28.0, Num), p.measure("s", 16.0, Num));
        let vx = b.x + (w - vw - sw - 4.0) / 2.0;
        p.text(&v, vx, b.y + 28.0, 28.0, Num, TEXT);
        p.text("s", vx + vw + 4.0, b.y + 32.0, 16.0, Num, MUTE);
        self.on(r(b.x, b.y, 56.0, 56.0), "minus", move |a| a.set_value((val - 1).max(0) / 5 * 5));
        self.on(r(b.right() - 56.0, b.y, 56.0, 56.0), "plus", move |a| a.set_value(val / 5 * 5 + 5));
        let mid = r(b.x + 60.0, b.y + 1.0, w - 120.0, 54.0);
        self.hit(mid, "value", Do::Text(Rc::new(move |a| a.edit(mid, &val.to_string(), false, true, Rc::new(|a, s| if let Ok(n) = s.trim().parse() { a.set_value(n) })))));

        for (i, sec) in [0, 15, 30, 60].into_iter().enumerate() {
            let (b, id) = (r(x + i as f32 * 90.0, y + 114.0, 82.0, 42.0), format!("p{sec}"));
            let on = self.glide(&format!("preset{i}"), if armed.unwrap_or(target) == sec { 1.0 } else { 0.0 });
            p.round_box(b, 7.0, mix(if self.is_hot(&id) { RAISED } else { CARD }, if armed.is_some() { AMBER_DIM } else { SELECT }, on), mix(FIELD_LINE, if armed.is_some() { AMBER } else { ACCENT }, on));
            let label = if sec == 0 { self.t("Live", "Direct").to_string() } else { format!("{sec}s") };
            p.centre(&label, b.x + 41.0, b.y + 21.0, 14.0, Semi, TEXT);
            self.on(b, id, move |a| { if a.snap.armed.is_some() { a.engine.arm(Some(sec)) } else { a.engine.set_delay(sec) }; a.refresh(); });
        }

        let (left, main) = (r(x, y + 172.0, 116.0, 56.0), r(x + 126.0, y + 172.0, w - 126.0, 56.0));
        let (hot, on) = (self.is_hot("arm"), armed.is_some());
        p.round_box(left, 7.0, if hot { RAISED } else { CARD }, if on { FIELD_LINE } else { AMBER });
        p.centre(if on { self.t("Cancel", "Annuler") } else { self.t("ARM", "ARMER") }, left.x + 58.0, left.y + 28.0, 14.5, if on { Semi } else { Bold }, if on { SOFT } else { AMBER });
        self.on(left, "arm", |a| { if a.snap.armed.is_some() { a.engine.disarm() } else { a.engine.arm(None) } a.refresh(); });

        let hot = self.is_hot("go");
        let base = mix(if hot { BLUE_HOT } else { BLUE }, if hot { rgb(255, 205, 120) } else { AMBER }, lit);
        p.round_box(main, 7.0, base, NONE);
        let go = match armed {
            Some(0) => self.t("GO: back to live", "GO : direct").into(),
            Some(n) => format!("GO: {n}s"),
            None if target > 0 => self.t("Disable Delay", "Désactiver").into(),
            None => self.t("Enable Delay", "Activer le délai").to_string(),
        };
        let key = if on { "armed" } else if target > 0 { "off" } else { "on" };
        let ink = if on { rgb(28, 18, 2) } else { WHITE };
        if self.go_before == key { self.retext("go", &go); } // only the number changed
        self.go_before = key;
        let cx = main.x + main.w / 2.0;
        for (s, a, dy) in self.rolling("go", &go, on) { p.centre(&s, cx, main.y + 28.0 + dy * 9.0, 15.5, Bold, fade(ink, a)); }
        self.on(main, "go", |a| { a.engine.toggle(); a.refresh(); });

        let note = if on { self.t("Nothing changes for viewers until you press GO.", "Rien ne change pour les spectateurs avant GO.") }
            else { self.t("ARM prepares a delay first. You apply it later with GO.", "ARMER prépare un délai. Vous l'appliquez ensuite avec GO.") };
        p.para(note, x, y + 240.0, w, 12.5, MUTE);
    }

    /// The last seconds of the stream: right is OBS now, further left is longer ago. Drag on it to prepare a delay.
    fn timeline(&mut self, p: &Painter, x: f32, y: f32, w: f32, cur: i32) {
        let (inst, armed, lag) = (self.snap.cfg.mode == "instant", self.snap.armed, self.snap.cfg.stream_lag);
        if self.drag_id != "line" { // the scale must not move under the pointer
            let need = [60, cur, self.snap.target, armed.unwrap_or(0), if inst { self.snap.cfg.buffer_seconds } else { 0 }].into_iter().max().unwrap_or(60);
            let step = match need { ..=60 => 10, ..=120 => 20, ..=300 => 50, _ => 100 };
            self.span = ((need + step - 1) / step * step, step);
        }
        let (span, step) = self.span;

        p.text(self.t("Timeline", "Chronologie"), x, y + 13.0, 14.0, Semi, SOFT);
        let tw = p.measure(self.t("Timeline", "Chronologie"), 14.0, Semi);
        p.text(self.t("Drag on it to prepare a delay", "Glissez dessus pour préparer un délai"), x + tw + 12.0, y + 13.5, 12.5, Regular, MUTE);
        let names = [("m1", "instant", self.t("Instant Mode", "Instant Mode")), ("m2", "overlay", self.t("Overlay mode", "Overlay mode"))];
        let mut mx = x + w;
        for (id, mode, name) in names.into_iter().rev() {
            let (tw, on) = (p.measure(name, 12.5, Semi) + 24.0, self.snap.cfg.mode == mode);
            mx -= tw;
            if on { p.round_box(r(mx, y, tw, 26.0), 6.0, SELECT, NONE); }
            p.centre(name, mx + tw / 2.0, y + 13.0, 12.5, Semi, if on || self.is_hot(id) { TEXT } else { MUTE });
            self.on(r(mx, y, tw, 26.0), id, move |a| a.set("mode", mode));
            mx -= 4.0;
        }

        let track = r(x, y + 72.0, w, 26.0);
        let (right, len) = (x + w - 10.0, w - 20.0);
        let at = |s: f32| right - (s / span as f32).clamp(0.0, 1.0) * len;
        p.round_box(track, 6.0, FIELD, FIELD_LINE);
        let st = p.save();
        p.clip_path(&Path::round(track, 6.0));
        let ready = if self.snap.streaming { (self.snap.buffered + lag).min(span) } else { 0 };
        if ready > 0 { let l = if ready == span { x } else { at(ready as f32) }; p.fill(r(l, track.y, x + w - l, 26.0), RAISED); }
        let seen = self.glide("seen", cur as f32);
        if seen > 0.0 { let l = at(seen); p.fill(r(l, track.y, x + w - l, 26.0), if self.snap.state == "offline" { SELECT } else { BLUE }); }
        p.restore(st);
        let mut s = 0;
        while s <= span {
            let tx = at(s as f32);
            p.line(tx, track.bottom() + 3.0, tx, track.bottom() + 7.0, DIM);
            if s == 0 { p.right(self.t("OBS now", "OBS"), x + w, y + 114.0, 12.0, Semi, SOFT); }
            else if s < span || tx - x > 14.0 { p.centre(&format!("-{s}s"), tx, y + 114.0, 12.0, Num, MUTE); }
            else { p.text(&format!("-{s}s"), x, y + 114.0, 12.0, Num, MUTE); }
            s += step;
        }
        // Two rows, so the labels never cover each other.
        let flag = |s: f32, label: &str, row: f32, c: Color| {
            let (fx, lw) = (at(s), p.measure(label, 12.5, Semi));
            p.fill(r(fx - 1.5, y + row + 9.0, 3.0, track.bottom() - y - row - 9.0), c);
            p.text(label, (fx - lw / 2.0).clamp(x, x + w - lw), y + row, 12.5, Semi, c);
            fx
        };
        flag(seen, self.t("Viewers", "Spectateurs"), 58.0, TEXT);
        if let Some(n) = armed {
            let fx = flag(n as f32, &armed_label(n), 40.0, AMBER);
            p.dot(fx, track.y + 13.0, if self.drag_id == "line" { 9.0 } else { 7.0 }, AMBER);
        }
        let mut last = armed.unwrap_or(-1);
        self.hit(r(x, y + 34.0, w, 90.0), "line", Do::Drag(Box::new(move |a, px| {
            let v = (((right - px) / len * span as f32).round() as i32).clamp(0, span);
            let v = if v <= lag { 0 } else { v };
            if v != last { last = v; a.engine.arm(Some(v)); a.refresh(); }
        })));
    }

    fn pill(&self, p: &Painter, d: &DestStatus, x: f32, cy: f32) {
        let s = match d.state {
            "live" => "LIVE",
            "connecting" => self.t("CONNECTING", "CONNEXION"),
            "error" => self.t("ERROR", "ERREUR"),
            "off" => self.t("OFF", "DÉSACTIVÉ"),
            _ => self.t("WAITING FOR STREAM", "EN ATTENTE DU FLUX"),
        };
        let c = match d.state { "live" => GREEN, "error" => RED, _ => MUTE };
        p.round_box(r(x, cy - 9.0, p.measure(s, 10.0, Bold) + 14.0, 18.0), 5.0, mix(CARD, c, 0.16), NONE);
        p.text(s, x + 7.0, cy, 10.0, Bold, c);
    }

    fn platforms(&mut self, p: &Painter, x: f32, y: f32, w: f32, up: bool) {
        // Enabled destinations first; four fit.
        let l = std::mem::take(&mut self.snap.destinations);
        let mut order: Vec<usize> = (0..l.len()).collect();
        order.sort_by_key(|i| !l[*i].enabled);
        let mut title = self.t("Platforms", "Plateformes").to_string();
        if l.len() > 4 { title += &format!("  (+{})", l.len() - 4); }
        p.text(&title, x, y + 8.0, 14.0, Semi, SOFT);
        let cw = (w - 12.0) / 2.0;
        for (i, d) in order.iter().take(4).map(|i| &l[*i]).enumerate() {
            let (live, id) = (d.state == "live", format!("card{i}"));
            let b = r(x + (i % 2) as f32 * (cw + 12.0), y + 26.0 + (i / 2) as f32 * 56.0, cw, 48.0);
            p.round_box(b, 8.0, if self.is_hot(&id) { RAISED } else { CARD }, NONE);
            let cy = b.y + 24.0;
            mark(p, &d.platform, b.x + 28.0, cy, 20.0, if live { TEXT } else if d.enabled { MUTE } else { DIM });
            let nw = p.cut(&d.name, b.x + 52.0, cy, 14.0, Semi, if d.enabled { TEXT } else { MUTE }, 130.0).min(130.0);
            self.pill(p, d, b.x + 62.0 + nw, cy);
            if d.enabled {
                let c = if live && d.current > 0 { ACCENT } else if live { TEXT } else { DIM };
                p.right("s", b.right() - 18.0, cy + 2.5, 13.0, Num, MUTE);
                for (s, a, dy) in self.rolling(&format!("card{}", d.id), &d.current.to_string(), up) { p.right(&s, b.right() - 28.0, cy + dy * 9.0, 20.0, Num, fade(c, a)); }
            }
            self.on(b, id, |a| { a.page = "multi"; a.scroll = 0.0; });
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
        p.round_box(b, 9.0, FIELD, if hot { ACCENT } else { FIELD_LINE });
        p.draw(shown.unwrap_or(&value), x + 14.0, y + 43.0, 13.5, Regular, TEXT, -1, true, bw - 60.0);
        p.icon(COPY, b.right() - 22.0, y + 43.0, 16.0, if hot { ACCENT } else { MUTE }, false);
        self.on(b, id, move |a| a.copy(&value));
        y + 80.0
    }

    fn switch(&mut self, p: &Painter, id: &str, on: bool, x: f32, cy: f32, click: impl Fn(&mut App) + 'static) {
        let b = r(x, cy - 11.0, 40.0, 22.0);
        p.round_box(b, 11.0, if on { BLUE } else { FIELD }, if self.is_hot(id) { ACCENT } else if on { BLUE } else { DIM });
        p.dot(if on { x + 29.0 } else { x + 11.0 }, cy, 7.5, if on { WHITE } else { MUTE });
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
            p.round_box(r(x, y, w, 36.0), 7.0, if self.is_hot(&key) { RAISED } else { CARD }, FIELD_LINE);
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
        p.round_box(b, 8.0, FIELD, if self.is_hot(id) { ACCENT } else { FIELD_LINE });
        p.cut(shown, b.x + 12.0, b.y + b.h / 2.0, 13.0, Regular, if empty { MUTE } else { TEXT }, b.w - 24.0);
        self.hit(b, id, Do::Text(Rc::new(move |a| a.edit(r(b.x + 12.0, b.y, b.w - 24.0, b.h), &value, secret, false, done.clone()))));
    }

    fn main_button(&mut self, p: &Painter, id: &str, label: &str, b: Rect, px: f32, click: impl Fn(&mut App) + 'static) {
        p.round_box(b, 7.0, if self.is_hot(id) { BLUE_HOT } else { BLUE }, NONE);
        p.centre(label, b.x + b.w / 2.0, b.y + b.h / 2.0, px, Semi, WHITE);
        self.on(b, id, click);
    }

    /// A slider with steps. Press anywhere on it and drag; every new step applies at once.
    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, p: &Painter, id: &str, shown: &str, steps: i32, cur: i32, x: f32, y: f32, w: f32, pick: impl Fn(&mut App, i32) + 'static) {
        let (left, len, cy) = (x + 9.0, w - 18.0 - 52.0, y + 15.0);
        let (at, held) = (left + len * cur as f32 / (steps - 1) as f32, self.drag_id == id);
        p.round_box(r(left - 3.0, cy - 3.0, len + 6.0, 6.0), 3.0, RAISED, NONE);
        if cur > 0 { p.round_box(r(left - 3.0, cy - 3.0, at - left + 3.0, 6.0), 3.0, BLUE, NONE); }
        p.dot(at, cy, if held { 10.0 } else { 9.0 }, if held || self.is_hot(id) { ACCENT } else { BLUE });
        p.dot(at, cy, if held { 7.0 } else { 6.5 }, WHITE);
        p.right(shown, x + w, cy, 13.0, Semi, TEXT);
        let mut last = cur;
        self.hit(r(x - 4.0, y, len + 26.0, 30.0), id, Do::Drag(Box::new(move |a, px| {
            let v = (((px - left) / len * (steps - 1) as f32).round_ties_even() as i32).clamp(0, steps - 1);
            if v != last { last = v; pick(a, v); a.invalidate(); }
        })));
    }

    fn tile(&mut self, p: &Painter, id: String, on: bool, b: Rect, click: impl Fn(&mut App) + 'static) {
        p.round_box(b, 8.0, if on { SELECT } else { FIELD }, if on { ACCENT } else if self.is_hot(&id) { MUTE } else { FIELD_LINE });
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
            p.round_box(r(x, y, bw, 128.0), 8.0, CARD, NONE);
            mark(p, &d.platform, x + 32.0, y + 32.0, 24.0, if d.enabled { ACCENT } else { DIM });
            p.cut(&d.name, x + 58.0, y + 32.0, 15.0, Semi, TEXT, 150.0);
            self.pill(p, d, x + 66.0 + p.measure(&d.name, 15.0, Semi).min(150.0), y + 32.0);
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
            self.field(p, &key("key"), if d.has_key { DOTS } else { self.t("Uses the stream key from OBS", "Utilise la clé de stream d'OBS") }, !d.has_key, String::new(), true,
                r(x + 30.0 + fw, y + 60.0, fw, 36.0), Rc::new(move |a, s| if !s.trim().is_empty() { f(a, s) }));
            let bad = !d.error.is_empty();
            let e = self.problem_text(&d.error);
            p.cut(if bad { &e } else { self.t("Server URL", "URL du serveur") }, x + 18.0, y + 111.0, 11.5, Regular, if bad { RED } else { DIM }, fw);
            p.text(self.t("Stream key", "Clé de stream"), x + 30.0 + fw, y + 111.0, 11.5, Regular, DIM);
            if d.has_key {
                let cl = self.t("Use OBS key instead", "Utiliser la clé d'OBS");
                let cw = p.measure(cl, 11.5, Semi);
                p.right(cl, x + bw - 18.0, y + 111.0, 11.5, Semi, if self.is_hot(&key("clr")) { TEXT } else { ACCENT });
                let f = text("key");
                self.on(r(x + bw - 18.0 - cw, y + 101.0, cw, 20.0), key("clr"), move |a| f(a, String::new()));
            }
            y += 140.0;
        }
        self.snap.destinations = l;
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
            p.round_box(b, 7.0, col, if on { WHITE } else if self.is_hot(&id) { ACCENT } else { col });
            if on { p.round_box(r(b.x - 2.5, b.y - 2.5, 33.0, 33.0), 9.0, NONE, WHITE); }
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
        p.round_box(r(rx, y, rw, sh + 92.0), 8.0, CARD, NONE);
        p.text(self.t("Preview", "Aperçu"), rx + 14.0, y + 22.0, 12.5, Semi, SOFT);
        let mut tx = rx + rw - 12.0;
        for (v, en, fr) in [("delayed", "Delayed", "Différé"), ("adding", "Adding Delay", "Ajout"), ("live", "Live", "Direct")] {
            let (tab, on, id) = (self.t(en, fr), self.preview == v, format!("pv{v}"));
            let cw = p.measure(tab, 11.5, Semi) + 18.0;
            tx -= cw;
            let b = r(tx, y + 10.0, cw, 24.0);
            if on { p.round_box(b, 6.0, SELECT, NONE); }
            p.centre(tab, tx + cw / 2.0, y + 22.0, 11.5, Semi, if on || self.is_hot(&id) { TEXT } else { MUTE });
            self.on(b, id, move |a| { a.preview = v; if !a.snap.preview.is_empty() { a.in_obs(v); } });
        }
        let s = r(rx + 12.0, y + 44.0, sw, sh);
        p.round_box(s, 6.0, rgb(36, 41, 49), NONE);
        self.preview_overlay(p, s, size);
        let (idle, shown) = (self.snap.state == "offline", !self.snap.preview.is_empty());
        p.cut(if idle { self.t("Show in OBS without a stream", "Afficher dans OBS sans direct") } else { self.t("Show in OBS: off while streaming", "Afficher dans OBS : inactif en direct") },
            rx + 14.0, s.bottom() + 24.0, 13.0, Semi, if idle { TEXT } else { DIM }, rw - 78.0);
        self.switch(p, "pvobs", shown, rx + rw - 54.0, s.bottom() + 24.0, move |a| { let v = if shown { "" } else { a.preview }; a.in_obs(v); });
        y += sh + 92.0;

        y = left.max(y) + 6.0;
        y = self.copyable(p, "ovurl", self.t("Overlay URL: add it in OBS as a Browser Source, 1920 x 1080", "URL de l'overlay : à ajouter dans OBS comme source navigateur, 1920 x 1080"), self.base() + "/overlay", y, w, None);
        y = self.copyable(p, "dockurl", self.t("Control panel: add in OBS under Docks > Custom Browser Docks", "Panneau de contrôle : dans OBS, Docks > Docks navigateur personnalisés"), self.base() + "/", y, w, None);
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
        p.round_box(r(x, y, bw, 132.0), 8.0, CARD, NONE);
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
        p.line(x + 16.0, y + 78.0, x + bw - 16.0, y + 78.0, FIELD_LINE);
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
                p.round_box(b, 7.0, SELECT, if self.is_hot("getkey") { ACCENT } else { SELECT });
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
        for (q, qf, a, af) in [
            ("What is the difference between the two modes?", "Quelle est la différence entre les deux modes ?", "Instant mode always keeps the last seconds ready, so a delay starts right away. Overlay mode only starts buffering when you ask, so it uses less memory but you stay live until the buffer is full.", "Le mode instantané garde toujours les dernières secondes prêtes : le délai démarre aussitôt. Le mode overlay ne met en tampon qu'à la demande : moins de mémoire, mais vous restez en direct le temps du remplissage."),
            ("What does ARM do?", "À quoi sert ARMER ?", "It prepares a delay while viewers keep seeing the same thing. The buffer fills in the background, and GO applies the delay at the next keyframe. You can prepare going back to live the same way.", "Il prépare un délai sans rien changer pour les spectateurs. Le tampon se remplit en arrière-plan et GO applique le délai à la prochaine image clé. Le retour au direct se prépare de la même façon."),
            ("Can I start a stream with the delay already on?", "Puis-je démarrer avec le délai déjà actif ?", "Yes. Set the delay before you press Start Streaming in OBS. Your channel goes live once the delay has passed, so nothing is shown early.", "Oui. Réglez le délai avant de lancer le direct dans OBS. Votre chaîne passe en ligne une fois le délai écoulé."),
            ("What happens when I stop streaming?", "Que se passe-t-il à l'arrêt du direct ?", "The delayed part still plays out for viewers, then the stream ends. Go back to live first to end right away.", "La partie différée est diffusée jusqu'au bout, puis le direct s'arrête. Revenez au direct d'abord pour terminer tout de suite."),
            ("Where are my stream keys?", "Où sont mes clés de stream ?", "On this PC only, encrypted for your Windows account. They are sent only to the platform they belong to.", "Uniquement sur ce PC, chiffrées pour votre compte Windows. Elles ne sont envoyées qu'à leur plateforme."),
        ] {
            section(p, self.t(q, qf), y + 8.0, w);
            y = p.para(self.t(a, af), column(w).0, y + 24.0, column(w).1.min(760.0), 13.5, MUTE) + 22.0;
        }
        y = self.choices(p, "gh", &[(crate::REPO, self.t("Open on GitHub", "Ouvrir sur GitHub").into())], column(w).0, y + 4.0, |_, u| { win::open(u); });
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

    fn update_row(&mut self, p: &Painter, y: f32, w: f32) -> f32 {
        let ((x, bw), (s, v)) = (column(w), self.updater.status());
        let sub = match s {
            "checking" => self.t("Checking...", "Vérification...").to_string(),
            "latest" => self.t("You have the newest version.", "Vous avez la dernière version.").into(),
            "available" => self.tf("Version {} is available.", "La version {} est disponible.", &[&v]),
            "waiting" => self.tf("Version {} installs when no stream is running and no delay is set.", "La version {} s'installera sans direct en cours ni délai réglé.", &[&v]),
            "installing" => self.tf("Installing version {}...", "Installation de la version {}...", &[&v]),
            "failed" => self.t("The update did not work. Check your internet connection and try again.", "La mise à jour a échoué. Vérifiez votre connexion et réessayez.").into(),
            _ => format!("{}{VERSION}", self.t("Installed version: ", "Version installée : ")),
        };
        let label = if s == "available" { self.tf("Update to {}", "Installer la {}", &[&v]) } else { self.t("Check for updates", "Rechercher").into() };
        let cw = p.measure(&label, 13.0, Semi) + 30.0;
        p.text(self.t("Updates", "Mises à jour"), x, y + 11.0, 14.0, Semi, TEXT);
        p.cut(&sub, x, y + 31.0, 12.5, Regular, match s { "failed" => RED, "latest" => GREEN, _ => MUTE }, bw - cw - 20.0);
        if s == "available" { self.main_button(p, "update", &label, r(x + bw - cw, y + 2.0, cw, 36.0), 13.0, |a| a.updater.check_now()); }
        else if !["checking", "installing", "waiting"].contains(&s) { self.choices(p, "upd", &[("", label)], x + bw - cw, y + 2.0, |a, _| a.updater.check_now()); }
        y + 56.0
    }

    fn settings(&mut self, p: &Painter, w: f32) {
        let mut y = self.header(p, self.t("Settings", "Paramètres"), self.t("Changes are saved right away.", "Les modifications sont enregistrées immédiatement."), w);
        let restart = self.t("Applies after VantixDelay restarts.", "S'applique après redémarrage de VantixDelay.");
        let c = self.snap.cfg.clone();
        y = self.number(p, "streamLag", self.t("Your normal stream lag, in seconds", "Votre latence habituelle, en secondes"), self.t("How far behind viewers are with no delay (0 to 60). The delay you pick then includes it.", "Le retard des spectateurs sans délai (0 à 60). Le délai choisi l'inclut alors."), c.stream_lag, y, w);
        y = self.number(p, "bufferSeconds", self.t("Instant buffer, in seconds", "Tampon instantané, en secondes"), self.t("The longest delay you can switch on without waiting (5 to 600).", "Le délai maximal disponible sans attente (5 à 600)."), c.buffer_seconds, y, w);
        y = self.hotkeys(p, y, w);
        let auto = win::autostart();
        y = self.option(p, "as", self.t("Start with Windows", "Démarrer avec Windows"), self.t("VantixDelay waits in the notification area, ready for OBS.", "VantixDelay attend dans la zone de notification, prêt pour OBS."), auto, y, w, move |a| {
            if !win::set_autostart(!auto) { a.say(a.t("Windows did not accept the change.", "Windows a refusé la modification.")); }
        });
        y = self.option(p, "ct", self.t("Keep running when the window is closed", "Continuer quand la fenêtre est fermée"), self.t("VantixDelay stays in the notification area.", "VantixDelay reste dans la zone de notification."), c.close_to_tray, y, w, |a| a.set("closeToTray", !a.snap.cfg.close_to_tray));
        y = self.option(p, "au", self.t("Update automatically", "Mises à jour automatiques"), self.t("New versions install by themselves, never while you are streaming.", "Les nouvelles versions s'installent seules, jamais pendant un direct."), c.auto_update, y, w, |a| {
            a.set("autoUpdate", !a.snap.cfg.auto_update);
            if a.snap.cfg.auto_update { a.updater.poke(); }
        });
        y = self.update_row(p, y, w);
        y = self.number(p, "rtmpPort", self.t("RTMP port", "Port RTMP"), restart, c.rtmp_port, y, w);
        y = self.number(p, "httpPort", self.t("Control port, for the overlay, dock and CLI", "Port de contrôle, pour l'overlay, le dock et la CLI"), restart, c.http_port, y, w) + 8.0;
        let (mb, cpu) = win::usage();
        p.text(&format!("VantixDelay {VERSION}   ·   {}{mb} MB   ·   {}{cpu:.1} s", self.t("Memory ", "Mémoire "), self.t("CPU time ", "Temps CPU ")), column(w).0, y + 8.0, 12.5, Regular, DIM);
        self.bottom = y + 20.0 + self.scroll;
    }
}
