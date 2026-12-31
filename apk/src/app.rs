//! The app itself: its state, every screen, and what taps do.
use crate::{icons as ic, store::*, util::*, Env};
use std::collections::VecDeque;
use std::sync::{atomic::Ordering::SeqCst, Mutex, MutexGuard};

// The PC app's palette.
const BASE: u32 = 0x0b0d13; const SIDE: u32 = 0x11141c; const CARD: u32 = 0x151924; const RAISED: u32 = 0x1a1f2c; const INPUT: u32 = 0x0e1118;
const LINE: u32 = 0x1e2433; const LINE2: u32 = 0x262f42; const TEXT: u32 = 0xf1f5f9; const DIM: u32 = 0x94a3b8; const MUTED: u32 = 0x64748b; const WHITE: u32 = 0xffffff;
const ACCENT: u32 = 0x5865f2; const GREEN: u32 = 0x10b981; const AMBER: u32 = 0xf59e0b; const RED: u32 = 0xef4444; const CYAN: u32 = 0x06b6d4;

#[derive(Clone, Copy, PartialEq)] enum Tab { Home, Files, Moves, Settings }
#[derive(Clone, PartialEq)] enum Sheet { None, Add, Folder, Setup, Item(u64), Delete(u64), Forget, Logs }
#[derive(Clone, Copy, PartialEq)] enum Kind { Folder, Video, Music, Image, Archive, Code, Text, Other }
#[derive(Clone, PartialEq)] enum Msg {
    Nothing, Go(Tab), Show(usize), Enter(String), Sheet(Sheet), Pick, MakeFolder, Save(u64), Delete(u64), Connect, Forget, Portal, Refresh, Stop, Clear, Search,
}
enum Job { List, Connect { token: String, guild: String, pass: String }, Upload { uri: String, folder: String }, Save { id: u64, uri: String }, Folder(String), Delete(u64) }
struct Move { name: String, up: bool, done: u64, total: u64, end: Option<bool> }

struct App {
    api: String, link: Option<Link>, files: Vec<Entry>, online: bool, busy: bool, jobs: VecDeque<Job>, moves: Vec<Move>, base: u64, logs: Vec<(String, u8)>,
    tab: Tab, filter: usize, folder: String, searching: bool, sheet: Sheet, fields: [String; 5], pick_to: String, save_id: u64,
    toast: Option<(String, u8, i64)>, now: i64, zone: i32,
    scroll: f32, most: f32, speed: f32, down: Option<(f32, f32, f32, bool)>, last: (f32, i64), hits: Vec<([f32; 4], Msg)>, effects: W,
}
static APP: Mutex<App> = Mutex::new(App {
    api: String::new(), link: None, files: vec![], online: false, busy: false, jobs: VecDeque::new(), moves: vec![], base: 0, logs: vec![],
    tab: Tab::Home, filter: 0, folder: String::new(), searching: false, sheet: Sheet::None, fields: [const { String::new() }; 5], pick_to: String::new(), save_id: 0,
    toast: None, now: 0, zone: 0, scroll: 0.0, most: 0.0, speed: 0.0, down: None, last: (0.0, 0), hits: vec![], effects: W(vec![]),
});
fn app() -> MutexGuard<'static, App> { APP.lock().unwrap_or_else(|e| e.into_inner()) }

// Text boxes, by the number Java knows them by.
const F_TOKEN: usize = 0; const F_GUILD: usize = 1; const F_PASS: usize = 2; const F_NAME: usize = 3; const F_SEARCH: usize = 4;

pub fn log(t: &str, tone: u8) { let mut a = app(); a.logs.insert(0, (t.into(), tone)); a.logs.truncate(200); }
/// Bytes of the running transfer that were done before the part now on its way.
pub fn base(n: u64) { app().base = n }

/// Everything Java asks for. The numbers are listed in Core.java.
pub fn entry(e: Env, op: i32, b: &[u8]) -> Vec<u8> {
    let mut r = R(b);
    if op == 5 { work(e); return vec![] }
    let mut a = app();
    match op {
        0 => {
            let n = r.i32() as usize;
            a.api = String::from_utf8_lossy(r.take(n)).into_owned();
            let t = r.rest();
            let v: Vec<&str> = t.split('\n').collect();
            if a.link.is_none() && v.len() == 7 {
                a.link = Some(Link { token: v[0].into(), guild: v[1].into(), index: v[2].into(), data: v[3].into(), key: unhex(v[4]), bot: v[5].into(), server: v[6].into() });
                a.queue(Job::List);
            }
        }
        1 => { let (w, h, top, bottom) = (r.f(), r.f(), r.f(), r.f()); a.now = r.i64(); a.zone = r.i32(); return a.draw(w, h, top, bottom) }
        2 => { let k = r.i32(); let (x, y) = (r.f(), r.f()); a.now = r.i64(); a.touch(k, x, y) }
        3 => { let i = r.i32() as usize; if i < 5 { a.fields[i] = r.rest(); if i == F_SEARCH { a.scroll = 0.0 } } }
        4 => {      // the Back button; an empty answer lets Android close the app
            if a.sheet != Sheet::None { a.on(Msg::Sheet(Sheet::None)) }
            else if a.searching { a.on(Msg::Search) }
            else if a.tab == Tab::Files && !a.folder.is_empty() { let up = parent(&a.folder); a.on(Msg::Enter(up)) }
            else if a.tab != Tab::Home { a.on(Msg::Go(Tab::Home)) }
            else { return vec![] }
            a.effects.i32(0).s("");
        }
        6 => { let to = a.pick_to.clone(); for u in r.rest().lines() { a.queue(Job::Upload { uri: u.into(), folder: to.clone() }) } }
        7 => {
            let n = r.i64() as u64 + a.base;
            if let Some(m) = a.moves.last_mut() { if m.end.is_none() { m.done = if m.total > 0 { n.min(m.total) } else { n } } }
        }
        8 => { let id = a.save_id; let uri = r.rest(); a.queue(Job::Save { id, uri }) }
        _ => {}
    }
    std::mem::take(&mut a.effects.0)
}

// ------------------------------------------------------------------ worker thread

fn work(e: Env) {
    loop {
        let (job, link, api) = {
            let mut a = app();
            let Some(j) = a.jobs.pop_front() else { a.busy = false; drop(a); e.up(9, b""); return };
            (j, a.link.clone().unwrap_or_default(), a.api.clone())
        };
        let mut s = Store { e, api, l: link };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut s, job))).unwrap_or_else(|_| Err(Oops { text: "Something went wrong.".into(), code: -1 }));
        let mut a = app();
        if let Err(o) = r {
            if o.code == 0 || o.code == 401 { a.online = false }
            a.jobs.clear();
            a.logs.insert(0, (o.text.clone(), 2));
            a.toast(&o.text, 2);
        }
        drop(a);
        e.up(9, b"");
    }
}

fn run(s: &mut Store, job: Job) -> Result<(), Oops> {
    match job {
        Job::List => { let v = s.list()?; let mut a = app(); a.files = v; a.online = true; if !a.folder.is_empty() { let f = a.folder.clone(); if !a.files.iter().any(|e| e.path.starts_with(&f)) { a.folder.clear() } } }
        Job::Connect { token, guild, pass } => {
            s.l = Link { token, guild, ..Default::default() };
            let v = s.connect(&pass)?;
            let l = &s.l;
            let t = [&l.token, &l.guild, &l.index, &l.data, &hex(&l.key), &l.bot.replace('\n', " "), &l.server.replace('\n', " ")].map(|x| x.to_string()).join("\n");
            let saved = s.e.up(10, t.as_bytes()).is_some();
            let mut a = app();
            a.toast(&if saved { format!("Connected to {}", l.server) } else { "Connected, but the settings could not be saved".into() }, if saved { 1 } else { 2 });
            a.link = Some(s.l.clone()); a.files = v; a.online = true; a.folder.clear();
            a.fields[F_TOKEN].clear(); a.fields[F_PASS].clear();
            if a.sheet == Sheet::Setup { a.sheet = Sheet::None }
        }
        Job::Upload { uri, folder } => {
            let Some(i) = s.e.up(4, uri.as_bytes()) else { return Err(Oops { text: "Cannot open that file.".into(), code: -1 }) };
            let mut r = R(&i);
            let total = r.i64().max(0) as u64;
            let name = clean(&r.rest());
            begin(&name, true, total);
            let got = s.upload(&format!("{folder}{name}"));
            s.e.up(6, b"");
            finish(got.is_ok());
            let e = got?;
            app().files.insert(0, e);
            log(&format!("Uploaded {name}"), 1);
        }
        Job::Save { id, uri } => {
            let e = find(id)?;
            if s.e.up(7, uri.as_bytes()).is_none() { return Err(Oops { text: "Cannot write there.".into(), code: -1 }) }
            begin(leaf(&e.path), false, e.size);
            let got = s.download(&e);
            let closed = s.e.up(11, &[got.is_ok() as u8]).is_some();
            finish(got.is_ok() && closed);
            got?;
            if !closed { return Err(Oops { text: "Error writing the file. Is the storage full?".into(), code: -1 }) }
            let t = format!("Saved {}", leaf(&e.path));
            log(&t, 1);
            app().toast(&t, 1);
        }
        Job::Folder(p) => { let e = s.folder(&p)?; app().files.insert(0, e) }
        Job::Delete(id) => {
            let e = find(id)?;
            let mut all: Vec<Entry> = if is_dir(&e.path) { app().files.iter().filter(|f| f.id != id && f.path.starts_with(&e.path)).cloned().collect() } else { vec![] };
            all.push(e.clone());
            for f in all { s.delete(&f)?; app().files.retain(|x| x.id != f.id); s.e.up(9, b""); }
            log(&format!("Deleted {}", leaf(&e.path)), 1);
        }
    }
    Ok(())
}
fn begin(name: &str, up: bool, total: u64) { let mut a = app(); a.base = 0; a.moves.push(Move { name: name.into(), up, done: 0, total, end: None }) }
fn finish(ok: bool) { if let Some(m) = app().moves.last_mut() { m.end = Some(ok); if ok { m.done = m.total } } }
fn find(id: u64) -> Result<Entry, Oops> { app().files.iter().find(|f| f.id == id).cloned().ok_or(Oops { text: "That file is no longer there.".into(), code: -1 }) }

// ------------------------------------------------------------------ paths and kinds

fn is_dir(p: &str) -> bool { p.ends_with('/') }
fn leaf(p: &str) -> &str { let q = p.strip_suffix('/').unwrap_or(p); q.rsplit('/').next().unwrap_or(q) }
fn parent(p: &str) -> String { let q = p.strip_suffix('/').unwrap_or(p); q.rfind('/').map_or(String::new(), |i| q[..i + 1].into()) }
fn clean(n: &str) -> String { let t = n.trim().replace(['/', '\\', '\n'], "_"); if t.is_empty() { "file".into() } else { t } }
fn kind(p: &str) -> Kind {
    if is_dir(p) { return Kind::Folder }
    match p.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "webm" => Kind::Video, "mp3" | "wav" | "flac" | "aac" | "ogg" => Kind::Music,
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "heic" => Kind::Image, "zip" | "rar" | "7z" | "tar" | "gz" | "iso" | "apk" => Kind::Archive,
        "json" | "js" | "ts" | "jsx" | "tsx" | "py" | "go" | "rs" | "html" | "css" | "c" | "cpp" | "sh" | "yaml" | "yml" | "blood" => Kind::Code,
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" => Kind::Text, _ => Kind::Other,
    }
}
fn look(k: Kind) -> (&'static [f32], u32) {
    match k { Kind::Folder => (ic::FOLDER, AMBER), Kind::Video => (ic::VIDEO, ACCENT), Kind::Music => (ic::MUSIC, RED), Kind::Image => (ic::IMAGE, CYAN), Kind::Archive => (ic::ARCHIVE, AMBER), Kind::Code => (ic::CODE, ACCENT), Kind::Text => (ic::TEXT, GREEN), Kind::Other => (ic::FILE, DIM) }
}
const GROUPS: [&str; 5] = ["All", "Media", "Documents", "Archives", "Other"];
fn group(k: Kind) -> usize { match k { Kind::Video | Kind::Music | Kind::Image => 1, Kind::Text | Kind::Code => 2, Kind::Archive => 3, _ => 4 } }

// ------------------------------------------------------------------ drawing: a list of shapes for Java's canvas, in dp

struct Ui { o: W, hits: Vec<([f32; 4], Msg)>, clip: Option<(f32, f32)> }
fn ink(c: u32, alpha: f32) -> i32 { (((alpha * 255.0) as u32) << 24 | c) as i32 }
const LEFT: u8 = 0; const MID: u8 = 2; const RIGHT: u8 = 4; const BOLD: u8 = 1;

impl Ui {
    fn fill(&mut self, r: [f32; 4], round: f32, c: i32) { self.o.u8(1).f(&r).f(&[round]).i32(c); }
    fn edge(&mut self, r: [f32; 4], round: f32, c: i32) { self.o.u8(2).f(&r).f(&[round]).i32(c); }
    /// One line of text, `y` its middle, cut with "..." at `w`.
    fn text(&mut self, x: f32, y: f32, w: f32, size: f32, c: u32, how: u8, s: &str) { self.o.u8(3).f(&[x, y, w, size]).i32(ink(c, 1.0)).u8(how).s(s); }
    fn icon(&mut self, i: &[f32], x: f32, y: f32, size: f32, c: u32) { self.o.u8(4).f(&[x, y, size / 24.0]).i32(ink(c, 1.0)).i32(i.len() as i32).f(i); }
    fn para(&mut self, x: f32, y: f32, w: f32, size: f32, c: u32, s: &str) { self.o.u8(7).f(&[x, y, w, size]).i32(ink(c, 1.0)).s(s); }
    fn field(&mut self, id: usize, r: [f32; 4], kind: u8, hint: &str, now: &str) { self.fill(r, 8.0, ink(INPUT, 1.0)); self.edge(r, 8.0, ink(LINE2, 1.0)); self.o.u8(8).u8(id as u8).f(&r).u8(kind).s(hint).s(now); }
    fn card(&mut self, r: [f32; 4]) { self.fill(r, 12.0, ink(CARD, 1.0)); self.edge(r, 12.0, ink(LINE, 1.0)); }
    fn hit(&mut self, r: [f32; 4], m: Msg) {
        let (mut y, mut h) = (r[1], r[3]);
        if let Some((top, end)) = self.clip { let e = (y + h).min(end); y = y.max(top); h = e - y; }
        if h > 0.0 { self.hits.push(([r[0], y, r[2], h], m)) }
    }
    fn button(&mut self, r: [f32; 4], s: &str, c: u32, on: bool, m: Msg) {
        let solid = c == ACCENT || c == RED;
        self.fill(r, 8.0, if solid { ink(c, if on { 1.0 } else { 0.35 }) } else { ink(RAISED, 1.0) });
        if !solid { self.edge(r, 8.0, ink(LINE2, 1.0)) }
        self.text(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, r[2] - 12.0, 14.0, if !on { DIM } else if solid { WHITE } else { TEXT }, MID | BOLD, s);
        self.hit(r, if on { m } else { Msg::Nothing });
    }
    fn logo(&mut self, x: f32, y: f32, s: f32) {
        self.fill([x, y, s, s], s * 0.27, ink(ACCENT, 1.0));
        let k = s * 0.66 / 24.0; let (x, y) = (x + s * 0.17, y + s * 0.17);
        self.fill([x + k, y + 4.0 * k, 16.0 * k, 16.0 * k], 8.0 * k, ink(WHITE, 1.0));
        self.fill([x + 4.0 * k, y + 10.0 * k, 19.0 * k, 10.0 * k], 5.0 * k, ink(WHITE, 1.0));
    }
    fn bar(&mut self, x: f32, y: f32, w: f32, part: f32, c: u32) { self.fill([x, y, w, 4.0], 2.0, ink(LINE2, 1.0)); if part > 0.0 { self.fill([x, y, (w * part.min(1.0)).max(4.0), 4.0], 2.0, ink(c, 1.0)) } }
}

impl App {
    fn toast(&mut self, t: &str, tone: u8) { self.toast = Some((t.into(), tone, 0)) }
    /// Adds a job and has Java start the worker if it is not running.
    fn queue(&mut self, j: Job) {
        self.jobs.push_back(j);
        if !self.busy { self.busy = true; STOP.store(false, SeqCst); self.effects.i32(1).s(""); }
    }
    fn setup_first(&mut self) -> bool { if self.link.is_none() { self.sheet = Sheet::Setup; true } else { false } }

    fn on(&mut self, m: Msg) {
        match m {
            Msg::Nothing => return,
            Msg::Go(t) => { self.tab = t; self.scroll = 0.0; self.searching = false; self.fields[F_SEARCH].clear(); self.filter = 0; if t == Tab::Files { self.folder.clear() } }
            Msg::Show(g) => { self.tab = Tab::Files; self.filter = g; self.scroll = 0.0 }
            Msg::Enter(p) => { self.tab = Tab::Files; self.folder = p; self.filter = 0; self.scroll = 0.0; self.searching = false; self.fields[F_SEARCH].clear() }
            Msg::Search => { self.searching = !self.searching; self.tab = Tab::Files; self.scroll = 0.0; self.fields[F_SEARCH].clear() }
            Msg::Sheet(s) => {
                if s == Sheet::Folder { self.fields[F_NAME].clear() }
                if self.sheet == Sheet::Setup && s != Sheet::Setup { self.fields[F_PASS].clear() }
                if (s == Sheet::Add || s == Sheet::Folder) && self.setup_first() { return }
                if s == Sheet::Setup { if let Some(l) = &self.link { self.fields[F_GUILD] = l.guild.clone() } }
                self.sheet = s
            }
            Msg::Pick => { self.sheet = Sheet::None; if self.setup_first() { return } self.pick_to = self.here(); self.effects.i32(2).s(""); }
            Msg::MakeFolder => {
                if self.fields[F_NAME].trim().is_empty() { return self.toast("Give the folder a name", 2) }
                let p = format!("{}{}/", self.here(), clean(&self.fields[F_NAME]));
                if self.files.iter().any(|f| f.path == p) { return self.toast("That folder already exists", 2) }
                self.sheet = Sheet::None;
                self.queue(Job::Folder(p))
            }
            Msg::Save(id) => { self.sheet = Sheet::None; self.save_id = id; if let Some(f) = self.files.iter().find(|f| f.id == id) { let n = leaf(&f.path).to_string(); self.effects.i32(3).s(&n); } }
            Msg::Delete(id) => { self.sheet = Sheet::None; self.queue(Job::Delete(id)) }
            Msg::Connect => {
                if self.busy { return }
                let old = self.link.as_ref().map_or(String::new(), |l| l.token.clone());
                let t = self.fields[F_TOKEN].trim().to_string();
                self.queue(Job::Connect { token: if t.is_empty() { old } else { t }, guild: self.fields[F_GUILD].trim().into(), pass: self.fields[F_PASS].clone() })
            }
            Msg::Forget => { if self.busy { return } self.sheet = Sheet::None; self.link = None; self.files.clear(); self.online = false; self.folder.clear(); self.moves.clear(); self.fields = Default::default(); self.effects.i32(6).s(""); }
            Msg::Portal => { self.effects.i32(4).s("https://discord.com/developers/applications"); }
            Msg::Refresh => { if self.setup_first() || self.busy { return } self.queue(Job::List) }
            Msg::Stop => { STOP.store(true, SeqCst); self.effects.i32(7).s(""); }
            Msg::Clear => self.moves.retain(|m| m.end.is_none()),
        }
        self.effects.i32(5).s("");
    }
    /// The folder that uploads and new folders go into.
    fn here(&self) -> String { if self.tab == Tab::Files { self.folder.clone() } else { String::new() } }

    /// `k`: 0 down, 1 move, 2 up, 3 cancelled.
    fn touch(&mut self, k: i32, x: f32, y: f32) {
        match (k, self.down) {
            (0, _) => { self.down = Some((x, y, self.scroll, false)); self.speed = 0.0; self.last = (y, self.now) }
            (1, Some((x0, y0, s0, drag))) => {
                let drag = drag || (y - y0).abs() > 10.0 || (x - x0).abs() > 16.0;
                self.down = Some((x0, y0, s0, drag));
                if drag && self.sheet == Sheet::None {
                    self.scroll = (s0 + y0 - y).clamp(0.0, self.most);
                    let dt = (self.now - self.last.1) as f32;
                    if dt > 0.0 { self.speed = self.speed * 0.4 + (self.last.0 - y) / dt * 0.6; self.last = (y, self.now) }
                }
            }
            (2, Some((_, _, _, drag))) => {
                self.down = None;
                if drag { if self.now - self.last.1 > 60 || self.sheet != Sheet::None { self.speed = 0.0 } self.last.1 = self.now; return }
                if let Some((_, m)) = self.hits.iter().rev().find(|(r, _)| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]) { let m = m.clone(); self.on(m) }
            }
            _ => { self.down = None; self.speed = 0.0 }
        }
    }

    fn row(&self, u: &mut Ui, f: &Entry, y: f32, w: f32, full: bool) {
        let (i, c) = look(kind(&f.path));
        u.icon(i, 20.0, y + 17.0, 24.0, c);
        u.text(58.0, y + 20.0, w - 116.0, 15.0, TEXT, LEFT, leaf(&f.path));
        let mut s = if is_dir(&f.path) { let n = self.files.iter().filter(|e| e.path.starts_with(&f.path) && !is_dir(&e.path)).count(); if n == 1 { "1 file".into() } else { format!("{n} files") } } else { format!("{}  ·  {}", size(f.size), date(f.time as i64 + self.zone as i64)) };
        if full { let p = parent(&f.path); if !p.is_empty() { s = format!("{s}  ·  {}", p.trim_end_matches('/')) } }
        u.text(58.0, y + 39.0, w - 116.0, 12.0, DIM, LEFT, &s);
        u.hit([0.0, y, w - 48.0, 58.0], if is_dir(&f.path) { Msg::Enter(f.path.clone()) } else { Msg::Sheet(Sheet::Item(f.id)) });
        u.icon(ic::DOTS, w - 40.0, y + 18.0, 22.0, DIM);
        u.hit([w - 48.0, y, 48.0, 58.0], Msg::Sheet(Sheet::Item(f.id)));
    }
    fn empty(&self, u: &mut Ui, y: f32, w: f32, i: &[f32], t: &str, s: &str) {
        u.icon(i, w / 2.0 - 22.0, y + 30.0, 44.0, MUTED);
        u.text(w / 2.0, y + 98.0, w - 40.0, 15.0, TEXT, MID | BOLD, t);
        u.text(w / 2.0, y + 120.0, w - 40.0, 13.0, DIM, MID, s);
    }

    fn draw(&mut self, w: f32, h: f32, top: f32, bottom: f32) -> Vec<u8> {
        let mut u = Ui { o: W(vec![]), hits: vec![], clip: None };
        // Coasting after a flick.
        if self.down.is_none() && self.speed != 0.0 {
            let dt = ((self.now - self.last.1) as f32).clamp(0.0, 50.0);
            self.last.1 = self.now;
            self.scroll += self.speed * dt;
            self.speed *= 0.996f32.powf(dt);
            if self.speed.abs() < 0.02 || self.scroll <= 0.0 || self.scroll >= self.most { self.speed = 0.0 }
        }
        self.scroll = self.scroll.clamp(0.0, self.most);
        if let Some(t) = &mut self.toast { if t.2 == 0 { t.2 = self.now + 4000 } if self.now > t.2 { self.toast = None } }

        u.fill([0.0, 0.0, w, h], 0.0, ink(BASE, 1.0));
        let nav = h - bottom - 60.0;
        let y0 = top + 60.0;
        u.clip = Some((y0, nav));
        u.o.u8(5).f(&[0.0, y0, w, (nav - y0).max(0.0)]);
        let end = match self.tab { Tab::Home => self.home(&mut u, y0 - self.scroll, w), Tab::Files => self.list(&mut u, y0 - self.scroll, w, y0, nav), Tab::Moves => self.transfers(&mut u, y0 - self.scroll, w), Tab::Settings => self.settings(&mut u, y0 - self.scroll, w) };
        u.o.u8(6);
        u.clip = None;
        self.most = (end + self.scroll + 84.0 - nav).max(0.0);

        // Top bar.
        u.fill([0.0, 0.0, w, y0], 0.0, ink(SIDE, 1.0));
        u.fill([0.0, y0 - 1.0, w, 1.0], 0.0, ink(LINE, 1.0));
        let (server, state, dot) = match &self.link { None => ("Discord Free Cloud", "Setup needed", AMBER), Some(l) => (l.server.as_str(), if self.busy { "Working..." } else if self.online { "Online" } else { "Offline" }, if self.online { GREEN } else { AMBER }) };
        let mut x = 16.0;
        let deep = self.tab == Tab::Files && !self.folder.is_empty();
        if self.searching {
            u.icon(ic::BACK, 14.0, top + 18.0, 24.0, TEXT); u.hit([0.0, top, 50.0, 60.0], Msg::Search);
            let r = [52.0, top + 9.0, w - 68.0, 42.0];
            // A real text box would float above an open sheet, so then only draw its text.
            if self.sheet == Sheet::None { u.field(F_SEARCH, r, 3, "Search files", &self.fields[F_SEARCH]) } else { u.text(66.0, top + 30.0, w - 96.0, 15.0, DIM, LEFT, &self.fields[F_SEARCH]) }
        } else {
            if deep { u.icon(ic::BACK, 14.0, top + 18.0, 24.0, TEXT); u.hit([0.0, top, 50.0, 60.0], Msg::Enter(parent(&self.folder))) } else { u.logo(x, top + 12.0, 36.0) }
            x += if deep { 38.0 } else { 48.0 };
            u.text(x, top + 22.0, w - x - 100.0, 16.0, WHITE, LEFT | BOLD, if deep { leaf(&self.folder) } else { match self.tab { Tab::Home => server, Tab::Files => "Files", Tab::Moves => "Transfers", Tab::Settings => "Settings" } });
            u.fill([x, top + 38.0, 7.0, 7.0], 3.5, ink(dot, 1.0));
            u.text(x + 13.0, top + 41.5, w - x - 110.0, 12.0, DIM, LEFT, state);
            u.icon(ic::SYNC, w - 86.0, top + 19.0, 21.0, if self.busy { MUTED } else { DIM }); u.hit([w - 98.0, top, 46.0, 60.0], Msg::Refresh);
            u.icon(ic::SEARCH, w - 40.0, top + 19.0, 22.0, DIM); u.hit([w - 52.0, top, 52.0, 60.0], Msg::Search);
        }

        // Add button, transfer strip, bottom tabs.
        if self.tab == Tab::Home || self.tab == Tab::Files {
            u.fill([w - 72.0, nav - 72.0, 56.0, 56.0], 18.0, ink(ACCENT, 1.0)); u.icon(ic::PLUS, w - 57.0, nav - 57.0, 26.0, WHITE);
            u.hit([w - 72.0, nav - 72.0, 56.0, 56.0], Msg::Sheet(Sheet::Add));
        }
        u.fill([0.0, nav, w, h - nav], 0.0, ink(SIDE, 1.0)); u.fill([0.0, nav, w, 1.0], 0.0, ink(LINE, 1.0));
        for (i, (t, n, g)) in [(Tab::Home, "Home", ic::HOME), (Tab::Files, "Files", ic::FOLDER), (Tab::Moves, "Transfers", ic::TRANSFERS), (Tab::Settings, "Settings", ic::GEAR)].into_iter().enumerate() {
            let (q, x) = (w / 4.0, w / 4.0 * i as f32);
            let on = t == self.tab;
            if on { u.fill([x + q / 2.0 - 28.0, nav + 7.0, 56.0, 28.0], 14.0, ink(ACCENT, 0.18)) }
            u.icon(g, x + q / 2.0 - 11.0, nav + 10.0, 22.0, if on { ACCENT } else { DIM });
            u.text(x + q / 2.0, nav + 46.0, q, 11.5, if on { WHITE } else { DIM }, MID, n);
            if t == Tab::Moves && self.moves.iter().any(|m| m.end.is_none()) { u.fill([x + q / 2.0 + 10.0, nav + 8.0, 9.0, 9.0], 4.5, ink(ACCENT, 1.0)) }
            u.hit([x, nav, q, 60.0], Msg::Go(t));
        }
        if self.sheet != Sheet::None { self.sheet_view(&mut u, w, h, top, bottom) }
        if let Some((t, tone, _)) = &self.toast {
            let y = top + 68.0;
            u.fill([16.0, y, w - 32.0, 44.0], 10.0, ink(RAISED, 1.0)); u.edge([16.0, y, w - 32.0, 44.0], 10.0, ink(LINE2, 1.0));
            u.fill([28.0, y + 18.0, 8.0, 8.0], 4.0, ink(if *tone == 1 { GREEN } else { RED }, 1.0));
            u.text(46.0, y + 22.0, w - 76.0, 13.5, TEXT, LEFT, t);
        }
        if let Some((x, y, _, false)) = self.down { if let Some((r, m)) = u.hits.iter().rev().find(|(r, _)| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]) { if *m != Msg::Nothing && r[3] < 200.0 { let r = *r; u.fill(r, 10.0, ink(WHITE, 0.06)) } } }
        self.hits = u.hits;
        // First byte: 1 = draw again at once, 2 = again within half a second, 4 = keep the screen on.
        let mut o = vec![(self.speed != 0.0) as u8 | (self.toast.is_some() as u8) << 1 | (self.busy as u8) << 2];
        o.append(&mut u.o.0);
        o
    }

    fn home(&self, u: &mut Ui, mut y: f32, w: f32) -> f32 {
        y += 16.0;
        if self.link.is_none() {
            u.card([16.0, y, w - 32.0, 168.0]);
            u.icon(ic::WARN, 32.0, y + 18.0, 24.0, AMBER);
            u.text(66.0, y + 30.0, w - 98.0, 15.0, WHITE, BOLD, "No storage server connected");
            u.para(32.0, y + 54.0, w - 64.0, 13.0, DIM, "Connect the same bot, server and password as on your PC to see the same files.");
            u.button([32.0, y + 110.0, w - 64.0, 42.0], "Set up bot & server", ACCENT, true, Msg::Sheet(Sheet::Setup));
            y += 184.0;
        }
        let real = || self.files.iter().filter(|f| !is_dir(&f.path));
        u.card([16.0, y, w - 32.0, 96.0]);
        u.edge([16.0, y, w - 32.0, 96.0], 12.0, ink(ACCENT, 0.4));
        u.text(32.0, y + 22.0, 200.0, 13.0, DIM, LEFT, "Stored on Discord");
        u.text(32.0, y + 48.0, w - 110.0, 26.0, WHITE, BOLD, &size(real().map(|f| f.size).sum()));
        let (n, d) = (real().count(), self.files.len() - real().count());
        u.text(32.0, y + 74.0, w - 64.0, 12.5, DIM, LEFT, &format!("{n} file{}, {d} folder{}", if n == 1 { "" } else { "s" }, if d == 1 { "" } else { "s" }));
        u.icon(ic::CLOUD, w - 78.0, y + 26.0, 42.0, ACCENT);
        y += 108.0;
        let c = (w - 44.0) / 2.0;
        for (i, (g, ico, col)) in [(1, ic::IMAGE, CYAN), (2, ic::TEXT, GREEN), (3, ic::ARCHIVE, AMBER), (4, ic::FILE, DIM)].into_iter().enumerate() {
            let (x, yy) = (16.0 + (i % 2) as f32 * (c + 12.0), y + (i / 2) as f32 * 76.0);
            u.card([x, yy, c, 64.0]);
            u.icon(ico, x + 14.0, yy + 20.0, 24.0, col);
            let n = real().filter(|f| group(kind(&f.path)) == g).count();
            u.text(x + 50.0, yy + 23.0, c - 58.0, 14.0, TEXT, BOLD, GROUPS[g]);
            u.text(x + 50.0, yy + 42.0, c - 58.0, 12.0, DIM, LEFT, &format!("{n} file{}", if n == 1 { "" } else { "s" }));
            u.hit([x, yy, c, 64.0], Msg::Show(g));
        }
        y += 164.0;
        u.text(16.0, y, 200.0, 14.0, WHITE, BOLD, "Recent");
        u.text(w - 16.0, y, 100.0, 13.0, ACCENT, RIGHT, "See all"); u.hit([w - 100.0, y - 20.0, 100.0, 40.0], Msg::Go(Tab::Files));
        y += 14.0;
        let mut v: Vec<&Entry> = real().collect();
        v.sort_by_key(|f| std::cmp::Reverse((f.time, f.id)));
        if v.is_empty() { self.empty(u, y, w, ic::CLOUD, "No files here yet", "Tap + to add some."); return y + 140.0 }
        for f in v.into_iter().take(6) { self.row(u, f, y, w, true); y += 58.0 }
        y
    }

    fn list(&self, u: &mut Ui, mut y: f32, w: f32, top: f32, end: f32) -> f32 {
        y += 12.0;
        let mut x = 16.0;
        for (i, n) in GROUPS.iter().enumerate() {
            let c = [46.0, 62.0, 90.0, 74.0, 58.0][i] * ((w - 32.0 - 24.0) / 330.0).min(1.1);
            let on = i == self.filter;
            u.fill([x, y, c, 34.0], 17.0, ink(if on { ACCENT } else { CARD }, 1.0));
            if !on { u.edge([x, y, c, 34.0], 17.0, ink(LINE2, 1.0)) }
            u.text(x + c / 2.0, y + 17.0, c - 6.0, 12.5, if on { WHITE } else { DIM }, MID, n);
            u.hit([x - 3.0, y - 6.0, c + 6.0, 46.0], Msg::Show(i));
            x += c + 6.0;
        }
        y += 46.0;
        let q = self.fields[F_SEARCH].to_lowercase();
        let wide = self.filter > 0 || (self.searching && !q.is_empty());
        let mut v: Vec<&Entry> = self.files.iter().filter(|f| f.path.starts_with(&self.folder) && f.path != self.folder && (wide || parent(&f.path) == self.folder)
            && (self.filter == 0 || !is_dir(&f.path) && group(kind(&f.path)) == self.filter) && (q.is_empty() || leaf(&f.path).to_lowercase().contains(&q))).collect();
        v.sort_by_key(|f| (!is_dir(&f.path), std::cmp::Reverse((f.time, f.id))));
        if v.is_empty() { self.empty(u, y, w, ic::FOLDER, if wide { "Nothing found" } else { "No files here yet" }, if wide { "Try another word or filter." } else { "Tap + to add some." }); return y + 140.0 }
        for f in v { if y + 58.0 > top && y < end { self.row(u, f, y, w, wide) } y += 58.0 }
        y
    }

    fn transfers(&self, u: &mut Ui, mut y: f32, w: f32) -> f32 {
        y += 16.0;
        if self.moves.is_empty() { self.empty(u, y, w, ic::TRANSFERS, "No transfers", "Uploads and downloads show up here."); return y + 140.0 }
        if self.busy { u.text(16.0, y + 8.0, w - 32.0, 12.0, DIM, LEFT, "Keep the app open until this is done."); y += 26.0 }
        for m in self.moves.iter().rev() {
            u.card([16.0, y, w - 32.0, 78.0]);
            let (c, s) = match m.end { Some(true) => (GREEN, "Done"), Some(false) => (RED, "Failed"), None => (if m.up { ACCENT } else { CYAN }, if m.up { "Uploading" } else { "Downloading" }) };
            u.text(32.0, y + 22.0, w - 170.0, 14.0, TEXT, BOLD, &m.name);
            u.text(if m.end.is_none() { w - 62.0 } else { w - 32.0 }, y + 22.0, 90.0, 12.0, c, RIGHT, s);
            u.bar(32.0, y + 40.0, w - 64.0, if m.end == Some(true) { 1.0 } else if m.total > 0 { m.done as f32 / m.total as f32 } else { 0.0 }, c);
            u.text(32.0, y + 60.0, w - 64.0, 12.0, DIM, LEFT, &if m.total > 0 { format!("{} of {}", size(m.done), size(m.total)) } else { size(m.done) });
            if m.end.is_none() { u.icon(ic::CLOSE, w - 52.0, y + 11.0, 22.0, DIM); u.hit([w - 66.0, y, 50.0, 40.0], Msg::Stop) }
            y += 88.0;
        }
        if self.moves.iter().any(|m| m.end.is_some()) { u.button([16.0, y, w - 32.0, 42.0], "Clear finished", RAISED, true, Msg::Clear); y += 54.0 }
        y
    }

    fn settings(&self, u: &mut Ui, mut y: f32, w: f32) -> f32 {
        y += 16.0;
        let on = self.link.is_some();
        u.card([16.0, y, w - 32.0, 156.0]);
        u.text(32.0, y + 24.0, w - 64.0, 15.0, WHITE, BOLD, "Bot & server");
        for (i, (k, v)) in [("Bot", self.link.as_ref().map_or("Not set", |l| &l.bot)), ("Server", self.link.as_ref().map_or("Not set", |l| &l.server))].into_iter().enumerate() {
            let yy = y + 52.0 + i as f32 * 22.0;
            u.text(32.0, yy, 80.0, 13.0, DIM, LEFT, k); u.text(w - 32.0, yy, w - 150.0, 13.0, TEXT, RIGHT, v);
        }
        u.button([32.0, y + 98.0, w - 64.0, 42.0], if on { "Change" } else { "Set up bot & server" }, if on { RAISED } else { ACCENT }, !self.busy, Msg::Sheet(Sheet::Setup));
        y += 168.0;
        u.card([16.0, y, w - 32.0, 98.0]);
        u.icon(ic::LOCK, 32.0, y + 14.0, 20.0, AMBER);
        u.text(60.0, y + 24.0, w - 92.0, 15.0, WHITE, BOLD, "Keep your password safe");
        u.para(32.0, y + 44.0, w - 64.0, 13.0, DIM, "Files are encrypted before upload. If you lose the password, they cannot be recovered.");
        y += 110.0;
        u.card([16.0, y, w - 32.0, 56.0]);
        u.icon(ic::PULSE, 32.0, y + 18.0, 20.0, ACCENT); u.text(62.0, y + 28.0, w - 94.0, 14.0, TEXT, LEFT, "Activity log"); u.hit([16.0, y, w - 32.0, 56.0], Msg::Sheet(Sheet::Logs));
        y += 68.0;
        if on { u.button([16.0, y, w - 32.0, 44.0], "Disconnect this phone", RED, !self.busy, Msg::Sheet(Sheet::Forget)); y += 56.0 }
        y
    }

    fn sheet_view(&self, u: &mut Ui, w: f32, h: f32, top: f32, bottom: f32) {
        u.fill([0.0, 0.0, w, h], 0.0, ink(0, 0.6));
        u.hit([0.0, 0.0, w, h], Msg::Sheet(Sheet::None));
        // With the keyboard up on a small phone, the set-up sheet leaves out its introduction.
        let brief = h - bottom - top < 426.0;
        let tall = match self.sheet { Sheet::Setup => if brief { 330.0 } else { 418.0 }, Sheet::Add => 186.0, Sheet::Folder => 178.0, Sheet::Item(id) => if self.files.iter().any(|f| f.id == id && is_dir(&f.path)) { 146.0 } else { 202.0 }, Sheet::Delete(_) | Sheet::Forget => 176.0, _ => 400.0 };
        let y = (h - bottom - tall).max(top + 8.0);
        u.fill([0.0, y, w, h - y + 24.0], 20.0, ink(RAISED, 1.0));
        u.fill([w / 2.0 - 18.0, y + 8.0, 36.0, 4.0], 2.0, ink(LINE2, 1.0));
        u.hit([0.0, y, w, h - y], Msg::Nothing);
        let head = |u: &mut Ui, t: &str| u.text(20.0, y + 34.0, w - 40.0, 17.0, WHITE, BOLD, t);
        let line = |u: &mut Ui, i: f32, ico: &[f32], c: u32, t: &str, m: Msg| { let yy = y + 60.0 + i * 56.0; u.icon(ico, 24.0, yy + 16.0, 24.0, c); u.text(64.0, yy + 28.0, w - 84.0, 15.0, if c == RED { RED } else { TEXT }, LEFT, t); u.hit([0.0, yy, w, 56.0], m) };
        let two = |u: &mut Ui, t: &str, c: u32, m: Msg| { let b = (w - 52.0) / 2.0; u.button([20.0, y + tall - 62.0, b, 44.0], "Cancel", BASE, true, Msg::Sheet(Sheet::None)); u.button([32.0 + b, y + tall - 62.0, b, 44.0], t, c, !(self.busy && self.sheet == Sheet::Setup), m) };
        let named = |id: u64| self.files.iter().find(|f| f.id == id);
        match self.sheet {
            Sheet::Add => { head(u, &if self.here().is_empty() { "Add to My Drive".into() } else { format!("Add to {}", leaf(&self.here())) }); line(u, 0.0, ic::UPLOAD, ACCENT, "Upload files", Msg::Pick); line(u, 1.0, ic::NEW_FOLDER, AMBER, "New folder", Msg::Sheet(Sheet::Folder)) }
            Sheet::Folder => { head(u, "New folder"); u.field(F_NAME, [20.0, y + 56.0, w - 40.0, 46.0], 0, "e.g. Photos", &self.fields[F_NAME]); two(u, "Create", ACCENT, Msg::MakeFolder) }
            Sheet::Item(id) => if let Some(f) = named(id) {
                head(u, leaf(&f.path));
                let d = is_dir(&f.path);
                if !d { line(u, 0.0, ic::TRANSFERS, CYAN, &format!("Download ({})", size(f.size)), Msg::Save(id)) }
                line(u, if d { 0.0 } else { 1.0 }, ic::CLOSE, RED, "Delete", Msg::Sheet(Sheet::Delete(id)));
            },
            Sheet::Delete(id) => if let Some(f) = named(id) { head(u, &format!("Delete {}?", leaf(&f.path))); u.para(20.0, y + 56.0, w - 40.0, 14.0, DIM, if is_dir(&f.path) { "This permanently removes the folder and everything in it." } else { "This permanently removes it from your storage." }); two(u, "Delete", RED, Msg::Delete(id)) },
            Sheet::Forget => { head(u, "Disconnect this phone?"); u.para(20.0, y + 56.0, w - 40.0, 14.0, DIM, "Forgets the bot token and key here. Your files on Discord are kept."); two(u, "Disconnect", RED, Msg::Forget) }
            Sheet::Setup => {
                head(u, "Set up cloud storage");
                let y = if brief { y - 88.0 } else { y };
                if !brief {
                u.para(20.0, y + 54.0, w - 40.0, 13.0, DIM, "Create a bot, invite it to your own server as Administrator, then copy the server ID. Use the same details as on your PC.");
                u.text(20.0, y + 118.0, w - 40.0, 13.0, ACCENT, BOLD, "Open Developer Portal"); u.hit([0.0, y + 104.0, 200.0, 32.0], Msg::Portal);
                }
                for (i, (f, k, t)) in [(F_TOKEN, 1, if self.link.is_some() { "Bot token (blank keeps the old one)" } else { "Bot token" }), (F_GUILD, 2, "Server ID"), (F_PASS, 1, "Encryption password, 8 or more characters")].into_iter().enumerate() { u.field(f, [20.0, y + 142.0 + i as f32 * 58.0, w - 40.0, 46.0], k, t, &self.fields[f]) }
                two(u, if self.busy { "Working..." } else { "Connect" }, ACCENT, Msg::Connect)
            }
            Sheet::Logs => { head(u, "Activity log"); if self.logs.is_empty() { u.text(20.0, y + 72.0, w - 40.0, 13.0, DIM, LEFT, "Nothing yet.") } for (i, (t, c)) in self.logs.iter().take(14).enumerate() { u.text(20.0, y + 68.0 + i as f32 * 23.0, w - 40.0, 13.0, [DIM, GREEN, RED][*c as usize], LEFT, t) } }
            Sheet::None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn paths() {
        assert_eq!((leaf("a/b/c.txt"), leaf("a/b/"), leaf("x")), ("c.txt", "b", "x"));
        assert_eq!((parent("a/b/c.txt"), parent("a/b/"), parent("a/")), ("a/b/".into(), "a/".into(), "".into()));
        assert_eq!(clean(" a/b\\c "), "a_b_c");
        assert!(kind("x.PNG") == Kind::Image && kind("a.zip/") == Kind::Folder);
    }
}
