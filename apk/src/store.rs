//! Files on Discord in the "dfc1" format, shared with the PC app and described in ../README.md. Runs on the worker thread.
use crate::{app, util::*, Env};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

pub const PART: usize = 8 << 20;
const MAX_PART: u64 = 64 << 20;
const SEAL: usize = 28;
const HEAD: usize = 44;
pub static STOP: AtomicBool = AtomicBool::new(false);

pub struct Oops { pub text: String, pub code: i32 }
type Res<T> = Result<T, Oops>;
fn oops<T>(text: &str) -> Res<T> { Err(Oops { text: text.into(), code: -1 }) }
const ODD: &str = "Unexpected answer from Discord.";

#[derive(Clone, Default)]
pub struct Link { pub token: String, pub guild: String, pub index: String, pub data: String, pub key: Vec<u8>, pub bot: String, pub server: String }

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Entry { pub id: u64, pub fid: [u8; 16], pub size: u64, pub parts: u32, pub psize: u32, pub time: u32, pub last: u64, pub path: String }

pub struct Store { pub e: Env, pub api: String, pub l: Link }

fn place(fid: &[u8; 16], i: u32) -> Vec<u8> { [&fid[..], &i.to_le_bytes()].concat() }

impl Entry {
    fn pack(&self) -> Vec<u8> {
        [&self.fid[..], &self.size.to_le_bytes(), &self.parts.to_le_bytes(), &self.psize.to_le_bytes(), &self.time.to_le_bytes(), &self.last.to_le_bytes(), self.path.as_bytes()].concat()
    }
    fn unpack(id: u64, b: &[u8]) -> Entry {
        let n4 = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let n8 = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        Entry { id, fid: b[..16].try_into().unwrap(), size: n8(16), parts: n4(24), psize: n4(28), time: n4(32), last: n8(36), path: String::from_utf8_lossy(&b[HEAD..]).into_owned() }
    }
    fn sane(&self) -> Res<()> {
        let p = self.psize as u64;
        if p == 0 || p > MAX_PART || self.size >> 47 != 0 || self.size.div_ceil(p) != self.parts as u64 { oops("Damaged index entry.") } else { Ok(()) }
    }
}

impl Store {
    /// AES-256-GCM over nonce(12) | text | tag(16), done by Java so phones use their AES hardware.
    fn gcm(&self, enc: bool, b: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
        let mut m = Vec::with_capacity(b.len() + 64);
        m.push(enc as u8);
        m.extend(&self.l.key);
        m.push(aad.len() as u8);
        m.extend(aad);
        m.extend(b);
        self.e.up(2, &m)
    }
    fn random(&self, n: i32) -> Res<Vec<u8>> { match self.e.up(3, &n.to_be_bytes()) { Some(v) if v.len() == n as usize => Ok(v), _ => oops("Encryption failed.") } }

    fn nap(&self, ms: u64) { for _ in 0..ms / 50 { if STOP.load(SeqCst) { return } std::thread::sleep(std::time::Duration::from_millis(50)); } }

    fn http(&self, verb: &str, url: &str, kind: &str, body: &[u8], auth: bool) -> Res<Vec<u8>> {
        let mut w = W::default();
        w.s(verb).s(url).s(kind).s(if auth { &self.l.token } else { "" });
        w.0.extend(body);
        let (mut tries, mut limited) = (0, 0);
        loop {
            if STOP.load(SeqCst) { return oops("Stopped.") }
            let mut a = self.e.up(1, &w.0).unwrap_or_default();
            let mut r = R(&a);
            let (code, wait) = (r.i32(), r.i32());
            if (200..300).contains(&code) { a.drain(..8); return Ok(a) }
            if code == 429 && limited < 50 { limited += 1; if wait > 5 { app::log(&format!("Discord asked us to wait {wait} seconds..."), 0); } self.nap(wait.clamp(0, 3600) as u64 * 1000 + 250); continue }
            if (code == 0 || code >= 500) && tries < 5 { self.nap(500 << tries); tries += 1; continue }
            if STOP.load(SeqCst) { return oops("Stopped.") }
            return Err(Oops { code, text: match code {
                0 => "No connection to Discord.".into(),
                401 => "Discord rejected the bot token.".into(),
                403 => "The bot is missing permissions on that server.".into(),
                404 => "Not found on Discord (wrong server ID, or the data was deleted).".into(),
                _ => format!("Discord returned error {code}."),
            } })
        }
    }
    fn ask(&self, verb: &str, path: &str, body: &str) -> Res<J> {
        let a = self.http(verb, &format!("{}{path}", self.api), if body.is_empty() { "" } else { "application/json" }, body.as_bytes(), true)?;
        if a.is_empty() { return Ok(J::Null) }
        J::parse(&a).ok_or(Oops { text: ODD.into(), code: -1 })
    }
    fn channel(&self, name: &str) -> Res<String> {
        let path = format!("/guilds/{}/channels", self.l.guild);
        for c in self.ask("GET", &path, "")?.arr() { if c.str("name") == name && *c.get("type") == J::Num(0.0) { return Ok(c.str("id").into()) } }
        let id = self.ask("POST", &path, &format!("{{\"name\":\"{name}\",\"type\":0}}"))?.str("id").to_string();
        if id.is_empty() { oops(ODD) } else { Ok(id) }
    }

    /// Fills in the rest of the link from token, guild and password, and returns the file list.
    pub fn connect(&mut self, pass: &str) -> Res<Vec<Entry>> {
        if pass.chars().count() < 8 { return oops("The password needs at least 8 characters.") }
        if !(15..=23).contains(&self.l.guild.len()) || !self.l.guild.bytes().all(|c| c.is_ascii_digit()) { return oops("The server ID should be a long number.") }
        if self.l.token.len() < 20 || !self.l.token.bytes().all(|c| c.is_ascii_graphic()) { return oops("That does not look like a bot token.") }
        self.l.bot = self.ask("GET", "/users/@me", "")?.str("username").into();
        self.l.server = self.ask("GET", &format!("/guilds/{}", self.l.guild), "")?.str("name").into();
        if self.l.server.is_empty() { self.l.server = "Server".into() }
        self.l.index = self.channel("dfc-index")?;
        self.l.data = self.channel("dfc-data")?;
        self.l.key = pbkdf2(pass.as_bytes(), format!("dfc1:{}", self.l.guild).as_bytes(), 600000).to_vec();
        self.list()
    }

    pub fn list(&self) -> Res<Vec<Entry>> {
        let (mut v, mut bad, mut before) = (vec![], 0, String::new());
        loop {
            let page = self.ask("GET", &format!("/channels/{}/messages?limit=100{before}", self.l.index), "")?;
            for m in page.arr() {
                before = format!("&before={}", m.str("id"));
                let Some(t) = m.str("content").strip_prefix("dfc1 ") else { continue };
                let raw = unb64(t);
                match if raw.len() > SEAL + HEAD { self.gcm(false, &raw, b"dfc1") } else { None } {
                    Some(b) => v.push(Entry::unpack(m.str("id").parse().unwrap_or(0), &b[12..b.len() - 16])),
                    None => bad += 1,
                }
            }
            if page.arr().len() < 100 { break }
        }
        if bad > 0 && v.is_empty() { return oops("Wrong password for this server.") }
        if bad > 0 { app::log(&format!("{bad} unreadable entries skipped"), 2) }
        Ok(v)
    }

    fn blank(&self, path: &str) -> Res<Entry> {
        if path.len() > 760 || path.encode_utf16().count() > 255 { return oops("That name is too long.") }
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as u32;
        Ok(Entry { fid: self.random(16)?.try_into().unwrap(), psize: PART as u32, time, path: path.into(), ..Default::default() })
    }
    fn post(&self, mut e: Entry) -> Res<Entry> {
        let raw = [&[0; 12][..], &e.pack(), &[0; 16]].concat();
        let Some(b) = self.gcm(true, &raw, b"dfc1") else { return oops("Encryption failed.") };
        let m = self.ask("POST", &format!("/channels/{}/messages", self.l.index), &format!("{{\"nonce\":\"{}\",\"enforce_nonce\":true,\"content\":\"dfc1 {}\"}}", hex(&e.fid[..12]), b64(&b)))?;
        e.id = m.str("id").parse().unwrap_or(0);
        if e.id == 0 { oops(ODD) } else { Ok(e) }
    }
    pub fn folder(&self, path: &str) -> Res<Entry> { self.post(self.blank(path)?) }

    fn kill(&self, ch: &str, id: u64) -> Res<()> {
        match self.ask("DELETE", &format!("/channels/{ch}/messages/{id}"), "") { Err(o) if o.code != 404 => Err(o), _ => Ok(()) }
    }

    /// Uploads what Java's open source stream gives.
    pub fn upload(&self, path: &str) -> Res<Entry> {
        let (mut e, mut ids) = (self.blank(path)?, vec![]);
        let r = self.send(&mut e, &mut ids).and_then(|_| self.post(e));
        if r.is_err() {
            // Leave no orphaned parts behind, also after Stop.
            let was = STOP.swap(false, SeqCst);
            for id in ids { if self.kill(&self.l.data, id).is_err() { break } }
            if was { STOP.store(true, SeqCst) }
        }
        r
    }
    fn send(&self, e: &mut Entry, ids: &mut Vec<u64>) -> Res<()> {
        let bound = hex(&e.fid[..12]);
        loop {
            let Some(text) = self.e.up(5, &(PART as i32).to_be_bytes()) else { return oops("Error reading the file.") };
            if text.is_empty() { return Ok(()) }
            let n = text.len();
            let at = place(&e.fid, e.parts);
            let raw = [&[0; 12][..], &text, &[0; 16]].concat();
            drop(text);
            let Some(b) = self.gcm(true, &raw, &at) else { return oops("Encryption failed.") };
            drop(raw);
            let mut body = format!("--{bound}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{{\"nonce\":\"{}\",\"enforce_nonce\":true,\"content\":\"{}\"}}\r\n--{bound}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"p.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n", hex(&at[8..]), e.last).into_bytes();
            body.extend(b);
            body.extend(format!("\r\n--{bound}--\r\n").bytes());
            app::base(e.size);
            let a = self.http("POST", &format!("{}/channels/{}/messages", self.api, self.l.data), &format!("multipart/form-data; boundary={bound}"), &body, true)?;
            e.last = J::parse(&a).unwrap_or(J::Null).str("id").parse().unwrap_or(0);
            if e.last == 0 { return oops(ODD) }
            ids.push(e.last);
            e.parts += 1;
            e.size += n as u64;
            if n < PART { return Ok(()) }
        }
    }

    /// Writes the file through Java's open target, last part first: each part links to the one before it.
    pub fn download(&self, e: &Entry) -> Res<()> {
        e.sane()?;
        let (mut id, mut done) = (e.last, 0);
        for i in (0..e.parts).rev() {
            let m = self.ask("GET", &format!("/channels/{}/messages/{id}", self.l.data), "")?;
            id = m.str("content").parse().unwrap_or(0);
            let url = m.get("attachments").arr().first().unwrap_or(&J::Null).str("url").to_string();
            if !url.starts_with("http") { return oops("A part has no attachment.") }
            app::base(done);
            let b = self.http("GET", &url, "", b"", false)?;
            let off = i as u64 * e.psize as u64;
            let n = (e.size - off).min(e.psize as u64) as usize;
            let Some(t) = (if b.len() == n + SEAL { self.gcm(false, &b, &place(&e.fid, i)) } else { None }) else { return oops("A part is damaged.") };
            drop(b);
            let mut w = W::default();
            w.i64(off as i64);
            w.0.extend(&t[12..12 + n]);
            if self.e.up(8, &w.0).is_none() { return oops("Error writing the file. Is the storage full?") }
            done += n as u64;
        }
        Ok(())
    }

    /// Oldest part first and the index entry last, so a broken delete can be repeated.
    pub fn delete(&self, e: &Entry) -> Res<()> {
        let (mut ids, mut id) = (vec![], e.last);
        while id != 0 && ids.len() < e.parts as usize {
            match self.ask("GET", &format!("/channels/{}/messages/{id}", self.l.data), "") {
                Ok(m) => { ids.push(id); id = m.str("content").parse().unwrap_or(0) }
                Err(o) if o.code == 404 => break,
                Err(o) => return Err(o),
            }
        }
        for id in ids.into_iter().rev() { self.kill(&self.l.data, id)? }
        self.kill(&self.l.index, e.id)
    }
}
