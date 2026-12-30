//! .p12 files, read tolerantly (BER or DER, old and new ciphers, missing key IDs) and written the way older tools expect.
use aes::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512};

pub struct Node { pub tag: u8, pub data: Vec<u8>, pub kids: Vec<Node> }
impl Node {
    fn read(b: &[u8], p: &mut usize, depth: u8) -> Option<Node> {
        if depth > 40 { return None } let tag = *b.get(*p)?; *p += 1; if tag & 0x1f == 0x1f { return None } let l = *b.get(*p)? as usize; *p += 1; let cons = tag & 0x20 != 0;
        let mut kids = vec![]; let data;
        if l == 0x80 { if !cons { return None } while b.get(*p..*p + 2)? != [0, 0] { kids.push(Node::read(b, p, depth + 1)?) } *p += 2; data = vec![]; }
        else {
            let n = if l < 0x80 { l } else { let k = l & 0x7f; if k > 4 { return None } let mut n = 0usize; for _ in 0..k { n = n << 8 | *b.get(*p)? as usize; *p += 1; } n };
            let e = p.checked_add(n)?; let c = b.get(*p..e)?; if cons { let mut q = 0; while q < c.len() { kids.push(Node::read(c, &mut q, depth + 1)?) } data = vec![] } else { data = c.to_vec() } *p = e;
        }
        if tag == 0x24 { return Some(Node { tag: 4, data: kids.into_iter().flat_map(|k| k.data).collect(), kids: vec![] }) }   // a string sent in pieces
        Some(Node { tag, data, kids })
    }
    pub fn parse(b: &[u8]) -> Option<Node> { Node::read(b, &mut 0, 0) }
    fn k(&self, i: usize) -> Option<&Node> { self.kids.get(i) }
    fn int(&self) -> u32 { self.data.iter().fold(0u32, |a, b| a.wrapping_shl(8) | *b as u32) }
    fn oid(&self) -> String { let d = &self.data; if d.is_empty() { return String::new() } let mut o = format!("{}.{}", (d[0] / 40).min(2), d[0] as u32 - 40 * (d[0] / 40).min(2) as u32); let mut n = 0u64; for b in &d[1..] { n = n << 7 | (*b & 0x7f) as u64; if b & 0x80 == 0 { o += &format!(".{n}"); n = 0; } } o }
    pub fn der(&self) -> Vec<u8> { if self.tag & 0x20 != 0 { tlv(self.tag, &self.kids.iter().flat_map(|k| k.der()).collect::<Vec<_>>()) } else { tlv(self.tag, &self.data) } }
}
pub fn tlv(tag: u8, c: &[u8]) -> Vec<u8> { let mut o = vec![tag]; let n = c.len(); if n < 128 { o.push(n as u8) } else { let b: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|x| *x == 0).collect(); o.push(0x80 | b.len() as u8); o.extend(b) } o.extend_from_slice(c); o }

fn hash(alg: &str, parts: &[&[u8]]) -> Vec<u8> { fn h<D: Digest>(p: &[&[u8]]) -> Vec<u8> { let mut d = D::new(); for x in p { d.update(x) } d.finalize().to_vec() } match alg { "sha224" => h::<Sha224>(parts), "sha256" => h::<Sha256>(parts), "sha384" => h::<Sha384>(parts), "sha512" => h::<Sha512>(parts), _ => h::<Sha1>(parts) } }
fn hmac(alg: &str, k: &[u8], m: &[u8]) -> Vec<u8> { macro_rules! h { ($t:ty) => {{ let mut x = <Hmac<$t> as Mac>::new_from_slice(k).unwrap(); x.update(m); x.finalize().into_bytes().to_vec() }} } match alg { "sha224" => h!(Sha224), "sha256" => h!(Sha256), "sha384" => h!(Sha384), "sha512" => h!(Sha512), _ => h!(Sha1) } }
fn hash_name(oid: &str) -> Option<&'static str> { Some(match oid { "1.3.14.3.2.26" | "1.2.840.113549.2.7" => "sha1", "2.16.840.1.101.3.4.2.4" | "1.2.840.113549.2.8" => "sha224", "2.16.840.1.101.3.4.2.1" | "1.2.840.113549.2.9" => "sha256", "2.16.840.1.101.3.4.2.2" | "1.2.840.113549.2.10" => "sha384", "2.16.840.1.101.3.4.2.3" | "1.2.840.113549.2.11" => "sha512", _ => return None }) }
/// RFC 7292 appendix B. `pw` is already UTF-16BE with its terminator (or empty).
fn kdf(alg: &str, id: u8, pw: &[u8], salt: &[u8], iters: u32, n: usize) -> Vec<u8> {
    let v = if matches!(alg, "sha384" | "sha512") { 128 } else { 64 }; let fill = |s: &[u8]| -> Vec<u8> { if s.is_empty() { vec![] } else { (0..v * s.len().div_ceil(v)).map(|i| s[i % s.len()]).collect() } };
    let d = vec![id; v]; let mut i = fill(salt); i.extend(fill(pw)); let mut out = vec![];
    while out.len() < n {
        let mut a = hash(alg, &[&d, &i]); for _ in 1..iters.max(1) { a = hash(alg, &[&a]) } out.extend_from_slice(&a); let b: Vec<u8> = (0..v).map(|k| a[k % a.len()]).collect();
        for c in i.chunks_mut(v) { let mut carry = 1u16; for k in (0..v).rev() { let x = c[k] as u16 + b[k] as u16 + carry; c[k] = x as u8; carry = x >> 8; } }
    }
    out.truncate(n); out
}
fn bmp(pw: &str) -> Vec<u8> { let mut o: Vec<u8> = pw.encode_utf16().flat_map(|c| c.to_be_bytes()).collect(); o.extend([0, 0]); o }
macro_rules! dec { ($t:ty, $k:expr, $iv:expr, $d:expr) => { cbc::Decryptor::<$t>::new_from_slices($k, $iv).ok()?.decrypt_padded_vec_mut::<Pkcs7>($d).ok() } }
fn rc2(key: &[u8], bits: usize, iv: &[u8], d: &[u8]) -> Option<Vec<u8>> {
    use aes::cipher::InnerIvInit; let c = rc2::Rc2::new_with_eff_key_len(key, bits); cbc::Decryptor::<rc2::Rc2>::inner_iv_slice_init(c, iv).ok()?.decrypt_padded_vec_mut::<Pkcs7>(d).ok()
}
fn decrypt(alg: &Node, d: &[u8], pw: &str, nul: bool) -> Option<Vec<u8>> {
    let oid = alg.k(0)?.oid(); let p = alg.k(1)?;
    if oid == "1.2.840.113549.1.5.13" {   // PBES2
        let kd = p.k(0)?; let en = p.k(1)?; if kd.k(0)?.oid() != "1.2.840.113549.1.5.12" { return None } let q = kd.k(1)?; let (salt, it) = (&q.k(0)?.data, q.k(1)?.int());
        let prf = q.kids.iter().skip(2).find(|x| x.tag == 0x30).and_then(|x| hash_name(&x.k(0)?.oid())).unwrap_or("sha1"); let eo = en.k(0)?.oid(); let iv = &en.k(1)?.data;
        let n = match eo.as_str() { "2.16.840.1.101.3.4.1.2" => 16, "2.16.840.1.101.3.4.1.22" => 24, "2.16.840.1.101.3.4.1.42" => 32, "1.2.840.113549.3.7" => 24, _ => return None };
        let mut key = vec![0u8; n]; match prf { "sha224" => pbkdf2::pbkdf2_hmac::<Sha224>(pw.as_bytes(), salt, it, &mut key), "sha256" => pbkdf2::pbkdf2_hmac::<Sha256>(pw.as_bytes(), salt, it, &mut key), "sha384" => pbkdf2::pbkdf2_hmac::<Sha384>(pw.as_bytes(), salt, it, &mut key), "sha512" => pbkdf2::pbkdf2_hmac::<Sha512>(pw.as_bytes(), salt, it, &mut key), _ => pbkdf2::pbkdf2_hmac::<Sha1>(pw.as_bytes(), salt, it, &mut key) }
        return match (eo.as_str(), n) { ("1.2.840.113549.3.7", _) => dec!(des::TdesEde3, &key, iv, d), (_, 16) => dec!(aes::Aes128, &key, iv, d), (_, 24) => dec!(aes::Aes192, &key, iv, d), _ => dec!(aes::Aes256, &key, iv, d) };
    }
    let kind = oid.strip_prefix("1.2.840.113549.1.12.1.")?; let (salt, it) = (&p.k(0)?.data, p.k(1)?.int()); let w = if nul { vec![] } else { bmp(pw) };
    let n = match kind { "3" => 24, "4" => 16, "5" => 16, "6" => 5, _ => return None }; let key = kdf("sha1", 1, &w, salt, it, n); let iv = kdf("sha1", 2, &w, salt, it, 8);
    match kind { "3" => dec!(des::TdesEde3, &key, &iv, d), "4" => dec!(des::TdesEde2, &key, &iv, d), "5" => rc2(&key, 128, &iv, d), _ => rc2(&key, 40, &iv, d) }
}

#[derive(Default)] pub struct Opened { pub keys: Vec<Vec<u8>>, pub certs: Vec<Vec<u8>> }
pub enum Fail { Password, Broken(&'static str) }
/// Keys come out as PKCS#8 DER.
pub fn open(b: &[u8], pw: &str) -> Result<Opened, Fail> {
    let broken = || Fail::Broken("it is damaged or not a .p12"); let pfx = Node::parse(b).filter(|n| n.tag == 0x30 && n.kids.len() >= 2).ok_or_else(broken)?;
    let auth = &pfx.k(1).and_then(|c| c.k(1)).and_then(|c| c.k(0)).ok_or_else(broken)?.data; let mut nul = false;
    if let Some(m) = pfx.k(2) {
        let di = m.k(0).ok_or_else(broken)?; let alg = di.k(0).and_then(|a| a.k(0)).map(|o| o.oid()).unwrap_or_default(); let want = &di.k(1).ok_or_else(broken)?.data; let salt = &m.k(1).ok_or_else(broken)?.data; let it = m.k(2).map(|x| x.int()).unwrap_or(1);
        let ok = if alg == "1.2.840.113549.1.5.14" { pbmac1(di.k(0).and_then(|a| a.k(1)), pw, auth).as_ref() == Some(want) } else {
            let a = hash_name(&alg).ok_or(Fail::Broken("its checksum is of an unknown kind"))?; let t = |w: &[u8]| hmac(a, &kdf(a, 3, w, salt, it, want.len()), auth) == *want;
            t(&bmp(pw)) || (pw.is_empty() && { nul = t(&[]); nul })
        };
        if !ok { return Err(Fail::Password) }
    }
    let mut o = Opened::default(); let safes = Node::parse(auth).ok_or_else(broken)?;
    for ci in &safes.kids {
        let c = ci.k(1).and_then(|x| x.k(0)).ok_or_else(broken)?;
        let plain = match ci.k(0).map(|x| x.oid()).as_deref() {
            Some("1.2.840.113549.1.7.1") => c.data.clone(),
            Some("1.2.840.113549.1.7.6") => { let e = c.k(1).ok_or_else(broken)?; let alg = e.k(1).ok_or_else(broken)?; let ct = e.k(2).ok_or_else(broken)?; let data = if ct.tag & 0x20 != 0 { ct.kids.iter().flat_map(|k| k.data.clone()).collect() } else { ct.data.clone() }; decrypt(alg, &data, pw, nul).ok_or(Fail::Password)? }
            _ => continue,
        };
        if let Some(s) = Node::parse(&plain) { bags(&s, pw, nul, &mut o, 0)? }
    }
    Ok(o)
}
fn bags(s: &Node, pw: &str, nul: bool, o: &mut Opened, depth: u8) -> Result<(), Fail> {
    for b in &s.kids {
        let (Some(id), Some(v)) = (b.k(0), b.k(1).and_then(|x| x.k(0))) else { continue };
        match id.oid().strip_prefix("1.2.840.113549.1.12.10.1.") {
            Some("1") => o.keys.push(v.der()),
            Some("2") => if let (Some(a), Some(d)) = (v.k(0), v.k(1)) { o.keys.push(decrypt(a, &d.data, pw, nul).ok_or(Fail::Password)?) },
            Some("3") => if let Some(c) = v.k(1).and_then(|x| x.k(0)) { o.certs.push(c.data.clone()) },
            Some("6") if depth < 4 => bags(v, pw, nul, o, depth + 1)?,
            _ => {}
        }
    }
    Ok(())
}
fn pbmac1(p: Option<&Node>, pw: &str, m: &[u8]) -> Option<Vec<u8>> {
    let p = p?; let q = p.k(0)?.k(1)?; let (salt, it) = (&q.k(0)?.data, q.k(1)?.int()); let n = q.kids.iter().skip(2).find(|x| x.tag == 2).map(|x| x.int()).unwrap_or(32) as usize; let mac = hash_name(&p.k(1)?.k(0)?.oid())?; let mut key = vec![0u8; n.min(128)];
    match q.kids.iter().skip(2).find(|x| x.tag == 0x30).and_then(|x| hash_name(&x.k(0)?.oid())).unwrap_or("sha1") { "sha256" => pbkdf2::pbkdf2_hmac::<Sha256>(pw.as_bytes(), salt, it, &mut key), "sha384" => pbkdf2::pbkdf2_hmac::<Sha384>(pw.as_bytes(), salt, it, &mut key), "sha512" => pbkdf2::pbkdf2_hmac::<Sha512>(pw.as_bytes(), salt, it, &mut key), _ => pbkdf2::pbkdf2_hmac::<Sha1>(pw.as_bytes(), salt, it, &mut key) }
    Some(hmac(mac, &key, m))
}

/// One key and its certificate, with the classic ciphers every tool reads.
pub fn make(key_pkcs8: &[u8], cert: &[u8], pw: &str, name: &str) -> Vec<u8> {
    const RSADSI: [u8; 6] = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d]; let oid = |t: &[u8]| { let mut o = RSADSI.to_vec(); o.extend_from_slice(t); tlv(6, &o) }; let cat = |v: &[&[u8]]| v.concat(); let int = |n: u32| { let b: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|x| *x == 0).collect(); let mut o = if b.first().is_none_or(|x| x & 0x80 != 0) { vec![0] } else { vec![] }; o.extend(b); tlv(2, &o) };
    const IT: u32 = 2048; let w = bmp(pw); let kid = hash("sha1", &[cert]);
    let attrs = tlv(0x31, &cat(&[&tlv(0x30, &cat(&[&oid(&[1, 9, 0x15]), &tlv(0x31, &tlv(4, &kid))])), &tlv(0x30, &cat(&[&oid(&[1, 9, 0x14]), &tlv(0x31, &tlv(0x1e, &name.encode_utf16().flat_map(|c| c.to_be_bytes()).collect::<Vec<_>>()))]))]));
    let seal = |d: &[u8]| { let salt = crate::util::random::<8>(); let key = kdf("sha1", 1, &w, &salt, IT, 24); let iv = kdf("sha1", 2, &w, &salt, IT, 8); let c = cbc::Encryptor::<des::TdesEde3>::new_from_slices(&key, &iv).unwrap().encrypt_padded_vec_mut::<Pkcs7>(d); (tlv(0x30, &cat(&[&oid(&[1, 12, 1, 3]), &tlv(0x30, &cat(&[&tlv(4, &salt), &int(IT)]))])), c) };
    let certbag = tlv(0x30, &cat(&[&oid(&[1, 12, 10, 1, 3]), &tlv(0xa0, &tlv(0x30, &cat(&[&oid(&[1, 9, 0x16, 1]), &tlv(0xa0, &tlv(4, cert))]))), &attrs])); let (ca, cc) = seal(&tlv(0x30, &certbag));
    let safe1 = tlv(0x30, &cat(&[&oid(&[1, 7, 6]), &tlv(0xa0, &tlv(0x30, &cat(&[&int(0), &tlv(0x30, &cat(&[&oid(&[1, 7, 1]), &ca, &tlv(0x80, &cc)]))])))]));
    let (ka, kc) = seal(key_pkcs8); let keybag = tlv(0x30, &cat(&[&oid(&[1, 12, 10, 1, 2]), &tlv(0xa0, &tlv(0x30, &cat(&[&ka, &tlv(4, &kc)]))), &attrs])); let safe2 = tlv(0x30, &cat(&[&oid(&[1, 7, 1]), &tlv(0xa0, &tlv(4, &tlv(0x30, &keybag)))]));
    let auth = tlv(0x30, &cat(&[&safe1, &safe2])); let salt = crate::util::random::<8>(); let mac = hmac("sha1", &kdf("sha1", 3, &w, &salt, IT, 20), &auth);
    let sha1 = tlv(0x30, &[6, 5, 0x2b, 0x0e, 3, 2, 0x1a, 5, 0]);
    tlv(0x30, &cat(&[&int(3), &tlv(0x30, &cat(&[&oid(&[1, 7, 1]), &tlv(0xa0, &tlv(4, &auth))])), &tlv(0x30, &cat(&[&tlv(0x30, &cat(&[&sha1, &tlv(4, &mac)])), &tlv(4, &salt), &int(IT)]))]))
}
