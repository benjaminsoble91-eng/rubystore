//! Everything RubyStore remembers (no secrets: those live in the keychain), and how the screens see it.
use crate::util::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Signer {
    pub id: String, pub kind: String, pub title: String, pub team: String, pub team_id: String, pub status: String, pub added: i64,
    #[serde(skip_serializing_if = "Option::is_none")] pub free: Option<bool>,
    // certificates
    #[serde(rename = "type")] pub sort: String, pub app_id: String, pub devices: usize, pub expires: i64, pub checked: i64, pub grants: Vec<String>, pub debug: bool, pub serial: String,
}
impl Signer { pub fn apple(&self) -> bool { self.kind == "apple" } pub fn bad(&self) -> bool { matches!(self.status.as_str(), "login" | "revoked" | "expired" | "device") } pub fn is_free(&self) -> bool { self.apple() && self.free != Some(false) } }

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Opts { pub name: String, pub bundle: String, pub version: String, pub icon: String, #[serde(rename = "iconURL")] pub icon_url: String, pub exts: String, pub watch: bool, pub files: bool, pub hz: bool, #[serde(rename = "anyOS")] pub any_os: bool, pub pad: bool, pub no_links: bool, pub fixes: bool, pub glass: String, pub tweaks: Vec<Tweak> }
impl Default for Opts { fn default() -> Self { Opts { name: String::new(), bundle: String::new(), version: String::new(), icon: String::new(), icon_url: String::new(), exts: "keep".into(), watch: false, files: false, hz: false, any_os: false, pad: false, no_links: false, fixes: false, glass: "app".into(), tweaks: vec![] } } }
#[derive(Clone, Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Tweak { pub name: String, pub path: String }

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Update { pub version: String, pub notes: String }

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct App {
    pub id: String, pub name: String, #[serde(rename = "self")] pub me: bool, pub bundle: String, pub orig: String, pub version: String, pub icon: String, pub signer: String,
    pub expires: i64, pub installed: i64, pub refreshed: i64, #[serde(skip_serializing_if = "String::is_empty")] pub lib: String, pub from: String, pub src: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub update: Option<Update>, pub exts: usize, pub tweaks: Vec<String>, #[serde(skip_serializing_if = "Option::is_none")] pub opts: Option<Opts>,
    pub team: String, pub cert: String, pub scheme: String, pub groups: Vec<String>, #[serde(skip_serializing_if = "Option::is_none")] pub data_bytes: Option<u64>,
    /// Set aside while this app is being moved to another signer: cleaned up on success.
    pub note: String,
}

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Lib { pub id: String, pub name: String, pub bundle: String, pub version: String, pub size: u64, pub icon: String, pub added: i64, #[serde(rename = "minOS")] pub min_os: String, pub exts: usize, pub watch: bool, pub encrypted: bool, pub tweaks: usize, pub from: String, pub src: String, pub file: String, pub once: bool, pub pad_only: bool }

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Source { pub url: String, pub name: String, pub sub: String, pub icon: String, pub apps: usize, pub updated: i64, #[serde(skip_serializing_if = "String::is_empty")] pub error: String, pub added: i64 }

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings { pub auto_refresh: bool, pub notify: bool, pub exts: String, pub keep_files: bool, pub ask_first: bool, pub theme: String, pub haptics: bool, pub anisette: String, pub icon: String, /** "ruby" or "rain": the whole look, and the name that goes with it */ pub skin: String }
impl Default for Settings { fn default() -> Self { Settings { auto_refresh: true, notify: true, exts: "keep".into(), keep_files: true, ask_first: false, theme: "auto".into(), haptics: true, anisette: String::new(), icon: "round".into(), skin: "ruby".into() } } }

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Phone { pub udid: String, pub name: String, pub product: String }

#[derive(Clone, Serialize, Deserialize, Default, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Store {
    pub setup_done: bool, pub default_signer: String, pub signers: Vec<Signer>, pub installed: Vec<App>, pub aside: Vec<App>, pub library: Vec<Lib>, pub sources: Vec<Source>, pub settings: Settings, pub phone: Phone,
    pub has_mac: bool, pub has_self: bool, pub known_apple_ids: Vec<String>, pub last_check: i64, pub last_bg: i64,
    /// Where RubyStore was moving to when it handed itself over ("move" target signer), finished at the next launch.
    pub moving: String,
}
impl Store {
    pub fn load(dir: &Path) -> Store {
        let p = dir.join("state.json");
        match std::fs::read(&p) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| { let _ = std::fs::rename(&p, dir.join("state.damaged.json")); log_line(format!("Saved state was unreadable ({e}); started fresh")); Store::default() }),
            Err(_) => Store::default(),
        }
    }
    pub fn save(&self, dir: &Path) { if let Ok(b) = serde_json::to_vec(self) { if let Err(e) = write_atomic(&dir.join("state.json"), &b) { log_line(format!("Could not save: {e}")) } } }
    /// iOS moves an app's folder when the app is updated, so remembered paths are put back under the folder of today.
    pub fn rebase(&mut self, dir: &Path) { let fix = |p: &mut String| if let Some(i) = p.rfind("/tweaks/") { *p = dir.join(&p[i + 1..]).to_string_lossy().into_owned() }; for o in self.installed.iter_mut().chain(&mut self.aside).filter_map(|a| a.opts.as_mut()) { fix(&mut o.icon); for t in &mut o.tweaks { fix(&mut t.path) } } }
    pub fn signer(&self, id: &str) -> Option<&Signer> { self.signers.iter().find(|s| s.id == id) }
    pub fn app(&self, id: &str) -> Option<&App> { self.installed.iter().chain(&self.aside).find(|a| a.id == id) }
    pub fn lib(&self, id: &str) -> Option<&Lib> { self.library.iter().find(|l| l.id == id) }
    /// Apps that count against iOS's limit of three from free Apple IDs.
    pub fn free_used(&self) -> usize { self.installed.iter().filter(|a| self.signer(&a.signer).map(|s| s.is_free()).unwrap_or(false)).count() }
}

#[derive(Clone, Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct JobErr { pub title: String, pub text: String, #[serde(skip_serializing_if = "Option::is_none")] pub fix: Option<Fix>, pub retry: bool }

pub struct Paths { pub dir: PathBuf }
impl Paths {
    pub fn new(dir: PathBuf) -> Self { for d in ["files", "icons", "aside", "work", "sources", "tweaks"] { let _ = std::fs::create_dir_all(dir.join(d)); } Paths { dir } }
    pub fn at(&self, a: &str, b: &str) -> PathBuf { self.dir.join(a).join(b) }
}

pub fn view(s: &Store) -> Value {
    let used = s.free_used();
    let signers: Vec<Value> = s.signers.iter().map(|x| { let mut v = serde_json::to_value(x).unwrap(); if x.is_free() { v["slots"] = json!({ "used": used, "max": 3 }); } v }).collect();
    json!({ "setup": { "done": s.setup_done }, "defaultSigner": s.default_signer, "signers": signers, "installed": s.installed, "aside": s.aside, "library": s.library.iter().filter(|l| !l.once).collect::<Vec<_>>(), "sources": s.sources, "settings": s.settings })
}
