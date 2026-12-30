//! Signing in to Apple: the helper server's machine identity ("anisette"), the password proof (SRP-6a, so the password
//! itself is never sent), the second factor, and the token the developer services take. The order of attempts and the
//! meaning of Apple's codes follow BariStore's published work (MIT).
use crate::{engine, host::{self, Req, Resp, Ws}, util::*};
use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::Pkcs7};
use hmac::{Hmac, Mac};
use num_bigint::BigUint;
use plist::Value as P;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;
use std::{collections::{HashMap, VecDeque}, sync::Mutex, time::{Duration, Instant}};
use tokio::time::sleep;

const SERVERS: [&str; 4] = ["https://ani.iloader.app", "https://mac-ani.jkcoxson.com", "https://ani.sidestore.io", "https://ani.sidestore.app"];
const BAG: &str = "https://gsa.apple.com/grandslam/GsService2/lookup";
const MAC_CLIENT: &str = "<MacBookPro18,3> <Mac OS X;26.6;25F84> <com.apple.AuthKit/1 (com.apple.akd/1.0)>";
const MAC_AGENT: &str = "AuthKit/1 (Macintosh; OS X 26.6) (com.apple.akd/1.0)";
/// New machine identities need a serial number since late December 2026; every sideloader sends this one.
const SERIAL: &str = "C02000000000";
const APP: [(&str, &str); 2] = [("X-Apple-I-Client-Bundle-Id", "com.mymculture.rubystore"), ("X-Apple-Client-App-Name", "RubyStore")];
const MISMATCH: i64 = -29004;
const TRIES: u32 = 5;

#[derive(Debug, Clone)]
pub enum Fail { Password(String), Unknown(String), Identity(i64, String), Busy, NoCode(String), Stop(String), Cancelled, NeedsCode, Lost(String, bool), Refused(String), Other(String), Offline }
impl From<host::NetErr> for Fail { fn from(e: host::NetErr) -> Self { if e.offline { Fail::Offline } else { Fail::Other(e.text) } } }
impl Fail {
    pub fn words(&self) -> String { match self {
        Fail::Password(w) => format!("Apple did not accept that email and password ({w}). If they are right, Apple may be limiting sign-ins for a while."),
        Fail::Unknown(w) => format!("Apple does not know this Apple ID ({w}). Check the email address."),
        Fail::Identity(MISMATCH, w) => format!("Apple turned down every new sign-in for now ({w}). Your Apple ID is fine. Try again later."),
        Fail::Identity(_, w) => format!("Apple turned down the sign-in helper ({w}). Try again, or pick another helper in Settings."),
        Fail::Busy => "Apple's sign-in is not available right now (HTTP 503). Try again later.".into(),
        Fail::NoCode(w) => format!("Apple could not send a code ({w}). Add a trusted phone number at account.apple.com, or wait a while."),
        Fail::Stop(w) | Fail::Other(w) | Fail::Lost(w, _) | Fail::Refused(w) => w.clone(),
        Fail::Cancelled => "Cancelled".into(), Fail::NeedsCode => "Apple wants a code before it lets RubyStore back in. Sign in again.".into(), Fail::Offline => "This iPhone is offline.".into(),
    } }
    pub fn oops(&self) -> Oops { let k = match self { Fail::Cancelled => Kind::Cancelled, Fail::Offline => return host::NetErr { text: String::new(), offline: true }.into(), Fail::NeedsCode | Fail::Refused(_) | Fail::Password(_) | Fail::Lost(..) => Kind::Login, Fail::Busy | Fail::Other(_) => Kind::Net, _ => Kind::Other }; Oops::new("Apple sign-in", self.words()).kind(k) }
}
type R<T> = Result<T, Fail>;
fn other<T>(s: impl Into<String>) -> R<T> { Err(Fail::Other(s.into())) }

// ---------------------------------------------------------------- the machine identity
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Machine { pub server: String, pub via: String, pub key: String, pub adi: String, pub serial: String, pub client: String, pub agent: String }
impl Machine {
    fn new(server: &str, client: &str, agent: &str, serial: &str) -> Self { Machine { server: server.into(), via: server.into(), key: b64(&random::<16>()), adi: String::new(), serial: serial.into(), client: client.into(), agent: agent.into() } }
    fn key(&self) -> [u8; 16] { unb64(&self.key).and_then(|k| k.try_into().ok()).unwrap_or([0; 16]) }
    fn device(&self) -> String { uuid_text(&self.key()).to_lowercase() }
    fn user(&self) -> String { hex(&sha256(&self.key())) }
    fn serials(&self) -> Vec<(String, String)> { if self.serial.is_empty() { vec![] } else { vec![("X-Apple-I-SRL-NO".into(), self.serial.clone())] } }
}
#[derive(Clone, Default)]
pub struct Heads { pub mid: String, pub otp: String, pub rinfo: String, pub device: String, serial: Vec<(String, String)> }
impl Heads {
    pub fn pairs(&self) -> Vec<(String, String)> { let mut v = vec![("X-Mme-Device-Id".into(), self.device.clone()), ("X-Apple-I-MD".into(), self.otp.clone()), ("X-Apple-I-MD-M".into(), self.mid.clone())]; v.extend(self.serial.clone()); v }
    fn cpd(&self) -> P { let mut d = Dict::new(); for (k, v) in [("bootstrap", "true"), ("icscrec", "true"), ("loc", "en_US"), ("pbe", "false"), ("prkgen", "true"), ("svct", "iCloud")] { d.insert(k.into(), P::String(v.into())); } for (k, v) in self.pairs() { d.insert(k, P::String(v)); } P::Dictionary(d) }
}
fn custom() -> Option<String> { let s = engine::e().st().settings.anisette.trim().trim_end_matches('/').to_string(); (s.starts_with("http://") || s.starts_with("https://")).then_some(s) }
fn servers(first: &str) -> Vec<String> { if let Some(c) = custom() { return vec![c] } let mut v: Vec<String> = SERVERS.iter().map(|s| s.to_string()).collect(); if let Some(i) = v.iter().position(|s| s == first) { let x = v.remove(i); v.insert(0, x); } v }
/// SideStore's published list, for when none of the built-in ones answer.
async fn more_servers() -> Vec<String> { if custom().is_some() { return vec![] } host::get("https://servers.sidestore.io/servers.json").await.ok().and_then(|r| r.json()).and_then(|v| v["servers"].as_array().map(|a| a.iter().filter_map(|s| s["address"].as_str().map(|x| x.trim_end_matches('/').to_string())).filter(|s| s.starts_with("https://") && !SERVERS.contains(&s.as_str())).take(8).collect())).unwrap_or_default() }

async fn helper(url: String, body: Option<Value>, secs: u32) -> Result<Resp, String> {
    let r = host::http(Req { method: if body.is_some() { "POST" } else { "GET" }, url, headers: if body.is_some() { vec![("Content-Type".into(), "application/json".into())] } else { vec![] }, body: body.map(|b| b.to_string().into_bytes()).unwrap_or_default(), secs, no_redirect: true }).await.map_err(|e| if e.offline { "offline".to_string() } else { e.text })?;
    if r.ok() { Ok(r) } else { Err(format!("HTTP {}", r.status)) }
}
#[derive(Clone, Debug)] struct Advert { client: String, agent: String }
async fn advert(server: &str) -> Result<Advert, String> {
    let v = helper(format!("{server}/v3/client_info"), None, 8).await?.json().ok_or("not an answer")?; let c = v["client_info"].as_str().unwrap_or("").trim().to_string(); let a = v["user_agent"].as_str().unwrap_or("").trim().to_string();
    if c.is_empty() || c.len() > 512 || !c.bytes().all(|b| (32..127).contains(&b)) || a.len() > 512 { return Err("bad client info".into()) }
    // These run Apple's Android library, which Apple has refused since autumn 2026.
    if c.contains("<Android;") || c.starts_with("<MacBookPro13,2> <macOS;13.1;22C65>") || c.starts_with("<MacBookPro15,1> <Mac OS X;10.15.2;19C57>") { return Err("runs a library Apple refuses".into()) }
    Ok(Advert { client: c, agent: if a.is_empty() { "akd/1.0 CFNetwork/808.1.4".into() } else { a } })
}
fn names_mac(c: &str) -> bool { ["<macOS;", "<Mac OS X;"].iter().any(|m| c.split_once(m).is_some_and(|x| x.1.starts_with(|c: char| c.is_ascii_digit()))) }

// ---------------------------------------------------------------- one conversation with Apple
pub struct Gs { pub m: tokio::sync::Mutex<Machine>, client: String, agent: String, bag: HashMap<String, String>, recent: Mutex<Option<(Instant, Heads)>> }
impl Gs {
    async fn open(m: Machine) -> R<Gs> {
        let mut g = Gs { client: m.client.clone(), agent: m.agent.clone(), m: tokio::sync::Mutex::new(m), bag: HashMap::new(), recent: Mutex::new(None) };
        for last in [false, true] {
            let r = host::http(Req { url: BAG.into(), headers: g.base(false), secs: 30, ..Default::default() }).await?;
            match r.status { 503 if !last => { sleep(Duration::from_secs(2)).await; continue } 503 => return Err(Fail::Busy), 429 => return Err(Fail::Stop("Apple is limiting sign-ins from this network. Try again later.".into())), x if !(200..300).contains(&x) => return other(format!("Apple's sign-in answered HTTP {x}.")), _ => {} }
            let d = plist_of(&r.body).ok_or_else(|| Fail::Other("Apple's sign-in directory was unreadable.".into()))?; g.bag = d.get("urls").and_then(|u| u.as_dictionary()).map(|u| u.iter().filter_map(|(k, v)| v.as_string().map(|v| (k.clone(), v.to_string()))).collect()).unwrap_or_default();
            if g.bag.is_empty() { return other("Apple's sign-in directory was empty.") } break;
        }
        Ok(g)
    }
    pub fn base(&self, js: bool) -> Vec<(String, String)> { let k = if js { "application/json" } else { "text/x-xml-plist" }; [("Content-Type", k), ("Accept", k), ("X-Mme-Client-Info", &self.client), ("User-Agent", &self.agent), ("X-Xcode-Version", "14.2 (14C18)"), ("X-Apple-App-Info", "com.apple.gs.xcode.auth")].iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }
    fn url(&self, k: &str) -> R<String> { self.bag.get(k).cloned().ok_or_else(|| Fail::Other(format!("Apple's sign-in directory has no {k}."))) }
    async fn post(&self, url: &str, body: P, extra: &[(String, String)]) -> R<Dict> {
        let mut h = self.base(false); h.extend_from_slice(extra); let data = xml(&body);
        for wait in [2u64, 5, 0] {
            let r = host::http(Req { method: "POST", url: url.into(), headers: h.clone(), body: data.clone(), secs: 60, no_redirect: false }).await?;
            if r.status == 429 && wait > 0 && r.headers.get("retry-after").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) <= wait { log!("Apple asked to slow down; again in {wait} s"); sleep(Duration::from_secs(wait)).await; continue }
            if r.status == 429 { return Err(Fail::Stop("Apple is limiting sign-ins for this account or network. Wait a while: every attempt can extend the wait.".into())) }
            if r.status == 503 { return Err(Fail::Busy) }
            let d = plist_of(&r.body); let inner = |d: &Dict| d.get("Response").and_then(|x| x.as_dictionary()).cloned();
            if !r.ok() { if let Some(x) = d.as_ref().and_then(inner).filter(|x| x.contains_key("Status")) { return Ok(x) } return if r.status == 401 { Err(Fail::Refused("Apple ended this sign-in (HTTP 401).".into())) } else { other(format!("Apple's sign-in answered HTTP {}.", r.status)) } }
            let d = d.ok_or_else(|| Fail::Other(format!("Apple's answer was unreadable: {}", r.text())))?; return Ok(inner(&d).unwrap_or(d));
        }
        Err(Fail::Busy)
    }
    async fn provision(&self, m: &mut Machine) -> R<()> {
        let (start, finish) = (self.url("midStartProvisioning")?, self.url("midFinishProvisioning")?); let ws = Ws::open(&format!("ws{}/v3/provisioning_session", &m.server[4..])).await.map_err(|e| Fail::Other(format!("The sign-in helper did not answer ({e}).")))?;
        let mut extra = vec![("X-Apple-I-MD-LU".to_string(), m.user()), ("X-Mme-Device-Id".to_string(), m.device())]; extra.extend(m.serials());
        let req = |r: Dict| { let mut d = Dict::new(); d.insert("Header".into(), P::Dictionary(Dict::new())); d.insert("Request".into(), P::Dictionary(r)); P::Dictionary(d) };
        for _ in 0..12 {
            let v: Value = serde_json::from_str(&ws.recv().await.map_err(|e| Fail::Other(format!("The sign-in helper stopped answering ({e}).")))?).unwrap_or(Value::Null);
            let reply = match v["result"].as_str().unwrap_or("") {
                "GiveIdentifier" => json!({ "identifier": m.key }),
                "GiveStartProvisioningData" => { let r = self.post(&start, req(Dict::new()), &extra).await?; json!({ "spim": s(&r, "spim") }) }
                "GiveEndProvisioningData" => { let mut q = Dict::new(); q.insert("cpim".into(), P::String(v["cpim"].as_str().unwrap_or("").into())); let r = self.post(&finish, req(q), &extra).await?; json!({ "ptm": s(&r, "ptm"), "tk": s(&r, "tk") }) }
                "ProvisioningSuccess" => { m.adi = v["adi_pb"].as_str().unwrap_or("").into(); if m.adi.is_empty() { return other("The sign-in helper sent nothing back.") } log!("New machine identity from {}", short(&m.server)); return Ok(()) }
                x => { log!("{}: {x} {}", short(&m.server), v["message"].as_str().unwrap_or("")); return other("The sign-in helper could not set itself up. Try again later.") }
            };
            ws.send(&reply.to_string()).await?;
        }
        other("The sign-in helper kept asking for more.")
    }
    /// Fresh one-time headers. Another server can answer for the same identity, so one that is down does not end a sign-in.
    pub async fn heads(&self, sim: Option<&str>) -> R<Heads> {
        let mut m = self.m.lock().await; let mut lost = false;
        for _ in 0..3 {
            if m.adi.is_empty() { if lost { log!("The helper forgot this identity; making another") } self.provision(&mut m).await.map_err(|e| if lost { Fail::Lost(e.words(), true) } else { e })?; }
            let mut body = json!({ "identifier": m.key, "adi_pb": m.adi }); if let Some(x) = sim { body["sim"] = json!(x); body["device_id"] = json!(m.device()); body["md_lu"] = json!(m.user()); }
            let (mut refused, mut own, mut list) = (false, false, servers(&m.via)); if !list.contains(&m.server) { list.push(m.server.clone()) }
            let mut why = String::new(); let mut reset = false;
            for srv in list {
                match helper(format!("{srv}/v3/get_headers"), Some(body.clone()), 10).await {
                    Err(e) => { if e == "offline" { return Err(Fail::Offline) } log!("{}: {e}", short(&srv)); why = e; }
                    Ok(r) => { let v = r.json().unwrap_or(Value::Null); let g = |k: &str| v[k].as_str().unwrap_or("").to_string();
                        if v["result"] == "Headers" && !g("X-Apple-I-MD-M").is_empty() && !g("X-Apple-I-MD").is_empty() { if m.via != srv { m.via = srv.clone(); } let ri = g("X-Apple-I-MD-RINFO"); return Ok(Heads { mid: g("X-Apple-I-MD-M"), otp: g("X-Apple-I-MD"), rinfo: if ri.is_empty() { "17106176".into() } else { ri }, device: m.device(), serial: m.serials() }) }
                        let msg = g("message"); log!("{}: {msg}", short(&srv)); refused = true; if srv == m.server { own = true; if msg.contains("-45061") { reset = true; break } } }
                }
            }
            if reset { let srl = m.serial.clone(); *m = Machine::new(&m.server.clone(), &m.client.clone(), &m.agent.clone(), &srl); lost = true; continue }
            return Err(if refused { Fail::Lost("The saved sign-in no longer works. Sign in again.".into(), own) } else { Fail::Other(format!("No sign-in helper answered ({why}). Check the internet and try again.")) });
        }
        Err(Fail::Lost("The sign-in helper kept losing its identity.".into(), true))
    }
    async fn forget(&self, serial: &str) { let mut m = self.m.lock().await; *m = Machine::new(&m.server.clone(), &m.client.clone(), &m.agent.clone(), serial); *self.recent.lock().unwrap() = None; }
    /// Headers for the developer services, shared for 30 seconds.
    pub async fn portal_heads(&self) -> R<Heads> { if let Some((t, h)) = &*self.recent.lock().unwrap() { if t.elapsed() < Duration::from_secs(30) { return Ok(h.clone()) } } let h = self.heads(None).await?; *self.recent.lock().unwrap() = Some((Instant::now(), h.clone())); Ok(h) }
}
fn short(s: &str) -> &str { s.trim_start_matches("https://") }
/// Apple sometimes sends a bare <dict>.
fn plist_of(b: &[u8]) -> Option<Dict> { let t = String::from_utf8_lossy(b); let t = t.trim(); if t.starts_with("<dict") { return read_plist(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\">{t}</plist>").as_bytes()) } read_plist(b) }
fn status(r: &Dict) -> (i64, String, Dict) { let st = r.get("Status").and_then(|x| x.as_dictionary()).unwrap_or(r); (st.get("ec").and_then(|x| x.as_signed_integer()).unwrap_or(0), s(st, "em").to_string(), st.clone()) }
fn check(r: &Dict) -> R<()> {
    let (c, em, _) = status(r); if c == 0 { return Ok(()) } let w = if em.is_empty() { c.to_string() } else { format!("{c}: {em}") }; log!("Apple answered {w}");
    Err(match c { -20970 => Fail::Unknown(w), -20101 | -22406 => Fail::Password(c.to_string()), -80045 | -80046 | -23782 | -22410 | MISMATCH => Fail::Identity(c, c.to_string()), -20209 => Fail::Stop("Apple locked this Apple ID for security. Unlock it at iforgot.apple.com, then try again.".into()), _ => Fail::Refused(format!("Apple said: {w}")) })
}

// ---------------------------------------------------------------- SRP-6a, RFC 5054 2048-bit, SHA-256
const N: &str = "AC6BDB41324A9A9BF166DE5E1389582FAF72B6651987EE07FC3192943DB56050A37329CBB4A099ED8193E0757767A13DD52312AB4B03310DCD7F48A9DA04FD50E8083969EDB767B0CF6095179A163AB3661A05FBD5FAAAE82918A9962F0B93B855F97993EC975EEAA80D740ADBF4FF747359D041D5C33EA71D281E446B14773BCA97B43A23FB801676BD207A436C6481F1D2B9078717461A5B9D32E688F87748544523B524B0D57D5EA77A2775D2ECFA032CFBDBF52FB3786160279004E57AE6AF874E7303CE53299CCC041C7BC308D82A5698F3A8D0C38271AE35F8E9DBFBB694B5C803D89F7AE435DE236D525F54759B65E372FCD68EF20FA7111F9E4AFF73";
fn h(p: &[&[u8]]) -> [u8; 32] { sha256(&p.concat()) }
fn pad(v: &BigUint) -> Vec<u8> { let b = v.to_bytes_be(); let mut o = vec![0u8; 256usize.saturating_sub(b.len())]; o.extend(b); o }
pub struct Srp { n: BigUint, a: BigUint, pub public: Vec<u8> }
pub struct Proof { pub m1: Vec<u8>, pub m2: Vec<u8>, pub s: Vec<u8> }
impl Default for Srp { fn default() -> Self { Self::new() } }
impl Srp {
    pub fn new() -> Srp { let n = BigUint::parse_bytes(N.as_bytes(), 16).unwrap(); loop { let a = BigUint::from_bytes_be(&random::<32>()); let p = BigUint::from(2u8).modpow(&a, &n).to_bytes_be(); if p.len() == 256 { return Srp { n, a, public: p } } } }   // full width, so padded and unpadded hashing agree
    pub fn prove(&self, user: &str, salt: &[u8], b_pub: &[u8], key: &[u8]) -> Option<Proof> {
        let n = &self.n; let g = BigUint::from(2u8); let b = BigUint::from_bytes_be(b_pub); if &b % n == BigUint::from(0u8) { return None }
        let big = |x: [u8; 32]| BigUint::from_bytes_be(&x); let nb = n.to_bytes_be(); let k = big(h(&[&nb, &pad(&g)])); let u = big(h(&[&pad(&BigUint::from_bytes_be(&self.public)), &pad(&b)])); let x = big(h(&[salt, &h(&[b":", key])]));
        let kv = k * g.modpow(&x, n) % n; let s = ((b + n - kv) % n).modpow(&(&self.a + u * x), n).to_bytes_be(); let kk = h(&[&s]);
        let xr: Vec<u8> = h(&[&nb]).iter().zip(h(&[&pad(&g)])).map(|(a, b)| a ^ b).collect(); let m1 = h(&[&xr, &h(&[user.as_bytes()]), salt, &self.public, b_pub, &kk]).to_vec(); let m2 = h(&[&self.public, &m1, &kk]).to_vec(); Some(Proof { m1, m2, s })
    }
}
fn mac(k: &[u8], m: &[u8]) -> Vec<u8> { let mut x = <Hmac<Sha256> as Mac>::new_from_slice(k).unwrap(); x.update(m); x.finalize().into_bytes().to_vec() }

// ---------------------------------------------------------------- signing in
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Account { pub email: String, pub password: String, pub adsid: String, pub idms: String, pub sk: String, pub c: String, pub first: String, pub last: String, pub token: String, pub expiry: i64, pub machine: Machine }
impl Account { fn fresh(&self) -> bool { self.expiry / 1000 > now() + 600 } pub fn name(&self) -> String { format!("{} {}", self.first.trim(), self.last.trim()).trim().to_string() } }

enum Stage { In(Dict), Devices(Dict, bool), Phone(Dict) }
fn request(r: Vec<(&str, P)>) -> P { let mut q = Dict::new(); for (k, v) in r { q.insert(k.into(), v); } let mut hd = Dict::new(); hd.insert("Version".into(), P::String("1.0.1".into())); let mut d = Dict::new(); d.insert("Header".into(), P::Dictionary(hd)); d.insert("Request".into(), P::Dictionary(q)); P::Dictionary(d) }
fn txt(x: &str) -> P { P::String(x.into()) }
async fn srp(gs: &Gs, email: &str, pw: &str) -> R<Stage> {
    let url = gs.url("gsService")?; let mut hd = gs.heads(None).await?; let c = Srp::new(); let app: Vec<(String, String)> = APP.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let init = |hd: &Heads| request(vec![("A2k", P::Data(c.public.clone())), ("cpd", hd.cpd()), ("o", txt("init")), ("ps", arr(vec!["s2k".into(), "s2k_fo".into()])), ("u", txt(email))]);
    let mut r = gs.post(&url, init(&hd), &app).await?;
    let (_, _, st) = status(&r); if st.get("hsc").and_then(|x| x.as_signed_integer()) == Some(434) { if let Some(d) = st.get("X-Apple-I-MD-DATA") { log!("Apple asked the helper to resync"); let sim = d.as_string().map(String::from).or_else(|| d.as_data().map(b64)).unwrap_or_default(); hd = gs.heads(Some(&sim)).await?; r = gs.post(&url, init(&hd), &app).await?; } }
    check(&r)?;
    let data = |d: &Dict, k: &str| d.get(k).and_then(|v| v.as_data()).map(|v| v.to_vec()).ok_or_else(|| Fail::Other(format!("Apple's answer lacks {k}.")));
    let (salt, b_pub, it, cc) = (data(&r, "s")?, data(&r, "B")?, r.get("i").and_then(|v| v.as_unsigned_integer()).unwrap_or(0) as u32, s(&r, "c").to_string()); let sp = s(&r, "sp"); if it == 0 || !matches!(sp, "" | "s2k" | "s2k_fo") { return other(format!("Apple asked for an unknown kind of proof ({sp}).")) }
    let dg = sha256(pw.as_bytes()); let pin = if sp == "s2k_fo" { hex(&dg).into_bytes() } else { dg.to_vec() }; let mut key = [0u8; 32]; pbkdf2::pbkdf2_hmac::<Sha256>(&pin, &salt, it, &mut key);
    let p = c.prove(email, &salt, &b_pub, &key).ok_or_else(|| Fail::Other("Apple sent an unusable number.".into()))?;
    let r2 = gs.post(&url, request(vec![("M1", P::Data(p.m1.clone())), ("c", txt(&cc)), ("cpd", hd.cpd()), ("o", txt("complete")), ("u", txt(email))]), &app).await?; check(&r2)?;
    if data(&r2, "M2")? != p.m2 { return other("Apple's own proof did not check out.") } let sealed = data(&r2, "spd")?;
    let spd = [p.s.clone(), sha256(&p.s).to_vec()].iter().find_map(|b| { let (k, iv) = (mac(b, b"extra data key:"), mac(b, b"extra data iv:")); plist_of(&cbc::Decryptor::<aes::Aes256>::new_from_slices(&k, &iv[..16]).ok()?.decrypt_padded_vec_mut::<Pkcs7>(&sealed).ok()?) }).ok_or_else(|| Fail::Other("Apple's session could not be opened.".into()))?;
    let (_, _, st) = status(&r2); let au = s(&st, "au"); log!("Password accepted{}", if au.is_empty() { String::new() } else { format!(", next: {au}") });
    Ok(match au { "trustedDeviceSecondaryAuth" => Stage::Devices(spd, false), "secondaryAuth" => Stage::Phone(spd), "repair" => Stage::In(spd), _ if st.get("hsc").and_then(|x| x.as_signed_integer()) == Some(409) => Stage::Devices(spd, true), _ => Stage::In(spd) })
}

// ---- the second factor ----
#[derive(Clone, PartialEq, Debug)] enum Way { Devices, Phone(i64, bool) }
struct Number { id: i64, shown: String, calls: bool }
async fn sf_heads(gs: &Gs, spd: &Dict, js: bool) -> R<Vec<(String, String)>> { let a = gs.heads(None).await?; let mut h = gs.base(js); h.extend(a.pairs()); h.push(("X-Apple-Identity-Token".into(), b64(format!("{}:{}", s(spd, "adsid"), s(spd, "GsIdmsToken")).as_bytes()))); h.push(("X-Apple-I-MD-RINFO".into(), a.rinfo)); Ok(h) }
fn numbers(v: &Value) -> Vec<Number> { v["trustedPhoneNumbers"].as_array().map(|a| a.iter().filter_map(|n| Some(Number { id: n["id"].as_i64()?, shown: n["numberWithDialCode"].as_str().unwrap_or("your trusted number").into(), calls: n["pushMode"] == "voice" })).collect()).unwrap_or_default() }
fn service_error(v: &Value) -> Option<(String, String)> { let e = v["serviceErrors"].as_array()?.first()?; let t = |k: &str| e[k].as_str().unwrap_or("").to_string(); Some((t("code"), [t("title"), t("message")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(": "))) }
async fn send_code(gs: &Gs, spd: &Dict, way: &mut Way) -> R<Option<String>> {
    if *way == Way::Devices { let r = host::http(Req { url: gs.url("trustedDeviceSecondaryAuth")?, headers: sf_heads(gs, spd, false).await?, ..Default::default() }).await?; log!("Asked for a code on the trusted devices ({})", r.status); return Ok(None) }
    for again in [false, true] {
        let Way::Phone(id, call) = *way else { unreachable!() };
        let r = host::http(Req { method: "PUT", url: "https://gsa.apple.com/auth/verify/phone".into(), headers: sf_heads(gs, spd, true).await?, body: json!({ "phoneNumber": { "id": id }, "mode": if call { "voice" } else { "sms" } }).to_string().into_bytes(), ..Default::default() }).await?;
        let v = r.json().unwrap_or(Value::Null); let e = service_error(&v); log!("Asked for a code by {} ({})", if call { "phone call" } else { "text" }, r.status); if r.ok() { return Ok(None) }
        if r.status == 412 { if let Some(n) = numbers(&v).first() { if n.id != id && !again { *way = Way::Phone(n.id, call); continue } } return Ok(None) }
        if e.as_ref().is_some_and(|e| e.0 == "-22979" || e.0 == "-22981") { return Ok(None) }   // sent a moment ago: that one still counts
        return Ok(Some(e.map(|e| e.1).filter(|x| !x.is_empty()).unwrap_or(format!("HTTP {}", r.status))));
    }
    Ok(None)
}
async fn check_code(gs: &Gs, spd: &Dict, way: &Way, code: &str) -> R<bool> {
    if let Way::Phone(id, call) = way {
        let r = host::http(Req { method: "POST", url: "https://gsa.apple.com/auth/verify/phone/securitycode".into(), headers: sf_heads(gs, spd, true).await?, body: json!({ "securityCode": { "code": code }, "phoneNumber": { "id": id }, "mode": if *call { "voice" } else { "sms" } }).to_string().into_bytes(), ..Default::default() }).await?;
        if r.ok() { return Ok(true) } let e = service_error(&r.json().unwrap_or(Value::Null)); if let Some((c, w)) = &e { if c != "-21669" { return other(format!("Apple did not take the code: {w}")) } } if e.is_none() && (r.status == 429 || r.status >= 500) { return other(format!("Apple answered HTTP {}.", r.status)) } return Ok(false)
    }
    let mut h = sf_heads(gs, spd, false).await?; h.push(("security-code".into(), code.into())); let r = host::http(Req { url: gs.url("validateCode")?, headers: h, ..Default::default() }).await?; let d = plist_of(&r.body).ok_or_else(|| Fail::Other(format!("Apple answered HTTP {}.", r.status)))?;
    if status(&d).0 == -21669 { return Ok(false) } check(&d).map(|_| true)
}
async fn second(gs: &Gs, spd: &Dict, phone: bool, sent: bool, quiet: bool) -> R<()> {
    if quiet { return Err(Fail::NeedsCode) }
    let r = host::http(Req { url: "https://gsa.apple.com/auth".into(), headers: sf_heads(gs, spd, true).await?, ..Default::default() }).await?; let v = r.json().unwrap_or(Value::Null); let nums = numbers(&v); let none = v["noTrustedDevices"] == true;
    if nums.is_empty() && none { return Err(Fail::NoCode("this Apple ID has no trusted phone number or device".into())) }
    let mut way = if phone { nums.iter().find(|n| !n.calls).or(nums.first()).map(|n| Way::Phone(n.id, n.calls)).unwrap_or(Way::Phone(1, false)) } else { Way::Devices }; let (mut send, mut chosen, mut err) = (!sent, false, String::new());
    for _ in 0..10 {
        if send { if let Some(w) = send_code(gs, spd, &mut way).await? { if !chosen { return Err(Fail::NoCode(w)) } err = format!("Apple did not send it that way ({w}). Try another."); } send = false; }
        let shown = |id: i64| nums.iter().find(|n| n.id == id).map(|n| n.shown.clone()).unwrap_or("your trusted number".into());
        let text = match &way { Way::Devices => "It just popped up on your other Apple devices.".into(), Way::Phone(i, true) => format!("Apple is calling {} and reads it out.", shown(*i)), Way::Phone(i, false) => format!("Apple texted it to {}.", shown(*i)) };
        let mut opts = vec![]; for n in &nums { if !n.calls && way != Way::Phone(n.id, false) { opts.push((format!("text:{}", n.id), format!("Text {}", n.shown))) } if n.calls || nums.len() == 1 && way == Way::Phone(n.id, false) { opts.push((format!("call:{}", n.id), format!("Call {}", n.shown))) } }
        if !none && way != Way::Devices { opts.push(("devices".into(), "Send it to my Apple devices".into())) } opts.push(("again".into(), "Send it again".into()));
        let a = engine::question("code", "Enter the code from Apple", &text, &err, opts.into_iter().map(|(a, b)| json!({ "id": a, "label": b })).collect(), vec![]).await.ok_or(Fail::Cancelled)?; err.clear(); let a = a.trim();
        if a == "again" { send = true; chosen = true } else if a == "devices" { way = Way::Devices; send = true; chosen = true }
        else if let Some((k, n)) = a.split_once(':') { way = Way::Phone(n.parse().unwrap_or(1), k == "call"); send = true; chosen = true }
        else if a.len() == 6 && a.bytes().all(|b| b.is_ascii_digit()) { if check_code(gs, spd, &way, a).await? { return Ok(()) } err = "That code was not right. Try again.".into() } else { err = "The code has 6 digits.".into() }
    }
    other("Too many tries for the code.")
}

async fn token(gs: &Gs, a: &mut Account) -> R<()> {
    use aes_gcm::{AesGcm, KeyInit, aead::{Aead, Payload, consts::U16}}; const X: &str = "com.apple.gs.xcode.auth"; let hd = gs.heads(None).await?; let sk = unb64(&a.sk).unwrap_or_default(); let sum = mac(&sk, format!("apptokens{}{X}", a.adsid).as_bytes());
    let r = gs.post(&gs.url("gsService")?, request(vec![("app", arr(vec![X.into()])), ("c", P::Data(unb64(&a.c).unwrap_or_default())), ("checksum", P::Data(sum)), ("cpd", hd.cpd()), ("o", txt("apptokens")), ("u", txt(&a.adsid)), ("t", txt(&a.idms))]), &[]).await?; check(&r)?;
    let bad = |w: &str| Fail::Refused(format!("Apple's token was unusable ({w}).")); let et = r.get("et").and_then(|v| v.as_data()).ok_or_else(|| bad("missing"))?; if et.len() < 35 || &et[..3] != b"XYZ" { return Err(bad("format")) }
    let c = AesGcm::<aes::Aes256, U16>::new_from_slice(&sk).map_err(|_| bad("key"))?; let d = c.decrypt(et[3..19].into(), Payload { msg: &et[19..], aad: &et[..3] }).ok().and_then(|x| plist_of(&x)).ok_or_else(|| bad("sealed"))?;
    if let Some(c) = d.get("status-code").and_then(|v| v.as_signed_integer()) { if c != 200 { return Err(bad(&c.to_string())) } }
    let t = d.get("t").and_then(|t| t.as_dictionary()).and_then(|t| t.get(X)).and_then(|t| t.as_dictionary()).ok_or_else(|| bad("empty"))?; a.token = s(t, "token").into(); a.expiry = t.get("expiry").and_then(|v| v.as_signed_integer()).unwrap_or(0); if a.token.is_empty() { return Err(bad("blank")) } Ok(())
}
async fn login_on(gs: &Gs, email: &str, pw: &str, quiet: bool) -> R<Account> {
    let mut st = srp(gs, email, pw).await?;
    for _ in 0..2 { match &st { Stage::In(_) => break, Stage::Devices(d, sent) => second(gs, d, false, *sent, quiet).await?, Stage::Phone(d) => second(gs, d, true, false, quiet).await? } st = srp(gs, email, pw).await?; }
    let Stage::In(spd) = st else { return other("Apple kept asking for a code.") }; let d = |k: &str| spd.get(k).and_then(|v| v.as_data()).map(b64).unwrap_or_default();
    let mut a = Account { email: email.into(), password: pw.into(), adsid: s(&spd, "adsid").into(), idms: s(&spd, "GsIdmsToken").into(), sk: d("sk"), c: d("c"), first: s(&spd, "fn").into(), last: s(&spd, "ln").into(), ..Default::default() }; token(gs, &mut a).await?; a.machine = gs.m.lock().await.clone(); Ok(a)
}

static PENDING: Mutex<Vec<Machine>> = Mutex::new(Vec::new());   // identities from attempts that have not signed in yet, so a retry looks like the same machine
/// Signs in through each helper and each way of introducing itself until one works; stops at once when Apple judged the password.
pub async fn login(email: &str, pw: &str, saved: Option<Machine>, quiet: bool) -> R<(Gs, Account)> {
    let email = email.trim().to_lowercase(); let mut last = Fail::Other("No sign-in helper answered. Check the internet, then try again.".into()); let (mut refused, mut nocode) = ([0; 2], [false; 2]); let (mut attempts, mut nobag, mut mism, mut numbered) = (0, 0, 0, 0);
    let mut list: VecDeque<String> = servers(saved.as_ref().map(|m| m.server.as_str()).unwrap_or("")).into(); let single = list.len() == 1; let mut widened = false;
    while let Some(server) = { if list.is_empty() && attempts == 0 && !widened { widened = true; list = more_servers().await.into() } list.pop_front() } {
        if mism >= 2 * TRIES || (0..2).all(|c| refused[c] >= 2 || nocode[c]) { break }
        let ad = match advert(&server).await { Ok(a) => a, Err(e) => { if e == "offline" { return Err(Fail::Offline) } log!("{}: {e}", short(&server)); if attempts == 0 { last = Fail::Other(format!("No sign-in helper could be used ({}: {e}). Try again later.", short(&server))) } continue } };
        let pair = [(MAC_CLIENT.to_string(), MAC_AGENT.to_string()), (ad.client.clone(), ad.agent.clone())]; let mut claims: VecDeque<usize> = if names_mac(&ad.client) { [0, 1].into() } else { [1].into() };
        if let Some(m) = &saved { if m.server == server && m.client == pair[1].0 && claims.len() == 2 { claims = [1, 0].into() } }
        let most = (2 * TRIES).min(mism + if single { 2 * TRIES } else { TRIES }); let mut kept: Option<Gs> = None; let mut remade = [false; 2];
        while let Some(c) = claims.pop_front() {
            let again = kept.take(); if refused[c] >= 2 || nocode[c] { continue } let reused = again.is_some();
            let gs = match again { Some(g) => g, None => {
                let m = saved.clone().filter(|m| m.server == server && m.client == pair[c].0).or_else(|| PENDING.lock().unwrap().iter().find(|m| m.server == server && m.client == pair[c].0).cloned()).unwrap_or_else(|| Machine::new(&server, &pair[c].0, &pair[c].1, SERIAL));
                match Gs::open(m).await { Ok(g) => g, Err(e @ (Fail::Busy | Fail::Stop(_) | Fail::Offline)) => return Err(e), Err(e) => { log!("{}", e.words()); if attempts == 0 { last = e } nobag += 1; if nobag >= 2 { return Err(last) } continue } }
            } };
            attempts += 1; log!("Signing in with {} ({})", short(&server), if c == 0 { "current Mac" } else { "as it introduces itself" });
            let r = login_on(&gs, &email, pw, quiet).await; { let m = gs.m.lock().await.clone(); let mut p = PENDING.lock().unwrap(); p.retain(|x| x.server != m.server || x.client != m.client); if r.is_err() && !m.adi.is_empty() && !matches!(r, Err(Fail::Identity(..))) { p.push(m) } }
            match r {
                Ok(a) => return Ok((gs, a)),
                Err(Fail::Busy) => { refused[c] += 1; last = Fail::Busy }
                Err(e @ Fail::NoCode(_)) => { nocode[c] = true; last = e }
                Err(Fail::Identity(code, w)) => {
                    log!("Apple refused this identity ({code})"); last = Fail::Identity(code, w); if code == MISMATCH { mism += 1; if !gs.m.lock().await.serial.is_empty() { numbered += 1 } }
                    gs.forget(if numbered < 2 || mism % 2 == 1 { SERIAL } else { "" }).await;   // after two refusals, take turns: Apple may have stopped liking either kind
                    if code == MISMATCH { if mism >= most { break } kept = Some(gs); claims.push_front(c) }
                }
                Err(e @ (Fail::Password(_) | Fail::Unknown(_) | Fail::Stop(_) | Fail::Cancelled | Fail::NeedsCode | Fail::Offline)) => return Err(e),
                Err(e) => { log!("{}", e.words()); if let Fail::Lost(_, true) = e { if !remade[c] { remade[c] = true; claims.push_back(c) } } last = e; if reused { break } }
            }
        }
    }
    Err(last)
}
/// Goes on with a saved sign-in: no password, no code. `Refused`/`Lost` mean Apple ended it.
pub async fn resume(a: &mut Account) -> R<Gs> {
    let gs = Gs::open(a.machine.clone()).await?; if a.fresh() { return Ok(gs) }
    let r = match token(&gs, a).await { Err(Fail::Busy) => { sleep(Duration::from_secs(2)).await; token(&gs, a).await } r => r }; r?; a.machine = gs.m.lock().await.clone(); Ok(gs)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn srp_agrees() {   // the server's half, from the same definitions
        let n = BigUint::parse_bytes(N.as_bytes(), 16).unwrap(); let g = BigUint::from(2u8); let (salt, key) = (random::<16>(), random::<32>()); let x = BigUint::from_bytes_be(&h(&[&salt, &h(&[b":", &key])])); let v = g.modpow(&x, &n);
        let c = Srp::new(); let b = BigUint::from_bytes_be(&random::<32>()); let k = BigUint::from_bytes_be(&h(&[&n.to_bytes_be(), &pad(&g)])); let bp = (k * &v + g.modpow(&b, &n)) % &n; let p = c.prove("a@b.c", &salt, &bp.to_bytes_be(), &key).unwrap();
        let a = BigUint::from_bytes_be(&c.public); let u = BigUint::from_bytes_be(&h(&[&pad(&a), &pad(&bp)])); assert_eq!((a * v.modpow(&u, &n) % &n).modpow(&b, &n).to_bytes_be(), p.s);
    }
    #[test] fn mac_names() { assert!(names_mac(MAC_CLIENT)); assert!(!names_mac("<PC> <Windows;6.2(0,0);9200>")); }
}
