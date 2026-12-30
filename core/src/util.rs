//! Small things everything else uses: errors a person can act on, the log, plists, hashes, times.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, path::Path, sync::Mutex};

pub type Res<T> = Result<T, Oops>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind { #[default] Other, Cancelled, Login, Slots, CertFull, AppIds, Net, Link, Exts, NoIPhone, Team, Gone }

/// What a button under an error does. `act` is one of the UI's fixes: pair, vpn, signin, signers, addsigner, connection, settings, url, trust, drop, notify.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fix { #[serde(rename = "do")] pub act: String, #[serde(skip_serializing_if = "Option::is_none")] pub arg: Option<String>, pub label: String }

#[derive(Clone, Debug, Default)]
pub struct Oops { pub title: String, pub text: String, pub fix: Option<Fix>, pub no_retry: bool, pub kind: Kind }
impl Oops {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self { Oops { title: title.into(), text: text.into(), ..Default::default() } }
    pub fn say(text: impl Into<String>) -> Self { Oops::new("That did not work", text) }
    pub fn fix(mut self, act: &str, arg: &str, label: &str) -> Self { self.fix = Some(Fix { act: act.into(), arg: (!arg.is_empty()).then(|| arg.into()), label: label.into() }); self }
    pub fn kind(mut self, k: Kind) -> Self { self.kind = k; self }
    pub fn once(mut self) -> Self { self.no_retry = true; self }
    pub fn cancelled() -> Self { Oops::say("Cancelled").kind(Kind::Cancelled) }
}
impl std::fmt::Display for Oops { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.text) } }
impl From<String> for Oops { fn from(s: String) -> Self { Oops::say(s) } }
impl From<&str> for Oops { fn from(s: &str) -> Self { Oops::say(s) } }
impl From<std::io::Error> for Oops {
    fn from(e: std::io::Error) -> Self {
        if e.raw_os_error() == Some(libc::ENOSPC) { return Oops::new("This iPhone is full", "There is not enough free space to finish. Free some up and try again."); }
        Oops::say(format!("A file could not be read or written: {e}"))
    }
}
pub fn oops<T>(text: impl Into<String>) -> Res<T> { Err(Oops::say(text)) }

// ---- log: kept in memory, shown in Settings, never holds passwords or codes ----
static LOG: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
pub fn log_line(s: String) {
    let line = format!("{}  {}", clock(now()), s.replace('\n', " "));
    #[cfg(feature = "dev")]
    eprintln!("{line}");
    let mut l = LOG.lock().unwrap();
    if l.len() >= 3000 { l.pop_front(); }
    l.push_back(line);
}
pub fn log_lines() -> Vec<String> { LOG.lock().unwrap().iter().cloned().collect() }
#[macro_export]
macro_rules! log { ($($a:tt)*) => { $crate::util::log_line(format!($($a)*)) } }

// ---- time ----
pub fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }
pub const DAY: i64 = 86400;
fn local(t: i64) -> libc::tm { unsafe { let mut tm: libc::tm = std::mem::zeroed(); let t = t as libc::time_t; libc::localtime_r(&t, &mut tm); tm } }
pub fn clock(t: i64) -> String { let m = local(t); format!("{:02}:{:02}:{:02}", m.tm_hour, m.tm_min, m.tm_sec) }
pub fn iso(t: i64) -> String { unsafe { let mut m: libc::tm = std::mem::zeroed(); let t = t as libc::time_t; libc::gmtime_r(&t, &mut m); format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", m.tm_year + 1900, m.tm_mon + 1, m.tm_mday, m.tm_hour, m.tm_min, m.tm_sec) } }
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 { let y = if m <= 2 { y - 1 } else { y }; let era = y.div_euclid(400); let yoe = y - era * 400; let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1; era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468 }
/// "2026-12-30", "2026-12-30T10:00:00Z", "2026-12-30T10:00:00-0500" to unix seconds; 0 when it is not a date.
pub fn parse_date(s: &str) -> i64 {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(m), Some(d)) = (n(0, 4), n(5, 7), n(8, 10)) else { return 0 };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return 0 }
    let mut t = days_from_civil(y, m, d) * DAY;
    if let (Some(h), Some(mi)) = (n(11, 13), n(14, 16)) { t += h * 3600 + mi * 60 + n(17, 19).unwrap_or(0); }
    if let Some(i) = s.get(19..).and_then(|x| x.rfind(['+', '-'])) {
        let z = &s[19 + i..]; let g: String = z[1..].chars().filter(|c| c.is_ascii_digit()).collect();
        if g.len() >= 4 { let o = g[..2].parse::<i64>().unwrap_or(0) * 3600 + g[2..4].parse::<i64>().unwrap_or(0) * 60; t += if z.starts_with('-') { o } else { -o }; }
    }
    t
}
pub fn plist_time(v: &plist::Value) -> i64 { v.as_date().map(|d| std::time::SystemTime::from(d).duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)).unwrap_or(0) }

// ---- bytes ----
pub fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
pub fn sha256(b: &[u8]) -> [u8; 32] { Sha256::digest(b).into() }
pub fn b64(b: &[u8]) -> String { use base64::Engine; base64::engine::general_purpose::STANDARD.encode(b) }
pub fn unb64(s: &str) -> Option<Vec<u8>> { use base64::Engine; let s: String = s.chars().filter(|c| !c.is_whitespace()).collect(); base64::engine::general_purpose::STANDARD.decode(&s).ok() }
unsafe extern "C" { fn sl_random(out: *mut u8, n: usize); }
pub fn random<const N: usize>() -> [u8; N] { let mut b = [0u8; N]; unsafe { sl_random(b.as_mut_ptr(), N) }; b }
pub fn uid() -> String { hex(&random::<8>()) }
pub fn uuid() -> String { let mut b = random::<16>(); b[6] = b[6] & 0x0f | 0x40; b[8] = b[8] & 0x3f | 0x80; uuid_text(&b) }
pub fn uuid_text(b: &[u8; 16]) -> String { let h = hex(b); format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]).to_uppercase() }
pub fn find(h: &[u8], n: &[u8]) -> Option<usize> { if n.is_empty() || h.len() < n.len() { return None } h.windows(n.len()).position(|w| w == n) }

// ---- plists ----
pub type Dict = plist::Dictionary;
pub fn read_plist(b: &[u8]) -> Option<Dict> { plist::Value::from_reader(std::io::Cursor::new(b)).ok().and_then(|v| v.into_dictionary()) }
pub fn read_plist_file(p: &Path) -> Option<Dict> { read_plist(&std::fs::read(p).ok()?) }
pub fn xml(v: &plist::Value) -> Vec<u8> { let mut o = Vec::new(); let _ = v.to_writer_xml(&mut o); o }
pub fn bin(v: &plist::Value) -> Vec<u8> { let mut o = Vec::new(); let _ = v.to_writer_binary(&mut o); o }
pub fn dict_xml(d: &Dict) -> Vec<u8> { xml(&plist::Value::Dictionary(d.clone())) }
pub fn s<'a>(d: &'a Dict, k: &str) -> &'a str { d.get(k).and_then(|v| v.as_string()).unwrap_or("") }
pub fn strs(v: Option<&plist::Value>) -> Vec<String> { match v { Some(plist::Value::Array(a)) => a.iter().filter_map(|x| x.as_string().map(String::from)).collect(), Some(plist::Value::String(x)) => vec![x.clone()], _ => vec![] } }
pub fn arr(v: Vec<String>) -> plist::Value { plist::Value::Array(v.into_iter().map(plist::Value::String).collect()) }

// ---- words ----
pub fn plural(n: usize, w: &str) -> String { format!("{n} {w}{}", if n == 1 { "" } else { "s" }) }
pub fn mb(n: u64) -> String { if n >= 1_000_000_000 { format!("{:.2} GB", n as f64 / 1e9) } else if n >= 1_000_000 { format!("{} MB", n / 1_000_000) } else { format!("{} KB", (n / 1000).max(1)) } }
/// "17.10.1" against "17.9": compares each number.
pub fn ver_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let p = |s: &str| -> Vec<u64> { s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).map(|x| x.parse().unwrap_or(u64::MAX)).collect() };
    let (a, b) = (p(a), p(b));
    for i in 0..a.len().max(b.len()) { let o = a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)); if o.is_ne() { return o } }
    std::cmp::Ordering::Equal
}

// ---- files ----
pub fn tree_size(p: &Path) -> u64 { let Ok(m) = p.symlink_metadata() else { return 0 }; if !m.is_dir() { return m.len() } std::fs::read_dir(p).map(|d| d.flatten().map(|e| tree_size(&e.path())).sum()).unwrap_or(0) }
pub fn write_atomic(p: &Path, b: &[u8]) -> std::io::Result<()> { let t = p.with_extension(format!("tmp{}", uid())); std::fs::write(&t, b)?; std::fs::rename(&t, p).inspect_err(|_| { let _ = std::fs::remove_file(&t); }) }
pub fn copy_tree(a: &Path, b: &Path) -> std::io::Result<()> {
    let m = a.symlink_metadata()?;
    if m.is_symlink() { let _ = std::fs::remove_file(b); return std::os::unix::fs::symlink(std::fs::read_link(a)?, b) }
    if m.is_dir() { std::fs::create_dir_all(b)?; for e in std::fs::read_dir(a)? { let e = e?; copy_tree(&e.path(), &b.join(e.file_name()))?; } return Ok(()) }
    std::fs::copy(a, b).map(|_| ())
}
/// A name that is safe as one path component.
pub fn safe_name(s: &str) -> String { let t: String = s.chars().map(|c| if c.is_control() || matches!(c, '/' | ':' | '\\') { '-' } else { c }).take(120).collect(); let t = t.trim().trim_start_matches('.').to_string(); if t.is_empty() { "file".into() } else { t } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn dates() { assert_eq!(parse_date("1970-01-02"), DAY); assert_eq!(parse_date("2026-12-30T10:00:00Z"), 1798624800); assert_eq!(parse_date("2026-12-30T05:00:00-05:00"), 1798624800); assert_eq!(parse_date("soon"), 0); assert_eq!(iso(1798624800), "2026-12-30T10:00:00Z"); }
    #[test] fn versions() { assert!(ver_cmp("17.10", "17.9").is_gt()); assert!(ver_cmp("1.0", "1.0.0").is_eq()); assert!(ver_cmp("v2.1-beta3", "2.1").is_gt()); }
}
