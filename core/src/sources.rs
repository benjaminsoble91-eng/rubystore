//! App sources in the AltStore format (and the older layouts people still publish).
use crate::{engine, host, model::{App, Source, Update}, util::*};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, sync::{Arc, Mutex}};

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Ver { pub version: String, pub build: String, pub date: i64, pub size: u64, pub notes: String, pub beta: bool, pub url: String, #[serde(rename = "minOS")] pub min_os: String }
#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Item { pub name: String, pub bundle: String, pub version: String, pub sub: String, pub size: u64, pub source: String, #[serde(rename = "sourceName")] pub source_name: String, pub dev: String, pub icon: String, #[serde(rename = "minOS")] pub min_os: String, pub date: i64, pub desc: String, pub shots: Vec<String>, pub versions: Vec<Ver>, pub privacy: Vec<Value> }
static CACHE: Mutex<Option<HashMap<String, Arc<Vec<Item>>>>> = Mutex::new(None);

fn t<'a>(v: &'a Value, k: &[&str]) -> &'a str { k.iter().find_map(|k| v[*k].as_str().map(|x| x.trim()).filter(|x| !x.is_empty())).unwrap_or("") }
fn num(v: &Value) -> u64 { v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)).or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|f| f as u64)).unwrap_or(0) }
fn https(u: &str) -> String { if u.starts_with("https://") || u.starts_with("http://") { u.replacen("http://", "https://", 1) } else { String::new() } }
/// Reads any known layout. None when it is not a source at all.
pub fn parse(b: &[u8], url: &str) -> Option<(Source, Vec<Item>)> {
    let v: Value = serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).ok()?; let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(""); let apps = v["apps"].as_array().or_else(|| v["Apps"].as_array()).cloned();
    // Older layouts: Scarlet's groups ({"Meta":…, "Tweaked":[…]}).
    let flat: Vec<Value> = match apps { Some(a) => a, None => v.as_object().map(|o| o.iter().filter(|(k, _)| *k != "Meta").filter_map(|(_, x)| x.as_array().cloned()).flatten().filter(|x| x["name"].is_string() && (x["down"].is_string() || x["downloadURL"].is_string())).collect()).unwrap_or_default() };
    if flat.is_empty() && !v["apps"].is_array() { return None }
    let name = [t(&v, &["name", "sourceName", "title"]), t(&v["Meta"], &["repoName"]), host].into_iter().find(|x| !x.is_empty()).unwrap_or("Source").to_string(); let icon = https([t(&v, &["iconURL", "sourceicon", "sourceIcon"]), t(&v["Meta"], &["repoIcon"])].into_iter().find(|x| !x.is_empty()).unwrap_or(""));
    let mut items: Vec<Item> = vec![];
    for a in &flat {
        let bundle = t(a, &["bundleIdentifier", "bundleID", "bundleId", "bundle_id"]).to_string(); let n = t(a, &["name"]); if n.is_empty() { continue } let bundle = if bundle.is_empty() { format!("unknown.{}", n.to_lowercase().replace(' ', "-")) } else { bundle };
        let mk = |x: &Value, beta: bool| Ver { version: { let s = t(x, &["version", "versionName"]).to_string(); if s.is_empty() { "1.0".into() } else { s } }, build: t(x, &["buildVersion"]).into(), date: parse_date(t(x, &["date", "versionDate"])), size: num(&x["size"]), notes: t(x, &["localizedDescription", "versionDescription"]).into(), beta: beta || x["beta"] == true, url: t(x, &["downloadURL", "downloadUrl", "down"]).into(), min_os: t(x, &["minOSVersion"]).into() };
        let mut vs: Vec<Ver> = a["versions"].as_array().map(|x| x.iter().map(|x| mk(x, false)).collect()).unwrap_or_default(); if let Some(ch) = a["releaseChannels"].as_array() { for c in ch { let b = c["track"] != "stable" && !c["track"].is_null(); if let Some(r) = c["releases"].as_array() { vs.extend(r.iter().map(|x| mk(x, b))) } } } if vs.is_empty() { vs.push(mk(a, false)) }
        vs.retain(|v| v.url.starts_with("http")); vs.dedup_by(|a, b| a.version == b.version && a.url == b.url); if vs.is_empty() { continue } let top = vs.iter().find(|v| !v.beta).unwrap_or(&vs[0]).clone();
        let mut shots: Vec<String> = vec![]; let mut eat = |x: &Value| if let Some(l) = x.as_array() { for s in l { let u = s.as_str().or_else(|| s["imageURL"].as_str()).unwrap_or(""); let u = https(u); if !u.is_empty() && shots.len() < 12 { shots.push(u) } } }; match &a["screenshots"] { Value::Object(o) => o.values().for_each(&mut eat), x => eat(x) } if shots.is_empty() { let mut eat = |x: &Value| if let Some(l) = x.as_array() { for s in l { let u = https(s.as_str().unwrap_or("")); if !u.is_empty() { shots.push(u) } } }; eat(&a["screenshotURLs"]) }
        let mut privacy = vec![]; match &a["appPermissions"]["privacy"] { Value::Object(o) => for (k, w) in o { privacy.push(json!({ "name": usage(k), "why": w.as_str().unwrap_or("") })) }, Value::Array(l) => for p in l { privacy.push(json!({ "name": usage(t(p, &["name"])), "why": t(p, &["usageDescription"]) })) }, _ => {} }
        let min = if top.min_os.is_empty() { t(a, &["minOSVersion"]).to_string() } else { top.min_os.clone() };
        let it = Item { name: n.into(), bundle, version: top.version.clone(), sub: t(a, &["subtitle", "tintSubtitle"]).into(), size: top.size, source: url.into(), source_name: name.clone(), dev: t(a, &["developerName", "dev"]).into(), icon: https(t(a, &["iconURL", "icon"])), min_os: min, date: top.date, desc: t(a, &["localizedDescription", "description"]).into(), shots, versions: vs, privacy };
        match items.iter_mut().find(|x| x.bundle == it.bundle && x.name == it.name) { Some(x) => { x.versions.extend(it.versions); x.versions.sort_by(|a, b| b.date.cmp(&a.date)); if it.date > x.date { x.version = it.version; x.date = it.date; x.size = it.size } } None => items.push(it) }
    }
    if v["apps"].is_null() && items.is_empty() { return None }
    Some((Source { url: url.into(), name, sub: t(&v, &["subtitle", "description"]).chars().take(300).collect(), icon, apps: items.len(), updated: now(), error: String::new(), added: now() }, items))
}
fn usage(k: &str) -> String { let k = k.trim_start_matches("NS").trim_end_matches("UsageDescription"); let mut o = String::new(); for c in k.chars() { if c.is_uppercase() && !o.is_empty() { o.push(' '); o.extend(c.to_lowercase()) } else { o.push(c) } } o }

fn file(url: &str) -> std::path::PathBuf { engine::e().paths.at("sources", &format!("{}.json", &hex(&sha256(url.as_bytes()))[..24])) }
fn all() -> HashMap<String, Arc<Vec<Item>>> {
    let mut c = CACHE.lock().unwrap(); if c.is_none() { let mut m = HashMap::new(); for s in &engine::e().st().sources { if let Ok(b) = std::fs::read(file(&s.url)) { if let Ok(v) = serde_json::from_slice::<Vec<Item>>(&b) { m.insert(s.url.clone(), Arc::new(v)); } } } *c = Some(m); } c.clone().unwrap()
}
fn keep(url: &str, v: Vec<Item>) { let _ = all(); let _ = write_atomic(&file(url), &serde_json::to_vec(&v).unwrap_or_default()); if let Some(m) = CACHE.lock().unwrap().as_mut() { m.insert(url.into(), Arc::new(v)); } }
pub fn tidy(u: &str) -> String { let u = u.trim(); let u = if let Some(i) = u.find("url=http") { let x = &u[i + 4..]; x.replace("%3A", ":").replace("%3a", ":").replace("%2F", "/").replace("%2f", "/") } else { u.to_string() }; let u = if u.contains("://") { u } else { format!("https://{u}") }; if let Some(r) = u.strip_prefix("https://github.com/") { if let Some((a, b)) = r.split_once("/blob/") { return format!("https://raw.githubusercontent.com/{a}/{b}") } } u }

pub async fn fetch(url: &str) -> Res<(Source, Vec<Item>)> {
    let r = host::http(host::Req { url: url.into(), headers: vec![("Accept".into(), "application/json, */*".into())], secs: 30, ..Default::default() }).await?;
    if !r.ok() { return Err(Oops::say(format!("That address answered with an error (HTTP {}).", r.status))) } parse(&r.body, url).ok_or_else(|| Oops::say("There is no app source at that link."))
}
pub async fn add(url: &str) -> Res<Source> {
    let url = tidy(url); if !url.starts_with("https://") && !url.starts_with("http://") { return oops("A source link starts with https://") } let (mut s, items) = fetch(&url).await?; keep(&url, items); let e = engine::e();
    e.change(|st| { if let Some(o) = st.sources.iter_mut().find(|x| x.url == url) { s.added = o.added; *o = s.clone() } else { st.sources.push(s.clone()) } }); updates(); Ok(s)
}
pub fn remove(url: &str) { let _ = std::fs::remove_file(file(url)); if let Some(m) = CACHE.lock().unwrap().as_mut() { m.remove(url); } engine::e().change(|s| { s.sources.retain(|x| x.url != url); for a in &mut s.installed { if a.src == url { a.update = None } } }); }
/// Fetches sources that are older than `age` seconds.
pub async fn refresh(age: i64) { let e = engine::e(); let l: Vec<String> = e.st().sources.iter().filter(|s| now() - s.updated > age).map(|s| s.url.clone()).collect(); if l.is_empty() { return }
    let h: Vec<_> = l.into_iter().map(|u| tokio::spawn(async move { let r = fetch(&u).await; (u, r) })).collect();
    for x in h { let Ok((u, r)) = x.await else { continue }; match r { Ok((n, items)) => { keep(&u, items); e.change(|s| if let Some(o) = s.sources.iter_mut().find(|x| x.url == u) { let a = o.added; *o = n; o.added = a }) } Err(x) => { log!("{u}: {x}"); if x.kind != Kind::Net { e.change(|s| if let Some(o) = s.sources.iter_mut().find(|x| x.url == u) { o.error = x.text.clone(); o.updated = now() - 3000 }) } } } } updates(); }
/// Marks installed apps that have a newer version in the source they came from (or any, when that is unknown).
pub fn updates() {
    let m = all(); let e = engine::e(); let pick = |a: &App| -> Option<(String, Update)> { let look = |u: &str| m.get(u).and_then(|l| l.iter().find(|i| i.bundle == a.orig)).filter(|i| ver_cmp(&i.version, &a.version).is_gt()).map(|i| (u.to_string(), Update { version: i.version.clone(), notes: i.versions.iter().find(|v| v.version == i.version).map(|v| v.notes.lines().next().unwrap_or("").chars().take(90).collect()).unwrap_or_default() })); if a.me { None } else if !a.src.is_empty() { look(&a.src) } else { m.keys().find_map(|u| look(u)) } };
    let found: Vec<(String, Option<(String, Update)>)> = e.st().installed.iter().map(|a| (a.id.clone(), pick(a))).collect(); e.change(|s| for (id, f) in found { if let Some(a) = s.installed.iter_mut().find(|a| a.id == id) { match f { Some((u, x)) => { a.src = u; a.update = Some(x) } None => a.update = None } } });
}
fn score(i: &Item, q: &str) -> u32 { let n = i.name.to_lowercase(); if n == q { 100 } else if n.starts_with(q) { 80 } else if n.split_whitespace().any(|w| w.starts_with(q)) { 60 } else if n.contains(q) { 50 } else if i.bundle.to_lowercase().contains(q) || i.dev.to_lowercase().contains(q) { 30 } else if i.sub.to_lowercase().contains(q) { 20 } else if q.len() > 3 && i.desc.to_lowercase().contains(q) { 5 } else { 0 } }
pub fn catalog(p: &Value) -> Value {
    let m = all(); let q = p["q"].as_str().unwrap_or("").trim().to_lowercase(); let (from, n) = (p["from"].as_u64().unwrap_or(0) as usize, p["n"].as_u64().unwrap_or(40).min(1000) as usize); let mut v: Vec<(u32, &Item)> = vec![];
    let order: Vec<String> = engine::e().st().sources.iter().map(|s| s.url.clone()).collect(); for u in &order { if p["source"].as_str().is_some_and(|s| s != u) { continue } if let Some(l) = m.get(u) { for i in l.iter() { if q.is_empty() { v.push((1, i)) } else { let s = score(i, &q); if s > 0 { v.push((s, i)) } } } } }
    if q.is_empty() { if p["source"].is_null() { v.sort_by_key(|x| std::cmp::Reverse(x.1.date)) } } else { v.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.date.cmp(&a.1.date))) }
    let total = v.len(); let items: Vec<Value> = v.into_iter().skip(from).take(n).map(|(_, i)| json!({ "name": i.name, "bundle": i.bundle, "version": i.version, "sub": i.sub, "size": i.size, "source": i.source, "sourceName": i.source_name, "dev": i.dev, "icon": i.icon, "minOS": i.min_os, "date": i.date })).collect(); json!({ "items": items, "total": total })
}
pub fn item(source: &str, bundle: &str) -> Option<Item> { all().get(source).and_then(|l| l.iter().find(|i| i.bundle == bundle).cloned()) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn layouts() {
        let (s, v) = parse(br#"{"name":"Orchard","apps":[{"name":"A","bundleIdentifier":"x.a","iconURL":"http://i/a.png","versions":[{"version":"2.0","date":"2026-01-02","downloadURL":"https://d/a2.ipa","size":5},{"version":"1.0","date":"2025-01-02","downloadURL":"https://d/a1.ipa","size":"4"}],"screenshots":{"iphone":["https://s/1.png",{"imageURL":"https://s/2.png"}]},"appPermissions":{"entitlements":[],"privacy":{"NSCameraUsageDescription":"Scans"}}}]}"#, "https://o/x.json").unwrap();
        assert_eq!((s.name.as_str(), s.apps, v[0].version.as_str(), v[0].versions.len(), v[0].shots.len(), v[0].icon.as_str()), ("Orchard", 1, "2.0", 2, 2, "https://i/a.png")); assert_eq!(v[0].privacy[0]["name"], "Camera");
        let (_, v) = parse(br#"{"name":"Old","apps":[{"name":"B","bundleIdentifier":"x.b","version":"3","versionDate":"2024-05-05","downloadURL":"https://d/b.ipa","size":7}]}"#, "u").unwrap(); assert_eq!(v[0].versions[0].size, 7);
        let (s, v) = parse(br#"{"Meta":{"repoName":"Red"},"Tweaked":[{"name":"C","version":"1","icon":"https://i","down":"https://d/c.ipa","bundleID":"x.c"}]}"#, "u").unwrap(); assert_eq!((s.name.as_str(), v[0].bundle.as_str()), ("Red", "x.c"));
        assert!(parse(b"{\"hello\":1}", "u").is_none()); assert!(parse(b"<html>", "u").is_none());
        assert_eq!(tidy("altstore://source?url=https%3A%2F%2Fa.b%2Fc.json"), "https://a.b/c.json"); assert_eq!(tidy("github.com/a/b/blob/main/x.json"), "https://raw.githubusercontent.com/a/b/main/x.json");
    }
}
