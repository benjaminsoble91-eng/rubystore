//! Certificates: opening a .p12, reading a provisioning profile, deciding what an app may ask for, and asking Apple
//! whether a certificate still stands.
use crate::{host, model::Signer, p12, p12::tlv, util::*};
use plist::Value as P;
use std::ffi::{CString, c_char};
use x509_cert::{Certificate, der::{Decode, Encode, asn1::ObjectIdentifier as Oid}};

unsafe extern "C" { fn rs_key_matches(key: *const c_char, cert: *const u8, n: usize) -> i32; fn rs_make_key_csr(name: *const c_char, key: *mut *mut c_char, csr: *mut *mut c_char) -> i32; fn rs_free(p: *mut std::ffi::c_void); fn sl_err() -> *const c_char; }
pub fn c_err() -> String { unsafe { std::ffi::CStr::from_ptr(sl_err()).to_string_lossy().into_owned() } }
pub fn key_matches(pem: &str, der: &[u8]) -> bool { let Ok(k) = CString::new(pem) else { return false }; unsafe { rs_key_matches(k.as_ptr(), der.as_ptr(), der.len()) == 1 } }
pub fn new_key(name: &str) -> Res<(String, String)> {
    let n = CString::new(name).unwrap(); let (mut k, mut c) = (std::ptr::null_mut(), std::ptr::null_mut());
    unsafe { if rs_make_key_csr(n.as_ptr(), &mut k, &mut c) != 0 { return oops(c_err()) } let t = |p: *mut c_char| { let s = std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned(); rs_free(p as _); s }; Ok((t(k), t(c))) }
}

/// A certificate with its private key.
#[derive(Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct Identity { pub der: String, pub key: String, #[serde(default)] pub serial: String, #[serde(default)] pub machine: String }
impl Identity { pub fn cert(&self) -> Vec<u8> { unb64(&self.der).unwrap_or_default() } pub fn sha(&self) -> String { hex(&sha256(&self.cert())) } }

#[derive(Clone, Default, Debug)]
pub struct Info { pub cn: String, pub team: String, pub org: String, pub expires: i64, pub serial: String, pub ocsp: Option<String> }
pub fn info(der: &[u8]) -> Option<Info> {
    let c = Certificate::from_der(der).ok()?; let t = &c.tbs_certificate; let mut i = Info::default();
    for rdn in t.subject.0.iter() { for a in rdn.0.iter() { let v = String::from_utf8_lossy(a.value.value()).into_owned(); match a.oid.to_string().as_str() { "2.5.4.3" => i.cn = v, "2.5.4.11" => i.team = v, "2.5.4.10" => i.org = v, _ => {} } } }
    i.expires = t.validity.not_after.to_unix_duration().as_secs() as i64; i.serial = hex(t.serial_number.as_bytes()).trim_start_matches('0').to_uppercase();
    for e in t.extensions.iter().flatten() { if e.extn_id == Oid::new_unwrap("1.3.6.1.5.5.7.1.1") { let b = e.extn_value.as_bytes(); if let Some(p) = find(b, &[0x2b, 6, 1, 5, 5, 7, 0x30, 1, 0x86]) { let n = *b.get(p + 9)? as usize; i.ocsp = b.get(p + 10..p + 10 + n).map(|x| String::from_utf8_lossy(x).into_owned()); } } }
    Some(i)
}

pub fn pem(label: &str, der: &[u8]) -> String { let b = b64(der); let mut o = format!("-----BEGIN {label}-----\n"); for l in b.as_bytes().chunks(64) { o.push_str(std::str::from_utf8(l).unwrap()); o.push('\n'); } o + &format!("-----END {label}-----\n") }

pub enum P12 { Open(Identity), WrongPassword, Bad(String) }
pub fn open_p12(b: &[u8], pw: &str) -> P12 {
    let o = match p12::open(b, pw) { Ok(o) => o, Err(p12::Fail::Password) => return P12::WrongPassword, Err(p12::Fail::Broken(w)) => return P12::Bad(format!("This .p12 could not be read: {w}.")) };
    if o.keys.is_empty() { return P12::Bad("This .p12 has no private key in it, so it cannot sign anything. Export it again together with its key.".into()) }
    for k in &o.keys { let k = pem("PRIVATE KEY", k); for c in &o.certs { if key_matches(&k, c) { let i = info(c).unwrap_or_default(); return P12::Open(Identity { der: b64(c), key: k, serial: i.serial, machine: String::new() }) } } }
    P12::Bad(if o.certs.is_empty() { "This .p12 has a key but no certificate in it." } else { "The certificate and the key in this .p12 do not belong together." }.into())
}
pub fn make_p12(id: &Identity, pw: &str, name: &str) -> Res<Vec<u8>> { let k = pkcs8(&id.key).ok_or("The signing key could not be read.")?; Ok(p12::make(&k, &id.cert(), pw, name)) }
/// PKCS#8 DER from a PEM key, whichever way it was written.
fn pkcs8(p: &str) -> Option<Vec<u8>> {
    let body = unb64(&p.lines().filter(|l| !l.starts_with("-----")).collect::<String>())?; if p.contains("BEGIN PRIVATE KEY") { return Some(body) }
    let tl = |tag: u8, c: &[u8]| { let mut o = vec![tag]; let n = c.len(); if n < 128 { o.push(n as u8) } else if n < 256 { o.extend([0x81, n as u8]) } else { o.extend([0x82, (n >> 8) as u8, n as u8]) } o.extend_from_slice(c); o };
    let mut inner = vec![2, 1, 0]; inner.extend([0x30, 0x0d, 6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1, 5, 0]); inner.extend(tl(4, &body)); Some(tl(0x30, &inner))
}

// ---- provisioning profiles ----
/// Device IDs are written with and without the dash, in either case.
fn same_phone(a: &str, b: &str) -> bool { let n = |x: &str| x.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect::<String>(); !a.trim().is_empty() && n(a) == n(b) }
/// Certificates often come with several profiles, old ones among them. Takes the one that is for this certificate and this iPhone, then the one that lasts longest.
pub fn best(all: &[Vec<u8>], der: &[u8], udid: &str) -> Option<Profile> { all.iter().filter_map(|b| Profile::parse(b)).filter(|p| p.has_cert(der)).max_by_key(|p| (if p.all || (!udid.is_empty() && p.covers(udid)) || p.shared() { 2 } else if p.outside(udid) { 0 } else { 1 }, p.expires)) }
pub static HERE: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
#[derive(Clone, Debug, Default)]
pub struct Profile { pub raw: Vec<u8>, pub d: Dict, pub name: String, pub uuid: String, pub team: String, pub team_name: String, pub app_id: String, pub expires: i64, pub all: bool, pub devices: Vec<String>, pub certs: Vec<Vec<u8>>, pub ents: Dict }
impl Profile {
    pub fn parse(b: &[u8]) -> Option<Profile> {
        let a = find(b, b"<?xml").or_else(|| find(b, b"<plist"))?; let e = a + find(&b[a..], b"</plist>")? + 8; let d = read_plist(&b[a..e])?; let ents = d.get("Entitlements")?.as_dictionary()?.clone();
        let app_id = s(&ents, "application-identifier").to_string(); let team = strs(d.get("TeamIdentifier")).into_iter().next().unwrap_or_else(|| app_id.split('.').next().unwrap_or("").into()); if team.is_empty() || app_id.is_empty() { return None }
        Some(Profile { raw: b.to_vec(), name: s(&d, "Name").into(), uuid: s(&d, "UUID").into(), team_name: s(&d, "TeamName").into(), expires: d.get("ExpirationDate").map(plist_time).unwrap_or(0), all: d.get("ProvisionsAllDevices").and_then(|v| v.as_boolean()).unwrap_or(false), devices: strs(d.get("ProvisionedDevices")), certs: d.get("DeveloperCertificates").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_data().map(|x| x.to_vec())).collect()).unwrap_or_default(), team, app_id, ents, d })
    }
    pub fn wildcard(&self) -> bool { self.app_id.ends_with('*') }
    pub fn pattern(&self) -> &str { self.app_id.split_once('.').map(|x| x.1).unwrap_or("*") }
    pub fn debug(&self) -> bool { self.ents.get("get-task-allow").and_then(|v| v.as_boolean()).unwrap_or(false) }
    pub fn kind(&self) -> &'static str { if self.all { "Enterprise certificate" } else if !self.devices.is_empty() { if self.debug() { "Development certificate" } else { "Ad hoc certificate" } } else { "App Store certificate" } }
    pub fn covers(&self, udid: &str) -> bool { self.all || self.devices.iter().any(|d| same_phone(d, udid)) }
    /// Lists a phone that RubyStore's own profile lists too.
    pub fn shared(&self) -> bool { HERE.get().is_some_and(|h| h.iter().any(|d| self.covers(d))) }
    /// As far as RubyStore can tell, not for this iPhone.
    pub fn outside(&self, udid: &str) -> bool { if !udid.is_empty() { !self.covers(udid) && !self.shared() } else { self.elsewhere() } }
    /// Looks to be for other phones: this app runs here, so this iPhone is one its own profile lists; if none of those is in this one, neither is this iPhone.
    pub fn elsewhere(&self) -> bool { !self.all && HERE.get().is_some_and(|h| !h.is_empty() && !h.iter().any(|d| self.covers(d))) }
    pub fn has_cert(&self, der: &[u8]) -> bool { self.certs.iter().any(|c| c == der) }
    /// What apps signed with it may use, in words.
    pub fn grants(&self) -> Vec<String> {
        const T: [(&str, &str); 22] = [("aps-environment", "Push notifications"), ("com.apple.security.application-groups", "App groups"), ("com.apple.developer.networking.networkextension", "Network extensions"), ("com.apple.developer.networking.vpn.api", "VPN settings"), ("com.apple.developer.kernel.increased-memory-limit", "More memory"), ("com.apple.developer.kernel.extended-virtual-addressing", "Extended addressing"), ("com.apple.developer.icloud-container-identifiers", "iCloud"), ("com.apple.developer.healthkit", "Health"), ("com.apple.developer.homekit", "Home"), ("com.apple.developer.siri", "Siri"), ("com.apple.developer.associated-domains", "Web links"), ("com.apple.developer.networking.wifi-info", "Wi-Fi details"), ("com.apple.developer.networking.multicast", "Multicast"), ("com.apple.developer.nfc.readersession.formats", "NFC"), ("com.apple.developer.in-app-payments", "Apple Pay"), ("com.apple.developer.carplay-audio", "CarPlay"), ("com.apple.external-accessory.wireless-configuration", "Accessories"), ("com.apple.developer.usernotifications.time-sensitive", "Time-sensitive alerts"), ("com.apple.developer.usernotifications.critical-alerts", "Critical alerts"), ("inter-app-audio", "Inter-app audio"), ("com.apple.developer.game-center", "Game Center"), ("com.apple.developer.family-controls", "Screen Time")];
        T.iter().filter(|(k, _)| match self.ents.get(k) { Some(P::Boolean(b)) => *b, Some(P::Array(a)) => !a.is_empty(), Some(_) => true, None => false }).map(|(_, n)| n.to_string()).collect()
    }
}

fn pat(p: &str, v: &str) -> bool { p == v || p == "*" || p.strip_suffix('*').is_some_and(|x| v.starts_with(x)) }
/// The entitlements an app is signed with: what it asked for, limited to what the profile grants, under the new team.
/// `asked` None (nothing to go by): everything the profile has. `extra`: allowed even if the app did not ask.
pub fn entitlements(prof: &Profile, bundle: &str, asked: Option<&Dict>, links: bool) -> (Dict, Vec<String>) {
    let team = &prof.team; let (mut out, mut lost) = (Dict::new(), vec![]);
    let id = if prof.wildcard() { format!("{team}.{bundle}") } else { prof.app_id.clone() };
    out.insert("application-identifier".into(), P::String(id.clone()));
    for k in ["com.apple.developer.team-identifier", "get-task-allow", "beta-reports-active"] { if let Some(v) = prof.ents.get(k) { out.insert(k.into(), v.clone()); } }
    let given = strs(prof.ents.get("keychain-access-groups")); let any = given.iter().any(|g| g.ends_with('*'));
    let mut kc: Vec<String> = if any { vec![id] } else { given.clone() };
    if any { if let Some(a) = asked { for g in strs(a.get("keychain-access-groups")) { let rest = g.split_once('.').filter(|(t, _)| t.len() == 10 && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())).map(|x| x.1).unwrap_or(""); let n = format!("{team}.{rest}"); if !rest.is_empty() && !rest.contains('*') && !kc.contains(&n) { kc.push(n) } } } }
    for g in &given { if !g.ends_with('*') && !kc.contains(g) { kc.push(g.clone()) } }
    if !kc.is_empty() { out.insert("keychain-access-groups".into(), arr(kc)); }
    let done = ["application-identifier", "com.apple.developer.team-identifier", "get-task-allow", "beta-reports-active", "keychain-access-groups"];
    for (k, pv) in prof.ents.iter() {
        if done.contains(&k.as_str()) || (!links && k == "com.apple.developer.associated-domains") { continue }
        // App groups are matched by meaning, not text: the profile's own are what the app is given.
        if k == "com.apple.security.application-groups" { let g = strs(Some(pv)); if !g.is_empty() && asked.is_none_or(|a| a.contains_key(k)) { out.insert(k.clone(), arr(g)); } continue }
        let Some(a) = asked else { if !has_star(pv) { out.insert(k.clone(), pv.clone()); } continue };
        let Some(rv) = a.get(k) else { if k.starts_with("com.apple.developer.kernel.") { out.insert(k.clone(), pv.clone()); } continue };
        let v = match (pv, rv) {
            (P::Array(p), P::Array(r)) => { let ok: Vec<P> = r.iter().filter(|x| x.as_string().is_some_and(|x| p.iter().any(|q| q.as_string().is_some_and(|q| pat(q, x))))).cloned().collect(); if ok.is_empty() { if has_star(pv) { None } else { Some(pv.clone()) } } else { Some(P::Array(ok)) } }
            (P::String(p), P::Array(r)) => { let ok: Vec<P> = r.iter().filter(|x| x.as_string().is_some_and(|x| pat(p, x))).cloned().collect(); (!ok.is_empty()).then_some(P::Array(ok)) }
            (P::Array(p), P::String(r)) => p.iter().any(|q| q.as_string().is_some_and(|q| pat(q, r))).then(|| rv.clone()),
            (P::String(p), P::String(r)) => Some(if pat(p, r) { rv.clone() } else if p.contains('*') { continue } else { pv.clone() }),
            _ => Some(pv.clone()),
        };
        if let Some(v) = v { out.insert(k.clone(), v); }
    }
    if let Some(a) = asked { for (k, v) in a.iter() { if !out.contains_key(k) && !done.contains(&k.as_str()) && v.as_boolean() != Some(false) { lost.push(k.clone()) } } }
    (out, lost)
}
fn has_star(v: &P) -> bool { match v { P::String(x) => x.contains('*'), P::Array(a) => a.iter().any(has_star), _ => false } }

/// The bundle ID an app gets: its own with the team added, so it never collides with the App Store copy.
pub fn bundle_id(orig: &str, wanted: &str, team: &str, prof: Option<&Profile>, taken: &[String]) -> String {
    let base = if wanted.is_empty() { orig } else { wanted }; let cert = prof.is_some();
    let (pre, wild) = match prof { Some(p) if p.wildcard() => (p.pattern().trim_end_matches('*').to_string(), true), Some(_) => (String::new(), false), None => (String::new(), true) }; let _ = wild;
    let mk = |b: &str| -> String { if !pre.is_empty() { if b.starts_with(&pre) { b.into() } else { format!("{pre}{b}") } } else if b.ends_with(team) || (cert && !wanted.is_empty()) { b.into() } else { format!("{b}.{team}") } };
    let first = mk(base); if !taken.contains(&first) { return first }
    (2..100).map(|k| mk(&format!("{base}.copy{k}"))).find(|x| !taken.contains(x)).unwrap_or(first)
}
/// Extensions must live under their app's ID: "old.Widget" becomes "new.Widget".
pub fn nested_id(old: &str, new: &str, cur: &str) -> String {
    if cur.is_empty() { return new.into() } if cur.strip_prefix(new).is_some_and(|r| r.starts_with('.')) { return cur.into() }
    if let Some(r) = cur.strip_prefix(old).filter(|r| r.starts_with('.')) { return format!("{new}{r}") } format!("{new}.{}", cur.rsplit('.').next().unwrap_or(cur))
}

/// Fills in a signer from a certificate and its profile.
pub fn describe(sg: &mut Signer, id: &Identity, p: &Profile, udid: &str) {
    let i = info(&id.cert()).unwrap_or_default(); sg.kind = "cert".into(); sg.team = if p.team_name.is_empty() { i.org.clone() } else { p.team_name.clone() }; sg.team_id = p.team.clone();
    sg.title = if sg.team.is_empty() { i.cn.split(':').next_back().unwrap_or("Certificate").trim().into() } else { sg.team.clone() }; sg.sort = p.kind().into(); sg.app_id = p.pattern().into(); sg.devices = p.devices.len(); sg.expires = if p.expires > 0 { p.expires.min(i.expires) } else { i.expires }; sg.grants = p.grants(); sg.debug = p.debug(); sg.serial = i.serial;
    if sg.status != "revoked" { sg.status = if sg.expires < now() { "expired" } else if p.outside(udid) { "device" } else { "valid" }.into(); }
}

// ---- is it still good? ----
#[derive(Debug, PartialEq, Clone, Copy)] pub enum Health { Good, Revoked, Unknown }
/// Asks Apple's OCSP responder.
pub async fn health(der: &[u8]) -> Health {
    let Some(q) = ocsp_request(der) else { return Health::Unknown }; let url = info(der).and_then(|i| i.ocsp).unwrap_or_else(|| "http://ocsp.apple.com/ocsp03-wwdrg3".into());
    let r = host::http(host::Req { method: "POST", url, headers: vec![("Content-Type".into(), "application/ocsp-request".into())], body: q.0, secs: 15, no_redirect: false }).await;
    match r { Ok(r) if r.ok() => read_ocsp(&r.body, &q.1), Ok(r) => { log!("Apple's certificate check answered HTTP {}", r.status); Health::Unknown } Err(e) => { log!("Apple's certificate check: {e}"); Health::Unknown } }
}
fn ocsp_request(der: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    use sha1::{Digest, Sha1}; let c = Certificate::from_der(der).ok()?; let t = &c.tbs_certificate; let name = t.issuer.to_der().ok()?; let ik = issuer_key(&name)?;
    let sn = tlv(2, t.serial_number.as_bytes()); let alg = [0x30, 9, 6, 5, 0x2b, 0x0e, 3, 2, 0x1a, 5, 0];
    let mut id = alg.to_vec(); id.extend(tlv(4, &Sha1::digest(&name))); id.extend(tlv(4, &Sha1::digest(&ik))); id.extend(&sn);
    let cid = tlv(0x30, &id); Some((tlv(0x30, &tlv(0x30, &tlv(0x30, &tlv(0x30, &cid)))), cid))
}
fn issuer_key(name: &[u8]) -> Option<Vec<u8>> { apple_certs().iter().find(|c| c.tbs_certificate.subject.to_der().ok().as_deref() == Some(name)).and_then(|c| c.tbs_certificate.subject_public_key_info.subject_public_key.as_bytes().map(|b| b.to_vec())) }
pub fn apple_certs() -> Vec<Certificate> {
    let src = include_str!("../../csign/apple_certs.h").replace("\\n", "\n"); let mut o = vec![];
    for p in src.split("-----BEGIN CERTIFICATE-----").skip(1) { if let Some(b) = p.split("-----END").next().and_then(unb64) { if let Ok(c) = Certificate::from_der(&b) { o.push(c) } } } o
}
fn read_ocsp(b: &[u8], cid: &[u8]) -> Health {   // the status tag right after our certificate's ID: [0] good, [1] revoked, [2] unknown
    if b.len() < 5 || find(&b[..b.len().min(16)], &[0x0a, 1, 0]).is_none() { return Health::Unknown }
    // Responders may leave out the NULL after the hash name, so match on the parts after it.
    let tail = &cid[cid.iter().position(|x| *x == 0x1a).map(|p| p + 3).unwrap_or(0)..]; let Some(p) = find(b, tail) else { return Health::Unknown };
    match b.get(p + tail.len()) { Some(0x80) => Health::Good, Some(0xa1) => Health::Revoked, _ => Health::Unknown }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn d(x: &str) -> Dict { read_plist(format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>{x}</dict></plist>").as_bytes()).unwrap() }
    fn prof(ents: &str) -> Profile { let e = d(ents); Profile { team: "TEAM123456".into(), app_id: s(&e, "application-identifier").into(), ents: e, ..Default::default() } }
    #[test] fn ids() {
        assert_eq!(bundle_id("com.a.b", "", "TEAM123456", None, &[]), "com.a.b.TEAM123456"); assert_eq!(bundle_id("com.a.b", "", "TEAM123456", None, &["com.a.b.TEAM123456".into()]), "com.a.b.copy2.TEAM123456");
        assert_eq!(nested_id("com.a.b", "com.a.b.T", "com.a.b.Widget"), "com.a.b.T.Widget"); assert_eq!(nested_id("com.a.b", "x.y", "com.other.Share"), "x.y.Share");
        let w = prof("<key>application-identifier</key><string>TEAM123456.*</string>"); assert_eq!(bundle_id("com.a.b", "com.a.b", "TEAM123456", Some(&w), &[]), "com.a.b"); assert_eq!(bundle_id("com.a.b", "", "TEAM123456", Some(&w), &[]), "com.a.b.TEAM123456");
    }
    #[test] fn ents() {
        let p = prof("<key>application-identifier</key><string>TEAM123456.*</string><key>keychain-access-groups</key><array><string>TEAM123456.*</string><string>com.apple.token</string></array><key>get-task-allow</key><false/><key>com.apple.developer.networking.networkextension</key><array><string>packet-tunnel-provider</string><string>app-proxy-provider</string></array><key>com.apple.developer.associated-domains</key><string>*</string><key>aps-environment</key><string>production</string>");
        let a = d("<key>keychain-access-groups</key><array><string>ABCDE12345.shared</string></array><key>com.apple.developer.networking.networkextension</key><array><string>packet-tunnel-provider</string></array><key>com.apple.developer.associated-domains</key><array><string>applinks:a.com</string></array><key>aps-environment</key><string>development</string><key>com.apple.developer.healthkit</key><true/>");
        let (e, lost) = entitlements(&p, "com.a.b", Some(&a), true); assert_eq!(s(&e, "application-identifier"), "TEAM123456.com.a.b"); assert_eq!(strs(e.get("keychain-access-groups")), ["TEAM123456.com.a.b", "TEAM123456.shared", "com.apple.token"]);
        assert_eq!(strs(e.get("com.apple.developer.networking.networkextension")), ["packet-tunnel-provider"]); assert_eq!(strs(e.get("com.apple.developer.associated-domains")), ["applinks:a.com"]); assert_eq!(s(&e, "aps-environment"), "production"); assert_eq!(lost, ["com.apple.developer.healthkit"]);
        assert!(!entitlements(&p, "com.a.b", Some(&a), false).0.contains_key("com.apple.developer.associated-domains")); let all = entitlements(&p, "x", None, true).0; assert!(!all.contains_key("com.apple.developer.associated-domains") && all.contains_key("aps-environment"));
    }
    #[test] fn certs() { assert_eq!(apple_certs().len(), 10); }
}
