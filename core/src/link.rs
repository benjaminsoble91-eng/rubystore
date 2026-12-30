//! Reaching the services of the iPhone RubyStore runs on, and what they do: install, remove, renew, read app data.
//! Two ways in: straight over the phone's own Wi-Fi address (needs a pairing record a computer made), or around a loopback VPN.
use crate::{engine, host, util::*};
use idevice::{Idevice, IdeviceError, ReadWrite, core_device_proxy::CoreDeviceProxy, IdeviceService, afc::{AfcClient, opcode::AfcFopenMode}, lockdown::LockdownClient, pairing_file::PairingFile, remote_pairing::{RemotePairingClient, RpPairingFile, RpPairingSocket, connect_tls_psk_tunnel_native}, rsd::RsdHandshake, tcp::{adapter::Adapter, handle::AdapterHandle}};
use plist::Value as P;
use serde_json::{Value, json};
use std::{net::{IpAddr, Ipv4Addr, SocketAddr}, path::Path, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpSocket, TcpStream}, task::JoinHandle, time::timeout};

/// Warnings from the device library go to RubyStore's log. Nothing below that: its finer messages can hold file contents.
struct Ear;
impl tracing::Subscriber for Ear {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool { *m.level() <= tracing::Level::WARN && (m.target().starts_with("idevice") || m.target().starts_with("jktcp")) }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id { tracing::span::Id::from_u64(1) }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {} fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {} fn enter(&self, _: &tracing::span::Id) {} fn exit(&self, _: &tracing::span::Id) {}
    fn event(&self, e: &tracing::Event<'_>) { struct V(String); impl tracing::field::Visit for V { fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn std::fmt::Debug) { if f.name() == "message" { self.0 = format!("{v:?}").chars().take(400).collect() } } } let mut v = V(String::new()); e.record(&mut v); log!("Link: {}", v.0) }
}
pub fn listen_in() { let _ = tracing::subscriber::set_global_default(Ear); }
pub type Io = Box<dyn ReadWrite>;
const ME: &str = "RubyStore";
#[derive(Clone, Copy, PartialEq, Eq, Debug)] pub enum Via { Direct, Vpn }
enum Way { Tunnel(tokio::sync::Mutex<AdapterHandle>, RsdHandshake), Classic(Dial, PairingFile) }
pub struct Link { pub via: Via, way: Way, pub udid: String, pub name: String, pub os: String, pub product: String, pub took: f64, _keep: Vec<Alive>, born: Instant }
struct Alive(JoinHandle<()>);
impl Drop for Alive { fn drop(&mut self) { self.0.abort() } }

// ---------------------------------------------------------------- sockets
#[derive(Clone, Debug)] pub enum Dial { Own(Ipv4Addr), At(IpAddr) }
impl Dial {
    async fn to(&self, port: u16, secs: u64) -> std::io::Result<TcpStream> {
        let f = async { match self { Dial::Own(a) => own_socket(*a, port).await, Dial::At(a) => { let s = if a.is_ipv4() { TcpSocket::new_v4()? } else { TcpSocket::new_v6()? }; pin(&s, a); s.connect(SocketAddr::new(*a, port)).await } } };
        let s = timeout(Duration::from_secs(secs), f).await.map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "no answer"))??; let _ = s.set_nodelay(true); Ok(s)
    }
}
/// A loopback-bound IPv6 socket aimed at the phone's own Wi-Fi address (as an IPv4-mapped one): the one kind of
/// connection iOS lets an app make to its own pairing service without a VPN.
#[cfg(target_os = "ios")]
async fn own_socket(a: Ipv4Addr, port: u16) -> std::io::Result<TcpStream> {
    use std::os::fd::FromRawFd;
    let s = unsafe {
        let fd = libc::socket(libc::AF_INET6, libc::SOCK_STREAM, 0); if fd < 0 { return Err(std::io::Error::last_os_error()) } let (z, one, lo): (i32, i32, u32) = (0, 1, libc::if_nametoindex(c"lo0".as_ptr())); libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_NOSIGPIPE, &one as *const _ as _, 4);
        libc::setsockopt(fd, libc::IPPROTO_IPV6, libc::IPV6_V6ONLY, &z as *const _ as _, 4); if libc::setsockopt(fd, libc::IPPROTO_IPV6, 125 /* IPV6_BOUND_IF */, &lo as *const _ as _, 4) != 0 { let e = std::io::Error::last_os_error(); libc::close(fd); return Err(e) }
        libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK); TcpSocket::from_raw_fd(fd)
    };
    s.connect(SocketAddr::new(IpAddr::V6(a.to_ipv6_mapped()), port)).await
}
#[cfg(not(target_os = "ios"))]
async fn own_socket(a: Ipv4Addr, port: u16) -> std::io::Result<TcpStream> { TcpSocket::new_v4()?.connect(SocketAddr::new(IpAddr::V4(a), port)).await }

struct Net { name: String, addr: Ipv4Addr, peer: Option<Ipv4Addr>, mask: u32 }
fn interfaces() -> Vec<Net> {
    let mut o = vec![]; unsafe { let mut p: *mut libc::ifaddrs = std::ptr::null_mut(); if libc::getifaddrs(&mut p) != 0 { return o } let mut i = p;
        let v4 = |s: *mut libc::sockaddr| if s.is_null() || (*s).sa_family as i32 != libc::AF_INET { None } else { Some(Ipv4Addr::from(u32::from_be((*(s as *const libc::sockaddr_in)).sin_addr.s_addr))) };
        while !i.is_null() { let x = &*i; i = x.ifa_next; if x.ifa_flags as i32 & libc::IFF_UP == 0 { continue } let Some(a) = v4(x.ifa_addr) else { continue };
            #[cfg(target_vendor = "apple")] let peer = if x.ifa_flags as i32 & libc::IFF_POINTOPOINT != 0 { v4(x.ifa_dstaddr) } else { None };
            #[cfg(not(target_vendor = "apple"))] let peer = None;
            o.push(Net { name: std::ffi::CStr::from_ptr(x.ifa_name).to_string_lossy().into_owned(), addr: a, peer, mask: v4(x.ifa_netmask).map(u32::from).unwrap_or(0) }); }
        libc::freeifaddrs(p); } o
}
/// Keeps connections to the loopback address inside the VPN, also when the phone would rather use cellular.
fn pin(_s: &TcpSocket, _a: &IpAddr) {
    #[cfg(target_os = "ios")] if let IpAddr::V4(t) = _a { let n = interfaces(); let u = |x: &&Net| x.name.starts_with("utun"); if let Some(i) = n.iter().filter(u).find(|x| x.peer == Some(*t) || (x.mask != 0 && u32::from(x.addr) & x.mask == u32::from(*t) & x.mask)) { use std::os::fd::AsRawFd; unsafe { let c = std::ffi::CString::new(i.name.clone()).unwrap(); let ix = libc::if_nametoindex(c.as_ptr()); if ix > 0 { libc::setsockopt(_s.as_raw_fd(), libc::IPPROTO_IP, 25 /* IP_BOUND_IF */, &ix as *const _ as _, 4); } } } }
}
/// The phone's own address on Wi-Fi (or its hotspot's).
pub fn own_addresses() -> Vec<Ipv4Addr> { if let Some(t) = engine::e().app.test_direct { return vec![t] } let mut n: Vec<Net> = interfaces().into_iter().filter(|x| (x.name.starts_with("en") || x.name.starts_with("bridge")) && !x.addr.is_link_local() && !x.addr.is_loopback()).collect(); n.sort_by_key(|x| (x.name != "en0", !x.name.starts_with("en"))); n.into_iter().map(|x| x.addr).collect() }
fn vpn_addresses() -> Vec<IpAddr> { if let Some(t) = engine::e().app.test_vpn { return vec![t.into()] } vec![Ipv4Addr::new(10, 7, 0, 1).into()] }
pub fn on_wifi() -> bool { !own_addresses().is_empty() }
const RP: u16 = 49152;
/// Whether something answers at the loopback address: a VPN that hands connections back is on.
pub async fn vpn_answers() -> bool { if cfg!(target_os = "ios") && !interfaces().iter().any(|n| n.name.starts_with("utun")) { return false } for a in vpn_addresses() { for p in [RP, 62078] { match Dial::At(a).to(p, 1).await { Ok(_) => return true, Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => return true, _ => {} } } } false }

// ---------------------------------------------------------------- opening a link
fn fail(e: impl std::fmt::Display) -> String { e.to_string() }
/// Both kinds of pairing a file can hold.
pub fn read_pairing(b: &[u8]) -> (Option<PairingFile>, Option<RpPairingFile>) { (PairingFile::from_bytes(b).ok(), RpPairingFile::from_bytes(b).ok().filter(|p| !p.identifier().is_empty())) }

async fn direct(pf: &PairingFile) -> Result<Link, String> {
    let mut last = "no Wi-Fi address".to_string();
    for a in own_addresses() { match timeout(Duration::from_secs(10), lockdown(Dial::Own(a), pf, Via::Direct)).await { Ok(Ok(l)) => return Ok(l), Ok(Err(e)) => last = e, Err(_) => last = "no answer in 10 seconds".into() } } Err(last)
}
async fn lockdown(d: Dial, pf: &PairingFile, via: Via) -> Result<Link, String> {
    let t0 = Instant::now(); let s = d.to(62078, 4).await.map_err(fail)?; let mut ld = LockdownClient::new(Idevice::new(Box::new(s), ME)); let legacy = ld.start_session(pf).await.map_err(fail)?;
    let get = |v: Result<P, IdeviceError>| v.ok().and_then(|x| x.as_string().map(String::from)).unwrap_or_default();
    let os = get(ld.get_value(Some("ProductVersion"), None).await); let udid = get(ld.get_value(Some("UniqueDeviceID"), None).await); let name = get(ld.get_value(Some("DeviceName"), None).await); let product = get(ld.get_value(Some("ProductType"), None).await); let mut keep = vec![];
    if let Ok(h) = service_via(&mut ld, &d, pf, legacy, "com.apple.mobile.heartbeat").await { keep.push(Alive(tokio::spawn(beat(h)))) }   // iOS ends the session of a host that stops answering
    let mut way = Way::Classic(d.clone(), pf.clone());
    if ver_cmp(&os, "17.4").is_ge() || os.is_empty() {
        match async { let io = service_via(&mut ld, &d, pf, legacy, "com.apple.internal.devicecompute.CoreDeviceProxy").await?; let p = CoreDeviceProxy::from_stream(Idevice::new(io, ME)).await.map_err(fail)?; let port = p.tunnel_info().server_rsd_port; let h = p.create_software_tunnel().map_err(fail)?.to_async_handle(); discover(h, port).await }.await { Ok((h, r)) => way = Way::Tunnel(tokio::sync::Mutex::new(h), r), Err(e) => log!("No tunnel ({e}); using the plain services") }
    }
    keep.push(Alive(tokio::spawn(async move { let _hold = ld; std::future::pending::<()>().await })));
    Ok(Link { via, way, udid, name, os, product, took: t0.elapsed().as_secs_f64(), _keep: keep, born: Instant::now() })
}
async fn service_via(ld: &mut LockdownClient, d: &Dial, pf: &PairingFile, legacy: bool, name: &str) -> Result<Io, String> {
    let (port, ssl) = ld.start_service(name).await.map_err(fail)?; let mut i = Idevice::new(Box::new(d.to(port, 5).await.map_err(fail)?), ME); if ssl { i.start_session(pf, legacy).await.map_err(fail)?; } i.get_socket().ok_or_else(|| "closed".into())
}
async fn beat(io: Io) { let mut p = Plists(io); loop { match timeout(Duration::from_secs(120), p.recv()).await { Ok(Ok(d)) if s(&d, "Command") == "Marco" => { let mut r = Dict::new(); r.insert("Command".into(), P::String("Polo".into())); if p.send(r).await.is_err() { return } } Ok(Ok(_)) => {} _ => return } } }
async fn discover(mut h: AdapterHandle, port: u16) -> Result<(AdapterHandle, RsdHandshake), String> { let s = timeout(Duration::from_secs(6), h.connect(port)).await.map_err(|_| "the tunnel did not answer")?.map_err(fail)?; let r = timeout(Duration::from_secs(8), RsdHandshake::new(s)).await.map_err(|_| "no service list")?.map_err(fail)?; Ok((h, r)) }

/// Over the VPN with a pairing made on this iPhone.
async fn remote(at: IpAddr, port: u16, pf: &mut RpPairingFile) -> Result<Link, String> {
    let t0 = Instant::now(); let d = Dial::At(at); let s = d.to(port, 4).await.map_err(|e| format!("{at}:{port}: {e}"))?; let mut c = RemotePairingClient::new(RpPairingSocket::new(s), ME);
    let step = |e: String, w: &str| format!("{w}: {e}"); timeout(Duration::from_secs(6), c.attempt_pair_verify()).await.map_err(|_| "no greeting".to_string())?.map_err(|e| step(fail(e), "greeting"))?;
    timeout(Duration::from_secs(8), c.validate_pairing(pf)).await.map_err(|_| "no answer to the pairing".to_string())?.map_err(|e| match e { IdeviceError::RemotePairing(_) => "unpaired".to_string(), e => step(fail(e), "pairing") })?;
    let tp = timeout(Duration::from_secs(8), c.create_tcp_listener()).await.map_err(|_| "no tunnel port".to_string())?.map_err(|e| step(fail(e), "tunnel port"))?; let ts = d.to(tp, 5).await.map_err(|e| step(fail(e), "tunnel"))?;
    let t = timeout(Duration::from_secs(10), connect_tls_psk_tunnel_native(ts, c.encryption_key())).await.map_err(|_| "the tunnel did not start".to_string())?.map_err(|e| step(fail(e), "tunnel start"))?; let i = t.info.clone();
    let (ours, theirs) = (i.client_address.parse::<IpAddr>().map_err(fail)?, i.server_address.parse::<IpAddr>().map_err(fail)?); let mut a = Adapter::new(Box::new(t.into_inner()), ours, theirs); a.set_mss((i.mtu as usize).min(8192) - 60); let (h, r) = discover(a.to_async_handle(), i.server_rsd_port).await?;
    let p = |k: &str| r.properties.get(k).and_then(|v| v.as_string()).unwrap_or("").to_string(); let (udid, os, product) = (p("UniqueDeviceID"), p("OSVersion"), p("ProductType")); let keep = vec![Alive(tokio::spawn(async move { let _hold = c; std::future::pending::<()>().await }))];
    let mut l = Link { via: Via::Vpn, way: Way::Tunnel(tokio::sync::Mutex::new(h), r), udid, name: String::new(), os, product, took: t0.elapsed().as_secs_f64(), _keep: keep, born: Instant::now() };
    if let Ok(io) = l.service("com.apple.mobile.heartbeat").await { l._keep.push(Alive(tokio::spawn(beat(io)))) } Ok(l)
}

#[derive(Default, Clone)] pub struct Pairs { pub mac: Option<PairingFile>, pub me: Option<RpPairingFile> }
pub async fn pairs() -> Pairs { let m = host::secret("pair.mac").await.and_then(|b| read_pairing(&b).0); let r = host::secret("pair.self").await.and_then(|b| read_pairing(&b).1); Pairs { mac: m, me: r } }

static CACHE: Mutex<Option<Arc<Link>>> = Mutex::new(None);
static LAST_PORT: Mutex<u16> = Mutex::new(RP);
static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub fn forget() { *CACHE.lock().unwrap() = None; }
/// A working link, new or still open from a moment ago.
pub async fn open() -> Res<Arc<Link>> {
    let _g = ONE.lock().await; let c = CACHE.lock().unwrap().clone();
    if let Some(l) = c { if l.born.elapsed() < Duration::from_secs(600) && l.alive().await { return Ok(l) } forget(); }
    let l = Arc::new(fresh().await?); log!("Connected {} in {:.2} s (iOS {})", if l.via == Via::Direct { "directly" } else { "through the VPN" }, l.took, l.os); *CACHE.lock().unwrap() = Some(l.clone());
    let e = engine::e(); e.change(|s| { if !l.udid.is_empty() { s.phone.udid = l.udid.clone(); } if !l.name.is_empty() { s.phone.name = l.name.clone(); } if !l.product.is_empty() { s.phone.product = l.product.clone(); } }); Ok(l)
}
async fn fresh() -> Res<Link> {
    let mut p = pairs().await; if p.mac.is_none() && p.me.is_none() { return Err(Oops::new("Not paired yet", "iOS only installs apps for a host this iPhone trusts. Pairing takes a minute and only happens once.").fix("pair", "", "Pair this iPhone").kind(Kind::Link)) }
    let wifi = on_wifi(); let mut why = vec![];
    if let Some(m) = &p.mac { match direct(m).await { Ok(l) => return Ok(l), Err(e) => { log!("Direct connection: {e}"); why.push(e) } } }
    let vpn = vpn_answers().await; let mut unpaired = false;
    if vpn { for a in vpn_addresses() {
        if let Some(r) = &mut p.me {
            let first = *LAST_PORT.lock().unwrap(); let mut tried = vec![]; let mut found: Option<Vec<u16>> = None; let mut next = Some(first);
            while let Some(port) = next.take().or_else(|| found.as_mut().and_then(|f| f.pop())) {
                if tried.contains(&port) { continue } tried.push(port); let mut again = 0;
                loop { match remote(a, port, r).await { Ok(l) => { *LAST_PORT.lock().unwrap() = port; return Ok(l) } Err(e) => { log!("Through the VPN: {e}"); if e == "unpaired" { unpaired = true; break } again += 1; let soft = e.contains("tunnel") || e.contains("service list"); why.push(e); if !soft || again > 1 { break } tokio::time::sleep(Duration::from_millis(400)).await; } } }
                if unpaired { break } if found.is_none() { found = Some(find_port(a).await) }
            }
        }
        if let (Some(m), false) = (&p.mac, unpaired) { if ver_cmp(&engine::e().app.os, "26.4").is_lt() { match timeout(Duration::from_secs(12), lockdown(Dial::At(a), m, Via::Vpn)).await { Ok(Ok(l)) => return Ok(l), Ok(Err(e)) => { log!("Through the VPN: {e}"); why.push(e) } Err(_) => why.push("no answer".into()) } } }
    } }
    engine::e().probe(); let o = |t: &str, x: &str| Oops::new(t, x).kind(Kind::Link); let app = engine::e().vpn_app();
    let refused = why.iter().any(|w| { let w = w.to_lowercase(); w.contains("invalidhostid") || w.contains("invalid host") || w.contains("pairing") && w.contains("invalid") });
    if unpaired || (refused && (p.me.is_none() || !vpn)) { return Err(o("Pair again", "This iPhone no longer accepts RubyStore's pairing. That happens after a reset of trusted computers or a restore.").fix("pair", "", "Pair again")) }
    if !vpn { return Err(if !wifi { o("Join Wi-Fi", "iOS only answers RubyStore over Wi-Fi. Join a network, then try again.") } else if p.mac.is_some() && p.me.is_none() { o("No answer from this iPhone", "The direct connection did not work here. A loopback VPN gets around that.").fix("vpn", "", "Show me how") } else { o(&format!("Turn on {app}"), "It hands the connection back to this iPhone, so RubyStore can talk to it. Nothing leaves your phone.").fix("vpn", "", "Show me how") }) }
    Err(if !wifi { o("Join Wi-Fi", &format!("{app} is on, but iOS only answers over Wi-Fi. Join a network, then try again.")) } else { o("This iPhone did not answer", &format!("{app} is on, but iOS did not pick up. Turn it off and on again. If that does not help, pair again or restart this iPhone.")).fix("connection", "", "Connection") })
}
/// The pairing service can move: ask the network for it, then knock on the usual range.
async fn find_port(a: IpAddr) -> Vec<u16> {
    let mut v: Vec<u16> = host::ask("bonjour.rp", json!({ "secs": 3 })).await.ok().and_then(|x| x["ports"].as_array().map(|p| p.iter().filter_map(|x| x.as_u64().map(|x| x as u16)).collect())).unwrap_or_default(); if !v.is_empty() { return v }
    log!("Looking for the pairing service's port"); let t0 = Instant::now(); let (mut silent, mut mute) = (0, 0);   // iOS hands out ports in order from 49152, so it is usually near the start
    for base in (RP as u32..65536).step_by(64) {
        let t: Vec<_> = (base..(base + 64).min(65536)).filter(|p| *p != 62078).map(|p| { let p = p as u16; tokio::spawn(async move { (p, knock(a, p).await) }) }).collect(); let mut hush = 0;
        for x in t { match x.await { Ok((p, Knock::Pairing)) => v.push(p), Ok((_, Knock::Nothing)) => hush += 1, Ok((_, Knock::Mute)) => mute += 1, _ => {} } }
        if !v.is_empty() { log!("Found it at {} after {:.1} s", v[0], t0.elapsed().as_secs_f64()); break } silent = if hush > 60 { silent + 1 } else { 0 }; if silent > 1 || mute > 48 || t0.elapsed() > Duration::from_secs(40) { log!("It is not where RubyStore looked"); break }
    } v.reverse(); v
}
enum Knock { Closed, Nothing, Mute, Pairing }
async fn knock(a: IpAddr, p: u16) -> Knock { let s = match Dial::At(a).to(p, 1).await { Ok(s) => s, Err(e) if e.kind() == std::io::ErrorKind::TimedOut => return Knock::Nothing, Err(_) => return Knock::Closed }; let mut c = RemotePairingClient::new(RpPairingSocket::new(s), ME); match timeout(Duration::from_secs(2), c.attempt_pair_verify()).await { Ok(Ok(_)) => Knock::Pairing, Ok(Err(_)) => Knock::Closed, Err(_) => Knock::Mute } }

// ---------------------------------------------------------------- services
/// Length-prefixed plists, the way most of the phone's services talk.
pub struct Plists(pub Io);
impl Plists {
    pub async fn send(&mut self, d: Dict) -> std::io::Result<()> { let b = dict_xml(&d); self.0.write_all(&(b.len() as u32).to_be_bytes()).await?; self.0.write_all(&b).await?; self.0.flush().await }
    pub async fn recv(&mut self) -> std::io::Result<Dict> { let n = self.0.read_u32().await? as usize; if n > 256 << 20 { return Err(std::io::Error::other("too long")) } let mut b = vec![0; n]; self.0.read_exact(&mut b).await?; read_plist(&b).ok_or_else(|| std::io::Error::other("not a plist")) }
}
fn dict(v: Vec<(&str, P)>) -> Dict { let mut d = Dict::new(); for (k, x) in v { d.insert(k.into(), x); } d }
fn st(x: &str) -> P { P::String(x.into()) }
fn lost(e: impl std::fmt::Display) -> Oops { forget(); Oops::new("The connection dropped", format!("This iPhone stopped answering part way ({e}). Try again.")).kind(Kind::Link) }

impl Link {
    async fn alive(&self) -> bool { matches!(timeout(Duration::from_secs(3), self.service("com.apple.mobile.installation_proxy")).await, Ok(Ok(_))) }
    pub async fn service(&self, name: &str) -> Result<Io, String> {
        match &self.way {
            Way::Tunnel(h, r) => { let x = r.services.get(&format!("{name}.shim.remote")).ok_or_else(|| format!("{name} is not offered"))?; let io = { let mut h = h.lock().await; timeout(Duration::from_secs(6), h.connect(x.port)).await.map_err(|_| "no answer")?.map_err(fail)? }; let mut i = Idevice::new(Box::new(io), ME); timeout(Duration::from_secs(6), i.rsd_checkin()).await.map_err(|_| "no answer")?.map_err(fail)?; i.get_socket().ok_or_else(|| "closed".into()) }
            Way::Classic(d, pf) => { let s = d.to(62078, 4).await.map_err(fail)?; let mut ld = LockdownClient::new(Idevice::new(Box::new(s), ME)); let legacy = ld.start_session(pf).await.map_err(fail)?; service_via(&mut ld, d, pf, legacy, name).await }
        }
    }
    async fn plists(&self, name: &str) -> Res<Plists> { self.service(name).await.map(Plists).map_err(lost) }
    async fn afc(&self) -> Res<AfcClient> { Ok(AfcClient::new(Idevice::new(self.service("com.apple.afc").await.map_err(lost)?, ME))) }

    /// Sends the app over and has iOS install it. `p(phase, 0..=1)`: 0 sending, 1 installing.
    pub async fn install(&self, ipa: &Path, bundle: &str, upgrade: bool, p: impl Fn(u8, f64)) -> Res<()> {
        let mut a = self.afc().await?; let dir = "PublicStaging"; let _ = a.mk_dir(dir).await; let name = format!("{dir}/ruby-{}.ipa", &uid()[..8]);
        if let Ok(l) = a.list_dir(dir).await { for f in l { if f.starts_with("ruby-") { let _ = a.remove(format!("{dir}/{f}")).await; } } }
        let total = ipa.metadata()?.len().max(1); let mut f = tokio::fs::File::open(ipa).await?; let mut done = 0u64;
        { let mut o = a.open(&name, AfcFopenMode::WrOnly).await.map_err(lost)?; let mut b = vec![0u8; 1 << 20];
          loop { let mut n = 0; while n < b.len() { let k = f.read(&mut b[n..]).await?; if k == 0 { break } n += k; } if n == 0 { break }
              timeout(Duration::from_secs(60), o.write_entire(&b[..n])).await.map_err(|_| lost("no answer"))?.map_err(|e| { let t = e.to_string(); if t.to_lowercase().contains("space") { Oops::new("This iPhone is full", "There is not enough free space for this app. Free some up and try again.") } else { lost(t) } })?; done += n as u64; p(0, done as f64 / total as f64); }
          o.close().await.map_err(lost)?; }
        let r = self.proxy(dict(vec![("Command", st(if upgrade { "Upgrade" } else { "Install" })), ("PackagePath", st(&name)), ("ClientOptions", P::Dictionary(dict(vec![("CFBundleIdentifier", st(bundle))])))]), 600, |x| p(1, x)).await;
        if let Ok(mut a) = self.afc().await { let _ = a.remove(&name).await; } r
    }
    async fn proxy(&self, d: Dict, secs: u64, p: impl Fn(f64)) -> Res<()> {
        let mut c = self.plists("com.apple.mobile.installation_proxy").await?; c.send(d).await.map_err(lost)?;
        loop {
            let r = timeout(Duration::from_secs(secs), c.recv()).await.map_err(|_| lost("no answer"))?.map_err(lost)?;
            if let Some(e) = r.get("Error").and_then(|x| x.as_string()) { return Err(refusal(e, s(&r, "ErrorDescription"), r.get("ErrorDetail").and_then(|x| x.as_signed_integer()).unwrap_or(0))) }
            if let Some(x) = r.get("PercentComplete").and_then(|x| x.as_unsigned_integer()) { p(x as f64 / 100.0) } if s(&r, "Status") == "Complete" { return Ok(()) }
        }
    }
    pub async fn uninstall(&self, bundle: &str) -> Res<()> { self.proxy(dict(vec![("Command", st("Uninstall")), ("ApplicationIdentifier", st(bundle))]), 120, |_| {}).await }
    /// Apps someone sideloaded or installed here: ID to its details.
    pub async fn apps(&self) -> Res<Vec<Dict>> {
        let mut c = self.plists("com.apple.mobile.installation_proxy").await?; let want = ["CFBundleIdentifier", "CFBundleDisplayName", "CFBundleName", "CFBundleShortVersionString", "SignerIdentity", "ProfileValidated", "Entitlements"];
        c.send(dict(vec![("Command", st("Browse")), ("ClientOptions", P::Dictionary(dict(vec![("ApplicationType", st("User")), ("ReturnAttributes", arr(want.iter().map(|x| x.to_string()).collect()))])))])).await.map_err(lost)?; let mut o = vec![];
        loop { let r = timeout(Duration::from_secs(30), c.recv()).await.map_err(|_| lost("no answer"))?.map_err(lost)?; if let Some(a) = r.get("CurrentList").and_then(|x| x.as_array()) { o.extend(a.iter().filter_map(|x| x.as_dictionary().cloned())) } if s(&r, "Status") == "Complete" || r.contains_key("Error") { return Ok(o) } }
    }
    /// Renews an app by giving iOS a newer profile for it: no reinstall.
    pub async fn profile(&self, raw: &[u8]) -> Res<()> {
        let mut c = self.plists("com.apple.misagent").await?; c.send(dict(vec![("MessageType", st("Install")), ("Profile", P::Data(raw.to_vec())), ("ProfileType", st("Provisioning"))])).await.map_err(lost)?; let r = timeout(Duration::from_secs(30), c.recv()).await.map_err(|_| lost("no answer"))?.map_err(lost)?;
        match r.get("Status").and_then(|x| x.as_unsigned_integer().or_else(|| x.as_signed_integer().map(|v| v as u64))) { Some(0) => Ok(()), x => Err(Oops::new("iOS did not take the new profile", format!("It answered {:#x}. Refreshing again usually fixes it.", x.unwrap_or(0) as u32))) }
    }
    /// An app's own files. iOS allows this for apps signed for development.
    pub async fn container(&self, bundle: &str) -> Res<AfcClient> {
        let mut c = self.plists("com.apple.mobile.house_arrest").await?; c.send(dict(vec![("Command", st("VendContainer")), ("Identifier", st(bundle))])).await.map_err(lost)?; let r = timeout(Duration::from_secs(20), c.recv()).await.map_err(|_| lost("no answer"))?.map_err(lost)?;
        if s(&r, "Status") != "Complete" { return Err(Oops::new("Its data is out of reach", format!("iOS does not let RubyStore read this app's files ({}).", s(&r, "Error"))).kind(Kind::Gone)) } Ok(AfcClient::new(Idevice::new(c.0, ME)))
    }
}

/// iOS's reasons, in words and with something to do about them.
fn refusal(e: &str, d: &str, n: i64) -> Oops {
    let all = format!("{e} {d}"); let has = |x: &str| all.contains(x) || format!("{:#x}", n as u32) == x; log!("iOS: {e}: {d}");
    let o = |t: &str, x: &str| Oops::new(t, x);
    if has("maximum number of apps") || has("0xe8008021") || has("ApplicationLimit") { return o("All 3 slots are in use", "iOS allows three apps signed with free Apple IDs. Set one aside and its slot is free again.").kind(Kind::Slots) }
    if has("0xe8008018") || has("no longer valid") { return o("This certificate was revoked", "Apple withdrew it, so iOS will not install anything signed with it. Sign with something else.").fix("signers", "", "Choose a signer").once() }
    if has("0xe8008012") { return o("This certificate is not for this iPhone", "Its profile lists other devices. You need one made for this iPhone.").fix("signers", "", "Choose a signer").once() }
    if has("0xe8008015") || has("valid provisioning profile") { return o("iOS did not accept the signature", "It has no valid profile for this app. Trying again makes a new one.") }
    if has("0xe8008011") { return o("This certificate has expired", "Sign with something else.").fix("signers", "", "Choose a signer").once() }
    if has("DeviceOSVersionTooLow") || has("MinimumOSVersion") || has("requires a newer version") { return o("Made for a newer iOS", "This app says it needs a newer version of iOS. Customize it and turn on \"Run on older iOS\" to try anyway.").once() }
    if has("MismatchedApplicationIdentifierEntitlement") || has("does not match installed application's application-identifier") { return o("Another copy is in the way", "An app with the same bundle ID is already here, signed by someone else. Remove it first, or give this one a different bundle ID.").kind(Kind::Team).once() }
    if ["Appex", "PlugIn", "Plugin", "Extension", "ExtensionKit", "XPC", "WatchKit", "Watch", "NSExtension"].iter().any(|x| all.contains(x)) { return o("An extension got in the way", "iOS did not accept one of this app's extensions. The app itself installs fine without them.").fix("drop", "", "Install without extensions").kind(Kind::Exts) }
    if has("0xe8008016") || has("ntitlement") { return o("iOS did not accept its permissions", "This app asks for something its signature may not have.").fix("drop", "", "Install without extensions").kind(Kind::Exts) }
    if has("InsufficientSpace") || has("nsufficient") || has("No space") || has("not enough storage") { return o("This iPhone is full", "There is not enough free space for this app. Free some up and try again.") }
    if has("Architecture") { return o("Not made for this iPhone", "This app has no 64-bit iPhone code in it.").once() } if has("PackageInspectionFailed") || has("PackageExtraction") || has("InstallProhibited") || has("Unpack") { return o("iOS could not open the app", &format!("{}. The file may be damaged.", if d.is_empty() { e } else { d.trim_end_matches('.') })) }
    if has("APIInternalError") || has("Interrupted") || has("InstallationTimeout") || has("Another install") { return o("iOS was busy", "It stopped half way through. Try again.") }
    o("iOS did not install it", &crate::sign::cap(if d.is_empty() { e } else { d }))
}

// ---------------------------------------------------------------- app data
const SKIP: [&str; 6] = ["/Library/Caches", "/Library/SplashBoard", "/Library/Saved Application State", "/Library/HTTPStorages", "/tmp", "/SystemData"];
fn is_dir(k: &str) -> bool { k == "S_IFDIR" }
pub async fn save_data(a: &mut AfcClient, to: &Path, p: impl Fn(u64)) -> Res<u64> {
    let mut q = vec!["/Documents".to_string(), "/Library".to_string()]; let mut n = 0u64; let mut missed = 0;
    while let Some(d) = q.pop() {
        std::fs::create_dir_all(to.join(&d[1..]))?; let Ok(l) = a.list_dir(d.clone()).await else { continue };
        for f in l { if f == "." || f == ".." { continue } let r = format!("{d}/{f}"); if SKIP.contains(&r.as_str()) { continue } let Ok(i) = a.get_file_info(r.clone()).await else { missed += 1; continue };
            if is_dir(&i.st_ifmt) { q.push(r); continue } if i.st_ifmt != "S_IFREG" { continue } let mut o = tokio::fs::File::create(to.join(&r[1..])).await?; let mut left = i.size as u64;
            if left > 0 { let mut h = a.open(r.clone(), AfcFopenMode::RdOnly).await.map_err(lost)?; while left > 0 { let b = h.read_n((left as usize).min(1 << 20)).await.map_err(lost)?; if b.is_empty() { break } o.write_all(&b).await?; left = left.saturating_sub(b.len() as u64); n += b.len() as u64; p(n); } let _ = h.close().await; } o.flush().await?; }
    }
    if missed > 0 { log!("{} could not be read and were left out", plural(missed, "file")) } Ok(n)
}
pub async fn put_data(a: &mut AfcClient, from: &Path, p: impl Fn(u64)) -> Res<()> {
    let mut q = vec![from.to_path_buf()]; let mut n = 0u64;
    while let Some(d) = q.pop() { let rel = format!("/{}", d.strip_prefix(from).unwrap().to_string_lossy()); if rel != "/" { let _ = a.mk_dir(rel.clone()).await; }
        for f in std::fs::read_dir(&d)?.flatten() { let path = f.path(); if path.is_dir() { q.push(path); continue } let r = format!("{}/{}", rel.trim_end_matches('/'), f.file_name().to_string_lossy()); let mut i = tokio::fs::File::open(&path).await?;
            let mut h = match a.open(r.clone(), AfcFopenMode::WrOnly).await { Ok(h) => h, Err(e) => { log!("{r}: {e}"); continue } }; let mut b = vec![0u8; 1 << 20]; loop { let k = i.read(&mut b).await?; if k == 0 { break } h.write_entire(&b[..k]).await.map_err(lost)?; n += k as u64; p(n); } let _ = h.close().await; } }
    Ok(())
}
/// Reads one file out of another app's container.
pub async fn peek(a: &mut AfcClient, path: &str) -> Option<Vec<u8>> { let i = a.get_file_info(path.to_string()).await.ok()?; if i.size > 4 << 20 { return None } let mut h = a.open(path.to_string(), AfcFopenMode::RdOnly).await.ok()?; let b = h.read_entire().await.ok(); let _ = h.close().await; b }

/// What "Test it" shows.
pub async fn test() -> Value { forget(); match open().await { Ok(l) => { let ok = l.apps().await; match ok { Ok(_) => json!({ "ok": true, "title": "It works", "text": if l.via == Via::Direct { format!("Reached this iPhone directly in {:.2} seconds.", l.took) } else { format!("Reached this iPhone through {} in {:.2} seconds.", engine::e().vpn_app(), l.took) } }), Err(e) => json!({ "ok": false, "title": e.title, "text": e.text }) } } Err(e) => json!({ "ok": false, "title": e.title, "text": e.text }) } }
