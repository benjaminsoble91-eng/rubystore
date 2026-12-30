//! Pairing this iPhone with RubyStore on it (iOS 27 and later): RubyStore announces itself on the network, Settings
//! lists it under Developer Mode, a code later both hold each other's keys.
use crate::{engine, host, link, util::*};
use idevice::remote_pairing::{PairableHost, PairableHostInfo, RpPairingFile, RpPairingSocket};
use serde_json::json;
use std::{sync::{Mutex, atomic::{AtomicU64, Ordering::SeqCst}}, time::Duration};
use tokio::{net::{TcpListener, TcpSocket}, task::JoinHandle, time::{Instant, timeout}};

static RUN: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static TURN: AtomicU64 = AtomicU64::new(0);   // stopping while iOS still asks about the local network must stick
fn state(s: &str, code: &str, error: &str) { engine::e().set_pair(json!({ "state": s, "code": if code.is_empty() { serde_json::Value::Null } else { json!(code) }, "error": if error.is_empty() { serde_json::Value::Null } else { json!(error) } })) }
pub fn stop() { TURN.fetch_add(1, SeqCst); if let Some(h) = RUN.lock().unwrap().take() { h.abort() } host::tell("bonjour.stop", json!({})); host::tell("stay", json!({ "why": "pair", "on": false })); host::tell("notify.drop", json!({ "id": "pair" })); state("idle", "", ""); }

pub async fn start() -> Res<()> {
    stop(); if !link::on_wifi() { return Err(Oops::new("Join Wi-Fi first", "Pairing goes over Wi-Fi, even though it stays on this iPhone.")) } let turn = TURN.load(SeqCst); state("starting", "", "");
    let mut pf = RpPairingFile::generate(&format!("RubyStore-{}", uuid()));   // a fresh identity each time: iOS ignores one it has seen before
    let info = PairableHostInfo::generate(host::brand(), "Mac17,7"); let l = listen().map_err(|e| Oops::say(format!("RubyStore could not open a port ({e}).")))?; let port = l.local_addr()?.port(); let id = pf.identifier().to_string();
    let said = host::ask("bonjour.publish", json!({ "type": "_remotepairing-pairable-host._tcp", "name": id, "port": port, "txt": info.mdns_txt_records(&id) })).await; if TURN.load(SeqCst) != turn { return Ok(()) } said.map_err(|e| { log!("Announcing: {e}"); Oops::new("RubyStore may not use the network", "Allow it in Settings, Privacy & Security, Local Network, then start again.").fix("settings", "", "Open Settings") })?;
    host::tell("stay", json!({ "why": "pair", "on": true })); host::tell("notify.ask", json!({})); state("listening", "", ""); log!("Waiting for Settings to pair");
    let h = tokio::spawn(async move {
        let end = Instant::now() + Duration::from_secs(900); let mut tries = 0;
        loop {
            let Ok(Ok((s, from))) = tokio::time::timeout_at(end, l.accept()).await else { finish(Some("Nothing asked to pair for 15 minutes. Start again when you are in Settings.")); return };
            log!("Settings is pairing ({})", if from.ip().to_canonical().is_loopback() { "loopback" } else { "Wi-Fi" }); let mut p = PairableHost::new(RpPairingSocket::new_device(s), info.clone());
            let r = timeout(Duration::from_secs(240), p.accept(&mut pf, |code| async move { host::tell("notify", json!({ "id": "pair", "title": format!("{code} is your code"), "body": "Type it in Settings to pair this iPhone with RubyStore.", "now": true })); state("code", &code, "") })).await;
            match r {
                Ok(Ok(_)) => { if let Err(e) = host::set_secret("pair.self", &pf.to_bytes()).await { finish(Some(&e.text)); return } let e = engine::e(); e.change(|s| s.has_self = true); link::forget(); log!("Paired"); finish(None); state("done", "", ""); e.probe(); return }
                e => { let w = match e { Ok(Err(e)) => e.to_string(), _ => "timed out".into() }; log!("Pairing: {w}"); tries += 1; host::tell("notify.drop", json!({ "id": "pair" })); if tries >= 4 { finish(Some("Settings and RubyStore could not agree after a few tries. Start again.")); return } state("listening", "", ""); }
            }
        }
    });
    *RUN.lock().unwrap() = Some(h); Ok(())
}
fn finish(err: Option<&str>) { host::tell("bonjour.stop", json!({})); host::tell("stay", json!({ "why": "pair", "on": false })); host::tell("notify.drop", json!({ "id": "pair" })); if let Some(e) = err { state("failed", "", e) } }
fn listen() -> std::io::Result<TcpListener> { match TcpSocket::new_v6().and_then(|s| { s.bind("[::]:0".parse().unwrap())?; s.listen(8) }) { Ok(l) => Ok(l), Err(_) => { let s = TcpSocket::new_v4()?; s.bind("0.0.0.0:0".parse().unwrap())?; s.listen(8) } } }

/// Keeps a pairing file someone made elsewhere. Says what it is good for.
pub async fn import(b: &[u8]) -> Res<String> {
    let (mac, me) = link::read_pairing(b); if mac.is_none() && me.is_none() { return Err(Oops::say("That is not a pairing file.")) }
    if mac.is_some() { host::set_secret("pair.mac", b).await? } if me.is_some() { host::set_secret("pair.self", b).await? } let udid = read_plist(b).map(|d| s(&d, "UDID").to_string()).unwrap_or_default();
    let e = engine::e(); e.change(|s| { s.has_mac |= mac.is_some(); s.has_self |= me.is_some(); if s.phone.udid.is_empty() && !udid.is_empty() { s.phone.udid = udid } }); link::forget(); e.probe();
    Ok(if mac.is_some() { "Pairing file added. RubyStore can connect without a VPN on Wi-Fi." } else { "Pairing file added" }.into())
}
pub async fn drop_all() { stop(); host::drop_secret("pair.mac").await; host::drop_secret("pair.self").await; link::forget(); engine::e().change(|s| { s.has_mac = false; s.has_self = false }); }

/// Other sideloaders on this iPhone and where they keep their pairing.
const HOLDERS: [(&str, &str, &[&str]); 6] = [("Gravitonium", "benstore", &["/Library/Application Support/Benstore/pairingFile.plist", "/Library/Application Support/Benstore/rpPairing.plist"]), ("Gravitonium", "gravitonium", &["/Library/Application Support/Benstore/pairingFile.plist", "/Library/Application Support/Benstore/rpPairing.plist"]), ("SideStore", "sidestore", &["/Documents/ALTPairingFile.mobiledevicepairing", "/Documents/PairingFile_RemoteRP.plist"]), ("StikDebug", "stik", &["/Documents/pairingFile.plist", "/Documents/rpPairing.plist"]), ("Feather", "feather", &["/Documents/Feather/pairingFile.plist", "/Documents/pairingFile.plist"]), ("LiveContainer", "livecontainer", &["/Documents/ALTPairingFile.mobiledevicepairing"])];
/// Looks for a Mac-made pairing file in the other sideloaders here (their apps are signed for development, so iOS lets a paired host read them).
pub async fn find() -> Res<String> {
    let l = link::open().await?; let apps = l.apps().await?; let mut seen = vec![]; let mut found: Option<(String, bool)> = None;
    for a in &apps { let id = s(a, "CFBundleIdentifier"); let low = format!("{} {}", id, s(a, "CFBundleDisplayName")).to_lowercase(); for (n, key, paths) in HOLDERS { if !low.contains(key) || seen.contains(&id.to_string()) { continue } let Ok(mut c) = l.container(id).await else { continue }; seen.push(id.into());
        for p in paths { if let Some(b) = link::peek(&mut c, p).await { let (mac, me) = link::read_pairing(&b); if let Some(m) = mac { let mine = engine::e().st().phone.udid.clone(); if let Some(u) = &m.udid { if !mine.is_empty() && !u.eq_ignore_ascii_case(&mine) { continue } } import(&b).await?; found = Some((n.into(), true)); break } else if me.is_some() && found.is_none() { found = Some((n.into(), false)) } } }
        if matches!(found, Some((_, true))) { break } } if matches!(found, Some((_, true))) { break } }
    Ok(match found { Some((n, true)) => format!("Found one in {n}. No VPN needed on Wi-Fi now."), Some((n, false)) => format!("{n} has one, but it is the same kind you already use"), None if seen.is_empty() => "None of your other sideloaders are open to RubyStore".into(), None => format!("Looked in {}. No pairing file there", plural(seen.len(), "app")) })
}

#[cfg(test)]
mod tests {
    use idevice::remote_pairing::srp_zero_led; use idevice_srp::{client::SrpClient, groups::G_3072, server::SrpServer}; use num_bigint::BigUint; use sha2::{Digest, Sha512};
    fn h(p: &[&[u8]]) -> Vec<u8> { let mut d = Sha512::new(); for x in p { d.update(x) } d.finalize().to_vec() }
    /// With an ordinary key both ways agree; with a zero-led one, ours agrees with the phone's half of the math.
    #[test] fn zero_led_keys() {
        let (n, g) = (&G_3072.n, &G_3072.g); let salt = crate::util::random::<16>(); let v = SrpClient::<Sha512>::new(&G_3072).compute_verifier(b"Pair-Setup", b"123456", &salt); let srv = SrpServer::<Sha512>::new(&G_3072); let (b, bp) = loop { let b = crate::util::random::<32>(); let p = srv.compute_public_ephemeral(&b, &v); if p.len() == 384 { break (b, p) } };
        let mut seen = [0, 0]; for i in 1u32.. { let a = BigUint::from_bytes_be(&crate::util::random::<8>()) + i; let ap = g.modpow(&a, n).to_bytes_be(); let short = ap.len() < 384; if seen[short as usize] >= 1 { if seen == [1, 1] { break } continue } seen[short as usize] += 1; let (m1, m2, k) = srp_zero_led(&b, &v, &ap, &bp, &salt).unwrap();
            if !short { let o = srv.process_reply(&b, &v, &ap, b"Pair-Setup", &salt).unwrap(); assert_eq!((&m1[..], &m2[..], &k[..]), (&o.m1[..], o.proof(), o.key())); }
            let mut pad = vec![0u8; 384 - ap.len()]; pad.extend(&ap); let mut gp = vec![0u8; 383]; gp.push(5); let kk = BigUint::from_bytes_be(&h(&[&n.to_bytes_be(), &gp])); let u = BigUint::from_bytes_be(&h(&[&pad, &bp])); let x = BigUint::from_bytes_be(&h(&[&salt, &h(&[b"Pair-Setup:123456"])])); let s = ((BigUint::from_bytes_be(&bp) + n - kk * g.modpow(&x, n) % n) % n).modpow(&(a + u * x), n); assert_eq!(k, h(&[&s.to_bytes_be()])); let _ = m2; }
        assert_eq!(seen, [1, 1]);
    }
}
