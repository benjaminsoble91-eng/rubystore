use rubycore::cert::{Identity, P12, info, key_matches, make_p12, open_p12};
fn f(n: &str) -> Vec<u8> { std::fs::read(format!("{}/tests/data/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap() }
fn good(n: &str, pw: &str) -> Identity { match open_p12(&f(n), pw) { P12::Open(i) => i, P12::WrongPassword => panic!("{n}: wrong password"), P12::Bad(e) => panic!("{n}: {e}") } }
#[test] fn reads_every_kind() {
    for (n, pw) in [("new.p12", "hunter2"), ("old.p12", "1"), ("des3.p12", "pässwörd"), ("empty.p12", ""), ("nomac.p12", "x"), ("plaincert.p12", "abc"), ("pbmac.p12", "abc")] {
        if !std::path::Path::new(&format!("{}/tests/data/{n}", env!("CARGO_MANIFEST_DIR"))).exists() || f(n).is_empty() { eprintln!("skip {n}"); continue }
        let i = good(n, pw); assert_eq!(i.cert(), f("cert.der"), "{n}"); assert!(key_matches(&i.key, &i.cert())); assert_eq!(i.serial, "1234567890ABCDEF");
        if n != "nomac.p12" { assert!(matches!(open_p12(&f(n), "nope"), P12::WrongPassword), "{n}"); }
    }
    assert!(matches!(open_p12(b"hello", "x"), P12::Bad(_))); assert!(matches!(open_p12(&f("cert.der"), "x"), P12::Bad(_)));
}
#[test] fn writes_one_others_read() {
    let i = good("new.p12", "hunter2"); let b = make_p12(&i, "sesame 1", "RubyStore").unwrap(); std::fs::write("/tmp/ruby-out.p12", &b).unwrap();
    let P12::Open(j) = open_p12(&b, "sesame 1") else { panic!() }; assert_eq!(j.cert(), i.cert());
    let o = std::process::Command::new("openssl").args(["pkcs12", "-in", "/tmp/ruby-out.p12", "-passin", "pass:sesame 1", "-nodes", "-legacy"]).output().unwrap(); let t = String::from_utf8_lossy(&o.stdout);
    assert!(t.contains("BEGIN PRIVATE KEY") && t.contains("BEGIN CERTIFICATE") && t.contains("friendlyName: RubyStore"), "{t} {}", String::from_utf8_lossy(&o.stderr));
}
#[test] fn cert_facts() { let i = info(&f("cert.der")).unwrap(); assert_eq!(i.team, "TEAM123456"); assert_eq!(i.cn, "Apple Development: tester@example.com (ABCDE12345)"); assert!(i.expires > 1_800_000_000); }
