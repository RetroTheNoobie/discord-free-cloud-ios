//! Small self-contained helpers: SHA-256, PBKDF2, base64, JSON, and the byte format spoken with Java.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
const H0: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];

fn block(h: &mut [u32; 8], b: &[u8]) {
    let mut w = [0u32; 64];
    for i in 0..16 { w[i] = u32::from_be_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()); }
    for i in 16..64 {
        let (a, e) = (w[i - 15], w[i - 2]);
        w[i] = w[i - 16].wrapping_add(a.rotate_right(7) ^ a.rotate_right(18) ^ a >> 3).wrapping_add(w[i - 7]).wrapping_add(e.rotate_right(17) ^ e.rotate_right(19) ^ e >> 10);
    }
    let mut s = *h;
    for i in 0..64 {
        let t = s[7].wrapping_add(s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25)).wrapping_add(s[4] & s[5] ^ !s[4] & s[6]).wrapping_add(K[i]).wrapping_add(w[i]);
        let u = (s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22)).wrapping_add(s[0] & s[1] ^ s[0] & s[2] ^ s[1] & s[2]);
        s = [t.wrapping_add(u), s[0], s[1], s[2], s[3].wrapping_add(t), s[4], s[5], s[6]];
    }
    for i in 0..8 { h[i] = h[i].wrapping_add(s[i]); }
}

/// Hashes `m`, continuing from `h` after `before` bytes that were already hashed.
fn finish(mut h: [u32; 8], m: &[u8], before: usize) -> [u8; 32] {
    let mut v = m.to_vec();
    v.push(0x80);
    while v.len() % 64 != 56 { v.push(0); }
    v.extend(((before + m.len()) as u64 * 8).to_be_bytes());
    for b in v.chunks(64) { block(&mut h, b); }
    out(h)
}
fn out(h: [u32; 8]) -> [u8; 32] {
    let mut o = [0; 32];
    for i in 0..8 { o[i * 4..i * 4 + 4].copy_from_slice(&h[i].to_be_bytes()); }
    o
}
pub fn sha256(m: &[u8]) -> [u8; 32] { finish(H0, m, 0) }

/// PBKDF2-HMAC-SHA256, one 32 byte block.
pub fn pbkdf2(pass: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut k = [0u8; 64];
    if pass.len() > 64 { k[..32].copy_from_slice(&sha256(pass)) } else { k[..pass.len()].copy_from_slice(pass) }
    let (mut i, mut o) = (H0, H0);
    block(&mut i, &k.map(|x| x ^ 0x36));
    block(&mut o, &k.map(|x| x ^ 0x5c));
    // A 32 byte message after one key block always pads to the same single block.
    let one = |h: [u32; 8], m: &[u8; 32]| { let mut b = [0u8; 64]; b[..32].copy_from_slice(m); b[32] = 0x80; b[62] = 3; let mut h = h; block(&mut h, &b); out(h) };
    let mut u = one(o, &finish(i, &[salt, &[0, 0, 0, 1]].concat(), 64));
    let mut t = u;
    for _ in 1..rounds {
        u = one(o, &one(i, &u));
        for j in 0..32 { t[j] ^= u[j]; }
    }
    t
}

pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn unhex(s: &str) -> Vec<u8> { (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()).collect() }

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64(b: &[u8]) -> String {
    let mut o = String::new();
    for c in b.chunks(3) {
        let v = (c[0] as usize) << 16 | (*c.get(1).unwrap_or(&0) as usize) << 8 | *c.get(2).unwrap_or(&0) as usize;
        for i in 0..4 { o.push(if i <= c.len() { B64[v >> (18 - 6 * i) & 63] as char } else { '=' }); }
    }
    o
}
pub fn unb64(s: &str) -> Vec<u8> {
    let (mut o, mut v, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() {
        let Some(d) = B64.iter().position(|x| *x == c) else { break };
        v = v << 6 | d as u32; n += 6;
        if n >= 8 { n -= 8; o.push((v >> n) as u8); }
    }
    o
}

#[derive(Debug, Clone, PartialEq)]
pub enum J { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<J>), Obj(Vec<(String, J)>) }
impl J {
    pub fn parse(b: &[u8]) -> Option<J> { let mut p = P { b, i: 0 }; let v = p.val(0)?; p.ws(); if p.i == b.len() { Some(v) } else { None } }
    pub fn get(&self, k: &str) -> &J { if let J::Obj(m) = self { for (a, v) in m { if a == k { return v } } } &J::Null }
    pub fn str(&self, k: &str) -> &str { if let J::Str(s) = self.get(k) { s } else { "" } }
    pub fn arr(&self) -> &[J] { if let J::Arr(a) = self { a } else { &[] } }
}
struct P<'a> { b: &'a [u8], i: usize }
impl P<'_> {
    fn ws(&mut self) { while self.i < self.b.len() && self.b[self.i] <= b' ' { self.i += 1 } }
    fn eat(&mut self, c: u8) -> bool { self.ws(); if self.b.get(self.i) == Some(&c) { self.i += 1; true } else { false } }
    fn val(&mut self, deep: u32) -> Option<J> {
        if deep > 60 { return None }
        self.ws();
        match *self.b.get(self.i)? {
            b'"' => Some(J::Str(self.string()?)),
            b'[' => { self.i += 1; let mut v = vec![]; if self.eat(b']') { return Some(J::Arr(v)) } loop { v.push(self.val(deep + 1)?); if self.eat(b']') { return Some(J::Arr(v)) } if !self.eat(b',') { return None } } }
            b'{' => { self.i += 1; let mut v = vec![]; if self.eat(b'}') { return Some(J::Obj(v)) } loop { self.ws(); let k = self.string()?; if !self.eat(b':') { return None } v.push((k, self.val(deep + 1)?)); if self.eat(b'}') { return Some(J::Obj(v)) } if !self.eat(b',') { return None } } }
            _ => {
                let s = self.i;
                while self.i < self.b.len() && !b",]} \r\n\t".contains(&self.b[self.i]) { self.i += 1 }
                match std::str::from_utf8(&self.b[s..self.i]).ok()? { "null" => Some(J::Null), "true" => Some(J::Bool(true)), "false" => Some(J::Bool(false)), n => n.parse().ok().map(J::Num) }
            }
        }
    }
    fn hex4(&mut self) -> Option<u16> { let v = u16::from_str_radix(std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?, 16).ok(); self.i += 4; v }
    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') { return None }
        let mut o: Vec<u8> = vec![];
        loop {
            let c = *self.b.get(self.i)?; self.i += 1;
            match c {
                b'"' => return Some(String::from_utf8_lossy(&o).into_owned()),
                b'\\' => {
                    let e = *self.b.get(self.i)?; self.i += 1;
                    let ch = match e {
                        b'n' => '\n', b'r' => '\r', b't' => '\t', b'b' => '\u{8}', b'f' => '\u{c}',
                        b'u' => {
                            let mut u = vec![self.hex4()?];
                            if u[0] & 0xfc00 == 0xd800 && self.b.get(self.i..self.i + 2) == Some(b"\\u") { self.i += 2; u.push(self.hex4()?); }
                            o.extend(String::from_utf16_lossy(&u).bytes()); continue
                        }
                        x => x as char,
                    };
                    o.extend(ch.to_string().bytes())
                }
                _ => o.push(c),
            }
        }
    }
}

/// Big-endian writer and reader, the same byte order as Java's ByteBuffer.
#[derive(Default)]
pub struct W(pub Vec<u8>);
impl W {
    pub fn u8(&mut self, v: u8) -> &mut W { self.0.push(v); self }
    pub fn i32(&mut self, v: i32) -> &mut W { self.0.extend(v.to_be_bytes()); self }
    pub fn i64(&mut self, v: i64) -> &mut W { self.0.extend(v.to_be_bytes()); self }
    pub fn f(&mut self, v: &[f32]) -> &mut W { for x in v { self.0.extend(x.to_be_bytes()); } self }
    pub fn s(&mut self, v: &str) -> &mut W { self.i32(v.len() as i32); self.0.extend(v.bytes()); self }
}
pub struct R<'a>(pub &'a [u8]);
impl<'a> R<'a> {
    pub fn take(&mut self, n: usize) -> &'a [u8] { let n = n.min(self.0.len()); let (a, b) = self.0.split_at(n); self.0 = b; a }
    pub fn i32(&mut self) -> i32 { self.take(4).try_into().map(i32::from_be_bytes).unwrap_or(0) }
    pub fn i64(&mut self) -> i64 { self.take(8).try_into().map(i64::from_be_bytes).unwrap_or(0) }
    pub fn f(&mut self) -> f32 { f32::from_bits(self.i32() as u32) }
    pub fn rest(&self) -> String { String::from_utf8_lossy(self.0).into_owned() }
}

pub fn size(n: u64) -> String {
    let (mut x, mut i) = (n as f64, 0);
    while x >= 1000.0 && i < 4 { x /= 1024.0; i += 1; }
    if i == 0 { format!("{n} B") } else if x >= 99.95 { format!("{x:.0} {}", ["", "KB", "MB", "GB", "TB"][i]) } else { format!("{x:.1} {}", ["", "KB", "MB", "GB", "TB"][i]) }
}

/// "Dec 29, 2026" for seconds since 1970, already in local time.
pub fn date(t: i64) -> String {
    let z = t.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{} {}, {}", ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1], doy - (153 * mp + 2) / 5 + 1, yoe + era * 400 + (m <= 2) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn hashes() {
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(hex(&sha256(&[b'a'; 119])), "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb");
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 4096)), "c5e478d59288c841aa530db6845c4c8d962893a001ce4e11a4963873aa98134a");
    }
    #[test] fn text() {
        for n in 0..9 { let v: Vec<u8> = (0..n).map(|x| x * 31).collect(); assert_eq!(unb64(&b64(&v)), v); }
        assert_eq!(b64(b"fo"), "Zm8=");
        let j = J::parse(br#" {"a":[1,null,{"b":"x\"\u00e9\ud83d\ude00\n"}],"t":0} "#).unwrap();
        assert_eq!(j.get("a").arr()[2].str("b"), "x\"é😀\n");
        assert!(J::parse(b"{\"a\":").is_none() && J::parse(b"[1] x").is_none() && J::parse(&[b'['; 9999]).is_none());
        assert_eq!((date(0), date(1798502400), date(951782400)), ("Jan 1, 1970".into(), "Dec 29, 2026".into(), "Feb 29, 2000".into()));
        assert_eq!((size(999), size(20 << 20), size(1100 << 20)), ("999 B".into(), "20.0 MB".into(), "1.1 GB".into()));
    }
}
