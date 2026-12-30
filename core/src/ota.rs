//! Installing without pairing or VPN, for certificates: iOS downloads the app from RubyStore itself. The small install
//! list has to come from a trusted website, so a public generator builds it from the app's name, ID and version.
use crate::{host, util::*};
use serde_json::json;
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicU64, AtomicBool, Ordering::Relaxed}}, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader}, net::{TcpListener, TcpStream}, time::{Instant, sleep}};

#[derive(Default)] struct Seen { asked: AtomicBool, sent: AtomicU64, done: AtomicBool }
fn enc(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
pub fn manifest_url(bundle: &str, name: &str, ver: &str, ipa: &str) -> String { format!("https://api.palera.in/genPlist?bundleid={}&name={}&version={}&fetchurl={}", enc(bundle), enc(name), enc(ver), enc(ipa)) }

/// Hands a signed app to iOS and stays until it has it. `p(phase, 0..=1)`: 0 waiting for the go-ahead, 1 downloading, 2 finishing.
pub async fn install(ipa: &Path, bundle: &str, name: &str, ver: &str, p: impl Fn(u8, f64)) -> Res<()> {
    let l = TcpListener::bind("127.0.0.1:0").await?; let port = l.local_addr()?.port(); let key = uid(); let total = ipa.metadata()?.len(); let seen = Arc::new(Seen::default()); let man = manifest_url(bundle, name, ver, &format!("http://127.0.0.1:{port}/{key}.ipa"));
    let r = host::get(&man).await.map_err(|e| if e.offline { Oops::from(e) } else { no_list(&e.text) })?; if !r.ok() || find(&r.body, b"software-package").is_none() { return Err(no_list(&format!("HTTP {}", r.status))) }
    let (file, s2) = (ipa.to_path_buf(), seen.clone()); let srv = tokio::spawn(async move { while let Ok((s, _)) = l.accept().await { let (f, k, w) = (file.clone(), key.clone(), s2.clone()); tokio::spawn(async move { if let Err(e) = serve(s, f, &k, total, w).await { log!("Handing over the app: {e}") } }); } }); let _stop = Stop(srv);
    host::tell("stay", json!({ "why": "ota", "on": true })); let _awake = Awake;
    host::ask("open.url", json!({ "url": format!("itms-services://?action=download-manifest&url={}", enc(&man)) })).await.map_err(|e| Oops::say(format!("iOS did not open its installer ({e}).")))?; log!("Asked iOS to install {bundle}"); p(0, 0.0);
    let t0 = Instant::now(); let mut last = (0u64, Instant::now());
    loop {
        sleep(Duration::from_millis(250)).await; let sent = seen.sent.load(Relaxed); if sent != last.0 { last = (sent, Instant::now()) }
        if seen.done.load(Relaxed) || sent >= total { break } if seen.asked.load(Relaxed) { p(1, sent as f64 / total.max(1) as f64); if last.1.elapsed() > Duration::from_secs(90) { return Err(Oops::new("iOS stopped downloading", "It asked for the app and then went quiet. Try again.")) } }
        else if t0.elapsed() > Duration::from_secs(120) { return Err(Oops::new("The install was not confirmed", "iOS asks before it installs. Tap Install when the question comes up.")) }
    }
    p(2, 1.0); for _ in 0..80 { if let Ok(v) = host::ask("installed", json!({ "bundle": bundle, "version": ver })).await { if v["yes"] == true { return Ok(()) } if v["yes"].is_null() { break } } sleep(Duration::from_millis(500)).await } sleep(Duration::from_secs(4)).await;
    // iOS does not tell an app how its installer got on, so without proof the person at the phone is asked, and a refusal is not recorded as installed.
    let a = crate::engine::question("pick", &format!("Did {name} install?"), "iOS does not tell RubyStore how it went. Give it a moment, then look at your Home Screen.", "", vec![json!({ "id": "yes", "label": "Yes, it is there" }), json!({ "id": "no", "label": "No, iOS refused it" })], vec![]).await;
    if a.as_deref() == Some("no") { log!("iOS refused {bundle}"); return Err(Oops::new("iOS refused the app", "Delete the blank icon if there is one. If iOS said the integrity could not be verified, the usual reasons are that this certificate does not include this iPhone, or that Apple has revoked it. Check the certificate, or sign with another one or an Apple ID.").fix("signers", "", "Look at my signers").once()) } Ok(())
}
fn no_list(w: &str) -> Oops { log!("Install list: {w}"); Oops::new("The install service did not answer", "Without pairing, iOS needs a small public service to start a certificate install, and it is not answering. Pair this iPhone and RubyStore can do without it.").fix("pair", "", "Pair this iPhone") }
struct Stop(tokio::task::JoinHandle<()>); impl Drop for Stop { fn drop(&mut self) { self.0.abort() } }
struct Awake; impl Drop for Awake { fn drop(&mut self) { host::tell("stay", json!({ "why": "ota", "on": false })) } }

async fn serve(s: TcpStream, file: PathBuf, key: &str, total: u64, seen: Arc<Seen>) -> std::io::Result<()> {
    let _ = s.set_nodelay(true); let mut s = BufReader::new(s);
    loop {
        let mut head = String::new(); if s.read_line(&mut head).await? == 0 { return Ok(()) } let mut range = None; loop { let mut l = String::new(); if s.read_line(&mut l).await? == 0 { return Ok(()) } if l.trim().is_empty() { break } if let Some((k, v)) = l.split_once(':') { if k.eq_ignore_ascii_case("range") { range = v.trim().strip_prefix("bytes=").and_then(|r| r.split_once('-')).map(|(a, b)| (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok())) } } }
        let mut w = head.split_whitespace(); let (m, path) = (w.next().unwrap_or(""), w.next().unwrap_or("")); let ours = path == format!("/{key}.ipa") && matches!(m, "GET" | "HEAD");
        if !ours { s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await?; continue }
        let (a, b) = match range { Some((Some(a), e)) => (a.min(total), e.map(|e| (e + 1).min(total)).unwrap_or(total)), Some((None, Some(n))) => (total.saturating_sub(n), total), _ => (0, total) }; let part = range.is_some(); let b = b.max(a);
        if part && a >= total { s.write_all(format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\n\r\n").as_bytes()).await?; continue }
        let mut h = format!("HTTP/1.1 {}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {}\r\n", if part { "206 Partial Content" } else { "200 OK" }, b - a); if part { h += &format!("Content-Range: bytes {a}-{}/{total}\r\n", b - 1) } s.write_all((h + "\r\n").as_bytes()).await?; if m == "HEAD" { continue }
        seen.asked.store(true, Relaxed); let mut f = tokio::fs::File::open(&file).await?; f.seek(std::io::SeekFrom::Start(a)).await?; let mut left = b - a; let mut buf = vec![0u8; 256 << 10]; let mut at = a;
        while left > 0 { let n = f.read(&mut buf[..(left as usize).min(256 << 10)]).await?; if n == 0 { break } s.write_all(&buf[..n]).await?; left -= n as u64; at += n as u64; seen.sent.fetch_max(at.min(total.saturating_sub(1)), Relaxed); } s.flush().await?; if at >= total { seen.done.store(true, Relaxed) }
    }
}

#[cfg(test)]
mod tests { use super::*; #[test] fn urls() { assert_eq!(manifest_url("a.b", "Tom & Jerry", "1.0", "http://127.0.0.1:1/x.ipa"), "https://api.palera.in/genPlist?bundleid=a.b&name=Tom%20%26%20Jerry&version=1.0&fetchurl=http%3A%2F%2F127.0.0.1%3A1%2Fx.ipa"); } }
