//! What the iPhone app calls (ios/ruby.h).
use crate::{engine::{self, AppInfo}, host::{self, Host}, link, sign, util::*};
use serde_json::{Value, json};
use std::{ffi::{CStr, CString, c_char}, path::PathBuf, sync::OnceLock};

type AskFn = extern "C" fn(token: u64, what: *const c_char, json: *const c_char, body: *const u8, n: usize);
type PushFn = extern "C" fn(kind: *const c_char, json: *const c_char);
struct App { ask: AskFn, push: PushFn }
impl Host for App {
    fn ask(&self, t: u64, w: &str, j: &str, b: &[u8]) { let (w, j) = (CString::new(w).unwrap_or_default(), CString::new(j).unwrap_or_default()); (self.ask)(t, w.as_ptr(), j.as_ptr(), b.as_ptr(), b.len()) }
    fn push(&self, k: &str, j: &str) { let (k, j) = (CString::new(k).unwrap_or_default(), CString::new(j).unwrap_or_default()); (self.push)(k.as_ptr(), j.as_ptr()) }
}
static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
fn text(p: *const c_char) -> String { if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() } }
pub fn info(v: &Value) -> (PathBuf, AppInfo) { let t = |k: &str| v[k].as_str().unwrap_or("").to_string(); (PathBuf::from(t("dir")), AppInfo { version: t("version"), build: v["build"].as_u64().unwrap_or(0), os: t("os"), model: t("model"), bundle: t("bundle"), path: t("path").into(), support: t("support").into(), home: t("home"), test_direct: t("testDirect").parse().ok(), test_vpn: t("testVPN").parse().ok() }) }
pub fn boot(v: &Value, h: Box<dyn Host>) -> &'static tokio::runtime::Runtime {
    let rt = RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(3).thread_stack_size(4 << 20).max_blocking_threads(12).enable_all().build().expect("runtime"));
    std::panic::set_hook(Box::new(|i| log!("Bug: {i}"))); host::install(h); sign::init(); link::listen_in(); let (d, a) = info(v); let _g = rt.enter(); engine::start(d, a); rt
}
/// Runs one call from the screens; the answer comes back as a "reply" push.
pub fn call(id: u64, m: String, p: Value) { let Some(rt) = RT.get() else { return }; rt.spawn(async move { let t = tokio::spawn(async move { engine::e().call(&m, p).await }); let v = match t.await { Ok(Ok(v)) => json!({ "id": id, "ok": v }), Ok(Err(o)) => json!({ "id": id, "error": { "text": if o.kind == Kind::Cancelled { "Cancelled".into() } else { o.text }, "title": o.title, "fix": o.fix } }), Err(_) => json!({ "id": id, "error": { "text": "RubyStore ran into a bug. The log has the details." } }) }; host::push("reply", &v) }); }

#[unsafe(no_mangle)] pub extern "C" fn ruby_start(config: *const c_char, ask: AskFn, push: PushFn) { boot(&serde_json::from_str(&text(config)).unwrap_or(Value::Null), Box::new(App { ask, push })); }
#[unsafe(no_mangle)] pub extern "C" fn ruby_call(id: u64, method: *const c_char, params: *const c_char) { call(id, text(method), serde_json::from_str(&text(params)).unwrap_or(json!({}))) }
/// Ends an ask. On failure `data` is the reason as text.
/// # Safety
/// `data` must point at `n` readable bytes.
#[unsafe(no_mangle)] pub unsafe extern "C" fn ruby_answer(token: u64, ok: bool, data: *const u8, n: usize) { let b = if data.is_null() || n == 0 { vec![] } else { unsafe { std::slice::from_raw_parts(data, n) }.to_vec() }; host::answer(token, if ok { Ok(b) } else { Err(String::from_utf8_lossy(&b).into_owned()) }) }
#[unsafe(no_mangle)] pub extern "C" fn ruby_progress(token: u64, done: u64, total: u64) { host::progress(token, done, total) }
/// The app was suspended or the network changed: open connections are not worth keeping.
#[unsafe(no_mangle)] pub extern "C" fn ruby_stale() { link::forget() }
#[unsafe(no_mangle)] pub extern "C" fn ruby_log(m: *const c_char) { log!("{}", text(m)) }
