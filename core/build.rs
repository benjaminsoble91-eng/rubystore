use std::{env, fs, path::PathBuf};
fn main() {
    let c = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../csign");
    println!("cargo:rerun-if-changed={}", c.display());
    let tp = c.join("tp");
    let inc = |b: &mut cc::Build| { b.include(&c).include(tp.join("mbedtls/include")).include(tp.join("libplist/include")).include(tp.join("libplist/src")).include(tp.join("libplist/libcnary/include")).include(tp.join("miniz")).opt_level(2).pic(true); };
    // third-party code, warnings off
    let mut b = cc::Build::new();
    inc(&mut b);
    b.warnings(false).flag_if_supported("-w").define("HAVE_STRNDUP", None).define("HAVE_STPCPY", None).define("HAVE_GMTIME_R", None).define("HAVE_TIMEGM", None).define("HAVE_LOCALTIME_R", None).flag("-include").flag(tp.join("libplist/pkgver.h").to_str().unwrap());
    for e in fs::read_dir(tp.join("mbedtls/library")).unwrap() { let p = e.unwrap().path(); if p.extension().is_some_and(|x| x == "c") { b.file(p); } }
    for f in ["common", "base64", "bplist", "bytearray", "hashtable", "jplist", "jsmn", "oplist", "plist", "ptrarray", "time64", "xplist", "out-default", "out-limd", "out-plutil"] { b.file(tp.join(format!("libplist/src/{f}.c"))); }
    for f in ["node", "node_list"] { b.file(tp.join(format!("libplist/libcnary/{f}.c"))); }
    for f in ["miniz", "miniz_tdef", "miniz_tinfl", "miniz_zip"] { b.file(tp.join(format!("miniz/{f}.c"))); }
    b.compile("rubytp");
    // ours
    let mut b = cc::Build::new();
    inc(&mut b);
    b.flag_if_supported("-Wno-unused-parameter").flag_if_supported("-Wno-sign-compare").flag_if_supported("-Wno-missing-field-initializers");
    for f in ["sign", "util", "zip"] { b.file(c.join(format!("{f}.c"))); }
    b.compile("rubysign");
}
