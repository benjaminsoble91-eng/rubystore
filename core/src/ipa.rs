//! App files: what is inside one, its icon, and getting tweaks out of the packages they come in.
use crate::{macho, util::*};
use plist::Value as P;
use std::{collections::BTreeMap, fs::File, io::{BufReader, Read, Write}, path::{Path, PathBuf}};

#[derive(Default, Debug)]
pub struct Facts { pub name: String, pub bundle: String, pub version: String, pub min_os: String, pub exts: usize, pub watch: bool, pub encrypted: bool, pub icon: Option<Vec<u8>>, pub pad_only: bool, pub libs: Vec<String> }
type Zip = zip::ZipArchive<BufReader<File>>;
fn open(p: &Path) -> Option<Zip> { zip::ZipArchive::new(BufReader::with_capacity(1 << 16, File::open(p).ok()?)).ok() }
fn read(z: &mut Zip, n: &str, max: u64) -> Option<Vec<u8>> { let f = z.by_name(n).ok()?; let mut b = vec![]; f.take(max).read_to_end(&mut b).ok()?; Some(b) }

pub enum Content { App, Cert, Inner(String), Deb, Dylib, Framework(String), Loose(String), Other(String) }
/// What a picked or downloaded file really is, whatever its name says.
pub fn kind(p: &Path) -> Content {
    let mut h = [0u8; 512]; let n = File::open(p).and_then(|mut f| f.read(&mut h)).unwrap_or(0); let h = &h[..n]; let size = p.metadata().map(|m| m.len()).unwrap_or(0);
    let bad = |s: &str| Content::Other(s.into()); if size == 0 { return bad("The file is empty. The download probably did not finish.") }
    if h.starts_with(b"PK") {
        let Some(mut z) = open(p) else { return bad("The file is cut off: its beginning is there but its end is missing. Download it again.") }; let names: Vec<String> = z.file_names().map(String::from).filter(|n| !n.starts_with("__MACOSX/")).collect();
        if names.iter().any(|n| root_of(n).is_some()) { return Content::App }
        if let Some(n) = names.iter().find(|n| n.ends_with(".app/Info.plist")) { return Content::Loose(n.trim_end_matches("Info.plist").into()) }
        let ends = |e: &[&str]| names.iter().find(|n| { let l = n.to_lowercase(); !l.rsplit('/').next().unwrap_or("").starts_with('.') && e.iter().any(|x| l.ends_with(x)) }).cloned();
        if let Some(n) = ends(&[".ipa", ".tipa"]) { return Content::Inner(n) } if ends(&[".p12", ".pfx"]).is_some() || ends(&[".mobileprovision"]).is_some() { return Content::Cert }
        if let Some(n) = names.iter().find_map(|n| n.find(".framework/").map(|i| n[..i + 11].to_string())) { return Content::Framework(n) }
        if let Some(n) = ends(&[".deb", ".dylib"]) { return Content::Inner(n) } let _ = &mut z; return bad("This .zip has no app in it.")
    }
    if h.starts_with(b"!<arch>\n") { return Content::Deb } if macho::is_program(h) { return Content::Dylib }
    let t = String::from_utf8_lossy(h); let t = t.trim_start_matches('\u{feff}').trim_start().to_lowercase();
    if t.starts_with("<!doc") || t.starts_with("<html") || t.starts_with("<head") { return bad("That is a web page, not an app. The link opens a page instead of the file itself.") }
    if t.starts_with("version https://git-lfs") { return bad("That is a placeholder (Git LFS), not the app. Use the project's release download.") }
    if t.starts_with('{') || t.starts_with('[') { return bad("The server sent a message instead of the app.") }
    bad(if h.starts_with(b"7z\xbc\xaf") { "That is a 7-Zip archive. Unpack it and add the .ipa inside." } else if h.starts_with(b"Rar!") { "That is a RAR archive. Unpack it and add the .ipa inside." } else if h.starts_with(&[0x1f, 0x8b]) { "That is a .gz archive. Unpack it and add the .ipa inside." } else if h.first() == Some(&0x30) { "That looks like a certificate. Add it under Signers." } else { "That is not an app file." })
}
fn root_of(n: &str) -> Option<&str> { let r = n.strip_prefix("Payload/")?; let i = r.find(".app/")?; (!r[..i].contains('/')).then(|| &n[..8 + i + 5]) }

/// Rewrites "X.app/…" at the top of a zip as a proper app file.
pub fn repack(src: &Path, prefix: &str, dst: &Path) -> Res<()> {
    let mut z = open(src).ok_or("This file could not be read.")?; let cut = prefix.trim_end_matches('/').rfind('/').map(|i| i + 1).unwrap_or(0); let mut o = zip::ZipWriter::new(File::create(dst)?);
    for i in 0..z.len() { let f = z.by_index_raw(i).map_err(|e| e.to_string())?; let n = f.name().to_string(); if n.starts_with(prefix) { o.raw_copy_file_rename(f, format!("Payload/{}", &n[cut..])).map_err(|e| e.to_string())? } } o.finish().map_err(|e| e.to_string())?; Ok(())
}
pub fn extract_one(src: &Path, name: &str, dst: &Path) -> Res<()> { let mut z = open(src).ok_or("This file could not be read.")?; let mut f = z.by_name(name).map_err(|e| e.to_string())?; std::io::copy(&mut f, &mut File::create(dst)?)?; Ok(()) }
/// The certificate, every profile and password hints from a .zip.
pub fn cert_parts(src: &Path) -> (Option<(String, Vec<u8>)>, Vec<Vec<u8>>, Vec<String>) {
    let (mut c, mut p, mut w) = (None, vec![], vec![]); let Some(mut z) = open(src) else { return (c, p, w) }; let names: Vec<String> = z.file_names().map(String::from).filter(|n| !n.starts_with("__MACOSX/") && !n.rsplit('/').next().unwrap_or("").starts_with('.')).collect();
    for n in names { let l = n.to_lowercase(); let base = n.rsplit('/').next().unwrap_or(&n).to_string();
        if c.is_none() && (l.ends_with(".p12") || l.ends_with(".pfx")) { c = read(&mut z, &n, 1 << 20).map(|b| (base, b)) } else if l.ends_with(".mobileprovision") || l.ends_with(".provisionprofile") { p.extend(read(&mut z, &n, 4 << 20)) } else if l.ends_with(".txt") { if let Some(b) = read(&mut z, &n, 8192) { w.extend(hints(&String::from_utf8_lossy(&b))) } if !base[..base.len() - 4].contains(' ') { w.push(base[..base.len() - 4].into()) } } }
    (c, p, w)
}
/// Likely passwords in a note: "Password: abc", "pass = abc", or a line that is just the password.
pub fn hints(t: &str) -> Vec<String> { let mut o: Vec<String> = vec![]; for l in t.lines() { let l = l.trim(); let low = l.to_lowercase(); let c = if low.contains("pass") || low.contains("pwd") { l.split_once([':', '=']).map(|x| x.1.trim()) } else if !l.contains(' ') && !l.contains(':') { Some(l) } else { None }; if let Some(c) = c { if !c.is_empty() && c.len() < 100 && !o.iter().any(|x| x == c) && o.len() < 12 { o.push(c.into()) } } } o }

pub fn inspect(p: &Path) -> Res<Facts> {
    let mut z = open(p).ok_or_else(|| Oops::say("This app file is damaged. Download it again."))?; let names: Vec<String> = z.file_names().map(String::from).collect();
    let root = names.iter().find_map(|n| root_of(n)).ok_or_else(|| Oops::say("There is no app inside this file."))?.to_string();
    let info = read(&mut z, &format!("{root}Info.plist"), 8 << 20).and_then(|b| read_plist(&b)).ok_or_else(|| Oops::say("This app has no readable Info.plist, so it cannot be installed."))?;
    let exe = s(&info, "CFBundleExecutable").to_string(); let mut f = Facts { bundle: s(&info, "CFBundleIdentifier").into(), min_os: s(&info, "MinimumOSVersion").into(), ..Default::default() };
    f.name = [s(&info, "CFBundleDisplayName"), s(&info, "CFBundleName"), &exe].into_iter().map(|x| x.trim()).find(|x| !x.is_empty()).unwrap_or("App").into(); f.version = [s(&info, "CFBundleShortVersionString"), s(&info, "CFBundleVersion")].into_iter().find(|x| !x.is_empty()).unwrap_or("1.0").into();
    if f.bundle.is_empty() || exe.is_empty() { return oops("This app is missing its ID or its program, so it cannot be installed.") }
    let tops = |d: &str, e: &str| { let pre = format!("{root}{d}/"); let mut v: Vec<&str> = names.iter().filter_map(|n| n.strip_prefix(&pre)?.split_once('/').map(|x| x.0)).filter(|x| x.ends_with(e)).collect(); v.sort(); v.dedup(); v.len() };
    f.exts = tops("PlugIns", ".appex") + tops("Extensions", ".appex"); f.watch = tops("Watch", ".app") > 0;
    f.pad_only = info.get("UIDeviceFamily").and_then(|v| v.as_array()).is_some_and(|a| !a.is_empty() && !a.iter().any(|x| x.as_signed_integer() == Some(1) || x.as_string() == Some("1")));
    let main = format!("{root}{exe}"); if !names.contains(&main) { return oops("This app's program is missing, so the file is incomplete.") }
    for n in [1u64 << 16, 64 << 20, 512 << 20] { let b = read(&mut z, &main, n).unwrap_or_default(); if let Some(e) = macho::encrypted_in(&b) { f.encrypted = e; break } if (b.len() as u64) < n { break } }
    f.libs = names.iter().filter_map(|n| n.strip_prefix(&format!("{root}Frameworks/"))?.split('/').next().map(String::from)).filter(|n| n.ends_with(".dylib")).collect(); f.libs.sort(); f.libs.dedup();
    f.icon = icon_name(&info, &names, &root, &z).and_then(|n| read(&mut z, &n, 8 << 20)).map(|b| uncrush(&b).unwrap_or(b)).or_else(|| read(&mut z, "iTunesArtwork", 8 << 20)); Ok(f)
}
fn icon_name(info: &Dict, names: &[String], root: &str, z: &Zip) -> Option<String> {
    let mut want: Vec<String> = vec![]; for k in ["CFBundleIcons", "CFBundleIcons~ipad"] { if let Some(d) = info.get(k).and_then(|v| v.as_dictionary()).and_then(|d| d.get("CFBundlePrimaryIcon")).and_then(|v| v.as_dictionary()) { want.extend(strs(d.get("CFBundleIconFiles"))); } } want.extend(strs(info.get("CFBundleIconFiles"))); want.extend(strs(info.get("CFBundleIconFile"))); want.push("AppIcon".into()); want.push("Icon".into());
    let size = |n: &str| z.index_for_name(n).map(|i| i as i64).unwrap_or(0); let _ = size;
    for w in want { let w = w.trim_end_matches(".png"); let mut v: Vec<&String> = names.iter().filter(|n| n.strip_prefix(root).is_some_and(|r| r.starts_with(w) && !r.contains('/') && r.to_lowercase().ends_with(".png"))).collect(); v.sort_by_key(|n| std::cmp::Reverse(px(n))); if let Some(n) = v.first() { return Some(n.to_string()) } }
    None
}
fn px(n: &str) -> u32 { let b = n.rsplit('/').next().unwrap_or(n); let scale = if b.contains("@3x") { 3 } else if b.contains("@2x") { 2 } else { 1 }; let base = b.split('x').next().unwrap_or("").chars().rev().take_while(|c| c.is_ascii_digit()).collect::<String>().chars().rev().collect::<String>().parse::<u32>().unwrap_or(57); base * scale }

// ---- PNG: Apple's "crushed" flavour to the ordinary one, and scaling a picked icon ----
fn chunk(o: &mut Vec<u8>, t: &[u8; 4], d: &[u8]) { o.extend((d.len() as u32).to_be_bytes()); let at = o.len(); o.extend(t); o.extend(d); let mut c = flate2::Crc::new(); c.update(&o[at..]); o.extend(c.sum().to_be_bytes()); }
pub fn uncrush(b: &[u8]) -> Option<Vec<u8>> {
    if b.get(..8)? != b"\x89PNG\r\n\x1a\n" || b.get(12..16)? != b"CgBI" { return None } let (mut p, mut ihdr, mut idat) = (8usize, vec![], vec![]);
    while p + 12 <= b.len() { let n = u32::from_be_bytes(b[p..p + 4].try_into().ok()?) as usize; let d = b.get(p + 8..p + 8 + n)?; match &b[p + 4..p + 8] { b"IHDR" => ihdr = d.to_vec(), b"IDAT" => idat.extend_from_slice(d), b"IEND" => break, _ => {} } p += 12 + n; }
    if ihdr.len() < 13 || ihdr[8] != 8 || ihdr[12] != 0 { return None } let (w, h) = (u32::from_be_bytes(ihdr[..4].try_into().ok()?) as usize, u32::from_be_bytes(ihdr[4..8].try_into().ok()?) as usize); let ch = match ihdr[9] { 6 => 4, 2 => 3, _ => return None }; if w == 0 || h == 0 || w * h > 16 << 20 { return None }
    let mut raw = Vec::with_capacity((w * ch + 1) * h); flate2::read::DeflateDecoder::new(&idat[..]).read_to_end(&mut raw).ok()?; let row = w * ch; if raw.len() < (row + 1) * h { return None }
    let mut prev = vec![0u8; row]; let mut out = Vec::with_capacity(raw.len());   // undo the filters, then swap BGRA to RGBA and take the alpha back out
    for y in 0..h {
        let f = raw[y * (row + 1)]; let mut l = raw[y * (row + 1) + 1..(y + 1) * (row + 1)].to_vec();
        for i in 0..row { let a = if i >= ch { l[i - ch] as i32 } else { 0 }; let u = prev[i] as i32; let c = if i >= ch { prev[i - ch] as i32 } else { 0 }; let q = match f { 1 => a, 2 => u, 3 => (a + u) / 2, 4 => { let p = a + u - c; let (x, y, z) = ((p - a).abs(), (p - u).abs(), (p - c).abs()); if x <= y && x <= z { a } else if y <= z { u } else { c } } _ => 0 }; l[i] = l[i].wrapping_add(q as u8); }
        prev.copy_from_slice(&l); out.push(0);
        for q in l.chunks(ch) { if ch == 4 { let a = q[3] as u32; let un = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 }; out.extend([un(q[2]), un(q[1]), un(q[0]), q[3]]) } else { out.extend([q[2], q[1], q[0]]) } }
    }
    let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast()); e.write_all(&out).ok()?; let z = e.finish().ok()?; let mut o = b"\x89PNG\r\n\x1a\n".to_vec(); chunk(&mut o, b"IHDR", &ihdr); chunk(&mut o, b"IDAT", &z); chunk(&mut o, b"IEND", &[]); Some(o)
}
/// One picture to a square PNG of `n` pixels (area average, no transparency: iOS wants opaque icons).
pub fn scale_icon(b: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut d = png::Decoder::new(std::io::Cursor::new(b)); d.set_transformations(png::Transformations::normalize_to_color8()); let mut r = d.read_info().ok()?; let mut buf = vec![0; r.output_buffer_size()?]; let i = r.next_frame(&mut buf).ok()?; let (w, h, c) = (i.width as usize, i.height as usize, i.color_type.samples());
    let side = w.min(h); let (ox, oy) = ((w - side) / 2, (h - side) / 2); let at = |x: usize, y: usize| { let p = &buf[(y * w + x) * c..]; match c { 1 => [p[0], p[0], p[0], 255], 2 => [p[0], p[0], p[0], p[1]], 3 => [p[0], p[1], p[2], 255], _ => [p[0], p[1], p[2], p[3]] } }; let mut out = Vec::with_capacity(n * n * 3);
    for y in 0..n { for x in 0..n { let (x0, x1) = (x * side / n, ((x + 1) * side).div_ceil(n).max(x * side / n + 1)); let (y0, y1) = (y * side / n, ((y + 1) * side).div_ceil(n).max(y * side / n + 1)); let mut t = [0u64; 3]; let mut k = 0u64;
        for sy in y0..y1.min(side) { for sx in x0..x1.min(side) { let p = at(ox + sx, oy + sy); let a = p[3] as u64; for q in 0..3 { t[q] += (p[q] as u64 * a + 255 * (255 - a)) / 255; } k += 1; } } out.extend(t.map(|v| (v / k.max(1)) as u8)); } }
    let mut o = vec![]; { let mut e = png::Encoder::new(&mut o, n as u32, n as u32); e.set_color(png::ColorType::Rgb); e.set_depth(png::BitDepth::Eight); let mut w = e.write_header().ok()?; w.write_image_data(&out).ok()?; } Some(o)
}

// ---- tweaks ----
/// Unpacks a tweak (.dylib, .deb, .framework or a .zip of one) into `out`: libraries, frameworks and resource bundles.
pub fn tweak_parts(src: &Path, name: &str, out: &Path) -> Res<Vec<PathBuf>> {
    std::fs::create_dir_all(out)?; let mut got = vec![];
    if src.is_dir() { let d = out.join(safe_name(name)); copy_tree(src, &d)?; return Ok(vec![d]) }
    match kind(src) {
        Content::Dylib => { let n = safe_name(name); let d = out.join(if n.ends_with(".dylib") { n } else { format!("{n}.dylib") }); std::fs::copy(src, &d)?; got.push(d) }
        Content::Deb => deb(src, out, &mut got)?,
        Content::Framework(pre) => { let z = open(src).ok_or("This tweak could not be read.")?; got.push(unzip_dir(z, &pre, out)?) }
        Content::Inner(n) if n.ends_with(".deb") || n.ends_with(".dylib") => { let t = out.join(format!("in-{}", uid())); extract_one(src, &n, &t)?; let r = tweak_parts(&t, n.rsplit('/').next().unwrap_or("tweak"), out); let _ = std::fs::remove_file(&t); return r }
        _ => return oops(format!("{name} is not a tweak RubyStore can add. It takes .dylib, .deb and .framework.")),
    }
    if got.is_empty() { return oops(format!("{name} has nothing in it that can be added to an app.")) } Ok(got)
}
fn unzip_dir(mut z: Zip, pre: &str, out: &Path) -> Res<PathBuf> {
    let base = pre.trim_end_matches('/').rsplit('/').next().unwrap_or("x.framework").to_string(); let cut = pre.len() - base.len() - 1;
    for i in 0..z.len() { let mut f = z.by_index(i).map_err(|e| e.to_string())?; let n = f.name().to_string(); if !n.starts_with(pre) || n.split('/').any(|c| c == "..") { continue } let d = out.join(&n[cut..]); if n.ends_with('/') { std::fs::create_dir_all(d)?; continue } std::fs::create_dir_all(d.parent().unwrap())?; std::io::copy(&mut f, &mut File::create(d)?)?; } Ok(out.join(base))
}
fn deb(src: &Path, out: &Path, got: &mut Vec<PathBuf>) -> Res<()> {
    let b = std::fs::read(src)?; let mut p = 8; let mut tar: Option<Vec<u8>> = None;
    while p + 60 <= b.len() {
        let h = &b[p..p + 60]; let n = String::from_utf8_lossy(&h[..16]).trim().trim_end_matches('/').to_string(); let sz: usize = String::from_utf8_lossy(&h[48..58]).trim().parse().map_err(|_| "This .deb is damaged.")?; let d = b.get(p + 60..p + 60 + sz).ok_or("This .deb is cut off.")?;
        if n.starts_with("data.tar") { let mut o = vec![]; let bad = |e: String| Oops::say(format!("This .deb could not be unpacked ({e})."));
            if n.ends_with(".gz") { flate2::read::GzDecoder::new(d).read_to_end(&mut o).map_err(|e| bad(e.to_string()))?; } else if n.ends_with(".xz") { lzma_rs::xz_decompress(&mut std::io::Cursor::new(d), &mut o).map_err(|e| bad(format!("{e:?}")))?; } else if n.ends_with(".lzma") { lzma_rs::lzma_decompress(&mut std::io::Cursor::new(d), &mut o).map_err(|e| bad(format!("{e:?}")))?; } else if n.ends_with(".zst") { ruzstd::decoding::StreamingDecoder::new(d).map_err(|e| bad(e.to_string()))?.read_to_end(&mut o).map_err(|e| bad(e.to_string()))?; } else if n.ends_with(".tar") { o = d.to_vec() } else { return Err(bad(format!("{n} is a kind it does not know"))) } tar = Some(o); }
        p += 60 + sz + (sz & 1);
    }
    let tar = tar.ok_or("This .deb has nothing inside.")?; let mut a = tar::Archive::new(&tar[..]); let mut roots: BTreeMap<PathBuf, ()> = BTreeMap::new();
    for e in a.entries()? {
        let mut e = e?; let path = e.path()?.to_string_lossy().trim_start_matches("./").to_string(); if path.split('/').any(|c| c == "..") { continue } let k = e.header().entry_type(); let parts: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect(); if parts.is_empty() { continue }
        // Tweak libraries, frameworks, and the resource bundles they load.
        let keep = parts.iter().position(|c| c.ends_with(".framework") || c.ends_with(".bundle")).filter(|_| !path.contains("PreferenceBundles") && !path.contains("PreferenceLoader")).or_else(|| (path.contains("DynamicLibraries/") || path.contains("TweakInject/") || path.contains("usr/lib/")).then(|| parts.iter().position(|c| c.ends_with(".dylib"))).flatten());
        let Some(i) = keep else { continue }; let rel: PathBuf = parts[i..].iter().collect(); let d = out.join(&rel);
        if k.is_dir() { std::fs::create_dir_all(&d)?; } else if k.is_file() { std::fs::create_dir_all(d.parent().unwrap())?; let mut f = File::create(&d)?; std::io::copy(&mut e, &mut f)?; roots.insert(out.join(parts[i]), ()); }
    }
    for r in roots.into_keys() { if r.extension().is_some_and(|x| x == "dylib") && File::open(&r).ok().and_then(|mut f| { let mut h = [0u8; 8]; f.read_exact(&mut h).ok()?; Some(macho::is_program(&h)) }) != Some(true) { continue } got.push(r) }
    log!("{}: {}", src.file_name().unwrap_or_default().to_string_lossy(), got.iter().map(|g| g.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect::<Vec<_>>().join(", ")); Ok(())
}
pub fn text(p: &P) -> &str { p.as_string().unwrap_or("") }
