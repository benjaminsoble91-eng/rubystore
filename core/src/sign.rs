//! From an app file to one this iPhone accepts: unpack, apply the changes, embed the profile, sign every piece, pack.
use crate::{cert::{self, Identity, Profile}, ipa, macho::Head, model::Opts, util::*};
use plist::Value as P;
use std::{collections::HashMap, ffi::{CStr, CString, c_char, c_void}, path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}};

unsafe extern "C" {
    fn rs_unzip_app(ipa: *const c_char, dir: *const c_char, out: *mut c_char, n: usize, step: extern "C" fn(*mut c_void, i32) -> i32, ctx: *mut c_void) -> i32;
    fn rs_zip_app(app: *const c_char, ipa: *const c_char, level: i32, step: extern "C" fn(*mut c_void, i32) -> i32, ctx: *mut c_void) -> i32;
    fn rs_sign(app: *const c_char, cert: *const u8, n: usize, key: *const c_char, ents: extern "C" fn(*mut c_void, *const c_char) -> *const c_char, step: extern "C" fn(*mut c_void, *const c_char) -> i32, ctx: *mut c_void) -> i32;
    fn sl_set_log(f: extern "C" fn(*const c_char));
}
extern "C" fn c_log(m: *const c_char) { log!("{}", unsafe { CStr::from_ptr(m) }.to_string_lossy()); }
pub fn init() { unsafe { sl_set_log(c_log) } }
fn c(p: &Path) -> CString { CString::new(p.as_os_str().as_encoded_bytes()).unwrap_or_default() }

/// Long work off the async threads: reports 0..=100 and stops when the flag is set.
#[derive(Clone)] pub struct Watch { pub stop: Arc<AtomicBool>, pub pct: Arc<dyn Fn(f64) + Send + Sync> }
extern "C" fn on_pct(x: *mut c_void, p: i32) -> i32 { let w = unsafe { &*(x as *const Watch) }; (w.pct)(p as f64 / 100.0); w.stop.load(Relaxed) as i32 }
fn failed(w: &Watch, title: &str) -> Oops { if w.stop.load(Relaxed) { return Oops::cancelled() } let e = cert::c_err(); if e.contains("encrypted by the App Store") { return encrypted() } Oops::new(title, cap(&e)) }
pub fn cap(s: &str) -> String { let mut c = s.trim().chars(); let t = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default(); if t.ends_with(['.', '!', '?']) { t } else { t + "." } }
pub fn encrypted() -> Oops { Oops::new("Still encrypted by the App Store", "This file came straight from the App Store, so only the account that bought it can run it. You need a decrypted copy.").once() }

pub async fn unpack(src: PathBuf, dir: PathBuf, w: Watch) -> Res<PathBuf> { blocking(move || { let mut b = vec![0u8; 4096]; let r = unsafe { rs_unzip_app(c(&src).as_ptr(), c(&dir).as_ptr(), b.as_mut_ptr() as _, b.len(), on_pct, &w as *const _ as _) }; if r != 0 { return Err(failed(&w, "The app could not be unpacked")) } Ok(PathBuf::from(CStr::from_bytes_until_nul(&b).unwrap().to_string_lossy().into_owned())) }).await }
pub async fn pack(app: PathBuf, out: PathBuf, w: Watch) -> Res<()> { blocking(move || if unsafe { rs_zip_app(c(&app).as_ptr(), c(&out).as_ptr(), 0, on_pct, &w as *const _ as _) } != 0 { Err(failed(&w, "The signed app could not be saved")) } else { Ok(()) }).await }
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> { tokio::task::spawn_blocking(f).await.unwrap_or_else(|e| Err(Oops::new("RubyStore ran into a bug", format!("This step stopped unexpectedly ({e}). The log has the details.")))) }

struct Sign { ents: HashMap<String, CString>, w: Watch, n: std::cell::Cell<usize>, total: usize }
extern "C" fn on_ents(x: *mut c_void, rel: *const c_char) -> *const c_char { let s = unsafe { &*(x as *const Sign) }; let r = unsafe { CStr::from_ptr(rel) }.to_string_lossy(); s.ents.get(r.as_ref()).map(|c| c.as_ptr()).unwrap_or(std::ptr::null()) }
extern "C" fn on_sign(x: *mut c_void, _: *const c_char) -> i32 { let s = unsafe { &*(x as *const Sign) }; let n = s.n.get() + 1; s.n.set(n); (s.w.pct)((n as f64 / s.total.max(1) as f64).min(1.0)); s.w.stop.load(Relaxed) as i32 }
pub async fn sign(app: PathBuf, id: Identity, ents: HashMap<String, Dict>, w: Watch) -> Res<()> {
    blocking(move || {
        let key = CString::new(id.key.clone()).map_err(|_| "The signing key is unreadable.")?; let der = id.cert(); let total = programs(&app);
        let mut m = HashMap::new(); for (k, v) in ents { m.insert(k, CString::new(dict_xml(&v)).map_err(|_| "Unusable entitlements.")?); }
        let s = Sign { ents: m, w: w.clone(), n: Default::default(), total }; if unsafe { rs_sign(c(&app).as_ptr(), der.as_ptr(), der.len(), key.as_ptr(), on_ents, on_sign, &s as *const _ as _) } != 0 { return Err(failed(&w, "Signing did not work")) } Ok(())
    }).await
}
fn programs(d: &Path) -> usize { std::fs::read_dir(d).map(|r| r.flatten().map(|e| { let p = e.path(); if p.is_dir() { programs(&p) + p.extension().is_some_and(|x| x == "framework" || x == "appex") as usize } else { p.extension().is_some_and(|x| x == "dylib") as usize } }).sum::<usize>()).unwrap_or(0) + 1 }

// ---------------------------------------------------------------- what the app is and wants
#[derive(Clone, Default, Debug)]
pub struct Piece { pub rel: String, pub bundle: String, pub exe: String, pub ents: Option<Dict> }
#[derive(Clone, Default, Debug)]
pub struct Wants { pub main: Piece, pub nested: Vec<Piece>, pub groups: Vec<String>, pub all: Dict }
const GROUPS: &str = "com.apple.security.application-groups";
fn piece(app: &Path, rel: &str) -> Option<Piece> { let d = app.join(rel); let i = read_plist_file(&d.join("Info.plist"))?; let exe = s(&i, "CFBundleExecutable").to_string(); let ents = Head::open(&d.join(&exe)).and_then(|h| h.entitlements()); Some(Piece { rel: rel.into(), bundle: s(&i, "CFBundleIdentifier").into(), exe, ents }) }
fn dirs(app: &Path, rel: &str, ext: &str) -> Vec<String> { let mut v: Vec<String> = std::fs::read_dir(app.join(rel)).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(ext)).map(|n| format!("{rel}/{n}")).collect()).unwrap_or_default(); v.sort(); v }
fn team_suffix(g: &str) -> Option<&str> { let (a, b) = g.rsplit_once('.')?; (b.len() == 10 && a.len() > 6 && b.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && b.bytes().any(|c| c.is_ascii_digit())).then_some(a) }
/// Reads the unpacked app and removes the parts that are not coming along.
pub fn wants(app: &Path, o: &Opts) -> Res<Wants> {
    for d in ["SC_Info", "META-INF", "_CodeSignature", "embedded.mobileprovision", "com.apple.WatchPlaceholder", "AppClips", "CodeResources"] { drop_path(&app.join(d)); }
    if !o.watch { drop_path(&app.join("Watch")); } if o.exts == "drop" { drop_path(&app.join("PlugIns")); drop_path(&app.join("Extensions")); }
    let main = piece(app, "").ok_or("This app has no readable Info.plist, so it cannot be installed.")?; let mut nested: Vec<Piece> = vec![];
    for d in ["PlugIns", "Extensions"] { for r in dirs(app, d, ".appex") { match piece(app, &r) { Some(p) if !p.exe.is_empty() => nested.push(p), _ => { log!("{r} is incomplete and was left out"); drop_path(&app.join(&r)) } } } }
    for w in dirs(app, "Watch", ".app") { nested.extend(piece(app, &w)); for r in dirs(app, &format!("{w}/PlugIns"), ".appex") { nested.extend(piece(app, &r)) } }
    let mut all = Dict::new(); let mut groups: Vec<String> = vec![];
    for p in std::iter::once(&main).chain(&nested) { if let Some(e) = &p.ents { for (k, v) in e.iter() { if !all.contains_key(k) { all.insert(k.clone(), v.clone()); } } for g in strs(e.get(GROUPS)) { let g = team_suffix(&g).unwrap_or(&g).to_string(); if g.starts_with("group.") && !g.contains('*') && !groups.contains(&g) { groups.push(g) } } } }
    Ok(Wants { main, nested, groups, all })
}
pub fn drop_path(p: &Path) { if p.symlink_metadata().is_ok_and(|m| m.is_dir()) { let _ = std::fs::remove_dir_all(p); } else { let _ = std::fs::remove_file(p); } }

// ---------------------------------------------------------------- changes
pub struct Plan { pub bundle: String, pub opts: Opts, pub profile: Profile, pub scheme: String, pub parts: PathBuf, pub support: PathBuf, pub os: String }
#[derive(Default, Debug)]
pub struct Ready { pub name: String, pub version: String, pub exts: usize, pub ents: HashMap<String, Dict>, pub lost: Vec<String>, pub tweaks: Vec<String>, pub icon: Option<Vec<u8>>, pub groups: Vec<String> }
const FW: &str = "@executable_path/Frameworks";
fn os_word(v: &str) -> u32 { let mut p = v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)); (p.next().unwrap_or(0) & 0xffff) << 16 | (p.next().unwrap_or(0) & 0xff) << 8 | (p.next().unwrap_or(0) & 0xff) }

pub fn prepare(app: &Path, w: &Wants, p: &Plan) -> Res<Ready> {
    let ip = app.join("Info.plist"); let mut i = read_plist_file(&ip).ok_or("This app has no readable Info.plist.")?; let o = &p.opts; let mut r = Ready::default(); let old = w.main.bundle.clone(); let team = &p.profile.team;
    i.insert("CFBundleIdentifier".into(), P::String(p.bundle.clone())); for k in ["UISupportedDevices", "CFBundleResourceSpecification", "ALTAppGroups", "RubyStore"] { i.remove(k); }
    if !o.name.trim().is_empty() { let n = o.name.trim(); for k in ["CFBundleDisplayName", "CFBundleName"] { i.insert(k.into(), P::String(n.into())); } for d in dirs(app, ".", ".lproj") { local_name(&app.join(d).join("InfoPlist.strings"), n) } }
    if !o.version.trim().is_empty() { i.insert("CFBundleShortVersionString".into(), P::String(o.version.trim().into())); }
    if o.files { for k in ["UIFileSharingEnabled", "LSSupportsOpeningDocumentsInPlace"] { i.insert(k.into(), P::Boolean(true)); } i.remove("UISupportsDocumentBrowser"); }
    if o.hz { i.insert("CADisableMinimumFrameDurationOnPhone".into(), P::Boolean(true)); }
    if o.pad { i.insert("UIDeviceFamily".into(), P::Array(vec![P::Integer(1.into()), P::Integer(2.into())])); i.remove("UIRequiresFullScreen"); i.insert("UISupportedInterfaceOrientations~ipad".into(), arr(["Portrait", "PortraitUpsideDown", "LandscapeLeft", "LandscapeRight"].iter().map(|x| format!("UIInterfaceOrientation{x}")).collect())); if !i.contains_key("UILaunchStoryboardName") && !i.contains_key("UILaunchScreen") { i.insert("UILaunchScreen".into(), P::Dictionary(Dict::new())); } }
    if o.no_links { i.remove("CFBundleURLTypes"); }
    if o.any_os { let v = if p.os.is_empty() { "15.0".to_string() } else { p.os.clone() }; relax(app, &mut i, &v); }
    if !p.scheme.is_empty() { let mut t = i.get("CFBundleURLTypes").and_then(|v| v.as_array()).cloned().unwrap_or_default(); let mut d = Dict::new(); d.insert("CFBundleURLName".into(), P::String("rubystore.open".into())); d.insert("CFBundleURLSchemes".into(), arr(vec![p.scheme.clone()])); t.retain(|x| x.as_dictionary().is_none_or(|d| s(d, "CFBundleURLName") != "rubystore.open")); t.push(P::Dictionary(d)); i.insert("CFBundleURLTypes".into(), P::Array(t)); }
    match o.glass.as_str() { "on" => { i.insert("UIDesignRequiresCompatibility".into(), P::Boolean(false)); } "off" => { i.insert("UIDesignRequiresCompatibility".into(), P::Boolean(true)); } _ => {} }
    if matches!(o.glass.as_str(), "on" | "off") { for x in std::iter::once(&w.main).chain(&w.nested) { if let Some(mut h) = Head::open(&app.join(&x.rel).join(&x.exe)) { let have = h.build().map(|b| b.2).unwrap_or(0); if o.glass == "on" && have < 26 << 16 { h.set_sdk(26 << 16) } else if o.glass == "off" && have >= 26 << 16 { h.set_sdk(18 << 16 | 5 << 8) } h.save()?; } } }
    if !o.icon.is_empty() { r.icon = icon(app, &mut i, Path::new(&o.icon)); }

    // Tweaks go into Frameworks, with what they link pointed at what is really there.
    std::fs::create_dir_all(app.join("Frameworks"))?; let mut loads: Vec<String> = vec![]; let mut added: Vec<PathBuf> = vec![];
    for (k, t) in o.tweaks.iter().enumerate() {
        let got = ipa::tweak_parts(Path::new(&t.path), &t.name, &p.parts.join(k.to_string()))?; let any = got.iter().any(|g| g.extension().is_some_and(|x| x == "dylib"));
        for g in got { let n = g.file_name().unwrap().to_string_lossy().into_owned(); if n.ends_with(".bundle") { drop_path(&app.join(&n)); copy_tree(&g, &app.join(&n))?; continue } let d = app.join("Frameworks").join(&n); drop_path(&d); copy_tree(&g, &d)?;
            let exe = if n.ends_with(".framework") { let e = read_plist_file(&d.join("Info.plist")).map(|i| s(&i, "CFBundleExecutable").to_string()).filter(|e| !e.is_empty()).unwrap_or_else(|| n.trim_end_matches(".framework").into()); format!("{n}/{e}") } else { n.clone() }; added.push(app.join("Frameworks").join(&exe)); if !any || n.ends_with(".dylib") { loads.push(format!("{FW}/{exe}")) } }
        r.tweaks.push(t.name.trim_end_matches(".dylib").trim_end_matches(".deb").trim_end_matches(".framework").into());
    }
    let mut hook = false; for a in &added { hook |= relink(app, a, &added)?; }
    if hook { let d = app.join("Frameworks/RubyHook.dylib"); drop_path(&d); std::fs::copy(p.support.join("RubyHook.dylib"), &d).map_err(|_| "RubyStore's tweak support file is missing. Reinstall RubyStore.")?; }

    // Groups and keychain groups carry the team in their name, so they change with the signer: the app keeps asking for the old ones and gets the new.
    let given = strs(p.profile.ents.get(GROUPS)); let mut map = Dict::new(); for g in &w.groups { let n = format!("{g}.{team}"); if given.contains(&n) { map.insert(g.clone(), P::String(n)); } else if given.contains(g) { continue } else if let Some(x) = given.first() { map.insert(g.clone(), P::String(x.clone())); } else { map.insert(g.clone(), P::String(String::new())); } }
    let old_team = w.all.get("keychain-access-groups").map(|v| strs(Some(v))).unwrap_or_default().iter().chain(std::iter::once(&s(&w.all, "application-identifier").to_string())).find_map(|g| g.split_once('.').filter(|(t, _)| t.len() == 10 && *t != team).map(|x| x.0.to_string())).unwrap_or_default();
    let shared = strs(w.all.get("keychain-access-groups")).iter().any(|g| !g.ends_with(&old) && !g.ends_with(".*") && g != "com.apple.token"); let cloud = w.all.keys().any(|k| k.contains("icloud") || k.contains("ubiquity")) && !p.profile.ents.keys().any(|k| k.contains("icloud-container-identifiers"));
    let one_id = !p.profile.wildcard();
    if o.fixes && (one_id || !map.is_empty() || cloud || (shared && !old_team.is_empty())) && p.support.join("RubyFix.dylib").exists() {
        let mut d = Dict::new(); d.insert("Groups".into(), P::Dictionary(map)); d.insert("OldTeam".into(), P::String(old_team)); d.insert("Team".into(), P::String(team.clone())); d.insert("NoCloud".into(), P::Boolean(cloud)); d.insert("Picker".into(), P::Boolean(one_id)); std::fs::copy(p.support.join("RubyFix.dylib"), app.join("Frameworks/RubyFix.dylib"))?; loads.insert(0, format!("{FW}/RubyFix.dylib"));
        for n in w.nested.iter().filter(|n| n.rel.ends_with(".appex") && !n.rel.starts_with("Watch")) { let ep = app.join(&n.rel).join("Info.plist"); if let Some(mut e) = read_plist_file(&ep) { e.insert("RubyStore".into(), P::Dictionary(d.clone())); std::fs::write(&ep, bin(&P::Dictionary(e)))?; } if let Some(mut h) = Head::open(&app.join(&n.rel).join(&n.exe)) { if h.add("@executable_path/../../Frameworks/RubyFix.dylib") { h.save()? } } }
        i.insert("RubyStore".into(), P::Dictionary(d));
    }
    if !loads.is_empty() { let mut h = Head::open(&app.join(&w.main.exe)).ok_or("This app's program could not be read.")?; for l in &loads { if !h.add(l) { if l.ends_with("RubyFix.dylib") { log!("No room for the compatibility fixes in this app"); continue } return Err(Oops::new("No room for tweaks", "This app's program has no space left to load anything extra, so tweaks cannot be added to it.").once()) } } h.save()?; }
    if std::fs::read_dir(app.join("Frameworks")).is_ok_and(|mut d| d.next().is_none()) { let _ = std::fs::remove_dir(app.join("Frameworks")); }

    let ver = s(&i, "CFBundleShortVersionString").to_string(); r.name = [s(&i, "CFBundleDisplayName"), s(&i, "CFBundleName"), &w.main.exe].into_iter().find(|x| !x.trim().is_empty()).unwrap_or("App").trim().into(); r.version = if ver.is_empty() { s(&i, "CFBundleVersion").into() } else { ver };
    std::fs::write(&ip, bin(&P::Dictionary(i)))?; std::fs::write(app.join("embedded.mobileprovision"), &p.profile.raw)?;
    let (e, lost) = cert::entitlements(&p.profile, &p.bundle, w.main.ents.as_ref(), !o.no_links); r.lost = lost; r.groups = strs(e.get(GROUPS)); r.ents.insert(String::new(), e);
    for n in &w.nested {
        let d = app.join(&n.rel); let ep = d.join("Info.plist"); let Some(mut e) = read_plist_file(&ep) else { continue }; let id = cert::nested_id(&old, &p.bundle, &n.bundle); e.insert("CFBundleIdentifier".into(), P::String(id.clone())); if !o.version.trim().is_empty() { e.insert("CFBundleShortVersionString".into(), P::String(o.version.trim().into())); }
        if e.contains_key("WKCompanionAppBundleIdentifier") { e.insert("WKCompanionAppBundleIdentifier".into(), P::String(p.bundle.clone())); }
        if let Some(x) = e.get_mut("NSExtension").and_then(|x| x.as_dictionary_mut()).and_then(|x| x.get_mut("NSExtensionAttributes")).and_then(|x| x.as_dictionary_mut()) { if x.contains_key("WKAppBundleIdentifier") { let c = cert::nested_id(&old, &p.bundle, s(x, "WKAppBundleIdentifier")); x.insert("WKAppBundleIdentifier".into(), P::String(c)); } }
        std::fs::write(&ep, bin(&P::Dictionary(e)))?; std::fs::write(d.join("embedded.mobileprovision"), &p.profile.raw)?; r.ents.insert(n.rel.clone(), cert::entitlements(&p.profile, &id, n.ents.as_ref(), !o.no_links).0); if n.rel.ends_with(".appex") { r.exts += 1 }
    }
    if !r.lost.is_empty() { log!("Not covered by this signer: {}", r.lost.join(", ")) } Ok(r)
}
/// Drops a translated name that would win over the new one.
fn local_name(p: &Path, _: &str) {
    let Ok(b) = std::fs::read(p) else { return }; if let Some(mut d) = read_plist(&b) { let a = d.remove("CFBundleDisplayName").is_some(); if d.remove("CFBundleName").is_some() || a { let _ = std::fs::write(p, bin(&P::Dictionary(d))); } return }
    let (t, wide) = match b.get(..2) { Some([0xff, 0xfe]) => (String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()), true), Some([0xfe, 0xff]) => (String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()), true), _ => (String::from_utf8_lossy(&b).into_owned(), false) };
    let k: String = t.lines().filter(|l| !l.contains("CFBundleDisplayName") && !l.contains("CFBundleName")).map(|l| format!("{l}\n")).collect(); if k.lines().count() != t.lines().count() { let _ = std::fs::write(p, if wide { let mut o = vec![0xff, 0xfe]; o.extend(k.encode_utf16().flat_map(|c| c.to_le_bytes())); o } else { k.into_bytes() }); }
}
fn relax(app: &Path, i: &mut Dict, v: &str) {
    if ver_cmp(s(i, "MinimumOSVersion"), v).is_gt() { i.insert("MinimumOSVersion".into(), P::String(v.into())); } let word = os_word(v);
    fn walk(d: &Path, v: &str, word: u32) { for e in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = e.path(); let Ok(m) = p.symlink_metadata() else { continue }; if m.is_dir() { let ip = p.join("Info.plist"); if matches!(p.extension().and_then(|x| x.to_str()), Some("framework" | "appex")) { if let Some(mut i) = read_plist_file(&ip) { if ver_cmp(s(&i, "MinimumOSVersion"), v).is_gt() { i.insert("MinimumOSVersion".into(), P::String(v.into())); let _ = std::fs::write(&ip, bin(&P::Dictionary(i))); } } } walk(&p, v, word) } else if m.is_file() && m.len() > 4096 && matches!(p.extension().and_then(|x| x.to_str()), None | Some("dylib")) { if let Some(mut h) = Head::open(&p) { h.set_min(word); let _ = h.save(); } } } }
    walk(app, v, word);
}
fn icon(app: &Path, i: &mut Dict, src: &Path) -> Option<Vec<u8>> {
    let b = std::fs::read(src).ok()?; let b = ipa::uncrush(&b).unwrap_or(b); let big = ipa::scale_icon(&b, 180)?; for (n, px) in [("60x60@2x", 120), ("60x60@3x", 180), ("76x76@2x~ipad", 152), ("83.5x83.5@2x~ipad", 167)] { std::fs::write(app.join(format!("RubyIcon{n}.png")), ipa::scale_icon(&b, px)?).ok()?; }
    let set = |f: &[&str]| { let mut p = Dict::new(); p.insert("CFBundleIconFiles".into(), arr(f.iter().map(|x| x.to_string()).collect())); let mut d = Dict::new(); d.insert("CFBundlePrimaryIcon".into(), P::Dictionary(p)); P::Dictionary(d) };
    for k in ["CFBundleIconFile", "CFBundleIconFiles", "CFBundleIconName", "CFBundleIconFiles~ipad"] { i.remove(k); } i.insert("CFBundleIcons".into(), set(&["RubyIcon60x60"])); i.insert("CFBundleIcons~ipad".into(), set(&["RubyIcon60x60", "RubyIcon76x76", "RubyIcon83.5x83.5"])); Some(big)
}
/// Points a tweak's links at what is in the app. True when it needs the hook library.
fn relink(app: &Path, lib: &Path, added: &[PathBuf]) -> Res<bool> {
    let Some(mut h) = Head::open(lib) else { return Err(Oops::new("This tweak does not fit", format!("{} has no 64-bit iPhone code in it.", lib.file_name().unwrap_or_default().to_string_lossy())).once()) }; if h.encrypted() { return Err(encrypted()) } let mut hook = false; let me = lib.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let fw = app.join("Frameworks"); let rel = |p: &Path| format!("{FW}/{}", p.strip_prefix(&fw).unwrap_or(p).to_string_lossy()); h.set_id(&rel(lib));
    for d in h.dylibs() {
        let base = d.name.rsplit('/').next().unwrap_or("").to_string(); let low = d.name.to_lowercase(); if base == me { continue }
        let to = if ["cydiasubstrate", "libsubstrate", "libhooker", "libellekit", "libblackjack", "libsubstitute", "/substitute"].iter().any(|x| low.contains(x)) { hook = true; format!("{FW}/RubyHook.dylib") }
            else if let Some(a) = added.iter().find(|a| a.file_name().is_some_and(|n| n.to_string_lossy() == base)) { rel(a) }
            else if d.name.starts_with("/System/") || (d.name.starts_with("/usr/lib/") && !low.contains("cephei") && !low.contains("libswift")) || d.name.starts_with("/usr/lib/swift/") { continue }
            else if fw.join(&base).exists() { format!("{FW}/{base}") } else if fw.join(format!("{base}.framework/{base}")).exists() { format!("{FW}/{base}.framework/{base}") }
            else if d.name.starts_with("@rpath/libswift") { format!("/usr/lib/swift/{base}") }
            else { return Err(Oops::new("This tweak needs another one", format!("{me} depends on {base}, which is not in its package. Add {base} as a tweak too.")).once()) };
        if d.name != to && !h.rename(&d.name, &to) { return Err(Oops::new("This tweak does not fit", format!("{me} has no room to be adjusted for use without a jailbreak.")).once()) }
    }
    h.save()?; Ok(hook)
}
