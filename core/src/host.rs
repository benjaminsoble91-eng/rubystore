//! The engine's side of the bridge to the app around it. The app does what only it can (URL loading, keychain,
//! pickers, notifications) and answers later by token; the engine pushes state and replies to the screens.
use crate::util::*;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{Mutex, OnceLock, atomic::{AtomicU64, Ordering::Relaxed}}};
use tokio::sync::oneshot;

pub trait Host: Send + Sync + 'static {
    /// Start `what`; `answer(token, …)` ends it.
    fn ask(&self, token: u64, what: &str, json: &str, body: &[u8]);
    /// For the screens: "reply" {id, ok|error} or an event name with its data.
    fn push(&self, kind: &str, json: &str);
}
type Progress = Box<dyn Fn(u64, u64) + Send>;
struct Wait { done: oneshot::Sender<Result<Vec<u8>, String>>, progress: Option<Progress> }
struct Bridge { host: Box<dyn Host>, next: AtomicU64, wait: Mutex<HashMap<u64, Wait>> }
static B: OnceLock<Bridge> = OnceLock::new();

pub fn install(h: Box<dyn Host>) { let _ = B.set(Bridge { host: h, next: AtomicU64::new(1), wait: Mutex::new(HashMap::new()) }); }
pub fn push(kind: &str, v: &Value) { if let Some(b) = B.get() { b.host.push(kind, &v.to_string()) } }
pub fn answer(token: u64, r: Result<Vec<u8>, String>) { if let Some(b) = B.get() { let w = b.wait.lock().unwrap().remove(&token); if let Some(w) = w { let _ = w.done.send(r); } } }
pub fn progress(token: u64, done: u64, total: u64) { if let Some(b) = B.get() { if let Some(w) = b.wait.lock().unwrap().get(&token) { if let Some(p) = &w.progress { p(done, total) } } } }

/// Tells the app to drop a request whose asker went away (a cancelled job).
struct Guard(u64);
impl Drop for Guard { fn drop(&mut self) { if let Some(b) = B.get() { if b.wait.lock().unwrap().remove(&self.0).is_some() { b.host.ask(0, "cancel", &json!({ "token": self.0 }).to_string(), &[]) } } } }

pub async fn ask_with(what: &str, v: Value, body: &[u8], progress: Option<Progress>) -> Result<Vec<u8>, String> {
    let b = B.get().ok_or("no host")?; let token = b.next.fetch_add(1, Relaxed); let (tx, rx) = oneshot::channel();
    b.wait.lock().unwrap().insert(token, Wait { done: tx, progress });
    let _g = Guard(token);
    b.host.ask(token, what, &v.to_string(), body);
    rx.await.unwrap_or_else(|_| Err("the app did not answer".into()))
}
pub async fn ask(what: &str, v: Value) -> Result<Value, String> { let r = ask_with(what, v, &[], None).await?; Ok(if r.is_empty() { Value::Null } else { serde_json::from_slice(&r).unwrap_or(Value::Null) }) }
// The app goes by the name of the look that is on.
static RAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_skin(s: &str) { RAIN.store(s == "rain", Relaxed) }
pub fn brand() -> &'static str { if RAIN.load(Relaxed) { "Ra1nstore" } else { "RubyStore" } }
/// Fire and forget.
pub fn tell(what: &str, v: Value) { if let Some(b) = B.get() { let mut t = v.to_string(); if what.starts_with("notify") || what == "remind" { t = t.replace("RubyStore", brand()) } b.host.ask(0, what, &t, &[]) } }

// ---- keychain ----
pub async fn secret(k: &str) -> Option<Vec<u8>> { ask_with("secret.get", json!({ "k": k }), &[], None).await.ok().filter(|b| !b.is_empty()) }
pub async fn set_secret(k: &str, v: &[u8]) -> Res<()> { ask_with("secret.set", json!({ "k": k }), v, None).await.map(|_| ()).map_err(|e| Oops::say(format!("This iPhone's keychain refused to store it: {e}"))) }
pub async fn drop_secret(k: &str) { let _ = ask_with("secret.del", json!({ "k": k }), &[], None).await; }
pub async fn secret_json<T: serde::de::DeserializeOwned>(k: &str) -> Option<T> { serde_json::from_slice(&secret(k).await?).ok() }
pub async fn set_secret_json<T: serde::Serialize>(k: &str, v: &T) -> Res<()> { set_secret(k, &serde_json::to_vec(v).unwrap_or_default()).await }

// ---- HTTP ----
#[derive(Clone, Default)]
pub struct Req { pub method: &'static str, pub url: String, pub headers: Vec<(String, String)>, pub body: Vec<u8>, pub secs: u32, pub no_redirect: bool }
#[derive(Debug, Default)]
pub struct Resp { pub status: u16, pub headers: HashMap<String, String>, pub url: String, pub body: Vec<u8> }
impl Resp {
    pub fn ok(&self) -> bool { (200..300).contains(&self.status) }
    pub fn json(&self) -> Option<Value> { serde_json::from_slice(&self.body).ok() }
    pub fn text(&self) -> String { String::from_utf8_lossy(&self.body[..self.body.len().min(300)]).into_owned() }
}
#[derive(Debug, Clone)]
pub struct NetErr { pub text: String, pub offline: bool }
impl std::fmt::Display for NetErr { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.text) } }
impl From<NetErr> for Oops { fn from(e: NetErr) -> Self { if e.offline { Oops::new("No internet", "This iPhone is offline. Join Wi-Fi or turn on cellular data, then try again.").kind(Kind::Net) } else { Oops::new("The internet did not answer", e.text).kind(Kind::Net) } } }

pub async fn http(r: Req) -> Result<Resp, NetErr> {
    let h: Vec<Value> = r.headers.iter().map(|(a, b)| json!([a, b])).collect();
    let v = json!({ "method": if r.method.is_empty() { "GET" } else { r.method }, "url": r.url, "headers": h, "secs": if r.secs == 0 { 45 } else { r.secs }, "redirect": !r.no_redirect });
    let b = ask_with("http", v, &r.body, None).await.map_err(net_err)?;
    unpack(b)
}
fn net_err(e: String) -> NetErr { let offline = e.starts_with("offline:"); NetErr { text: e.trim_start_matches("offline:").trim().to_string(), offline } }
fn unpack(b: Vec<u8>) -> Result<Resp, NetErr> {   // 4-byte big-endian length, JSON head, then the body
    let bad = || NetErr { text: "unreadable answer".into(), offline: false };
    let n = u32::from_be_bytes(b.get(..4).ok_or_else(bad)?.try_into().unwrap()) as usize; let head: Value = serde_json::from_slice(b.get(4..4 + n).ok_or_else(bad)?).map_err(|_| bad())?;
    let headers = head["headers"].as_object().map(|o| o.iter().map(|(k, v)| (k.to_lowercase(), v.as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
    Ok(Resp { status: head["status"].as_u64().unwrap_or(0) as u16, headers, url: head["url"].as_str().unwrap_or("").into(), body: b[4 + n..].to_vec() })
}
pub fn pack(status: u16, url: &str, headers: Value, body: &[u8]) -> Vec<u8> { let h = json!({ "status": status, "url": url, "headers": headers }).to_string(); let mut o = (h.len() as u32).to_be_bytes().to_vec(); o.extend_from_slice(h.as_bytes()); o.extend_from_slice(body); o }
pub async fn get(url: &str) -> Result<Resp, NetErr> { http(Req { url: url.into(), ..Default::default() }).await }

pub struct Got { pub status: u16, pub name: String, pub kind: String }
/// Downloads to a file; `p(done, total)`, total 0 when the server does not say.
pub async fn download(url: &str, dest: &std::path::Path, p: impl Fn(u64, u64) + Send + 'static) -> Result<Got, NetErr> {
    let r = ask_with("download", json!({ "url": url, "dest": dest }), &[], Some(Box::new(p))).await.map_err(net_err)?;
    let v: Value = serde_json::from_slice(&r).unwrap_or(Value::Null);
    Ok(Got { status: v["status"].as_u64().unwrap_or(200) as u16, name: v["name"].as_str().unwrap_or("").into(), kind: v["type"].as_str().unwrap_or("").into() })
}

// ---- WebSocket (the sign-in helper's provisioning) ----
pub struct Ws(u64);
impl Ws {
    pub async fn open(url: &str) -> Result<Ws, NetErr> { let v = ask("ws.open", json!({ "url": url, "secs": 30 })).await.map_err(net_err)?; Ok(Ws(v["id"].as_u64().unwrap_or(0))) }
    pub async fn send(&self, t: &str) -> Result<(), NetErr> { ask("ws.send", json!({ "id": self.0, "text": t })).await.map(|_| ()).map_err(net_err) }
    pub async fn recv(&self) -> Result<String, NetErr> { let v = tokio::time::timeout(std::time::Duration::from_secs(30), ask("ws.recv", json!({ "id": self.0 }))).await.map_err(|_| NetErr { text: "no answer in 30 seconds".into(), offline: false })?.map_err(net_err)?; Ok(v["text"].as_str().unwrap_or("").into()) }
}
impl Drop for Ws { fn drop(&mut self) { tell("ws.close", json!({ "id": self.0 })) } }
