//! Test stand-in for the iPhone app: serves the real screens in a browser, runs the real engine, and answers what the
//! engine asks of iOS. Every https address goes to a pretend internet (RUBY_FAKE), so nothing here reaches Apple.
use rubycore::{ffi_dev as ffi, host::{self, Host}};
use serde_json::{Value, json};
use std::{collections::HashMap, io::{BufRead, BufReader, Read, Write}, net::{TcpListener, TcpStream}, path::PathBuf, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering::Relaxed}, mpsc::{Sender, channel}}};

#[derive(Default)]
struct World { picks: Vec<Value>, prompts: Vec<String>, native: Vec<Value>, secrets: HashMap<String, String>, listeners: Vec<Sender<String>>, waiting: HashMap<u64, Sender<String>>, ws: HashMap<u64, Arc<Mutex<tungstenite::WebSocket<TcpStream>>>>, bonjour: Value, fail: HashMap<String, String>, offline: bool }
struct Dev { w: Arc<Mutex<World>>, fake: String, dir: PathBuf }
static SEQ: AtomicU64 = AtomicU64::new(1);
fn map(fake: &str, u: &str) -> String { if u.starts_with("http://127.0.0.1") { return u.into() } match u.split_once("://") { Some((_, r)) => format!("{fake}/{r}"), None => u.into() } }

impl Host for Dev {
    fn push(&self, kind: &str, js: &str) {
        let mut w = self.w.lock().unwrap(); if kind == "reply" { let v: Value = serde_json::from_str(js).unwrap(); if let Some(t) = w.waiting.remove(&v["id"].as_u64().unwrap()) { let _ = t.send(js.into()); } return }
        let m = format!("{{\"t\":\"{kind}\",\"d\":{js}}}"); w.listeners.retain(|l| l.send(m.clone()).is_ok());
    }
    fn ask(&self, token: u64, what: &str, js: &str, body: &[u8]) {
        let v: Value = serde_json::from_str(js).unwrap_or(Value::Null); let (w, fake, body, what, dir) = (self.w.clone(), self.fake.clone(), body.to_vec(), what.to_string(), self.dir.clone()); let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
        if !what.starts_with("secret") && !matches!(what.as_str(), "http" | "download" | "busy") && !what.starts_with("ws.") { w.lock().unwrap().native.push(json!({ "what": what, "with": v })); }
        let ok = |x: Value| host::answer(token, Ok(x.to_string().into_bytes())); let no = |x: &str| host::answer(token, Err(x.into()));
        if let Some(f) = w.lock().unwrap().fail.get(&what) { return no(f) }
        match what.as_str() {
            "secret.get" => { let b = w.lock().unwrap().secrets.get(&t("k")).and_then(|x| rubycore::util::unb64(x)).unwrap_or_default(); host::answer(token, Ok(b)) }
            "secret.set" | "secret.del" => { let mut g = w.lock().unwrap(); if what == "secret.set" { g.secrets.insert(t("k"), rubycore::util::b64(&body)); } else { g.secrets.remove(&t("k")); } let _ = std::fs::write(dir.join("secrets.json"), serde_json::to_vec(&g.secrets).unwrap()); host::answer(token, Ok(vec![])) }
            "http" => { std::thread::spawn(move || { if w.lock().unwrap().offline { return host::answer(token, Err("offline:".into())) } let u = v["url"].as_str().unwrap(); let mut r = ureq::AgentBuilder::new().redirects(5).timeout(std::time::Duration::from_secs(v["secs"].as_u64().unwrap_or(30))).build().request(v["method"].as_str().unwrap_or("GET"), &map(&fake, u)); for h in v["headers"].as_array().unwrap() { r = r.set(h[0].as_str().unwrap(), h[1].as_str().unwrap()) }
                let r = if body.is_empty() { r.call() } else { r.send_bytes(&body) }; let r = match r { Ok(r) | Err(ureq::Error::Status(_, r)) => r, Err(e) => return host::answer(token, Err(e.to_string())) }; let st = r.status(); let hs: serde_json::Map<String, Value> = r.headers_names().iter().map(|n| (n.clone(), json!(r.header(n).unwrap_or("")))).collect(); let mut b = vec![]; let _ = r.into_reader().read_to_end(&mut b); host::answer(token, Ok(host::pack(st, u, Value::Object(hs), &b))) }); }
            "download" => { std::thread::spawn(move || { if w.lock().unwrap().offline { return host::answer(token, Err("offline:".into())) } let u = v["url"].as_str().unwrap(); let r = match ureq::get(&map(&fake, u)).call() { Ok(r) | Err(ureq::Error::Status(_, r)) => r, Err(e) => return host::answer(token, Err(e.to_string())) }; let st = r.status(); let total: u64 = r.header("content-length").and_then(|x| x.parse().ok()).unwrap_or(0); let mut i = r.into_reader(); let mut f = std::fs::File::create(v["dest"].as_str().unwrap()).unwrap(); let mut b = [0u8; 65536]; let mut n = 0; while let Ok(k) = i.read(&mut b) { if k == 0 { break } f.write_all(&b[..k]).unwrap(); n += k as u64; host::progress(token, n, total) } let name = u.split('?').next().unwrap().rsplit('/').next().unwrap(); host::answer(token, Ok(json!({ "status": st, "name": name }).to_string().into_bytes())) }); }
            "ws.open" => { std::thread::spawn(move || { let u = v["url"].as_str().unwrap(); let base = fake.trim_start_matches("http://").to_string(); let s = TcpStream::connect(&base).unwrap(); match tungstenite::client(format!("ws://{base}/{}", u.split_once("://").unwrap().1), s) { Ok((x, _)) => { let id = SEQ.fetch_add(1, Relaxed); w.lock().unwrap().ws.insert(id, Arc::new(Mutex::new(x))); host::answer(token, Ok(json!({ "id": id }).to_string().into_bytes())) } Err(e) => host::answer(token, Err(e.to_string())) } }); }
            "ws.send" | "ws.recv" => { let x = w.lock().unwrap().ws.get(&v["id"].as_u64().unwrap()).cloned(); let Some(x) = x else { return no("closed") }; std::thread::spawn(move || { let mut s = x.lock().unwrap(); let r = if what == "ws.send" { s.send(tungstenite::Message::Text(v["text"].as_str().unwrap().into())).map(|_| json!({})) } else { s.read().map(|m| json!({ "text": m.into_text().unwrap_or_default().to_string() })) }; host::answer(token, r.map(|v| v.to_string().into_bytes()).map_err(|e| e.to_string())) }); }
            "ws.close" => { w.lock().unwrap().ws.remove(&v["id"].as_u64().unwrap_or(0)); }
            "pick" => { let p = { let mut g = w.lock().unwrap(); if g.picks.is_empty() { json!([]) } else { g.picks.remove(0) } }; ok(json!({ "files": p })) }
            "prompt" => { let p = { let mut g = w.lock().unwrap(); if g.prompts.is_empty() { None } else { Some(g.prompts.remove(0)) } }; ok(json!({ "text": p })) }
            "bonjour.publish" => { w.lock().unwrap().bonjour = v; ok(json!({})) } "bonjour.stop" => { w.lock().unwrap().bonjour = Value::Null; ok(json!({})) } "bonjour.rp" => ok(json!({ "ports": [] })),
            "share" => { let p = t("path"); let _ = std::fs::copy(&p, dir.join("shared").join(p.rsplit('/').next().unwrap())); ok(json!({})) }
            "open.url" => { let u = t("url"); std::thread::spawn(move || { if let Some(m) = u.strip_prefix("itms-services://?action=download-manifest&url=") { let _ = ureq::post(&format!("{fake}/__itms")).send_string(m); } host::answer(token, Ok(b"{}".to_vec())) }); }
            "status" => ok(json!({ "notify": true, "bg": true, "free": 48_000_000_000u64 })), "installed" => { let b = t("bundle"); std::thread::spawn(move || { let r = ureq::get(&format!("{fake}/__installed?{b}")).call().ok().and_then(|r| r.into_json::<Value>().ok()).unwrap_or(json!({ "yes": if std::path::Path::new("/tmp/ruby/unsure").exists() { Value::Null } else { json!(true) } })); host::answer(token, Ok(r.to_string().into_bytes())) }); }
            _ => ok(json!({})),
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect(); let v: Value = serde_json::from_slice(&std::fs::read(&a[1]).expect("config")).unwrap(); let ui = PathBuf::from(v["ui"].as_str().unwrap()); let dir = PathBuf::from(v["dir"].as_str().unwrap()); std::fs::create_dir_all(dir.join("shared")).unwrap();
    let w = Arc::new(Mutex::new(World::default())); if let Ok(b) = std::fs::read(dir.join("secrets.json")) { w.lock().unwrap().secrets = serde_json::from_slice(&b).unwrap_or_default() }
    ffi::boot(&v, Box::new(Dev { w: w.clone(), fake: v["fake"].as_str().unwrap().into(), dir: dir.clone() })); ffi::call(0, "active".into(), json!({ "vpnApps": v["vpnApps"] }));
    let l = TcpListener::bind(("127.0.0.1", v["port"].as_u64().unwrap() as u16)).unwrap(); println!("ruby ready"); for s in l.incoming().flatten() { let (w, ui, dir) = (w.clone(), ui.clone(), dir.clone()); std::thread::spawn(move || { let _ = serve(s, w, ui, dir); }); }
}
fn send(s: &mut TcpStream, st: &str, ty: &str, b: &[u8]) -> std::io::Result<()> { s.write_all(format!("HTTP/1.1 {st}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", b.len()).as_bytes())?; s.write_all(b) }
fn serve(s: TcpStream, w: Arc<Mutex<World>>, ui: PathBuf, dir: PathBuf) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?); let mut s = s; let mut h = String::new(); r.read_line(&mut h)?; let mut n = 0; loop { let mut l = String::new(); if r.read_line(&mut l)? == 0 || l.trim().is_empty() { break } if let Some(x) = l.to_lowercase().strip_prefix("content-length:") { n = x.trim().parse().unwrap_or(0) } } let mut b = vec![0; n]; r.read_exact(&mut b)?;
    let path = h.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap().to_string(); let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
    match path.as_str() {
        "/call" => { let id = SEQ.fetch_add(1, Relaxed); let (tx, rx) = channel(); w.lock().unwrap().waiting.insert(id, tx); ffi::call(id, v["m"].as_str().unwrap_or("").into(), v["p"].clone()); let r = rx.recv().unwrap_or_default(); send(&mut s, "200 OK", "application/json", r.as_bytes()) }
        "/events" => { let (tx, rx) = channel(); w.lock().unwrap().listeners.push(tx); s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\n")?; for m in rx { s.write_all(format!("data: {m}\n\n").as_bytes())?; s.flush()?; } Ok(()) }
        "/__pick" => { w.lock().unwrap().picks.push(v); send(&mut s, "200 OK", "application/json", b"{}") } "/__prompt" => { w.lock().unwrap().prompts.push(v.as_str().unwrap_or("").into()); send(&mut s, "200 OK", "application/json", b"{}") } "/__fail" => { let mut g = w.lock().unwrap(); g.offline = v["offline"] == true; g.fail = v["fail"].as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x.as_str().unwrap_or("").into())).collect()).unwrap_or_default(); drop(g); send(&mut s, "200 OK", "application/json", b"{}") }
        "/__native" => { let x = { let mut g = w.lock().unwrap(); json!({ "native": std::mem::take(&mut g.native), "bonjour": g.bonjour }) }; send(&mut s, "200 OK", "application/json", x.to_string().as_bytes()) } "/__secrets" => { let x = json!(w.lock().unwrap().secrets); send(&mut s, "200 OK", "application/json", x.to_string().as_bytes()) }
        p => { let f = p.trim_start_matches('/'); let f = if f.is_empty() { "index.html" } else { f }; let file = if let Some(i) = f.strip_prefix("icon/") { let a = dir.join("icons").join(i); if a.exists() { a } else { dir.join("tweaks").join(i) } } else { ui.join(f) }; match std::fs::read(&file) { Ok(b) => { let t = match file.extension().and_then(|x| x.to_str()) { Some("html") => "text/html; charset=utf-8", Some("css") => "text/css", Some("js") => "text/javascript", Some("png") => "image/png", Some("woff2") => "font/woff2", _ => "application/octet-stream" }; send(&mut s, "200 OK", t, &b) } Err(_) => send(&mut s, "404 Not Found", "text/plain", b"no") } }
    }
}
