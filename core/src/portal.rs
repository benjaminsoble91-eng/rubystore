//! Apple's developer services: the team, this iPhone, the signing certificate, App IDs, app groups and profiles.
use crate::{cert::{self, Identity, Profile}, gsa::{Account, Fail, Gs}, host::{self, Req}, util::*};
use plist::Value as P;
use serde_json::{Value, json};
use std::time::Duration;

pub struct Apple { pub gs: Gs, pub acc: Account, pub signer: String }
#[derive(Clone, Debug, Default)] pub struct Team { pub id: String, pub name: String, pub free: bool }
#[derive(Clone, Debug, Default)] pub struct AppId { pub id: String, pub bundle: String, pub name: String, pub expires: i64, pub features: Dict }
#[derive(Clone, Debug, Default)] pub struct DevCert { pub serial: String, pub machine: String, pub machine_id: String, pub name: String, pub der: Vec<u8>, pub expires: i64 }

fn list(d: &Dict, k: &str) -> Vec<Dict> { d.get(k).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_dictionary().cloned()).collect()).unwrap_or_default() }
fn when(v: Option<&P>) -> i64 { match v { Some(P::Date(_)) => plist_time(v.unwrap()), Some(P::String(x)) => parse_date(x), _ => 0 } }
pub fn login_again(why: &str) -> Oops { Oops::new("Sign in again", if why.is_empty() { "Apple ended this sign-in, which happens now and then." } else { why }).kind(Kind::Login) }
/// Apple takes letters, digits and spaces in names.
fn clean(n: &str) -> String { let t: String = n.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect(); let t = t.split_whitespace().collect::<Vec<_>>().join(" "); if t.is_empty() { "RubyStore App".into() } else { t.chars().take(50).collect() } }

impl Apple {
    async fn headers(&self) -> Res<Vec<(String, String)>> {
        let h = self.gs.portal_heads().await.map_err(|e| match e { Fail::Lost(..) => login_again("The saved sign-in no longer works."), e => e.oops() })?;
        let mut v = self.gs.base(false); v.extend(h.pairs()); v.push(("X-Apple-GS-Token".into(), self.acc.token.clone())); v.push(("X-Apple-I-Identity-Id".into(), self.acc.adsid.clone())); Ok(v)
    }
    async fn call(&self, act: &str, team: &str, body: Vec<(&str, P)>) -> Res<Dict> {
        let url = format!("https://developerservices2.apple.com/services/QH65B2/{}{act}.action?clientId=XABBG36SBA", if act == "listTeams" { "" } else { "ios/" }); let mut d = Dict::new();
        for (k, v) in [("clientId", "XABBG36SBA"), ("protocolVersion", "QH65B2")] { d.insert(k.into(), P::String(v.into())); } d.insert("requestId".into(), P::String(uuid())); d.insert("userLocale".into(), arr(vec!["en_US".into()])); if !team.is_empty() { d.insert("teamId".into(), P::String(team.into())); }
        for (k, v) in body { d.insert(k.into(), v); }
        let reads = act.starts_with("list") || act.starts_with("download"); let mut wait = if reads { vec![5u64, 2] } else { vec![] };
        loop {
            let r = host::http(Req { method: "POST", url: url.clone(), headers: self.headers().await?, body: dict_xml(&d), secs: 60, no_redirect: false }).await;
            let r = match r { Ok(r) => r, Err(e) => { if let (false, Some(w)) = (e.offline, wait.pop()) { tokio::time::sleep(Duration::from_secs(w)).await; continue } return Err(e.into()) } };
            let Some(a) = read_plist(&r.body) else {
                if r.status >= 500 { if let Some(w) = wait.pop() { tokio::time::sleep(Duration::from_secs(w)).await; continue } }
                if r.status == 401 { return Err(login_again("")) } return Err(Oops::new("Apple did not answer properly", format!("Its developer service answered HTTP {} to {act}. Try again in a moment.", r.status)).kind(Kind::Net))
            };
            let c = a.get("resultCode").and_then(|v| v.as_signed_integer()).unwrap_or(0); if c == 0 { return Ok(a) }
            let w = [s(&a, "userString"), s(&a, "resultString")].into_iter().find(|x| !x.is_empty()).unwrap_or("refused").to_string(); log!("Apple: {act}: {c} {w}");
            return Err(match c { 1100 => login_again(""), 7460 => Oops::new("Apple's certificate limit", w).kind(Kind::CertFull), 9120 | 9223 | 9400 => Oops::new("No App IDs left this week", w).kind(Kind::AppIds), 1200 | 7001 | 35 if w.to_lowercase().contains("agreement") => Oops::new("Apple has new terms", "Sign in at developer.apple.com with this Apple ID and accept the agreement there, then try again.").fix("url", "https://developer.apple.com/account", "Open the website"), _ if w.to_lowercase().contains("maximum app id") || w.to_lowercase().contains("maximum number of app") => Oops::new("No App IDs left this week", w).kind(Kind::AppIds), _ if w.to_lowercase().contains("maximum") && act.contains("CSR") => Oops::new("Apple's certificate limit", w).kind(Kind::CertFull), _ => Oops::new("Apple said no", format!("{w} ({c})")) });
        }
    }
    pub async fn team(&self) -> Res<Team> {
        let r = self.call("listTeams", "", vec![]).await?; let mut v: Vec<Team> = list(&r, "teams").iter().map(|t| {
            let m: Vec<String> = list(t, "memberships").iter().map(|m| s(m, "name").to_lowercase()).collect(); let paid = matches!(s(t, "type"), "Company/Organization" | "In-House") || !(m.is_empty() || m.len() == 1 && m[0].contains("free"));
            Team { id: s(t, "teamId").into(), name: s(t, "name").into(), free: !paid } }).collect();
        v.sort_by_key(|t| t.free); v.into_iter().next().ok_or_else(|| Oops::new("This Apple ID has no team", "Sign in once at developer.apple.com with it (it is free) and accept the agreement, then try again.").fix("url", "https://developer.apple.com/account", "Open the website").kind(Kind::Team))
    }
    pub async fn register(&self, team: &str, udid: &str, name: &str) -> Res<()> {
        let n = |x: &str| x.replace('-', "").to_lowercase(); if list(&self.call("listDevices", team, vec![]).await?, "devices").iter().any(|d| n(s(d, "deviceNumber")) == n(udid)) { return Ok(()) }
        log!("Registering this iPhone with Apple"); self.call("addDevice", team, vec![("deviceNumber", P::String(udid.into())), ("name", P::String(clean(if name.is_empty() { "iPhone" } else { name })))]).await.map(|_| ())
    }
    pub async fn certs(&self, team: &str) -> Res<Vec<DevCert>> { Ok(list(&self.call("listAllDevelopmentCerts", team, vec![]).await?, "certificates").iter().map(|c| DevCert { serial: [s(c, "serialNumber"), s(c, "serialNum")].into_iter().find(|x| !x.is_empty()).unwrap_or("").into(), machine: s(c, "machineName").into(), machine_id: s(c, "machineId").into(), name: s(c, "name").into(), der: c.get("certContent").and_then(|v| v.as_data()).map(|v| v.to_vec()).unwrap_or_default(), expires: when(c.get("expirationDate")) }).collect()) }
    pub async fn revoke(&self, team: &str, serial: &str) -> Res<()> { log!("Revoking certificate {serial}"); self.call("revokeDevelopmentCert", team, vec![("serialNumber", P::String(serial.into()))]).await.map(|_| ()) }
    /// The certificate RubyStore signs with, while Apple still lists it; else a new one. `Kind::CertFull` when the team has no room.
    pub async fn identity(&self, team: &str) -> Res<Identity> {
        let k = format!("cert.{team}"); let have = self.certs(team).await?;
        if let Some(i) = host::secret_json::<Identity>(&k).await { if have.iter().any(|c| c.der == i.cert() || (c.der.is_empty() && c.serial.trim_start_matches('0').eq_ignore_ascii_case(&i.serial))) { return Ok(i) } log!("Apple no longer lists this certificate; making a new one"); }
        let (key, csr) = cert::new_key("RubyStore")?; let machine = uuid();
        self.call("submitDevelopmentCSR", team, vec![("csrContent", P::String(csr)), ("machineId", P::String(machine.clone())), ("machineName", P::String("RubyStore".into()))]).await?;
        for wait in [0u64, 2, 4] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            if let Some(c) = self.certs(team).await?.into_iter().find(|c| cert::key_matches(&key, &c.der)) { let i = Identity { der: b64(&c.der), key, serial: cert::info(&c.der).map(|i| i.serial).unwrap_or(c.serial), machine }; host::set_secret_json(&k, &i).await?; log!("Apple issued a new signing certificate"); return Ok(i) }
        }
        Err(Oops::new("Apple is still making the certificate", "It was issued but is not listed yet. Try again in a minute."))
    }
    pub async fn app_ids(&self, team: &str) -> Res<Vec<AppId>> { Ok(list(&self.call("listAppIds", team, vec![]).await?, "appIds").iter().map(app_id).collect()) }
    pub async fn add_app_id(&self, team: &str, bundle: &str, name: &str) -> Res<AppId> { log!("New App ID {bundle}"); let r = self.call("addAppId", team, vec![("identifier", P::String(bundle.into())), ("name", P::String(clean(name)))]).await?; r.get("appId").and_then(|a| a.as_dictionary()).map(app_id).ok_or_else(|| "Apple did not create the App ID.".into()) }
    pub async fn profile(&self, team: &str, id: &str) -> Res<Profile> {
        let r = self.call("downloadTeamProvisioningProfile", team, vec![("appIdId", P::String(id.into()))]).await?;
        r.get("provisioningProfile").and_then(|p| p.as_dictionary()).and_then(|p| p.get("encodedProfile")).and_then(|v| v.as_data()).and_then(Profile::parse).ok_or_else(|| "Apple sent no usable profile.".into())
    }
    /// Gives an App ID the app's groups (under our team). Quietly does without when Apple says no: apps mostly cope.
    pub async fn groups(&self, team: &str, a: &AppId, want: &[String]) -> Vec<String> {
        if want.is_empty() { return vec![] } let have = match self.call("listApplicationGroups", team, vec![]).await { Ok(r) => list(&r, "applicationGroupList"), Err(e) => { log!("App groups: {e}"); return vec![] } }; let (mut ids, mut out) = (vec![], vec![]);
        for g in want {
            let n = format!("{g}.{team}"); let mut id = have.iter().find(|x| s(x, "identifier") == n).map(|x| s(x, "applicationGroup").to_string()).unwrap_or_default();
            if id.is_empty() { match self.call("addApplicationGroup", team, vec![("identifier", P::String(n.clone())), ("name", P::String(clean(&format!("RubyStore {g}"))))]).await { Ok(r) => id = r.get("applicationGroup").and_then(|x| x.as_dictionary()).map(|x| s(x, "applicationGroup").to_string()).unwrap_or_default(), Err(e) => log!("App group {n}: {e}") } }
            if !id.is_empty() { ids.push(id); out.push(n) }
        }
        if ids.is_empty() { return vec![] }
        if a.features.get("APG3427HIY").and_then(|v| v.as_boolean()) != Some(true) { if let Err(e) = self.call("updateAppId", team, vec![("appIdId", P::String(a.id.clone())), ("APG3427HIY", P::Boolean(true))]).await { if !self.capabilities(team, a, &["APP_GROUPS"]).await { log!("App groups are not available here: {e}"); return vec![] } } }
        match self.call("assignApplicationGroupToAppId", team, vec![("appIdId", P::String(a.id.clone())), ("applicationGroups", arr(ids))]).await { Ok(_) => out, Err(e) => { log!("App groups: {e}"); vec![] } }
    }
    pub async fn capabilities(&self, team: &str, a: &AppId, names: &[&str]) -> bool {
        let Ok(mut h) = self.headers().await else { return false }; h.retain(|(k, _)| k != "Content-Type" && k != "Accept"); for k in ["Content-Type", "Accept"] { h.push((k.into(), "application/vnd.api+json".into())) }
        let caps: Vec<Value> = names.iter().map(|n| json!({ "type": "bundleIdCapabilities", "attributes": { "settings": [], "enabled": true }, "relationships": { "capability": { "data": { "id": n, "type": "capabilities" } } } })).collect();
        let body = json!({ "data": { "type": "bundleIds", "id": a.id, "attributes": { "hasExclusiveManagedCapabilities": false, "teamId": team, "bundleType": "bundle", "identifier": a.bundle, "seedId": team, "name": a.name }, "relationships": { "bundleIdCapabilities": { "data": caps } } } });
        match host::http(Req { method: "PATCH", url: format!("https://developerservices2.apple.com/services/v1/bundleIds/{}", a.id), headers: h, body: body.to_string().into_bytes(), secs: 45, no_redirect: false }).await { Ok(r) => { log!("Capabilities {} for {}: {}", names.join(", "), a.bundle, r.status); r.ok() } Err(e) => { log!("Capabilities: {e}"); false } }
    }
    /// More memory for apps that ask for it. Free teams get the memory limit but not extended addressing.
    pub async fn memory(&self, team: &str, a: &AppId) { if !self.capabilities(team, a, &["INCREASED_MEMORY_LIMIT", "EXTENDED_VIRTUAL_ADDRESSING"]).await { self.capabilities(team, a, &["INCREASED_MEMORY_LIMIT"]).await; } }
}
fn app_id(d: &Dict) -> AppId { AppId { id: s(d, "appIdId").into(), bundle: s(d, "identifier").into(), name: s(d, "name").into(), expires: when(d.get("expirationDate")), features: d.get("features").and_then(|f| f.as_dictionary()).cloned().unwrap_or_default() } }

/// Capability names on Apple's side for what paid teams' apps may ask for.
pub fn paid_capabilities(ents: &Dict) -> Vec<&'static str> {
    const M: [(&str, &str); 17] = [("aps-environment", "PUSH_NOTIFICATIONS"), ("com.apple.developer.networking.networkextension", "NETWORK_EXTENSIONS"), ("com.apple.developer.networking.vpn.api", "PERSONAL_VPN"), ("com.apple.developer.healthkit", "HEALTHKIT"), ("com.apple.developer.homekit", "HOMEKIT"), ("com.apple.developer.siri", "SIRIKIT"), ("com.apple.developer.networking.wifi-info", "ACCESS_WIFI_INFORMATION"), ("com.apple.developer.networking.multipath", "MULTIPATH"), ("com.apple.developer.networking.HotspotConfiguration", "HOT_SPOT"), ("com.apple.developer.nfc.readersession.formats", "NFC_TAG_READING"), ("com.apple.developer.associated-domains", "ASSOCIATED_DOMAINS"), ("com.apple.developer.default-data-protection", "DATA_PROTECTION"), ("com.apple.developer.game-center", "GAME_CENTER"), ("inter-app-audio", "INTER_APP_AUDIO"), ("com.apple.external-accessory.wireless-configuration", "WIRELESS_ACCESSORY_CONFIGURATION"), ("com.apple.developer.ClassKit-environment", "CLASSKIT"), ("com.apple.developer.applesignin", "APPLE_ID_AUTH")];
    M.iter().filter(|(k, _)| ents.contains_key(k)).map(|(_, v)| *v).collect()
}
pub fn wants_memory(e: &Dict) -> bool { e.contains_key("com.apple.developer.kernel.increased-memory-limit") || e.contains_key("com.apple.developer.kernel.extended-virtual-addressing") }
