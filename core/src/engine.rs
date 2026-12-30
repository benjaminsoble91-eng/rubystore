//! The engine: state, questions, connection status and the calls the screens make. The long work is in work.rs.
use crate::{cert::{self, Identity, P12, Profile}, gsa::{self, Fail}, host, ipa::{self, Content}, link, macho, model::*, pair, portal::{self, Apple}, sources, util::*, work};
use serde_json::{Value, json};
use std::{collections::HashMap, net::Ipv4Addr, path::{Path, PathBuf}, sync::{Arc, Mutex, MutexGuard, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}}, time::Duration};
use tokio::sync::{Notify, oneshot};

#[derive(Default, Clone)]
pub struct AppInfo { pub version: String, pub build: u64, pub os: String, pub model: String, pub bundle: String, pub path: PathBuf, pub support: PathBuf, pub home: String, pub test_direct: Option<Ipv4Addr>, pub test_vpn: Option<Ipv4Addr> }
#[derive(Default, Clone)] struct Conn { wifi: bool, vpn: bool, apps: Vec<String>, test: Value, probed: bool }
pub struct Pending { p12: Vec<u8>, profiles: Vec<Vec<u8>>, into: String }
pub const ORIG: &str = "com.mymculture.rubystore";
pub const FEED: &str = "https://raw.githubusercontent.com/benjaminsoble91-eng/rubystore/main/update.json";

pub struct Engine {
    pub paths: Paths, pub app: AppInfo, st: Mutex<Store>, pub jobs: Mutex<Vec<work::Job>>, ask: Mutex<Option<(Value, oneshot::Sender<String>)>>, ask_lane: tokio::sync::Mutex<()>, pair: Mutex<Value>, conn: Mutex<Conn>, dirty: Notify,
    pub lane: tokio::sync::Mutex<()>, apple: tokio::sync::Mutex<HashMap<String, Arc<Apple>>>, pending: Mutex<HashMap<String, Pending>>, pub active: AtomicBool, pub quiet: AtomicBool, bg_off: AtomicBool, update: Mutex<Value>, reminded: Mutex<String>, pub news: Mutex<Vec<Value>>,
}
static E: OnceLock<Engine> = OnceLock::new();
pub fn e() -> &'static Engine { E.get().expect("engine") }
pub fn start(dir: PathBuf, app: AppInfo) {
    let paths = Paths::new(dir); let mut st = Store::load(&paths.dir); st.rebase(&paths.dir); own_record(&mut st, &app); let _ = std::fs::remove_dir_all(paths.dir.join("work")); let _ = std::fs::create_dir_all(paths.dir.join("work")); st.library.retain(|l| !l.once && paths.at("files", &l.file).exists());
    host::set_skin(&st.settings.skin); log!("RubyStore {} on iOS {}", app.version, app.os); st.save(&paths.dir);
    let _ = E.set(Engine { paths, app, st: Mutex::new(st), jobs: Mutex::new(vec![]), ask: Mutex::new(None), ask_lane: tokio::sync::Mutex::new(()), pair: Mutex::new(json!({ "state": "idle" })), conn: Mutex::new(Conn::default()), dirty: Notify::new(), lane: tokio::sync::Mutex::new(()), apple: tokio::sync::Mutex::new(HashMap::new()), pending: Mutex::new(HashMap::new()), active: AtomicBool::new(true), quiet: AtomicBool::new(false), bg_off: AtomicBool::new(false), update: Mutex::new(Value::Null), reminded: Mutex::new(String::new()), news: Mutex::new(vec![]) });
    tokio::spawn(async { loop { e().dirty.notified().await; tokio::time::sleep(Duration::from_millis(45)).await; host::push("state", &e().view()); } });
}
/// RubyStore's own entry in the list, from the profile it was installed with.
fn own_record(st: &mut Store, a: &AppInfo) {
    let Some(p) = std::fs::read(a.path.join("embedded.mobileprovision")).ok().and_then(|b| Profile::parse(&b)) else { return }; let _ = cert::HERE.set(if p.all { vec![] } else { p.devices.clone() }); let when = a.path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(now());
    let cert = read_plist_file(&a.path.join("Info.plist")).and_then(|i| own_cert(&a.path.join(s(&i, "CFBundleExecutable")))).map(|c| hex(&sha256(&c))).unwrap_or_default(); if st.phone.udid.is_empty() && p.devices.len() == 1 { st.phone.udid = p.devices[0].clone() }
    let signer = st.signers.iter().find(|s| s.team_id == p.team && (s.apple() || p.all || !p.debug())).or_else(|| st.signers.iter().find(|s| s.team_id == p.team)).map(|s| s.id.clone()).unwrap_or_default();
    let old = st.installed.iter().find(|x| x.me).cloned(); let same = old.as_ref().is_some_and(|o| o.cert == cert && (o.installed - when).abs() < 5 && o.bundle == a.bundle); let mut n = old.unwrap_or_default();
    if !same { n = App { id: "self".into(), name: "RubyStore".into(), me: true, bundle: a.bundle.clone(), orig: ORIG.into(), icon: "img/icon-round.png".into(), installed: when, cert, team: p.team.clone(), expires: p.expires, ..Default::default() } }
    n.version = a.version.clone(); n.signer = signer; n.expires = n.expires.max(p.expires); st.installed.retain(|x| !x.me); st.installed.push(n);
}
/// The certificate this running copy was signed with, out of its own signature.
pub fn own_cert(exe: &Path) -> Option<Vec<u8>> { let b = macho::signature(exe)?; let mut i = 0; while i + 4 < b.len() { if b[i] == 0x30 && b[i + 1] == 0x82 { let n = 4 + ((b[i + 2] as usize) << 8 | b[i + 3] as usize); if let Some(d) = b.get(i..i + n) { if let Some(c) = cert::info(d) { if c.team.len() == 10 && !c.team.contains(' ') { return Some(d.to_vec()) } i += n; continue } } } i += 1; } None }

struct AskGuard; impl Drop for AskGuard { fn drop(&mut self) { if let Some(e) = E.get() { *e.ask.lock().unwrap() = None; e.touch(); } } }
/// Puts a question on screen and waits. None: cancelled, or nobody is there to answer.
pub async fn question(kind: &str, title: &str, text: &str, err: &str, options: Vec<Value>, steps: Vec<String>) -> Option<String> {
    let e = e(); if e.quiet.load(Relaxed) { return None } let _l = e.ask_lane.lock().await; let (tx, rx) = oneshot::channel(); *e.ask.lock().unwrap() = Some((json!({ "id": uid(), "kind": kind, "title": title, "text": text, "err": err, "options": options, "steps": steps }), tx)); let _g = AskGuard; e.touch();
    if !e.active.load(Relaxed) { host::tell("notify", json!({ "id": "ask", "title": title, "body": text, "now": true })) } rx.await.ok().filter(|a| !a.is_empty())
}

impl Engine {
    pub fn st(&self) -> MutexGuard<'_, Store> { self.st.lock().unwrap() }
    pub fn change<T>(&self, f: impl FnOnce(&mut Store) -> T) -> T { let r = { let mut s = self.st(); let r = f(&mut s); s.save(&self.paths.dir); r }; self.touch(); self.remind(); r }
    pub fn touch(&self) { self.dirty.notify_one() }
    pub fn view(&self) -> Value {
        let mut v = view(&self.st()); let c = self.conn.lock().unwrap().clone(); let (mac, me) = { let s = self.st(); (s.has_mac, s.has_self) };
        v["app"] = json!({ "version": self.app.version, "build": self.app.build, "os": self.app.os, "model": self.app.model, "home": self.app.home, "canSelfPair": ver_cmp(&self.app.os, "27.0").is_ge(), "bgBlocked": self.bg_off.load(Relaxed) }); v["conn"] = json!({ "mac": mac, "self": me, "wifi": c.wifi, "vpn": c.vpn, "vpnApp": c.apps.first(), "test": c.test });
        v["jobs"] = json!(self.jobs.lock().unwrap().iter().map(|j| j.view()).collect::<Vec<_>>()); v["ask"] = self.ask.lock().unwrap().as_ref().map(|a| a.0.clone()).unwrap_or(Value::Null); v["pair"] = self.pair.lock().unwrap().clone(); v["selfUpdate"] = self.update.lock().unwrap().clone(); v
    }
    pub fn set_pair(&self, v: Value) { *self.pair.lock().unwrap() = v; self.touch() }
    pub fn vpn_app(&self) -> String { self.conn.lock().unwrap().apps.first().cloned().unwrap_or("your loopback VPN".into()) }
    pub fn wifi(&self) -> bool { self.conn.lock().unwrap().wifi }
    pub fn reachable(&self) -> bool { let c = self.conn.lock().unwrap().clone(); let s = self.st(); c.wifi && (s.has_mac || (s.has_self && c.vpn)) }
    /// Looks at the network again in the background.
    pub fn probe(&self) { tokio::spawn(async { e().probe_now().await }); }
    pub async fn probe_now(&self) { let (w, v) = (link::on_wifi(), link::vpn_answers().await); let ch = { let mut c = self.conn.lock().unwrap(); let ch = c.wifi != w || c.vpn != v || !c.probed; c.wifi = w; c.vpn = v; c.probed = true; ch }; if ch { self.touch() } }
    /// Local reminders the day before something expires; iOS shows them even if RubyStore never runs.
    fn remind(&self) {
        let (l, on) = { let s = self.st(); let mut m: HashMap<i64, Vec<String>> = HashMap::new(); for a in &s.installed { if a.expires > now() + 3600 { m.entry(a.expires / 7200).or_default().push(if a.me { "RubyStore".into() } else { a.name.clone() }) } } let mut l: Vec<Value> = m.into_iter().map(|(k, n)| { let at = k * 7200 - DAY; json!({ "at": at.max(now() + 900), "title": if n.len() == 1 { format!("{} expires tomorrow", n[0]) } else { format!("{} apps expire tomorrow", n.len()) }, "body": "Open RubyStore on Wi-Fi and they are good for another week." }) }).collect(); l.sort_by_key(|v| v["at"].as_i64()); l.truncate(20); (l, s.settings.notify) };
        let ask = on && self.st().installed.iter().any(|a| !a.me); let v = json!({ "list": if on { l } else { vec![] }, "ask": ask });   // iOS's question comes with the first app, not at first launch
         let k: String = v["list"].as_array().unwrap().iter().map(|x| format!("{}{}", x["at"].as_i64().unwrap() / 7200, x["title"])).collect(); let mut r = self.reminded.lock().unwrap(); if *r != k { *r = k; host::tell("remind", v) }
    }

    // ---- Apple IDs ----
    /// A signed-in session for a signer. Apple ending it is remembered, so the screens can say so.
    pub async fn apple(&self, id: &str) -> Res<Arc<Apple>> {
        let mut m = self.apple.lock().await; if let Some(a) = m.get(id) { if a.acc.expiry / 1000 > now() + 600 { return Ok(a.clone()) } } let sg = self.st().signer(id).cloned().ok_or("This Apple ID was removed.")?; let again = |w: &str| portal::login_again(w).fix("signin", id, "Sign in again");
        let Some(mut acc) = host::secret_json::<gsa::Account>(&format!("apple.{id}")).await else { self.ended(id); return Err(again("Its sign-in is not on this iPhone any more.")) };
        let gs = match gsa::resume(&mut acc).await {
            Ok(g) => g, Err(Fail::Offline) => return Err(Fail::Offline.oops()), Err(f @ (Fail::Refused(_) | Fail::Lost(..) | Fail::Identity(..) | Fail::Password(_))) => {
                log!("{}: {}. Signing in again", sg.title, f.words()); let r = if acc.password.is_empty() { Err(f) } else { gsa::login(&acc.email, &acc.password, Some(acc.machine.clone()), self.quiet.load(Relaxed)).await };
                match r { Ok((g, a)) => { acc = a; g } Err(f @ (Fail::Offline | Fail::Busy | Fail::Other(_) | Fail::Stop(_))) => return Err(f.oops()), Err(Fail::Cancelled) => return Err(Oops::cancelled()), Err(f) => { self.ended(id); return Err(again(&f.words())) } }
            } Err(f) => return Err(f.oops())
        };
        host::set_secret_json(&format!("apple.{id}"), &acc).await?; let a = Arc::new(Apple { gs, acc, signer: id.into() }); m.insert(id.into(), a.clone()); if sg.status != "ok" { self.change(|s| if let Some(x) = s.signers.iter_mut().find(|x| x.id == id) { x.status = "ok".into() }) } Ok(a)
    }
    pub fn ended(&self, id: &str) { self.change(|s| if let Some(x) = s.signers.iter_mut().find(|x| x.id == id) { x.status = "login".into() }); if let Ok(mut m) = self.apple.try_lock() { m.remove(id); } }
    async fn login(&self, email: &str, pw: &str) -> Res<Value> {
        let email = email.trim().to_lowercase(); if !email.contains('@') || pw.is_empty() { return oops("Enter the email and password of your Apple ID.") } let old = self.st().signers.iter().find(|s| s.apple() && s.title.eq_ignore_ascii_case(&email)).cloned(); let saved = match &old { Some(o) => host::secret_json::<gsa::Account>(&format!("apple.{}", o.id)).await.map(|a| a.machine), None => None };
        let (gs, acc) = gsa::login(&email, pw, saved, false).await.map_err(|f| f.oops())?; let id = old.as_ref().map(|o| o.id.clone()).unwrap_or_else(uid); let ap = Apple { gs, acc: acc.clone(), signer: id.clone() }; let team = ap.team().await?; log!("Signed in: team {} ({})", team.id, if team.free { "free" } else { "developer program" });
        host::set_secret_json(&format!("apple.{id}"), &acc).await?; let sg = Signer { id: id.clone(), kind: "apple".into(), title: email, team: if team.name.is_empty() { acc.name() } else { team.name.clone() }, team_id: team.id.clone(), status: "ok".into(), added: old.map(|o| o.added).unwrap_or(now()), free: Some(team.free), ..Default::default() };
        self.apple.lock().await.insert(id.clone(), Arc::new(ap)); self.change(|s| { if let Some(x) = s.signers.iter_mut().find(|x| x.id == id) { *x = sg } else { s.signers.push(sg) } if s.default_signer.is_empty() || s.signer(&s.default_signer).is_none_or(|d| d.bad()) { s.default_signer = id.clone() } for a in &mut s.installed { if a.team == team.id && a.signer.is_empty() { a.signer = id.clone() } } }); Ok(json!({ "signer": id }))
    }

    // ---- certificates ----
    /// Takes whatever was picked (a .p12, a profile, a .zip of both) and gets as far as it can without asking.
    async fn take_cert(&self, files: Vec<(String, PathBuf)>, into: &str) -> Res<Value> {
        let (mut p12, mut prof, mut words): (Option<(String, Vec<u8>)>, Vec<Vec<u8>>, Vec<String>) = (None, vec![], vec![String::new()]); let mut files = files; let mut _tidy = None;
        for round in 0..2 {
            for (n, p) in files.drain(..) { let l = n.to_lowercase(); if l.ends_with(".mobileprovision") || l.ends_with(".provisionprofile") { prof.extend(std::fs::read(&p).ok()) } else if matches!(ipa::kind(&p), Content::Cert) { let (a, b, w) = ipa::cert_parts(&p); p12 = a.or(p12); prof.extend(b); words.extend(w) } else if l.ends_with(".txt") { words.extend(ipa::hints(&String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default()))) } else { let b = std::fs::read(&p).unwrap_or_default(); if Profile::parse(&b).is_some() && b.first() == Some(&0x30) && !l.ends_with(".p12") && !l.ends_with(".pfx") { prof.push(b) } else { p12 = Some((n, b)) } } }
            if p12.is_none() && into.is_empty() && !prof.is_empty() { if let Some(r) = self.new_profile(&prof).await { return r } }
            if round == 0 && (p12.is_none() || (prof.is_empty() && into.is_empty())) { let need = if p12.is_none() { "Now choose the .p12 that goes with this profile" } else { "Now choose its profile (.mobileprovision)" }; if p12.is_none() && prof.is_empty() { return oops("There is no certificate in that file.") } host::push("toast", &json!({ "text": need })); files = picked("cert").await?; if files.is_empty() { return Ok(Value::Null) } _tidy = Some(Tidy(files.iter().map(|x| x.1.clone()).collect())); }
        }
        let (name, p12) = p12.ok_or("There is no .p12 certificate in that selection.")?; if prof.is_empty() && into.is_empty() { return oops("A certificate needs its profile too (.mobileprovision). They usually come together.") }
        let pd = Pending { p12, profiles: prof, into: into.into() }; for w in &words { match cert::open_p12(&pd.p12, w) { P12::Open(i) => return self.finish_cert(i, &pd).await, P12::Bad(x) => return oops(x), P12::WrongPassword => {} } }
        let t = uid(); self.pending.lock().unwrap().insert(t.clone(), pd); Ok(json!({ "locked": t, "name": name }))
    }
    async fn finish_cert(&self, id: Identity, pd: &Pending) -> Res<Value> {
        let info = cert::info(&id.cert()).ok_or("This certificate could not be read.")?;
        if !pd.into.is_empty() {
            let sg = self.st().signer(&pd.into).cloned().ok_or("This Apple ID was removed.")?; let ap = self.apple(&sg.id).await?; let c = ap.certs(&sg.team_id).await?; let hit = c.iter().find(|c| c.der == id.cert() || c.serial.trim_start_matches('0').eq_ignore_ascii_case(&id.serial)).ok_or_else(|| Oops::say(if info.team != sg.team_id { "That certificate belongs to another Apple ID." } else { "Apple does not list that certificate any more, so it cannot sign." }))?;
            host::set_secret_json(&format!("cert.{}", sg.team_id), &Identity { machine: hit.machine_id.clone(), ..id }).await?; return Ok(json!({ "ok": true }))
        }
        let udid = self.st().phone.udid.clone(); let Some(p) = cert::best(&pd.profiles, &id.cert(), &udid) else { let any = pd.profiles.iter().find_map(|b| Profile::parse(b)).ok_or("That profile could not be read. It should be a .mobileprovision file.")?; return Err(Oops::say(if any.team == info.team { "This profile was made for a different certificate of the same team. Use the one that came with this .p12." } else { "This profile belongs to another certificate. Use the one that came with this .p12." })) };
        if pd.profiles.len() > 1 { log!("{} profiles came with it. Using {}, good until {}", pd.profiles.len(), p.name, p.expires) }
        let mut sg = Signer { id: uid(), added: now(), ..Default::default() }; cert::describe(&mut sg, &id, &p, &udid); if let Some(o) = self.st().signers.iter().find(|x| x.kind == "cert" && x.serial == sg.serial) { sg.id = o.id.clone(); sg.added = o.added }
        host::set_secret_json(&format!("cert.{}", sg.id), &id).await?; host::set_secret(&format!("prof.{}", sg.id), &p.raw).await?; let sid = sg.id.clone(); log!("Certificate added: {} ({}, {})", sg.title, sg.sort, sg.status);
        self.change(|s| { if let Some(x) = s.signers.iter_mut().find(|x| x.id == sid) { *x = sg } else { s.signers.push(sg) } if s.default_signer.is_empty() || s.signer(&s.default_signer).is_none_or(|d| d.bad()) { s.default_signer = sid.clone() } for a in &mut s.installed { if a.team == info.team && a.signer.is_empty() { a.signer = sid.clone() } } }); Ok(json!({ "signer": sid }))
    }
    /// Only a profile was picked: gives it to the certificate it belongs to.
    async fn new_profile(&self, l: &[Vec<u8>]) -> Option<Res<Value>> {
        let (ids, udid): (Vec<String>, String) = { let s = self.st(); (s.signers.iter().filter(|x| x.kind == "cert").map(|x| x.id.clone()).collect(), s.phone.udid.clone()) };
        for id in ids { let Some(i) = host::secret_json::<Identity>(&format!("cert.{id}")).await else { continue }; let Some(p) = cert::best(l, &i.cert(), &udid) else { continue }; if let Err(x) = host::set_secret(&format!("prof.{id}"), &p.raw).await { return Some(Err(x)) }
            log!("New profile for a certificate: {}", p.name); self.change(|s| if let Some(x) = s.signers.iter_mut().find(|x| x.id == id) { let old = x.checked; if x.status != "revoked" { x.status = String::new() } cert::describe(x, &i, &p, &udid); x.checked = old }); return Some(Ok(json!({ "signer": id }))) } None
    }
    /// What the "is this iPhone in it" answer rests on, so it can be checked by eye.
    async fn cert_devices(&self, id: &str) -> Res<Value> {
        let p = host::secret(&format!("prof.{id}")).await.and_then(|b| Profile::parse(&b)).ok_or("Its profile is not on this iPhone any more.")?; let u = self.st().phone.udid.clone(); let own = cert::HERE.get().cloned().unwrap_or_default(); let (mine, how) = if !u.is_empty() { (vec![u], "from the pairing") } else { (own, "from the profile this app was installed with") };
        Ok(json!({ "name": p.name, "until": p.expires, "all": p.all, "listed": p.devices, "mine": mine, "how": how }))
    }
    async fn check_cert(&self, id: &str) -> Res<String> {
        let i = host::secret_json::<Identity>(&format!("cert.{id}")).await.ok_or("This certificate is not on this iPhone any more.")?; let h = cert::health(&i.cert()).await; let udid = self.st().phone.udid.clone(); let p = host::secret(&format!("prof.{id}")).await.and_then(|b| Profile::parse(&b));
        let mut was = String::new(); let sg = self.change(|s| s.signers.iter_mut().find(|x| x.id == id).map(|x| { was = x.status.clone(); if h != cert::Health::Unknown { x.checked = now(); x.status = if h == cert::Health::Revoked { "revoked" } else { "valid" }.into(); } if let Some(p) = &p { if x.status != "revoked" { x.status = String::new(); cert::describe(x, &i, p, &udid) } } x.clone() })).ok_or("This certificate was removed.")?;
        if sg.status == "revoked" && was != "revoked" { host::tell("notify", json!({ "id": format!("rev.{id}"), "title": format!("{} was revoked", sg.title), "body": "Apple withdrew this certificate. Apps signed with it stop opening until you sign them another way.", "now": true })) }
        Ok(match (h, sg.status.as_str()) { (cert::Health::Revoked, _) => "Apple has revoked this certificate".into(), (_, "expired") => "This certificate has expired".into(), (_, "device") => "Apple says it is good, but its profile does not seem to list this iPhone".into(), (cert::Health::Good, _) => "Apple says it is good".into(), _ => "Apple did not answer. Try again later".into() })
    }

    // ---- files coming in ----
    /// Adds an app file to the library. Moves it when `own`.
    pub async fn add_file(&self, path: &Path, name: &str, from: &str, src: &str, own: bool) -> Res<Lib> {
        let id = uid(); let file = format!("{id}.ipa"); let dst = self.paths.at("files", &file); let (p, n) = (path.to_path_buf(), name.to_string()); let tmp = self.paths.at("work", &format!("{id}.in")); let d2 = dst.clone(); let t2 = tmp.clone();
        let f = crate::sign::blocking(move || { let mut cur = p.clone(); let mut mine = own; for _ in 0..3 { match ipa::kind(&cur) {
                Content::App => { if mine { if std::fs::rename(&cur, &d2).is_err() { std::fs::copy(&cur, &d2)?; let _ = std::fs::remove_file(&cur); } } else { std::fs::copy(&cur, &d2)?; } return ipa::inspect(&d2).inspect_err(|_| { let _ = std::fs::remove_file(&d2); }) }
                Content::Loose(pre) => { ipa::repack(&cur, &pre, &t2)?; cur = t2.clone(); mine = true } Content::Inner(i) if i.ends_with(".ipa") || i.ends_with(".tipa") => { let o = t2.with_extension("in2"); ipa::extract_one(&cur, &i, &o)?; cur = o; mine = true }
                Content::Deb | Content::Dylib | Content::Framework(_) | Content::Inner(_) => return Err(Oops::new("That is a tweak", format!("{n} changes another app. Add that app first, then pick this under Customize, Tweaks.")).once()), Content::Cert => return Err(Oops::new("That is a certificate", "Add it under Settings, Signers.").once()), Content::Other(w) => return Err(Oops::new("That is not an app", w).once()) } } oops("That file could not be read.") }).await; let _ = std::fs::remove_file(&tmp);
        let f = f?; let mut icon = String::new(); if let Some(b) = &f.icon { if std::fs::write(self.paths.at("icons", &format!("{id}.png")), b).is_ok() { icon = format!("icon/{id}.png") } }
        let l = Lib { id, name: f.name, bundle: f.bundle, version: f.version, size: dst.metadata().map(|m| m.len()).unwrap_or(0), icon, added: now(), min_os: f.min_os, exts: f.exts, watch: f.watch, encrypted: f.encrypted, tweaks: 0, from: from.into(), src: src.into(), file, once: false, pad_only: f.pad_only }; log!("Added {} {} ({}){}", l.name, l.version, mb(l.size), if l.encrypted { ", still encrypted" } else { "" });
        self.change(|s| { let dup: Vec<String> = s.library.iter().filter(|x| x.bundle == l.bundle && x.version == l.version && x.size == l.size && !s.installed.iter().chain(&s.aside).any(|a| a.lib == x.id)).map(|x| x.id.clone()).collect(); for d in dup { self.forget_lib(s, &d) } s.library.insert(0, l.clone()) }); Ok(l)
    }
    pub fn forget_lib(&self, s: &mut Store, id: &str) { if let Some(i) = s.library.iter().position(|l| l.id == id) { let l = s.library.remove(i); let _ = std::fs::remove_file(self.paths.at("files", &l.file)); let _ = std::fs::remove_file(self.paths.at("icons", &format!("{id}.png"))); } }
    /// A file handed over by another app or the share sheet: works out what it is.
    async fn opened(&self, name: &str, path: &Path) -> Res<()> {
        let _tidy = Tidy(vec![path.into()]);
        let l = name.to_lowercase(); let b = if path.metadata().map(|m| m.len()).unwrap_or(0) < 1 << 20 { std::fs::read(path).unwrap_or_default() } else { vec![] }; let (mac, me) = link::read_pairing(&b);
        let v = if mac.is_some() || me.is_some() { let t = pair::import(&b).await?; json!({ "text": t }) } else if l.ends_with(".p12") || l.ends_with(".pfx") || l.ends_with(".mobileprovision") || matches!(ipa::kind(path), Content::Cert) { json!({ "cert": self.take_cert(vec![(name.into(), path.into())], "").await? }) } else { json!({ "lib": self.add_file(path, name, "", "", true).await?.id }) }; self.tell_ui(v); Ok(())
    }
    /// News for the screens; kept until they are up when they are not yet.
    fn tell_ui(&self, v: Value) { self.news.lock().unwrap().push(v); host::push("news", &json!({})) }

    // ---- everything the screens can ask for ----
    pub async fn call(&'static self, m: &str, p: Value) -> Res<Value> {
        let t = |k: &str| p[k].as_str().unwrap_or("").to_string(); let id = t("id"); let nil = Ok(Value::Null);
        match m {
            "hello" => { self.probe(); Ok(self.view()) }
            "news" => Ok(json!(std::mem::take(&mut *self.news.lock().unwrap()))),
            "setup.done" => { self.change(|s| s.setup_done = true); nil }
            "cert.devices" => self.cert_devices(&id).await,
            "settings" => { self.change(|s| { let mut v = serde_json::to_value(&s.settings).unwrap(); if let Some(o) = p.as_object() { for (k, x) in o { v[k] = x.clone() } } if let Ok(n) = serde_json::from_value::<Settings>(v) { host::set_skin(&n.skin); s.settings = n } }); if p.get("skin").is_some() { self.remind() } if p.get("notify").is_some() { self.reminded.lock().unwrap().clear(); self.remind() } nil }
            "icon" => { let k = t("k"); host::ask("icon", json!({ "k": k })).await.map_err(|e| Oops::say(format!("iOS did not change the icon ({e}).")))?; self.change(|s| { s.settings.icon = k.clone(); for a in &mut s.installed { if a.me { a.icon = format!("img/icon-{k}.png") } } }); nil }
            "signer.default" => { self.change(|s| s.default_signer = id); nil }
            "signer.remove" => { let sg = self.st().signer(&id).cloned(); if let Some(sg) = sg { if sg.apple() { self.apple.lock().await.remove(&id); host::drop_secret(&format!("apple.{id}")).await; } else { host::drop_secret(&format!("cert.{id}")).await; host::drop_secret(&format!("prof.{id}")).await; } } self.change(|s| { s.signers.retain(|x| x.id != id); if s.default_signer == id { s.default_signer = s.signers.first().map(|x| x.id.clone()).unwrap_or_default() } }); nil }
            "apple.login" => self.login(&t("email"), &t("password")).await,
            "apple.ids" => { let sg = self.st().signer(&id).cloned().ok_or("This Apple ID was removed.")?; let mut l = self.apple(&id).await?.app_ids(&sg.team_id).await?; l.sort_by_key(|a| a.expires); Ok(json!(l.iter().map(|a| json!({ "id": a.id, "name": a.name, "bundle": a.bundle, "expires": a.expires })).collect::<Vec<_>>())) }
            "apple.export" => { let sg = self.st().signer(&id).cloned().ok_or("This Apple ID was removed.")?; let i = host::secret_json::<Identity>(&format!("cert.{}", sg.team_id)).await.ok_or("RubyStore has not made a certificate for this Apple ID yet. It does that at the first install.")?;
                let pw = host::ask("prompt", json!({ "title": "Password for the file", "text": "Whoever opens the .p12 needs this password.", "secure": true, "ok": "Export" })).await.map_err(Oops::say)?; let Some(pw) = pw["text"].as_str().filter(|x| !x.is_empty()) else { return nil }; let f = self.paths.at("work", "RubyStore certificate.p12"); std::fs::write(&f, cert::make_p12(&i, pw, "RubyStore")?)?; let _ = host::ask("share", json!({ "path": f })).await; let _ = std::fs::remove_file(f); nil }
            "pick" => self.pick(&t("kind"), &t("into")).await,
            "cert.unlock" => { let tk = t("token"); let pd = self.pending.lock().unwrap().remove(&tk).ok_or("Choose the certificate again.")?; match cert::open_p12(&pd.p12, &t("password")) { P12::Open(i) => self.finish_cert(i, &pd).await, P12::Bad(x) => oops(x), P12::WrongPassword => { self.pending.lock().unwrap().insert(tk, pd); oops("That password does not open this certificate.") } } }
            "cert.check" => Ok(json!({ "text": self.check_cert(&id).await? })),
            "job.retry" => { work::retry(&id, &p["set"]); nil } "job.cancel" => { work::cancel(&id); nil } "job.clear" => { work::clear(&id); nil }
            "install" => { let q: work::Install = serde_json::from_value(no_nulls(p)).map_err(|e| Oops::say(e.to_string()))?; Ok(json!({ "job": work::start(work::Work::Install(q)) })) }
            "refresh" => { let all = p["all"] == true; let ids: Vec<String> = p["ids"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(); let l = work::due(&ids, all); if l.is_empty() { if !ids.is_empty() { let a = self.st().app(&ids[0]).cloned(); if let Some(a) = a { let sg = self.st().signer(&a.signer).cloned(); return Err(match sg { Some(s) if !s.apple() => Oops::say(format!("{} is good until its certificate runs out. There is nothing to refresh.", a.name)), _ => Oops::say(format!("RubyStore does not know what {} was signed with. Sign it another way to change that.", a.name)) }) } } return Ok(json!({ "fresh": true })) } Ok(json!({ "job": work::start(work::Work::Refresh(l)) })) }
            "update" => { let l: Vec<String> = self.st().installed.iter().filter(|a| a.update.is_some() && (p["all"] == true || a.id == id)).map(|a| a.id.clone()).collect(); let mut first = Value::Null; for x in l { let j = work::update(&x)?; if first.is_null() { first = json!(j) } } Ok(if first.is_null() { Value::Null } else { json!({ "job": first }) }) }
            "open" => { let a = self.st().app(&id).cloned().ok_or("This app is gone.")?; host::ask("open.app", json!({ "bundle": a.bundle, "scheme": a.scheme })).await.map_err(|_| Oops::say(format!("iOS did not open {}. Open it from your Home Screen.", a.name)))?; nil }
            "remove" => { let a = self.st().app(&id).cloned().ok_or("This app is gone.")?; if !self.reachable() && self.st().signer(&a.signer).is_none_or(|s| !s.apple()) { let r = question("guide", &format!("Delete {}", a.name), "RubyStore has no connection to this iPhone right now, so this one is yours to do.", "", vec![json!({ "id": "done", "label": "It is gone" })], vec!["Go to your Home Screen".into(), format!("Hold {} and choose Remove App", a.name)]).await; if r.is_some() { work::gone(&id) } return nil } Ok(json!({ "job": work::start(work::Work::Remove(id)) })) }
            "aside" => Ok(json!({ "job": work::start(work::Work::Aside(id)) })), "restore" => Ok(json!({ "job": work::start(work::Work::Restore(id)) })),
            "aside.delete" => { let _ = std::fs::remove_dir_all(self.paths.at("aside", &id)); self.change(|s| s.aside.retain(|a| a.id != id)); nil }
            "library.delete" => { self.change(|s| { self.forget_lib(s, &id); for a in s.installed.iter_mut().chain(&mut s.aside) { if a.lib == id { a.lib.clear() } } }); nil }
            "library.share" => { let l = self.st().lib(&id).cloned().ok_or("This file is gone.")?; let f = self.paths.at("work", &format!("{}.ipa", safe_name(&format!("{} {}", l.name, l.version)))); let _ = std::fs::remove_file(&f); let src = self.paths.at("files", &l.file); if std::fs::hard_link(&src, &f).is_err() { std::fs::copy(&src, &f)?; } let _ = host::ask("share", json!({ "path": f })).await; let _ = std::fs::remove_file(f); nil }
            "library.fetch" => { let u = sources::tidy(&t("url")); if !u.starts_with("http") { return oops("A link starts with https://") } let l = u.to_lowercase(); let l = l.split(['?', '#']).next().unwrap_or("").to_string(); if !l.ends_with(".ipa") && !l.ends_with(".tipa") && !l.ends_with(".zip") { if let Ok((s, _)) = sources::fetch(&u).await { sources::add(&u).await?; return Ok(json!({ "source": s.name })) } } Ok(json!({ "job": work::start(work::Work::Fetch(u)) })) }
            "pair.start" => { if let Err(x) = pair::start().await { self.set_pair(json!({ "state": "failed", "error": x.text })) } nil } "pair.stop" => { pair::stop(); nil } "pair.reset" => { if self.pair.lock().unwrap()["state"] != "listening" { self.set_pair(json!({ "state": "idle" })) } nil } "pair.forget" => { pair::drop_all().await; nil } "pair.find" => Ok(json!({ "text": pair::find().await? })),
            "conn.test" => { self.conn.lock().unwrap().test = json!("busy"); self.touch(); self.probe_now().await; let r = link::test().await; if r["ok"] == true { work::sync().await } self.conn.lock().unwrap().test = r; self.touch(); nil }
            "openSettings" => { let _ = host::ask("open.settings", json!({ "at": t("at") })).await; nil } "openVPN" => { host::ask("open.vpn", json!({})).await.map_err(|_| Oops::say("No VPN app RubyStore knows is installed. Shadowrocket and LocalDevVPN both work."))?; nil } "openURL" => { let u = t("url"); if u.starts_with("https://") { let _ = host::ask("open.url", json!({ "url": u })).await; } nil }
            "copy" => { host::tell("copy", json!({ "text": t("text") })); nil } "notify.ask" => { host::tell("notify.ask", json!({ "settings": true })); nil }
            "answer" => { let a = self.ask.lock().unwrap().take(); if let Some((q, tx)) = a { if id.is_empty() || q["id"] == json!(id) { let _ = tx.send(t("value")); } else { *self.ask.lock().unwrap() = Some((q, tx)) } } self.touch(); nil }
            "catalog" => Ok(sources::catalog(&p)), "catalog.app" => sources::item(&t("source"), &t("bundle")).map(|i| json!(i)).ok_or_else(|| "This app is no longer in that source.".into()), "source.add" => { let s = sources::add(&t("url")).await?; Ok(json!({ "name": s.name })) } "source.remove" => { sources::remove(&t("url")); nil }
            "logs" => { let mut l = log_lines(); l.reverse(); l.truncate(400); Ok(json!(l)) }
            "logs.share" => { let f = self.paths.at("work", "RubyStore log.txt"); std::fs::write(&f, format!("RubyStore {} ({}), iOS {}, {}\n\n{}\n", self.app.version, self.app.build, self.app.os, self.app.model, log_lines().join("\n")))?; let _ = host::ask("share", json!({ "path": f })).await; nil }
            "storage" => Ok(self.storage()),
            "storage.clean" => { if t("k") == "files" { self.change(|s| { let l: Vec<String> = s.installed.iter().map(|a| a.lib.clone()).filter(|l| !l.is_empty()).collect(); for x in &l { self.forget_lib(s, x) } for a in &mut s.installed { a.lib.clear() } }) } else if !work::busy() { for d in ["work", "tweaks"] { for f in std::fs::read_dir(self.paths.dir.join(d)).into_iter().flatten().flatten() { if d == "tweaks" && self.keeps(&f.path()) { continue } crate::sign::drop_path(&f.path()) } } host::tell("clean", json!({})) } Ok(self.storage()) }
            "checkup" => Ok(json!(self.checkup().await)),
            "self.update" => { let u = self.look_for_update().await?; match u { Some(_) => Ok(json!({ "job": work::start(work::Work::SelfUpdate) })), None => Ok(json!({ "text": "You have the newest version" })) } }
            "self.sign" => Ok(json!({ "job": work::start(work::Work::SelfSign(t("signer"))) })),
            // from the app around the screens
            "opened" => { let (n, f) = (t("name"), PathBuf::from(t("path"))); if let Err(x) = self.opened(&n, &f).await { self.tell_ui(json!({ "error": x.text })) } nil }
            "link" => { self.deep(&t("url")).await; nil }
            "active" => { self.active.store(true, Relaxed); self.quiet.store(false, Relaxed); self.bg_off.store(p["bgOff"] == true, Relaxed); { let mut c = self.conn.lock().unwrap(); c.apps = p["vpnApps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(); } self.touch(); tokio::spawn(async { e().wake().await }); nil }
            "inactive" => { self.active.store(false, Relaxed); nil }
            "net" => { self.probe_now().await; nil }
            "bg" => { let r = work::background().await; Ok(json!({ "ok": r })) }
            _ => Err(Oops::say(format!("RubyStore does not know how to {m}."))),
        }
    }
    async fn pick(&self, kind: &str, into: &str) -> Res<Value> {
        let l = picked(kind).await?; if l.is_empty() { return Ok(Value::Null) } let _tidy = Tidy(l.iter().map(|x| x.1.clone()).collect());
        match kind {
            "cert" => self.take_cert(l, into).await,
            "pairing" => { let b = std::fs::read(&l[0].1)?; let x = pair::import(&b).await?; let _ = std::fs::remove_file(&l[0].1); Ok(json!({ "ok": true, "text": x })) }
            "image" => { let f = self.paths.at("tweaks", &format!("icon-{}.png", uid())); let b = std::fs::read(&l[0].1)?; std::fs::write(&f, ipa::scale_icon(&b, 512).ok_or("That picture could not be used.")?)?; let _ = std::fs::remove_file(&l[0].1); let n = f.file_name().unwrap().to_string_lossy().into_owned(); Ok(json!({ "path": f, "url": format!("icon/{n}") })) }
            "tweak" => { let mut o = vec![]; for (n, p) in l { if matches!(ipa::kind(&p), Content::App | Content::Cert | Content::Other(_)) && !p.is_dir() { return oops(format!("{n} is not a tweak. RubyStore takes .dylib, .deb and .framework.")) } let d = self.paths.at("tweaks", &uid()); std::fs::create_dir_all(&d)?; let f = d.join(safe_name(&n)); if std::fs::rename(&p, &f).is_err() { copy_tree(&p, &f)? } o.push(json!({ "name": n, "path": f })) } Ok(json!({ "files": o })) }
            _ => { let mut o = vec![]; let mut bad: Option<Oops> = None; if l.len() == 1 && (matches!(ipa::kind(&l[0].1), Content::Cert) || l[0].0.to_lowercase().ends_with(".p12")) { return self.take_cert(l, "").await } for (n, p) in l { match self.add_file(&p, &n, "", "", true).await { Ok(x) => o.push(x.id), Err(x) => bad = Some(x) } } if o.is_empty() { return Err(bad.unwrap_or_else(|| "Nothing was added.".into())) } if let Some(b) = bad { host::push("toast", &json!({ "text": b.text })) } Ok(json!({ "added": o })) }
        }
    }
    fn keeps(&self, p: &Path) -> bool { let s = self.st(); let p = p.to_string_lossy(); s.installed.iter().chain(&s.aside).filter_map(|a| a.opts.as_ref()).any(|o| (!o.icon.is_empty() && o.icon.starts_with(p.as_ref())) || o.tweaks.iter().any(|t| t.path.starts_with(p.as_ref()))) }
    fn storage(&self) -> Value { let (mut used, mut old) = (0, 0); for f in std::fs::read_dir(self.paths.dir.join("tweaks")).into_iter().flatten().flatten() { let n = tree_size(&f.path()); if self.keeps(&f.path()) { used += n } else { old += n } } json!({ "files": tree_size(&self.paths.dir.join("files")) + used, "aside": tree_size(&self.paths.dir.join("aside")), "other": tree_size(&self.paths.dir.join("work")) + old }) }
    /// rubystore://install?url=… and rubystore://source?url=…: always asks first, since any website can open these.
    async fn deep(&'static self, u: &str) {
        let (what, q) = u.split_once("://").map(|x| x.1).unwrap_or("").split_once('?').unwrap_or(("", "")); let arg = |k: &str| q.split('&').find_map(|x| x.split_once('=').filter(|(a, _)| *a == k).map(|x| unpercent(x.1))).unwrap_or_default(); let what = what.trim_matches('/');
        if what == "handover" { work::start(work::Work::MoveIn(arg("port").parse().unwrap_or(0), arg("key"))); return } let url = arg("url"); if !url.starts_with("https://") { return } let site = url.split('/').nth(2).unwrap_or("").to_string();
        let (a, b, c) = if what == "source" { ("Add this source?", format!("Its apps come from {site}."), "Add source") } else if what == "install" { ("Get this app?", format!("RubyStore would download it from {site}. Only go on if you trust it."), "Download") } else { return };
        if question("guide", a, &b, "", vec![json!({ "id": "yes", "label": c })], vec![]).await.is_some() { if what == "source" { match sources::add(&url).await { Ok(s) => self.tell_ui(json!({ "text": format!("Added {}", s.name) })), Err(x) => self.tell_ui(json!({ "error": x.text })) } } else { work::start(work::Work::Fetch(url)); } }
    }
    pub async fn look_for_update(&self) -> Res<Option<Value>> { let r = host::http(host::Req { url: FEED.into(), secs: 12, ..Default::default() }).await?; let v = r.json().filter(|_| r.ok()).unwrap_or(Value::Null); let n = v["version"].as_str().unwrap_or(""); if n.is_empty() || !ver_cmp(n, &self.app.version).is_gt() || !v["url"].as_str().unwrap_or("").starts_with("https://") { return Ok(None) } *self.update.lock().unwrap() = v.clone(); self.touch(); Ok(Some(v)) }
    /// What happens when RubyStore comes to the front.
    async fn wake(&'static self) {
        self.probe_now().await; let _ = self.look_for_update().await; sources::refresh(3 * 3600).await; let l: Vec<String> = self.st().signers.iter().filter(|s| s.kind == "cert" && now() - s.checked > 12 * 3600).map(|s| s.id.clone()).collect(); for x in l { let _ = self.check_cert(&x).await; }
        if self.reachable() && !work::busy() { work::sync().await; let d = work::due(&[], true); if self.st().settings.auto_refresh && !d.is_empty() && work::soonest(&d) < now() + 3 * DAY && d.iter().all(|x| { let s = self.st(); s.app(x).and_then(|a| s.signer(&a.signer)).is_some_and(|g| !g.bad()) }) { log!("Renewing apps that expire soon"); work::start(work::Work::Refresh(d)); } }
    }

    async fn checkup(&self) -> Vec<Value> {
        let mut o = vec![]; let mut add = |ok: bool, warn: bool, t: &str, x: String, fix: Value| o.push(json!({ "ok": ok, "warn": warn, "title": t, "text": x, "fix": fix })); let fix = |d: &str, a: &str, l: &str| json!({ "do": d, "arg": a, "label": l });
        self.probe_now().await; let net = host::http(host::Req { url: "https://gsa.apple.com/grandslam/GsService2/lookup".into(), headers: vec![("Accept".into(), "text/x-xml-plist".into())], secs: 12, ..Default::default() }).await; match &net { Ok(r) => add(true, false, "Internet", if r.status < 500 { "Works, and Apple answers".into() } else { format!("Works, but Apple is having trouble right now (HTTP {})", r.status) }, Value::Null), Err(x) => add(false, false, "Internet", if x.offline { "This iPhone is offline".into() } else { x.text.clone() }, Value::Null) }
        let l = self.st().signers.clone(); if l.is_empty() { add(false, false, "Signer", "None yet. Add an Apple ID or a certificate".into(), fix("addsigner", "", "Add")) }
        for x in &l { if x.apple() { match self.apple(&x.id).await { Ok(a) => match a.team().await { Ok(_) => add(true, false, "Apple ID", format!("{} is signed in", x.title), Value::Null), Err(y) => add(false, false, "Apple ID", format!("{}: {}", x.title, y.text), if y.kind == Kind::Login { fix("signin", &x.id, "Sign in") } else { Value::Null }) }, Err(y) => add(false, false, "Apple ID", format!("{}: {}", x.title, y.text), if y.kind == Kind::Login { fix("signin", &x.id, "Sign in") } else { Value::Null }) } } else { let w = self.check_cert(&x.id).await.unwrap_or_else(|y| y.text); let bad = self.st().signer(&x.id).is_none_or(|s| s.bad()); add(!bad, w.contains("did not answer"), "Certificate", format!("{}: {}", x.title, w), Value::Null) } }
        let (mac, me) = { let s = self.st(); (s.has_mac, s.has_self) }; let need = l.iter().any(|x| x.apple()); if !mac && !me { add(false, !need, "Pairing", if need { "This iPhone is not paired with RubyStore yet".into() } else { "Not paired. Certificates install without it, refreshing an Apple ID's apps does not".into() }, fix("pair", "", "Pair")) } else { add(true, false, "Pairing", if mac { "This iPhone trusts RubyStore. No VPN needed on Wi-Fi".into() } else { "This iPhone trusts RubyStore".into() }, Value::Null);
            match link::open().await { Ok(k) => { add(true, false, "Connection", if k.via == link::Via::Direct { format!("Direct, {:.2} seconds", k.took) } else { format!("Through {}, {:.2} seconds", self.vpn_app(), k.took) }, Value::Null); work::sync().await } Err(x) => add(false, false, "Connection", x.text, x.fix.map(|f| json!(f)).unwrap_or(Value::Null)) } }
        let n = host::ask("status", json!({})).await.unwrap_or(Value::Null); if n["notify"] == false { add(false, true, "Notifications", "Off, so codes and reminders cannot reach you".into(), fix("notify", "", "Allow")) } else if n["notify"] == true { add(true, false, "Notifications", "On".into(), Value::Null) } if n["bg"] == false { add(false, true, "Refreshing by itself", "Background App Refresh is off for this app".into(), fix("settings", "", "Open")) } else if n["bg"] == true { add(true, false, "Refreshing by itself", "iOS lets RubyStore run in the background".into(), Value::Null) }
        if let Some(f) = n["free"].as_u64() { add(f > 1_500_000_000, f > 700_000_000, "Free space", format!("{} left", mb(f)), Value::Null) } o
    }
}
/// Files iOS handed over arrive in folders of their own (work/in-…). Gone once they were dealt with.
struct Tidy(Vec<PathBuf>); impl Drop for Tidy { fn drop(&mut self) { for p in &self.0 { if let Some(d) = p.parent().filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("in-"))) { let _ = std::fs::remove_dir_all(d); } } } }
/// The screens leave things they have no value for as null; here that means the default.
fn no_nulls(v: Value) -> Value { match v { Value::Object(o) => Value::Object(o.into_iter().filter(|(_, x)| !x.is_null()).map(|(k, x)| (k, no_nulls(x))).collect()), Value::Array(a) => Value::Array(a.into_iter().map(no_nulls).collect()), x => x } }
/// Files chosen in the system's picker, copied to a place RubyStore may read.
async fn picked(kind: &str) -> Res<Vec<(String, PathBuf)>> { let v = host::ask("pick", json!({ "kind": kind })).await.map_err(Oops::say)?; Ok(v["files"].as_array().map(|a| a.iter().filter_map(|f| Some((f["name"].as_str()?.to_string(), PathBuf::from(f["path"].as_str()?)))).collect()).unwrap_or_default()) }
fn unpercent(x: &str) -> String { let b = x.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'%' { if let Some(h) = x.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(h); i += 3; continue } } o.push(b[i]); i += 1; } String::from_utf8_lossy(&o).into_owned() }
