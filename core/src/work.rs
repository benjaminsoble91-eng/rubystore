//! The long work: installing, refreshing, setting aside, moving. Each runs as a job the screens can follow and cancel.
use crate::{cert::{self, Identity, Profile}, engine::{self, ORIG, e, question}, host, ipa, link::{self, Link}, model::*, ota, portal::{self, Apple}, sign::{self, Plan, Ready, Wants, Watch}, sources, util::*};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{path::{Path, PathBuf}, sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}}, time::Duration};
use tokio::{task::AbortHandle, time::{sleep, timeout}};

#[derive(Clone, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Install { pub lib: String, pub source: String, pub bundle: String, pub ver: Option<usize>, pub signer: String, pub opts: Opts, pub replace: Option<String>, pub save: bool }
#[derive(Clone, Debug)]
pub enum Work { Install(Install), Refresh(Vec<String>), Aside(String), Restore(String), Remove(String), Fetch(String), SelfSign(String), SelfUpdate, MoveIn(u16, String) }
pub struct Job { pub id: String, work: Work, status: &'static str, pct: f64, msg: String, title: String, name: String, icon: String, app: String, lib: String, key: String, done: Done, fixed: bool, error: Option<JobErr>, stop: Arc<AtomicBool>, task: Option<AbortHandle> }
#[derive(Default, Clone, Debug)] pub struct Done { title: String, text: String, app: String }
fn done(t: impl Into<String>, x: impl Into<String>) -> Res<Done> { Ok(Done { title: t.into(), text: x.into(), app: String::new() }) }
impl Job {
    fn kind(&self) -> &'static str { match self.work { Work::Install(_) => "install", Work::Refresh(_) => "refresh", Work::Aside(_) => "aside", Work::Restore(_) => "restore", Work::Remove(_) => "remove", Work::Fetch(_) => "fetch", Work::SelfSign(_) | Work::SelfUpdate => "self", Work::MoveIn(..) => "move" } }
    pub fn view(&self) -> Value { let o = |s: &str| if s.is_empty() { Value::Null } else { json!(s) }; json!({ "id": self.id, "kind": self.kind(), "status": self.status, "pct": self.pct.round() as i64, "msg": self.msg, "title": self.title, "name": self.name, "icon": self.icon, "app": o(&self.app), "lib": o(&self.lib), "key": self.key, "doneTitle": o(&self.done.title), "doneText": o(&self.done.text), "canCancel": !self.fixed, "error": self.error }) }
    fn live(&self) -> bool { matches!(self.status, "queued" | "running" | "waiting") }
}

#[derive(Clone)] pub struct Ctx { id: String, stop: Arc<AtomicBool> }
impl Ctx {
    fn edit(&self, f: impl FnOnce(&mut Job)) { if let Some(j) = e().jobs.lock().unwrap().iter_mut().find(|j| j.id == self.id) { f(j) } e().touch() }
    fn at(&self, p: f64) { let mut ch = false; if let Some(j) = e().jobs.lock().unwrap().iter_mut().find(|j| j.id == self.id) { let p = (p * 100.0).clamp(0.0, 99.0); if p.round() > j.pct.round() { ch = true } if p > j.pct { j.pct = p } } if ch { e().touch() } }
    fn step(&self, p: f64, m: &str) { self.edit(|j| j.msg = m.into()); self.at(p) }
    fn span(&self, a: f64, b: f64) -> impl Fn(f64) + Send + Sync + Clone + 'static { let c = self.clone(); move |x| c.at(a + (b - a) * x.clamp(0.0, 1.0)) }
    fn watch(&self, a: f64, b: f64) -> Watch { Watch { stop: self.stop.clone(), pct: Arc::new(self.span(a, b)) } }
    /// Past this point stopping half way would leave a mess.
    fn commit(&self) { self.edit(|j| j.fixed = true) }
}
/// One app at a time goes through signing and installing.
async fn turn(c: &Ctx) -> tokio::sync::MutexGuard<'static, ()> { if let Ok(g) = e().lane.try_lock() { return g } c.edit(|j| j.status = "queued"); let g = e().lane.lock().await; c.edit(|j| j.status = "running"); g }

// ---------------------------------------------------------------- the list of jobs
pub fn busy() -> bool { e().jobs.lock().unwrap().iter().any(|j| j.live()) }
fn target(w: &Work) -> String { match w { Work::Install(q) => format!("i{}{}{}{}", q.lib, q.source, q.bundle, q.replace.clone().unwrap_or_default()), Work::Refresh(l) => format!("r{}", l.join(",")), Work::Aside(a) | Work::Restore(a) | Work::Remove(a) => format!("a{a}"), Work::Fetch(u) => format!("f{u}"), _ => "self".into() } }
pub fn start(w: Work) -> String {
    let e = e(); let item = match &w { Work::Install(q) if q.lib.is_empty() => sources::item(&q.source, &q.bundle).map(|i| (i.name, i.icon)), _ => None }; let t = target(&w); if let Some(j) = e.jobs.lock().unwrap().iter().find(|j| j.live() && target(&j.work) == t) { return j.id.clone() } let id = uid(); let s = e.st(); let app = |i: &str| s.app(i).cloned().unwrap_or_default();
    let title; let (mut name, mut icon, mut a, mut lib, mut key) = (String::new(), String::new(), String::new(), String::new(), String::new());
    match &w {
        Work::Install(q) => { if let Some(l) = s.lib(&q.lib) { name = l.name.clone(); icon = l.icon.clone(); lib = l.id.clone() } else if let Some(i) = item { name = i.0; icon = i.1; key = format!("{}|{}", q.source, q.bundle) } if !q.opts.name.trim().is_empty() { name = q.opts.name.trim().into() } let up = q.replace.as_ref().is_some_and(|r| { let x = app(r); a = r.clone(); x.update.is_some() && q.lib.is_empty() }); title = format!("{} {name}", if q.save { "Signing" } else if up { "Updating" } else { "Installing" }); }
        Work::Refresh(l) => { if l.len() == 1 { let x = app(&l[0]); title = format!("Refreshing {}", x.name); name = x.name; icon = x.icon; a = x.id } else { title = "Refreshing your apps".into(); name = "RubyStore".into(); icon = "img/icon-round.png".into() } }
        Work::Aside(i) | Work::Restore(i) | Work::Remove(i) => { let x = app(i); title = match w { Work::Aside(_) => format!("Setting {} aside", x.name), Work::Restore(_) => format!("Bringing back {}", x.name), _ => format!("Removing {}", x.name) }; name = x.name; icon = x.icon; a = x.id }
        Work::Fetch(u) => { title = "Downloading".into(); name = u.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("App").trim_end_matches(".ipa").replace("%20", " ") } Work::SelfSign(_) => { title = "Signing RubyStore again".into(); name = "RubyStore".into(); icon = "img/icon-round.png".into(); a = "self".into() } Work::SelfUpdate => { title = "Updating RubyStore".into(); name = "RubyStore".into(); icon = "img/icon-round.png".into(); a = "self".into() } Work::MoveIn(..) => { title = "Moving in".into(); name = "RubyStore".into(); icon = "img/icon-round.png".into() }
    }
    drop(s); e.jobs.lock().unwrap().push(Job { id: id.clone(), work: w, status: "queued", pct: 0.0, msg: "Starting".into(), title, name, icon, app: a, lib, key, done: Done::default(), fixed: false, error: None, stop: Arc::new(AtomicBool::new(false)), task: None }); launch(&id); id
}
fn launch(id: &str) {
    let (w, c) = { let mut l = e().jobs.lock().unwrap(); let Some(j) = l.iter_mut().find(|j| j.id == id) else { return }; j.stop = Arc::new(AtomicBool::new(false)); j.status = "running"; j.error = None; j.pct = 0.0; j.fixed = false; j.msg = "Starting".into(); (j.work.clone(), Ctx { id: id.into(), stop: j.stop.clone() }) };
    e().touch(); host::tell("busy", json!({ "on": true })); log!("{}", { let l = e().jobs.lock().unwrap(); l.iter().find(|j| j.id == id).map(|j| j.title.clone()).unwrap_or_default() });
    let c2 = c.clone(); let h = tokio::spawn(async move { go(&c2, w).await }); { let mut l = e().jobs.lock().unwrap(); if let Some(j) = l.iter_mut().find(|j| j.id == id) { j.task = Some(h.abort_handle()) } }
    let id = id.to_string(); tokio::spawn(async move { let r = match h.await { Ok(r) => r, Err(x) if x.is_cancelled() => Err(Oops::cancelled()), Err(_) => Err(Oops::new("RubyStore ran into a bug", "This stopped unexpectedly. Share the log from Settings so it can be fixed.")) }; finish(&id, r) });
}
fn finish(id: &str, r: Res<Done>) {
    let e = e(); let mut note = None; { let mut l = e.jobs.lock().unwrap(); let Some(i) = l.iter().position(|j| j.id == id) else { return };
        match r {
            Ok(d) => { let j = &mut l[i]; j.status = "done"; j.pct = 100.0; if !d.app.is_empty() { j.app = d.app.clone() } log!("{}", if d.title.is_empty() { "Done" } else { &d.title }); if j.kind() != "refresh" { note = Some((d.title.clone(), d.text.clone())) } j.done = d; if j.kind() != "install" { let id = id.to_string(); tokio::spawn(async move { sleep(Duration::from_secs(7)).await; clear(&id) }); } }
            Err(o) if o.kind == Kind::Cancelled => { log!("Cancelled"); l.remove(i); }
            Err(o) => { let j = &mut l[i]; log!("{}: {}", o.title, o.text); j.status = "failed"; j.task = None; note = Some((format!("{}: {}", j.name, o.title), o.text.clone())); j.error = Some(JobErr { title: o.title, text: o.text, fix: o.fix, retry: !o.no_retry }); }
        } }
    if !busy() { host::tell("busy", json!({ "on": false })) } if let (Some((t, x)), false, false) = (note, e.active.load(Relaxed), e.quiet.load(Relaxed)) { host::tell("notify", json!({ "id": format!("job.{id}"), "title": t, "body": x, "now": true })) } e.touch();
}
pub fn retry(id: &str, set: &Value) { { let mut l = e().jobs.lock().unwrap(); let Some(j) = l.iter_mut().find(|j| j.id == id) else { return }; if j.live() { return } if let Some(x) = set["exts"].as_str() { if let Work::Install(q) = &mut j.work { q.opts.exts = x.into() } } } launch(id) }
pub fn cancel(id: &str) { let mut l = e().jobs.lock().unwrap(); if let Some(i) = l.iter().position(|j| j.id == id) { if l[i].fixed && l[i].live() { return } l[i].stop.store(true, Relaxed); match &l[i].task { Some(t) if l[i].live() => t.abort(), _ => { l.remove(i); } } } drop(l); e().touch() }
pub fn clear(id: &str) { e().jobs.lock().unwrap().retain(|j| j.id != id || j.live()); e().touch() }
pub fn update(app: &str) -> Res<String> { let (a, up) = { let s = e().st(); let a = s.app(app).cloned().ok_or("This app is gone.")?; let u = a.update.clone(); (a, u) }; if up.is_none() { return oops("There is no update for this app.") } Ok(start(Work::Install(Install { source: a.src.clone(), bundle: a.orig.clone(), signer: a.signer.clone(), opts: Opts { version: String::new(), ..a.opts.clone().unwrap_or_default() }, replace: Some(a.id.clone()), ..Default::default() }))) }

async fn go(c: &Ctx, w: Work) -> Res<Done> {
    match w {
        Work::Install(q) => install(c, q).await, Work::Refresh(l) => refresh(c, &l).await, Work::Aside(a) => { let _g = turn(c).await; let l = link::open().await?; let n = e().st().app(&a).cloned().ok_or("This app is gone.")?; aside(c, &l, &n, 0.0, 1.0).await?; done(format!("{} is set aside", n.name), "Its slot is free, its data is safe. Bring it back any time.") }
        Work::Restore(a) => restore(c, &a).await, Work::Remove(a) => { let _g = turn(c).await; c.step(0.1, "Removing it"); let x = e().st().app(&a).cloned().ok_or("This app is gone.")?; link::open().await?.uninstall(&x.bundle).await?; gone(&a); done(format!("{} is removed", x.name), "") }
        Work::Fetch(u) => { let l = fetch(c, &u, "", None, 0.0, 1.0).await?; c.edit(|j| { j.lib = l.id.clone(); j.name = l.name.clone(); j.icon = l.icon.clone() }); done(format!("{} is ready", l.name), "Find it under Ready to install.") }
        Work::SelfSign(s) => self_sign(c, &s).await, Work::SelfUpdate => self_update(c).await, Work::MoveIn(p, k) => move_in(c, p, &k).await,
    }
}

// ---------------------------------------------------------------- getting the file
async fn fetch(c: &Ctx, url: &str, from: &str, src: Option<&str>, a: f64, b: f64) -> Res<Lib> {
    c.step(a + 0.01, "Downloading"); let dst = e().paths.at("work", &format!("{}.part", uid())); let sp = c.span(a, a + (b - a) * 0.95); let c2 = c.clone(); let last = std::sync::Mutex::new(0u64);
    let g = host::download(url, &dst, move |d, t| { if t > 0 { sp(d as f64 / t as f64) } let m = d >> 20; let mut l = last.lock().unwrap(); if *l != m { *l = m; c2.edit(|j| j.msg = if t > 0 { format!("Downloading, {} of {}", mb(d), mb(t)) } else { format!("Downloading, {}", mb(d)) }) } }).await?;
    if g.status >= 400 { let _ = std::fs::remove_file(&dst); return Err(Oops::new("The download did not work", match g.status { 404 | 410 => "The file is not there any more.".to_string(), 401 | 403 => "The website does not hand out this file without signing in.".into(), n => format!("The website answered with an error (HTTP {n}).") })) }
    c.step(a + (b - a) * 0.96, "Looking inside"); let name = if g.name.is_empty() { url.rsplit('/').next().unwrap_or("app.ipa").to_string() } else { g.name }; let r = e().add_file(&dst, &name, from, src.unwrap_or(""), true).await; let _ = std::fs::remove_file(&dst); r
}
async fn install(c: &Ctx, q: Install) -> Res<Done> {
    let e = e(); let mut lo = 0.0;
    let lib = if !q.lib.is_empty() { e.st().lib(&q.lib).cloned().ok_or("This app file was deleted. Add it again.")? } else {
        let i = sources::item(&q.source, &q.bundle).ok_or("This app is no longer in that source.")?; let v = q.ver.and_then(|n| i.versions.get(n)).or_else(|| i.versions.iter().find(|v| v.version == i.version)).or(i.versions.first()).ok_or("This source has no download for it.")?.clone(); need_os(&v.min_os, &q.opts)?;
        let have = e.st().library.iter().find(|l| l.bundle == i.bundle && l.version == v.version && l.src == q.source).cloned(); match have { Some(l) => l, None => { lo = 0.45; let l = fetch(c, &v.url, &i.source_name, Some(&q.source), 0.0, lo).await?; if l.bundle != i.bundle && !i.bundle.starts_with("unknown.") { log!("The source says {}, the file is {}", i.bundle, l.bundle) } l } }
    };
    c.edit(|j| { j.lib = lib.id.clone(); if j.name.is_empty() { j.name = lib.name.clone(); j.title = format!("{} {}", if q.save { "Signing" } else { "Installing" }, lib.name) } if j.icon.is_empty() || !lib.icon.is_empty() { j.icon = lib.icon.clone() } });
    if lib.encrypted { return Err(sign::encrypted()) } need_os(&lib.min_os, &q.opts)?; let _g = turn(c).await;
    let m = put(c, Put { src: Src::Lib(lib.clone()), signer: q.signer.clone(), opts: q.opts.clone(), replace: q.replace.clone(), id: None, lo, hi: 1.0, save: q.save }).await?; if q.save { return done(format!("{} is signed", m.app.name), if m.apple { "The saved file installs on this iPhone only, until its 7 days are up." } else { "Install the saved file any way you like." }) }
    if let Some(old) = &m.old_lib { if *old != lib.id { e.change(|s| if !s.installed.iter().chain(&s.aside).any(|a| a.lib == *old) { e.forget_lib(s, old) }) } }
    if !e.st().settings.keep_files { e.change(|s| { e.forget_lib(s, &lib.id); if let Some(a) = s.installed.iter_mut().find(|a| a.id == m.app.id) { a.lib.clear() } }) }
    let mut d = Done { title: format!("{} is installed", m.app.name), text: good_for(&m), app: m.app.id.clone() }; if !m.note.is_empty() { d.text = format!("{} {}", d.text, m.note) } Ok(d)
}
fn need_os(min: &str, o: &Opts) -> Res<()> { let os = &e().app.os; if !o.any_os && !min.is_empty() && !os.is_empty() && ver_cmp(min, os).is_gt() { return Err(Oops::new(format!("Needs iOS {min}"), format!("This iPhone is on iOS {os}. Customize the app and turn on \"Run on older iOS\" to try anyway.")).once()) } Ok(()) }
fn good_for(m: &Made) -> String { let d = ((m.app.expires - now()) as f64 / DAY as f64).round() as i64; if m.apple { if d > 30 { "Good for a year.".into() } else { format!("Good for {d} days. RubyStore renews it for you.") } } else { format!("Good for {d} days.") } }

// ---------------------------------------------------------------- signing and installing one app
enum Src { Lib(Lib), Me, File(PathBuf) }
struct Put { src: Src, signer: String, opts: Opts, replace: Option<String>, id: Option<String>, lo: f64, hi: f64, save: bool }
struct Made { app: App, note: String, apple: bool, old_lib: Option<String> }
struct Keys { id: Identity, prof: Profile }
struct Tmp(PathBuf); impl Drop for Tmp { fn drop(&mut self) { sign::drop_path(&self.0) } }

fn usable(id: &str) -> Res<Signer> {
    let s = e().st(); let g = s.signer(id).or_else(|| s.signers.iter().find(|x| x.id == s.default_signer)).cloned().ok_or_else(|| Oops::new("Nothing to sign with", "Add an Apple ID or a certificate first.").fix("addsigner", "", "Add a signer").once())?;
    match g.status.as_str() { "login" => Err(portal::login_again("Apple ended this sign-in.").fix("signin", &g.id, "Sign in again")), "revoked" => Err(Oops::new("This certificate was revoked", "Apple withdrew it, so iOS will not install anything signed with it.").fix("signers", "", "Choose a signer").once()), "expired" => Err(Oops::new("This certificate has expired", "Sign with something else.").fix("signers", "", "Choose a signer").once()), _ => Ok(g) }
}
async fn put(c: &Ctx, p: Put) -> Res<Made> {
    let e = e(); let sg = usable(&p.signer)?; let (lo, w) = (p.lo, p.hi - p.lo); let at = |x: f64| lo + w * x; c.step(at(0.0), "Getting ready");
    let mut link = if p.save { None } else if sg.apple() { Some(link::open().await?) } else if e.reachable() { match timeout(Duration::from_secs(6), link::open()).await { Ok(Ok(l)) => Some(l), _ => None } } else { None };
    let (orig, name, src) = match &p.src { Src::Lib(l) => (l.bundle.clone(), l.name.clone(), Some(e.paths.at("files", &l.file))), Src::File(f) => (ORIG.to_string(), "RubyStore".to_string(), Some(f.clone())), Src::Me => (ORIG.to_string(), "RubyStore".to_string(), None) }; let me = !matches!(p.src, Src::Lib(_));
    let team = sg.team_id.clone(); let old = { let s = e.st(); p.replace.as_ref().and_then(|r| s.installed.iter().find(|a| a.id == *r)).or_else(|| s.installed.iter().find(|a| a.orig == orig && a.team == team && a.me == me && p.opts.bundle.trim().is_empty() && a.opts.as_ref().is_none_or(|o| o.bundle.is_empty()))).cloned() }; let same = old.as_ref().is_some_and(|o| o.team == team);
    // Free Apple IDs get three apps at a time. Ask before anything is signed.
    if !p.save && sg.is_free() && !old.as_ref().is_some_and(|o| e.st().signer(&o.signer).is_some_and(|s| s.is_free())) && e.st().free_used() >= 3 { make_room(c, link.as_ref().unwrap(), at(0.01), at(0.04), &name, false).await?; }

    let job = e.paths.at("work", &uid()); std::fs::create_dir_all(&job)?; let _tmp = Tmp(job.clone()); let mut opts = p.opts.clone(); if let Src::Lib(l) = &p.src { if l.pad_only && !e.app.model.contains("iPad") { opts.pad = true } } let mut note = String::new();
    let prof = if sg.apple() { None } else { Some(host::secret(&format!("prof.{}", sg.id)).await.and_then(|b| Profile::parse(&b)).ok_or("This certificate's profile is not on this iPhone any more. Add it again.")?) };
    let taken: Vec<String> = e.st().installed.iter().filter(|a| Some(&a.id) != old.as_ref().map(|o| &o.id)).map(|a| a.bundle.clone()).collect(); let bundle = match &old { Some(o) if same && (p.opts.bundle.trim().is_empty() || o.bundle.starts_with(p.opts.bundle.trim())) => o.bundle.clone(), _ => cert::bundle_id(&orig, p.opts.bundle.trim(), &team, prof.as_ref(), &taken) }; let scheme = format!("ruby{}", &hex(&sha256(bundle.as_bytes()))[..12]);
    let (mut tries, mut saved) = (0, None::<u64>);
    loop {
        tries += 1; sign::drop_path(&job.join("app")); let lo2 = if tries > 1 { 0.3 } else { 0.05 };
        c.step(at(lo2), "Unpacking"); let app = match &src { Some(f) => sign::unpack(f.clone(), job.join("app"), c.watch(at(lo2), at(0.16))).await?, None => { let d = job.join("app/Payload/RubyStore.app"); let (a, b) = (e.app.path.clone(), d.clone()); sign::blocking(move || { std::fs::create_dir_all(b.parent().unwrap())?; copy_tree(&a, &b)?; Ok(()) }).await?; d } };
        let wants = { let (a, o) = (app.clone(), opts.clone()); sign::blocking(move || sign::wants(&a, &o)).await? };
        let keys = if sg.apple() { apple_keys(c, &sg, link.as_deref(), &bundle, if opts.name.trim().is_empty() { &name } else { opts.name.trim() }, &wants, at(0.17), at(0.3)).await? } else { Keys { id: host::secret_json::<Identity>(&format!("cert.{}", sg.id)).await.ok_or("This certificate is not on this iPhone any more. Add it again.")?, prof: prof.clone().unwrap() } };
        c.step(at(0.31), &format!("Signing with {}", sg.title)); let plan = Plan { bundle: bundle.clone(), opts: opts.clone(), profile: keys.prof.clone(), scheme: scheme.clone(), parts: job.join("parts"), support: e.app.support.clone(), os: e.app.os.split('.').take(2).collect::<Vec<_>>().join(".") };
        let (r, wants): (Ready, Wants) = { let a = app.clone(); sign::blocking(move || { let r = sign::prepare(&a, &wants, &plan)?; Ok((r, wants)) }).await? }; sign::sign(app.clone(), keys.id.clone(), r.ents.clone(), c.watch(at(0.33), at(0.46))).await?;
        { let q = &keys.prof; log!("{}: this iPhone is {} in its profile, {}, compatibility fixes {}", q.kind(), if q.all { "covered (any device)" } else if q.outside(&e.st().phone.udid) { "NOT" } else if q.shared() || !e.st().phone.udid.is_empty() { "listed" } else { "not known to be" }, if q.debug() { "needs Developer Mode" } else { "no Developer Mode needed" }, if opts.fixes { "on" } else { "off" }); }
        c.step(at(0.46), "Packing it up"); let ipa = job.join("signed.ipa"); sign::pack(app.clone(), ipa.clone(), c.watch(at(0.46), at(0.54))).await?; sign::drop_path(&job.join("app")); let expires = if sg.apple() { keys.prof.expires } else { sg.expires };
        if p.save {
            let f = e.paths.at("work", &format!("{} signed.ipa", safe_name(&format!("{} {}", r.name, r.version)))); let _ = std::fs::remove_file(&f); std::fs::rename(&ipa, &f)?; let _t = Tmp(f.clone()); c.step(at(0.98), "Choose where to keep it"); host::ask("share", json!({ "path": f })).await.map_err(|x| Oops::say(format!("iOS could not save the file ({x}).")))?;
            return Ok(Made { app: App { name: r.name.clone(), expires, ..Default::default() }, note: String::new(), apple: sg.apple(), old_lib: None })
        }

        // Another team means another app to iOS: carry the data over by hand.
        if let (Some(o), false, Some(l), None) = (&old, same || me, &link, saved) { let full = sg.is_free() && e.st().free_used() >= 3; match carry_out(c, l, o, &job.join("data"), at(0.54), at(0.6)).await { Ok(n) => { saved = Some(n); if o.bundle == bundle || full { keep_aside(o, &job.join("data"), n)?; l.uninstall(&o.bundle).await?; } } Err(x) if x.kind == Kind::Gone => { if question("guide", "Its data stays behind", &format!("iOS does not let RubyStore copy what {} saved, because of how it was signed before. The new copy starts empty.", o.name), "", vec![json!({ "id": "go", "label": "Go on without it" })], vec![]).await.is_none() { return Err(Oops::cancelled()) } saved = Some(0); if o.bundle == bundle || full { l.uninstall(&o.bundle).await?; } } Err(x) => return Err(x) } }
        if me && old.as_ref().is_some_and(|o| o.me && o.bundle == bundle) { e.change(|s| s.moving = "again".into()); host::tell("notify", json!({ "id": "self", "title": "RubyStore is ready", "body": "Tap to open it again.", "after": 25 })) }
        let up = old.as_ref().is_some_and(|o| o.bundle == bundle); let res = hand_over(c, &mut link, &ipa, &bundle, &r, up, at(0.6), at(0.97)).await;
        if let Err(x) = res {
            if x.kind == Kind::Exts && opts.exts != "drop" && !wants.nested.is_empty() && tries < 3 { log!("Trying again without extensions"); opts.exts = "drop".into(); opts.watch = false; note = "iOS did not accept its extensions, so those were left out.".into(); continue }
            if x.kind == Kind::Slots && tries < 3 { if let Some(l) = &link { make_room(c, l, at(0.6), at(0.65), &name, true).await?; continue } } return Err(x)
        }
        // Remember it.
        c.commit(); let aid = p.id.clone().or(old.as_ref().filter(|_| same || !me).map(|o| o.id.clone())).unwrap_or_else(uid); let icon = keep_icon(&aid, r.icon.as_deref(), match &p.src { Src::Lib(l) => &l.icon, _ => "" }); let (lib, from, sfrom) = match &p.src { Src::Lib(l) => (l.id.clone(), l.from.clone(), l.src.clone()), _ => Default::default() };
        let mut a = App { id: aid.clone(), name: r.name.clone(), me: me && same, bundle: bundle.clone(), orig: orig.clone(), version: r.version.clone(), icon: if me { "img/icon-round.png".into() } else { icon }, signer: sg.id.clone(), expires, installed: now(), refreshed: if sg.apple() { now() } else { 0 }, lib, from, src: sfrom, update: None, exts: r.exts, tweaks: r.tweaks.clone(), opts: Some(p.opts.clone()), team: team.clone(), cert: keys.id.sha(), scheme: scheme.clone(), groups: wants.groups.clone(), data_bytes: None, note: String::new() };
        if let Some(o) = &old { if same { a.installed = o.installed } if a.from.is_empty() { a.from = o.from.clone(); a.src = o.src.clone() } } let old_lib = old.as_ref().map(|o| o.lib.clone()).filter(|l| !l.is_empty());
        if let (Some(o), Some(n), Some(l)) = (&old, saved, &link) { if n > 0 { c.step(at(0.97), "Putting its data back"); let d = job.join("data"); let d = if d.exists() { d } else { e.paths.at("aside", &o.id).join("data") }; if let Err(x) = carry_in(l, &bundle, &d).await { log!("{x}"); note = "Its data could not be moved. RubyStore keeps it with the copy that is set aside.".into(); keep_aside(o, &d, n)?; } else { let _ = std::fs::remove_dir_all(e.paths.at("aside", &o.id)); e.change(|s| s.aside.retain(|x| x.id != o.id)) } } if o.bundle != bundle { let _ = l.uninstall(&o.bundle).await; } }
        else if let (Some(o), false, None) = (&old, same || me, &link) { note = format!("The earlier copy of {} is still there. Delete it when you no longer need it.", o.name); a.id = uid() }
        if !me || same { e.change(|s| { s.installed.retain(|x| x.id != a.id && x.bundle != a.bundle); s.installed.push(a.clone()) }); sources::updates(); }
        let mine = e.st().installed.iter().find(|x| x.me).map(|x| x.team.clone()).unwrap_or_default(); let first = !e.st().installed.iter().any(|x| x.team == team && x.id != a.id && !x.me); if mine != team && first && !me { note = format!("{note} If iOS says the developer is not trusted, allow {} in Settings, General, VPN & Device Management.", if sg.apple() { &sg.title } else { &sg.team }).trim().into() }
        return Ok(Made { app: a, note, apple: sg.apple(), old_lib })
    }
}
fn keep_icon(id: &str, made: Option<&[u8]>, from: &str) -> String { let e = e(); let f = format!("app-{id}.png"); let d = e.paths.at("icons", &f); let ok = match made { Some(b) => std::fs::write(&d, b).is_ok(), None => from.strip_prefix("icon/").is_some_and(|n| std::fs::copy(e.paths.at("icons", n), &d).is_ok()) }; if ok { format!("icon/{f}?{}", now()) } else { from.into() } }
/// Gets the app onto the phone: over the link, or through iOS's own installer for certificates.
async fn hand_over(c: &Ctx, link: &mut Option<Arc<Link>>, ipa: &Path, bundle: &str, r: &Ready, up: bool, a: f64, b: f64) -> Res<()> {
    let Some(l) = link.clone() else { let c2 = c.clone(); let sp = c.span(a, b); c.step(a, "iOS is asking. Tap Install"); return ota::install(ipa, bundle, &r.name, &r.version, move |k, x| { if k == 0 { return } c2.edit(|j| { let m = if k == 1 { "iOS is copying the app" } else { "iOS is finishing up" }; if j.msg != m { j.msg = m.into() } }); if k == 1 { sp(x * 0.9) } }).await };
    let go = async |l: &Link| { let (s1, s2) = (c.span(a, a + (b - a) * 0.6), c.span(a + (b - a) * 0.6, b)); let c2 = c.clone(); let ph = AtomicBool::new(false); c.step(a, "Sending it to iOS"); l.install(ipa, bundle, up, |k, x| { if k == 0 { s1(x) } else { if !ph.swap(true, Relaxed) { c2.edit(|j| { j.msg = "Installing".into(); j.fixed = true }) } s2(x) } }).await };
    match go(&l).await { Err(x) if x.kind == Kind::Link || x.title == "iOS was busy" => { log!("{x} Trying once more"); sleep(Duration::from_secs(1)).await; link::forget(); let l = link::open().await?; let r = go(&l).await; *link = Some(l); r } r => r }
}

// ---- Apple's side of a signature ----
async fn apple_keys(c: &Ctx, sg: &Signer, l: Option<&Link>, bundle: &str, name: &str, w: &Wants, a: f64, b: f64) -> Res<Keys> {
    let r = apple_keys2(c, sg, l, bundle, name, w, a, b).await; if let Err(x) = &r { if x.kind == Kind::Login { e().ended(&sg.id); return Err(x.clone().fix("signin", &sg.id, "Sign in again")) } } r
}
async fn apple_keys2(c: &Ctx, sg: &Signer, l: Option<&Link>, bundle: &str, name: &str, w: &Wants, a: f64, b: f64) -> Res<Keys> {
    c.step(a, "Asking Apple"); let ap = e().apple(&sg.id).await?; let t = &sg.team_id; let sp = c.span(a, b); let (udid, pn) = { let s = e().st(); (l.map(|l| l.udid.clone()).filter(|u| !u.is_empty()).unwrap_or(s.phone.udid.clone()), s.phone.name.clone()) }; if udid.is_empty() { return if l.is_none() { Err(Oops::new("RubyStore does not know this iPhone yet", "Apple signs for one iPhone by name. Connect once, then this works too.").fix("connection", "", "Set up the connection")) } else { oops("This iPhone did not say who it is. Restart it and try again.") } }
    ap.register(t, &udid, &pn).await?; sp(0.2); let id = identity(&ap, t, l).await?; sp(0.45); let ids = ap.app_ids(t).await?;
    let ai = match ids.iter().find(|x| x.bundle.eq_ignore_ascii_case(bundle)) { Some(x) => x.clone(), None => ap.add_app_id(t, bundle, name).await.map_err(|x| if x.kind == Kind::AppIds { let next = ids.iter().map(|i| i.expires).filter(|x| *x > now()).min(); Oops::new("No App IDs left this week", format!("Apple gives free Apple IDs 10 new apps every 7 days, and this one used them all.{} A certificate has no such limit.", next.map(|n| format!(" The next one frees up in {}.", plural(((n - now()) as f64 / DAY as f64).ceil().max(1.0) as usize, "day"))).unwrap_or_default())).fix("signers", "", "Choose another signer") } else { x })? }; sp(0.6);
    let gr = ap.groups(t, &ai, &w.groups).await; if !w.groups.is_empty() { log!("App groups: {}", if gr.is_empty() { "none".into() } else { gr.join(", ") }) } if portal::wants_memory(&w.all) { ap.memory(t, &ai).await } if sg.free == Some(false) { let want = portal::paid_capabilities(&w.all); if !want.is_empty() && !ap.capabilities(t, &ai, &want).await { for x in want { ap.capabilities(t, &ai, &[x]).await; } } } sp(0.8);
    let mut prof = ap.profile(t, &ai.id).await?; if !prof.has_cert(&id.cert()) { sleep(Duration::from_secs(2)).await; prof = ap.profile(t, &ai.id).await?; if !prof.has_cert(&id.cert()) { return oops("Apple's profile does not include the new certificate yet. Try again in a minute.") } } sp(1.0); Ok(Keys { id, prof })
}
/// The signing certificate, sorting out Apple's limit of one with the person when another tool holds it.
async fn identity(ap: &Apple, team: &str, l: Option<&Link>) -> Res<Identity> {
    match ap.identity(team).await { Err(x) if x.kind == Kind::CertFull => {} r => return r }
    let list = ap.certs(team).await?; let shared = match l { Some(l) => borrow(l, &list).await, None => None }; let mut opts = vec![]; if let Some((from, _)) = &shared { opts.push(json!({ "id": "share", "label": format!("Share {from}'s"), "sub": "Both keep working side by side" })) }
    for c in &list { let who = if c.machine.is_empty() { "an unnamed tool".to_string() } else { c.machine.clone() }; opts.push(json!({ "id": format!("rev:{}", c.serial), "label": format!("Replace the one from {who}"), "sub": "Its apps stop opening until it signs them again" })) }
    let a = question("choice", "Apple allows one certificate", "Another tool already made one for this Apple ID. RubyStore can share it or replace it.", "", opts, vec![]).await; let Some(a) = a else { return Err(if e().quiet.load(Relaxed) { Oops::new("Apple's certificate limit", "Another tool made a new certificate for this Apple ID. Open RubyStore to choose what happens.") } else { Oops::cancelled() }) };
    if a == "share" { let (_, i) = shared.unwrap(); host::set_secret_json(&format!("cert.{team}"), &i).await?; return Ok(i) } if let Some(s) = a.strip_prefix("rev:") { ap.revoke(team, s).await?; } ap.identity(team).await
}
/// Gravitonium keeps its certificate where a paired host may read it.
async fn borrow(l: &Link, list: &[portal::DevCert]) -> Option<(String, Identity)> {
    for a in l.apps().await.ok()? { let id = s(&a, "CFBundleIdentifier").to_string(); let n = format!("{id} {}", s(&a, "CFBundleDisplayName")).to_lowercase(); if !n.contains("benstore") && !n.contains("gravitonium") && !n.contains("snowstore") { continue } let Ok(mut c) = l.container(&id).await else { continue }; let dir = "/Library/Application Support/Benstore"; let files = c.list_dir(dir).await.unwrap_or_default();
        for f in files.iter().filter(|f| f.starts_with("identity") && f.ends_with(".plist")) { let Some(d) = link::peek(&mut c, &format!("{dir}/{f}")).await.and_then(|b| read_plist(&b)) else { continue }; let (Some(cd), Some(k)) = (d.get("Certificate").and_then(|x| x.as_data()), d.get("PrivateKey").and_then(|x| x.as_data())) else { continue }; let key = String::from_utf8_lossy(k).trim_end_matches('\0').to_string(); if let Some(m) = list.iter().find(|c| c.der == cd) { if cert::key_matches(&key, cd) { return Some((s(&a, "CFBundleDisplayName").into(), Identity { der: b64(cd), key, serial: cert::info(cd)?.serial, machine: m.machine_id.clone() })) } } } }
    None
}

// ---------------------------------------------------------------- slots and data
/// All three free slots are in use: which app steps aside?
async fn make_room(c: &Ctx, l: &Link, a: f64, b: f64, new: &str, full: bool) -> Res<()> {
    sync().await; let (list, n) = { let s = e().st(); (s.installed.iter().filter(|x| !x.me && s.signer(&x.signer).is_some_and(|g| g.is_free())).cloned().collect::<Vec<_>>(), s.free_used()) }; if n < 3 && !full { return Ok(()) }
    if list.is_empty() { return Err(Oops::new("All 3 slots are in use", "iOS allows three apps from free Apple IDs, and other sideloaders are using them. Delete one of those, or sign this app with a certificate.")) }
    let r = question("choice", "Which app steps aside?", &format!("iOS allows three apps from free Apple IDs. RubyStore keeps the data of the one you pick, so you can bring it back later. {new} takes its slot."), "", list.iter().map(|x| json!({ "id": x.id, "label": x.name, "sub": format!("Good for {}", plural(((x.expires - now()).max(0) / DAY) as usize, "more day")), "icon": x.icon })).collect(), vec![]).await.ok_or_else(Oops::cancelled)?;
    let x = list.into_iter().find(|x| x.id == r).ok_or_else(Oops::cancelled)?; aside(c, l, &x, a, b).await
}
fn keep_aside(a: &App, data: &Path, n: u64) -> Res<()> { let e = e(); let d = e.paths.at("aside", &a.id); if data != d.join("data") { let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d)?; if data.exists() && std::fs::rename(data, d.join("data")).is_err() { copy_tree(data, &d.join("data"))? } } e.change(|s| { s.installed.retain(|x| x.id != a.id); s.aside.retain(|x| x.id != a.id); let mut x = a.clone(); x.data_bytes = Some(n); x.update = None; s.aside.push(x) }); Ok(()) }
async fn carry_out(c: &Ctx, l: &Link, a: &App, to: &Path, lo: f64, hi: f64) -> Res<u64> { c.step(lo, &format!("Copying what {} saved", a.name)); let mut k = l.container(&a.bundle).await?; let sp = c.span(lo, hi); link::save_data(&mut k, to, |n| sp(1.0 - 1.0 / (1.0 + n as f64 / 40e6))).await }
async fn carry_in(l: &Link, bundle: &str, from: &Path) -> Res<()> { if !from.exists() { return Ok(()) } let mut k = l.container(bundle).await?; link::put_data(&mut k, from, |_| {}).await }
async fn aside(c: &Ctx, l: &Link, a: &App, lo: f64, hi: f64) -> Res<()> {
    if a.lib.is_empty() { return Err(Oops::new("Its file is gone", format!("RubyStore no longer has the file of {}, so it could not bring it back. Add the file again first.", a.name)).once()) } let d = e().paths.at("work", &uid()); let _t = Tmp(d.clone());
    let n = match carry_out(c, l, a, &d, lo, lo + (hi - lo) * 0.8).await { Ok(n) => n, Err(x) if x.kind == Kind::Gone => { question("guide", "Its data cannot be copied", &format!("iOS keeps what {} saved out of RubyStore's reach, because of how it was signed. Setting it aside deletes that data.", a.name), "", vec![json!({ "id": "go", "label": "Set aside without its data" })], vec![]).await.ok_or_else(Oops::cancelled)?; 0 } Err(x) => return Err(x) };
    c.commit(); c.step(lo + (hi - lo) * 0.85, "Freeing its slot"); keep_aside(a, &d, n)?; if let Err(x) = l.uninstall(&a.bundle).await { let mut b = a.clone(); b.data_bytes = None; e().change(|s| { s.aside.retain(|y| y.id != b.id); s.installed.push(b) }); let _ = std::fs::remove_dir_all(e().paths.at("aside", &a.id)); return Err(x) } log!("{} set aside with {} of data", a.name, mb(n)); Ok(())
}
async fn restore(c: &Ctx, id: &str) -> Res<Done> {
    let e = e(); let a = e.st().aside.iter().find(|a| a.id == id).cloned().ok_or("This app is gone.")?; let lib = { let s = e.st(); s.lib(&a.lib).or_else(|| s.library.iter().find(|l| l.bundle == a.orig)).cloned() }.ok_or_else(|| Oops::new("Its file is gone", format!("Add the app file of {} again, then bring it back. Its data is still here.", a.name)))?; let _g = turn(c).await;
    let sg = usable(&a.signer).or_else(|_| usable(""))?; let m = put(c, Put { src: Src::Lib(lib), signer: sg.id, opts: a.opts.clone().unwrap_or_default(), replace: None, id: Some(a.id.clone()), lo: 0.0, hi: 0.88, save: false }).await?; let d = e.paths.at("aside", id).join("data"); let mut note = m.note.clone();
    if d.exists() && a.data_bytes.unwrap_or(0) > 0 { c.step(0.89, "Putting its data back"); let r = match link::open().await { Ok(l) => carry_in(&l, &m.app.bundle, &d).await, Err(x) => Err(x) }; if let Err(x) = r { log!("{x}"); let mut k = a.clone(); k.id = uid(); let _ = std::fs::rename(e.paths.at("aside", id), e.paths.at("aside", &k.id)); e.change(|s| { s.aside.retain(|x| x.id != id); s.aside.push(k) }); return done(format!("{} is back, without its data", m.app.name), "iOS did not let RubyStore put its data back. It is kept under Set aside.") } }
    let _ = std::fs::remove_dir_all(e.paths.at("aside", id)); e.change(|s| s.aside.retain(|x| x.id != id)); if note.is_empty() { note = "It picks up where you left off.".into() } Ok(Done { title: format!("{} is back", m.app.name), text: note, app: m.app.id })
}
/// Forgets an app that is no longer installed. Its file stays, ready to install again.
pub fn gone(id: &str) { e().change(|s| s.installed.retain(|a| a.id != id || a.me)); let _ = std::fs::remove_file(e().paths.at("icons", &format!("app-{id}.png"))); }
/// Drops apps someone deleted from the Home Screen.
pub async fn sync() { if !e().reachable() { return } let Ok(l) = link::open().await else { return }; let Ok(v) = l.apps().await else { return }; if v.is_empty() { return } let have: Vec<String> = v.iter().map(|d| s(d, "CFBundleIdentifier").to_string()).collect(); let miss: Vec<(String, String)> = e().st().installed.iter().filter(|a| !a.me && now() - a.installed.max(a.refreshed) > 120 && !have.contains(&a.bundle)).map(|a| (a.id.clone(), a.name.clone())).collect(); for (id, n) in miss { log!("{n} is no longer installed"); gone(&id) } }

// ---------------------------------------------------------------- refreshing
/// Which apps a refresh would renew. Certificates have nothing to renew.
pub fn due(ids: &[String], all: bool) -> Vec<String> { let s = e().st(); s.installed.iter().filter(|a| { let Some(g) = s.signer(&a.signer) else { return false }; g.apple() && if all { now() - a.refreshed.max(if a.me { 0 } else { a.installed }) > 1800 && (g.is_free() || a.expires < now() + 30 * DAY) } else { ids.contains(&a.id) } }).map(|a| a.id.clone()).collect() }
pub fn soonest(l: &[String]) -> i64 { let s = e().st(); l.iter().filter_map(|i| s.app(i)).map(|a| a.expires).min().unwrap_or(i64::MAX) }
async fn refresh(c: &Ctx, ids: &[String]) -> Res<Done> {
    let e = e(); let _g = turn(c).await; c.step(0.03, "Reaching this iPhone"); let mut apps: Vec<App> = { let s = e.st(); ids.iter().filter_map(|i| s.installed.iter().find(|a| a.id == *i)).cloned().collect() }; apps.sort_by_key(|a| (a.me, a.expires)); if apps.is_empty() { return done("Nothing to refresh", "") } let l = link::open().await?; sync().await;
    let n = apps.len(); let (mut ok, mut bad): (Vec<App>, Vec<(String, Oops)>) = (vec![], vec![]); let mut redone = 0;
    for (i, a) in apps.iter().enumerate() {
        if e.st().app(&a.id).is_none() { continue } let (x, y) = (0.08 + 0.9 * i as f64 / n as f64, 0.08 + 0.9 * (i + 1) as f64 / n as f64); c.step(x, &if n > 1 { format!("Renewing {} ({} of {n})", a.name, i + 1) } else { format!("Renewing {}", a.name) });
        match renew(c, &l, a, x, y).await { Ok(full) => { redone += full as usize; ok.push(e.st().app(&a.id).cloned().unwrap_or_default()) } Err(o) if o.kind == Kind::Cancelled => return Err(o), Err(o) => { log!("{}: {}", a.name, o.text); let stop = matches!(o.kind, Kind::Login | Kind::Net | Kind::Link); bad.push((a.name.clone(), o)); if stop { break } } }
    }
    e.change(|s| s.last_check = now()); if let Some((who, o)) = bad.into_iter().next() { return Err(if ok.is_empty() { o } else { Oops { title: format!("{} did not refresh", who), ..o } }) }
    let d = ok.iter().map(|a| a.expires).min().map(|x| ((x - now()) as f64 / DAY as f64).round() as i64).unwrap_or(7); done(format!("Fresh for {d} days"), if redone == 0 { "Nothing had to be reinstalled.".to_string() } else { format!("{} signed again with the new certificate.", plural(redone, "app")) })
}
/// Renews one app. False: a newer profile was enough. True: it had to be signed again.
async fn renew(c: &Ctx, l: &Link, a: &App, lo: f64, hi: f64) -> Res<bool> {
    let e = e(); let sg = usable(&a.signer)?; let ap = e.apple(&sg.id).await.map_err(|x| x)?; let t = &sg.team_id; let (udid, pn) = { let s = e.st(); (s.phone.udid.clone(), s.phone.name.clone()) }; let login = |x: Oops| { if x.kind == Kind::Login { engine::e().ended(&sg.id); x.fix("signin", &sg.id, "Sign in again") } else { x } };
    if !udid.is_empty() { ap.register(t, &udid, &pn).await.map_err(login)?; } let ids = ap.app_ids(t).await.map_err(login)?; let ai = match ids.iter().find(|x| x.bundle.eq_ignore_ascii_case(&a.bundle)) { Some(x) => x.clone(), None => { let x = ap.add_app_id(t, &a.bundle, &a.name).await?; ap.groups(t, &x, &a.groups).await; x } }; c.at(lo + (hi - lo) * 0.5);
    let p = ap.profile(t, &ai.id).await.map_err(login)?; if !a.cert.is_empty() && p.certs.iter().any(|d| hex(&sha256(d)) == a.cert) { l.profile(&p.raw).await?; e.change(|s| if let Some(x) = s.installed.iter_mut().find(|x| x.id == a.id) { x.expires = p.expires; x.refreshed = now() }); log!("{} renewed", a.name); return Ok(false) }
    log!("{} was signed with a certificate Apple no longer lists; signing it again", a.name); if a.me { return self_put(c, &sg.id, None, lo, hi).await.map(|_| true) }
    let lib = e.st().lib(&a.lib).cloned().ok_or_else(|| Oops::new("Its file is gone", format!("The certificate that signed {} is gone, so it has to be signed again, and RubyStore no longer has its file. Add the file again and install it over this one. Its data stays.", a.name)))?;
    put(c, Put { src: Src::Lib(lib), signer: sg.id.clone(), opts: a.opts.clone().unwrap_or_default(), replace: Some(a.id.clone()), id: None, lo, hi, save: false }).await.map(|_| true)
}
/// What iOS's background time is used for. True when nothing is left to do.
pub async fn background() -> bool {
    let e = e(); let d = due(&[], true); if !e.st().settings.auto_refresh || d.is_empty() || soonest(&d) > now() + 5 * DAY { return true } if busy() { return true } e.quiet.store(!e.active.load(Relaxed), Relaxed); e.probe_now().await; if !e.reachable() { e.quiet.store(false, Relaxed); return false }
    log!("Refreshing in the background"); let id = start(Work::Refresh(d)); let ok = loop { sleep(Duration::from_millis(400)).await; let st = e.jobs.lock().unwrap().iter().find(|j| j.id == id).map(|j| j.status); match st { Some("done") => break true, Some("failed") | None => break false, _ => {} } }; if ok { clear(&id) } e.change(|s| s.last_bg = now()); e.quiet.store(false, Relaxed); ok
}

// ---------------------------------------------------------------- RubyStore itself
async fn self_put(c: &Ctx, signer: &str, file: Option<PathBuf>, lo: f64, hi: f64) -> Res<Made> { let old = e().st().installed.iter().find(|a| a.me).cloned(); put(c, Put { src: file.map(Src::File).unwrap_or(Src::Me), signer: signer.into(), opts: Opts { name: host::brand().into(), ..Default::default() }, replace: old.map(|o| o.id), id: None, lo, hi, save: false }).await }
async fn self_update(c: &Ctx) -> Res<Done> {
    let e = e(); let v = e.look_for_update().await?.ok_or("You have the newest version.")?; let me = e.st().installed.iter().find(|a| a.me).cloned().unwrap_or_default(); let f = e.paths.at("work", &format!("{}.ipa", uid())); let _t = Tmp(f.clone()); c.step(0.02, "Downloading"); let sp = c.span(0.02, 0.4); let g = host::download(v["url"].as_str().unwrap_or(""), &f, move |d, t| if t > 0 { sp(d as f64 / t as f64) }).await?; if g.status >= 400 { return oops(format!("The download answered HTTP {}.", g.status)) }
    if let Some(h) = v["sha256"].as_str() { let f2 = f.clone(); let got = sign::blocking(move || Ok(hex(&sha256(&std::fs::read(f2)?)))).await?; if !got.eq_ignore_ascii_case(h) { return Err(Oops::new("The download is not right", "It does not match what the developer published, so RubyStore did not install it.")) } }
    let i = ipa::inspect(&f)?; if i.bundle != ORIG { return oops("That is not RubyStore.") } let _g = turn(c).await; let same = usable(&me.signer)?.team_id == me.team;
    // Signed by a team that is not here (another sideloader put this copy on): iOS makes the update a second app, so everything moves over to it.
    let m = self_put(c, &me.signer, Some(f), 0.4, if same { 1.0 } else { 0.8 }).await?; if same { host::tell("exit", json!({})); return done("RubyStore is updated", "Open it again.") } hand_on(c, m).await
}
async fn self_sign(c: &Ctx, signer: &str) -> Res<Done> {
    let e = e(); let sg = usable(signer)?; let me = e.st().installed.iter().find(|a| a.me).cloned(); let same = me.as_ref().is_some_and(|m| m.team == sg.team_id); let _g = turn(c).await; let m = self_put(c, &sg.id, None, 0.0, if same { 1.0 } else { 0.8 }).await?; if same { host::tell("exit", json!({})); return done("RubyStore is signed again", "Open it again.") } hand_on(c, m).await
}
/// A second copy with its own ID is installed: hands everything over to it, privately, on this iPhone.
async fn hand_on(c: &Ctx, m: Made) -> Res<Done> {
    c.commit(); c.step(0.82, "Opening the new RubyStore"); let l = tokio::net::TcpListener::bind("127.0.0.1:0").await?; let port = l.local_addr()?.port(); let key = hex(&random::<24>()); host::tell("stay", json!({ "why": "move", "on": true })); let url = format!("{}://handover?port={port}&key={key}", m.app.scheme);
    // A new developer has to be allowed before iOS opens the copy, so that gets as many tries as it takes.
    while host::ask("open.app", json!({ "bundle": m.app.bundle, "scheme": m.app.scheme, "url": url })).await.is_err() {
        c.step(0.82, "Waiting for the new copy"); if crate::engine::question("guide", "One more step to keep your setup", "The new copy is installed, but iOS did not open it yet. Your apps and settings move over as soon as it opens.", "", vec![json!({ "id": "go", "label": "Open the new copy" })], vec!["If iOS says the developer is not trusted, allow it in Settings, General, VPN & Device Management".into(), "Come back here, to the old copy, and tap the button".into()]).await.is_none() { host::tell("stay", json!({ "why": "move", "on": false })); return Err(Oops::new("Nothing was moved yet", "This copy still has everything, so keep it. To try again, sign it another way with the same signer.").once()) }
    }
    let c2 = c.clone(); let r = timeout(Duration::from_secs(600), give(l, &key, move |x| c2.at(0.82 + 0.17 * x))).await; host::tell("stay", json!({ "why": "move", "on": false }));
    match r { Ok(Ok(())) => done("Moved", "The new RubyStore has everything. You can delete this one."), _ => Err(Oops::new("The move did not finish", "The new RubyStore is installed but did not fetch your apps and settings. Try again from here.")) }
}
const MOVE: [&str; 5] = ["files", "icons", "aside", "tweaks", "sources"];
fn walk(d: &Path, root: &Path, o: &mut Vec<String>) { for f in std::fs::read_dir(d).into_iter().flatten().flatten() { let p = f.path(); if p.is_dir() { walk(&p, root, o) } else if let Ok(r) = p.strip_prefix(root) { o.push(r.to_string_lossy().into_owned()) } } }
/// The old copy's half: a one-time server only the new copy knows the address of.
async fn give(l: tokio::net::TcpListener, key: &str, p: impl Fn(f64)) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader}; let e = e(); let root = e.paths.dir.clone(); let mut files = vec![]; for d in MOVE { walk(&root.join(d), &root, &mut files) } let mut secrets = serde_json::Map::new(); let mut names = vec!["pair.mac".to_string(), "pair.self".into()]; for s in &e.st().signers { if s.apple() { names.push(format!("apple.{}", s.id)); names.push(format!("cert.{}", s.team_id)) } else { names.push(format!("cert.{}", s.id)); names.push(format!("prof.{}", s.id)) } } for n in names { if let Some(b) = host::secret(&n).await { secrets.insert(n, json!(b64(&b))); } }
    let man = json!({ "state": *e.st(), "secrets": secrets, "files": files, "bundle": e.app.bundle }).to_string().into_bytes(); let mut sent = 0usize;
    loop {
        let (s, _) = l.accept().await?; let mut s = BufReader::new(s); let mut head = String::new(); s.read_line(&mut head).await?; loop { let mut x = String::new(); if s.read_line(&mut x).await? == 0 || x.trim().is_empty() { break } } let path = head.split_whitespace().nth(1).unwrap_or("").to_string(); let Some(what) = path.strip_prefix(&format!("/{key}/")) else { s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?; continue };
        if what == "done" { s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?; s.flush().await?; return Ok(()) } if what == "list" { s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", man.len()).as_bytes()).await?; s.write_all(&man).await?; s.flush().await?; continue }
        let Some(f) = what.parse::<usize>().ok().and_then(|i| files.get(i)) else { s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?; continue }; let mut f = tokio::fs::File::open(root.join(f)).await?; let n = f.metadata().await?.len(); s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n").as_bytes()).await?; let mut b = vec![0u8; 256 << 10]; loop { let k = f.read(&mut b).await?; if k == 0 { break } s.write_all(&b[..k]).await?; } s.flush().await?; sent += 1; p(sent as f64 / files.len().max(1) as f64);
    }
}
/// The new copy's half.
async fn move_in(c: &Ctx, port: u16, key: &str) -> Res<Done> {
    if port == 0 || key.len() < 40 || !key.bytes().all(|b| b.is_ascii_hexdigit()) { return oops("That link is not from RubyStore.") } let e = e(); if (!e.st().signers.is_empty() || !e.st().library.is_empty()) && crate::engine::question("pick", "Bring over the other copy's setup?", "This copy already has its own signers or apps. What the other copy has would take their place.", "", vec![json!({ "id": "yes", "label": "Yes, use the other copy's" }), json!({ "id": "no", "label": "No, keep what is here" })], vec![]).await.as_deref() != Some("yes") { return Err(Oops::new("Nothing was moved", "Both copies keep what they have.").once()) }
    c.commit(); c.step(0.05, "Taking over your apps and settings"); let base = format!("http://127.0.0.1:{port}/{key}"); let v = host::get(&format!("{base}/list")).await?.json().ok_or("The other RubyStore did not answer. Open it and try again.")?; let files: Vec<String> = v["files"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for (i, f) in files.iter().enumerate() { if f.split('/').any(|x| x == "..") || !MOVE.contains(&f.split('/').next().unwrap_or("")) { continue } let d = e.paths.dir.join(f); std::fs::create_dir_all(d.parent().unwrap())?; host::download(&format!("{base}/{i}"), &d, |_, _| {}).await?; c.at(0.05 + 0.8 * (i + 1) as f64 / files.len() as f64) }
    if let Some(m) = v["secrets"].as_object() { for (k, x) in m { if let Some(b) = x.as_str().and_then(unb64) { host::set_secret(k, &b).await? } } } let mut st: Store = serde_json::from_value(v["state"].clone()).map_err(|x| Oops::say(x.to_string()))?; let me = e.st().installed.iter().find(|a| a.me).cloned(); st.installed.retain(|a| !a.me); if let Some(mut m) = me { m.signer = st.signers.iter().find(|s| s.team_id == m.team).map(|s| s.id.clone()).unwrap_or_default(); st.installed.push(m) } st.moving.clear(); st.setup_done = true; st.rebase(&e.paths.dir); e.change(|s| *s = st); let _ = host::get(&format!("{base}/done")).await;
    let old = v["bundle"].as_str().unwrap_or("").to_string(); c.step(0.9, "Removing the old copy"); e.probe_now().await; let away = if e.reachable() && !old.is_empty() && old != e.app.bundle { match link::open().await { Ok(l) => { sleep(Duration::from_secs(1)).await; l.uninstall(&old).await.is_ok() } Err(_) => false } } else { false }; done("Moved in", if away { "Your apps and settings are here, and the old copy is gone." } else { "Your apps and settings are here. Delete the old RubyStore from your Home Screen." })
}
