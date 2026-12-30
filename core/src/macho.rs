//! Reading and editing program headers without loading the program: what it links, whether the App Store encrypted it,
//! what it was built for, and which entitlements it was signed with.
use crate::util::*;
use std::{fs::{File, OpenOptions}, io::{Read, Seek, SeekFrom, Write}, path::Path};

const LC_LOAD_DYLIB: u32 = 0xc; const LC_ID_DYLIB: u32 = 0xd; const LC_LOAD_WEAK: u32 = 0x8000_0018; const LC_REEXPORT: u32 = 0x8000_001f; const LC_LAZY: u32 = 0x20; const LC_UPWARD: u32 = 0x8000_0023;
const LC_ENC: u32 = 0x21; const LC_ENC64: u32 = 0x2c; const LC_BUILD: u32 = 0x32; const LC_MIN_IOS: u32 = 0x25; const LC_SIG: u32 = 0x1d; const LC_SEG64: u32 = 0x19;

fn le(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn be(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap())).unwrap_or(0) }
fn put(b: &mut [u8], o: usize, v: u32) { b[o..o + 4].copy_from_slice(&v.to_le_bytes()) }

/// Where the versions that get signed start and how long they are: the ordinary arm64 one, or every arm64e one when there is none (see csign/sign.c). (0, whole file) for a thin file.
fn slices(f: &mut File) -> Vec<(u64, u64)> {
    let Ok(len) = f.metadata().map(|m| m.len()) else { return vec![] }; let mut h = vec![0u8; 8 + 32 * 20]; if f.seek(SeekFrom::Start(0)).is_err() { return vec![] } let n = f.read(&mut h).unwrap_or(0); h.truncate(n);
    match be(&h, 0) {
        m @ (0xcafebabe | 0xcafebabf) => {
            let sz = if m == 0xcafebabf { 32 } else { 20 }; let mut all = vec![];
            for i in 0..be(&h, 4).min(20) as usize {
                let a = 8 + sz * i; if a + sz > h.len() || be(&h, a) != 0x0100_000c { continue }
                let (o, l) = if sz == 32 { ((be(&h, a + 8) as u64) << 32 | be(&h, a + 12) as u64, (be(&h, a + 16) as u64) << 32 | be(&h, a + 20) as u64) } else { (be(&h, a + 8) as u64, be(&h, a + 12) as u64) };
                if o.checked_add(l).is_none_or(|e| e > len) { continue } if be(&h, a + 4) & 0xff < 2 { return vec![(o, l)] } all.push((o, l));
            }
            all
        }
        _ => if matches!(le(&h, 0), 0xfeedfacf | 0xfeedface) { vec![(0, len)] } else { vec![] },
    }
}
pub struct Head { pub path: std::path::PathBuf, off: u64, len: u64, h: Vec<u8>, room: usize, dirty: bool, /** the same program for other chips, changed along with this one */ more: Vec<Head> }
pub struct Dylib { pub name: String, at: usize, pub weak: bool, pub cmd: u32 }
impl Head {
    pub fn open(p: &Path) -> Option<Head> { let mut f = File::open(p).ok()?; let mut v = slices(&mut f).into_iter().map(|(o, l)| Self::at(&mut f, p, o, l)).collect::<Option<Vec<_>>>()?; if v.is_empty() { return None } let mut h = v.remove(0); h.more = v; Some(h) }
    fn at(f: &mut File, p: &Path, off: u64, len: u64) -> Option<Head> {
        let mut h = vec![0u8; 32]; f.seek(SeekFrom::Start(off)).ok()?; f.read_exact(&mut h).ok()?;
        if le(&h, 0) != 0xfeedfacf { return None }
        let want = (32 + le(&h, 20) as usize + 65536).min(len as usize); let mut b = vec![0u8; want]; f.seek(SeekFrom::Start(off)).ok()?; f.read_exact(&mut b).ok()?;
        let mut r = Head { path: p.into(), off, len, h: b, room: 0, dirty: false, more: vec![] }; if 32 + r.csz() > r.h.len() { return None }
        r.room = r.first_section().saturating_sub(32 + r.csz()); Some(r)
    }
    fn n(&self) -> usize { le(&self.h, 16) as usize }
    fn csz(&self) -> usize { le(&self.h, 20) as usize }
    pub fn filetype(&self) -> u32 { le(&self.h, 12) }
    fn cmds(&self) -> Vec<(u32, usize, usize)> { let mut o = 32; let mut v = vec![]; for _ in 0..self.n() { let (c, s) = (le(&self.h, o), le(&self.h, o + 4) as usize); if s < 8 || o + s > 32 + self.csz() { break } v.push((c, o, s)); o += s; } v }
    fn first_section(&self) -> usize {
        let mut m = self.h.len();
        for (c, o, s) in self.cmds() { if c == LC_SEG64 { for k in 0..le(&self.h, o + 64) as usize { let q = o + 72 + 80 * k; if q + 80 > o + s { break } let (so, t) = (le(&self.h, q + 48) as usize, le(&self.h, q + 64) & 0xff); if so > 0 && t != 1 && t != 0xc && t != 0x12 { m = m.min(so); } } } }
        m
    }
    fn text(&self, o: usize, s: usize) -> String { let a = o + le(&self.h, o + 8) as usize; let e = o + s; if a >= e { return String::new() } let b = &self.h[a..e]; String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).into_owned() }
    pub fn dylibs(&self) -> Vec<Dylib> { self.cmds().into_iter().filter(|(c, ..)| matches!(*c, LC_LOAD_DYLIB | LC_LOAD_WEAK | LC_REEXPORT | LC_LAZY | LC_UPWARD)).map(|(c, o, s)| Dylib { name: self.text(o, s), at: o, weak: c == LC_LOAD_WEAK, cmd: c }).collect() }
    pub fn encrypted(&self) -> bool { self.cmds().iter().any(|(c, o, _)| matches!(*c, LC_ENC | LC_ENC64) && le(&self.h, o + 16) != 0) || self.more.iter().any(|m| m.encrypted()) }
    /// (platform, minimum OS, SDK), versions as 0xMMMMmmpp.
    pub fn build(&self) -> Option<(u32, u32, u32)> { self.cmds().into_iter().find_map(|(c, o, _)| match c { LC_BUILD => Some((le(&self.h, o + 8), le(&self.h, o + 12), le(&self.h, o + 16))), LC_MIN_IOS => Some((2, le(&self.h, o + 8), le(&self.h, o + 12))), _ => None }) }
    pub fn set_sdk(&mut self, v: u32) { for m in &mut self.more { m.set_sdk(v) } for (c, o, _) in self.cmds() { match c { LC_BUILD => put(&mut self.h, o + 16, v), LC_MIN_IOS => put(&mut self.h, o + 12, v), _ => continue } self.dirty = true; } }
    pub fn set_min(&mut self, v: u32) { for m in &mut self.more { m.set_min(v) } for (c, o, _) in self.cmds() { let at = match c { LC_BUILD => o + 12, LC_MIN_IOS => o + 8, _ => continue }; if le(&self.h, at) > v { put(&mut self.h, at, v); self.dirty = true; } } }

    fn splice(&mut self, at: usize, old: usize, new: Vec<u8>) -> bool {   // replace a load command, moving the rest
        let end = 32 + self.csz(); let grow = new.len() as isize - old as isize; if grow > self.room as isize { return false }
        let tail = self.h[at + old..end].to_vec(); self.h[at..at + new.len()].copy_from_slice(&new); let t = at + new.len(); self.h[t..t + tail.len()].copy_from_slice(&tail);
        let ne = (end as isize + grow) as usize; if ne < end { self.h[ne..end].fill(0); }
        let z = (self.csz() as isize + grow) as u32; put(&mut self.h, 20, z); self.room = (self.room as isize - grow) as usize; self.dirty = true; true
    }
    fn dylib_cmd(cmd: u32, name: &str) -> Vec<u8> { let sz = (24 + name.len() + 1 + 7) & !7; let mut b = vec![0u8; sz]; put(&mut b, 0, cmd); put(&mut b, 4, sz as u32); put(&mut b, 8, 24); put(&mut b, 12, 2); put(&mut b, 16, 0x10000); put(&mut b, 20, 0x10000); b[24..24 + name.len()].copy_from_slice(name.as_bytes()); b }
    pub fn rename(&mut self, from: &str, to: &str) -> bool { for m in &mut self.more { if !m.rename(from, to) { return false } }
        let Some(d) = self.dylibs().into_iter().find(|d| d.name == from) else { return true }; let old = le(&self.h, d.at + 4) as usize;
        let mut c = Self::dylib_cmd(d.cmd, to); c[12..24].copy_from_slice(&self.h[d.at + 12..d.at + 24]); if c.len() < old { c.resize(old, 0); put(&mut c, 4, old as u32); }
        self.splice(d.at, old, c)
    }
    pub fn set_id(&mut self, id: &str) -> bool { for m in &mut self.more { m.set_id(id); } let Some((_, o, s)) = self.cmds().into_iter().find(|c| c.0 == LC_ID_DYLIB) else { return true }; let mut c = Self::dylib_cmd(LC_ID_DYLIB, id); if c.len() < s { c.resize(s, 0); put(&mut c, 4, s as u32); } self.splice(o, s, c) }
    pub fn weaken(&mut self, name: &str) { for m in &mut self.more { m.weaken(name) } if let Some(d) = self.dylibs().into_iter().find(|d| d.name == name) { put(&mut self.h, d.at, LC_LOAD_WEAK); self.dirty = true; } }
    pub fn add(&mut self, name: &str) -> bool { for m in &mut self.more { if !m.add(name) { return false } }
        if self.dylibs().iter().any(|d| d.name == name) { return true }
        let c = Self::dylib_cmd(LC_LOAD_WEAK, name);
        // Tight header: three commands only debuggers read can make way (source version, data in code, function starts).
        for spare in [0x2a, 0x29, 0x26] { if c.len() > self.room { if let Some((_, o, s)) = self.cmds().into_iter().find(|x| x.0 == spare) { self.splice(o, s, vec![]); let n = self.n(); put(&mut self.h, 16, n as u32 - 1); } } }
        let (n, end) = (self.n(), 32 + self.csz());
        if !self.splice(end, 0, c) { return false } put(&mut self.h, 16, n as u32 + 1); true
    }
    /// The entitlements in its signature.
    pub fn entitlements(&self) -> Option<Dict> {
        let (_, o, _) = self.cmds().into_iter().find(|c| c.0 == LC_SIG)?; let (off, n) = (le(&self.h, o + 8) as u64, le(&self.h, o + 12) as usize); if off + n as u64 > self.len || !(12..64 << 20).contains(&n) { return None }
        let mut f = File::open(&self.path).ok()?; f.seek(SeekFrom::Start(self.off + off)).ok()?; let mut b = vec![0u8; n]; f.read_exact(&mut b).ok()?; ents_in(&b)
    }
    pub fn save(self) -> std::io::Result<()> { for m in self.more { m.save()? } if !self.dirty { return Ok(()) } let mut f = OpenOptions::new().write(true).open(&self.path)?; f.seek(SeekFrom::Start(self.off))?; f.write_all(&self.h) }
}
fn blob(b: &[u8], slot: u32) -> Option<&[u8]> { if be(b, 0) != 0xfade0cc0 { return None } (0..be(b, 8).min(32) as usize).find_map(|i| (be(b, 12 + 8 * i) == slot).then(|| { let o = be(b, 16 + 8 * i) as usize; b.get(o..o + be(b, o + 4) as usize) }).flatten()) }
fn ents_in(b: &[u8]) -> Option<Dict> { read_plist(blob(b, 5)?.get(8..)?) }

/// Whether a file starts like a program (thin or fat).
pub fn is_program(b: &[u8]) -> bool { matches!(le(b, 0), 0xfeedfacf | 0xfeedface) || (matches!(be(b, 0), 0xcafebabe | 0xcafebabf) && (1..20).contains(&be(b, 4))) }

/// The certificate and entitlements a program on disk was signed with (used on RubyStore itself).
pub fn signature(p: &Path) -> Option<Vec<u8>> { let h = Head::open(p)?; let (_, o, _) = h.cmds().into_iter().find(|c| c.0 == LC_SIG)?; let mut f = File::open(p).ok()?; f.seek(SeekFrom::Start(h.off + le(&h.h, o + 8) as u64)).ok()?; let mut b = vec![0u8; le(&h.h, o + 12) as usize]; f.read_exact(&mut b).ok()?; blob(&b, 0x10000).map(|x| x[8..].to_vec()) }

/// From the start of a program inside a zip: whether it is encrypted. None when it needs more bytes than given.
pub fn encrypted_in(b: &[u8]) -> Option<bool> {
    let base = match be(b, 0) { 0xcafebabe => { let mut at = None; for i in 0..be(b, 4).min(20) as usize { if be(b, 8 + 20 * i) == 0x0100_000c { at = Some(be(b, 8 + 20 * i + 8) as usize); break } } at? } _ => 0 };
    let h = b.get(base..)?; if h.len() < 32 { return None } let is64 = le(h, 0) == 0xfeedfacf; let mut o = if is64 { 32 } else { 28 }; if h.len() < o + le(h, 20) as usize { return None }
    for _ in 0..le(h, 16) { let (c, s) = (le(h, o), le(h, o + 4) as usize); if matches!(c, LC_ENC | LC_ENC64) && le(h, o + 16) != 0 { return Some(true) } if s < 8 { break } o += s; }
    Some(false)
}
