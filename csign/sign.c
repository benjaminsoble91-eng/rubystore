// App signer: Mach-O code signatures (SHA-256 CodeDirectory, requirements, XML + DER entitlements, CMS with
// Apple's CDHashes attributes) and _CodeSignature/CodeResources. Binaries are memory-mapped and hashed on
// several threads, so size does not matter much. Fat binaries are cut down to their arm64 part, or keep every arm64e version.
#include "sl.h"
#include "apple_certs.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <time.h>
#include <dirent.h>
#include <fcntl.h>
#include <unistd.h>
#include <pthread.h>
#include <stdatomic.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <mbedtls/x509_crt.h>
#include <mbedtls/pk.h>

static uint32_t rd32(const uint8_t *p) { return p[0] | p[1] << 8 | p[2] << 16 | (uint32_t)p[3] << 24; }
static uint64_t rd64(const uint8_t *p) { return rd32(p) | (uint64_t)rd32(p + 4) << 32; }
static void wr32(uint8_t *p, uint32_t v) { p[0] = v; p[1] = v >> 8; p[2] = v >> 16; p[3] = v >> 24; }
static void wr64(uint8_t *p, uint64_t v) { wr32(p, (uint32_t)v); wr32(p + 4, (uint32_t)(v >> 32)); }
static uint32_t rbe32(const uint8_t *p) { return (uint32_t)p[0] << 24 | p[1] << 16 | p[2] << 8 | p[3]; }
static void wbe32(uint8_t *p, uint32_t v) { p[0] = v >> 24; p[1] = v >> 16; p[2] = v >> 8; p[3] = v; }
static void wbe64(uint8_t *p, uint64_t v) { wbe32(p, (uint32_t)(v >> 32)); wbe32(p + 4, (uint32_t)v); }

// ---------------- DER ----------------
static void der_len(sl_buf *b, size_t n) {
  if (n < 0x80) sl_buf_putc(b, (uint8_t)n);
  else if (n < 0x100) { sl_buf_putc(b, 0x81); sl_buf_putc(b, (uint8_t)n); }
  else if (n < 0x10000) { sl_buf_putc(b, 0x82); sl_buf_putc(b, n >> 8); sl_buf_putc(b, (uint8_t)n); }
  else { sl_buf_putc(b, 0x83); sl_buf_putc(b, n >> 16); sl_buf_putc(b, n >> 8); sl_buf_putc(b, (uint8_t)n); }
}
static void der(sl_buf *b, uint8_t tag, const void *c, size_t n) { sl_buf_putc(b, tag); der_len(b, n); sl_buf_put(b, c, n); }
static void der_buf(sl_buf *b, uint8_t tag, sl_buf *c) { der(b, tag, c->p, c->n); sl_buf_free(c); }

static const uint8_t OID_SIGNED_DATA[] = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x07,0x02};
static const uint8_t OID_DATA[]        = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x07,0x01};
static const uint8_t OID_SHA256[]      = {0x60,0x86,0x48,0x01,0x65,0x03,0x04,0x02,0x01};
static const uint8_t OID_RSA[]         = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x01,0x01};
static const uint8_t OID_CT[]          = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x09,0x03};
static const uint8_t OID_MD[]          = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x09,0x04};
static const uint8_t OID_TIME[]        = {0x2A,0x86,0x48,0x86,0xF7,0x0D,0x01,0x09,0x05};
static const uint8_t OID_CDHASHES[]    = {0x2A,0x86,0x48,0x86,0xF7,0x63,0x64,0x09,0x01};
static const uint8_t OID_CDHASHES2[]   = {0x2A,0x86,0x48,0x86,0xF7,0x63,0x64,0x09,0x02};
static const uint8_t OID_WWDR_EXT[]    = {0x2A,0x86,0x48,0x86,0xF7,0x63,0x64,0x06,0x02,0x01};

// ---------------- entitlements DER ----------------
static int key_cmp(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static void ents_der_value(sl_buf *b, plist_t v) {
  sl_buf c = {0};
  switch (plist_get_node_type(v)) {
    case PLIST_BOOLEAN: { uint8_t x = 0; plist_get_bool_val(v, &x); uint8_t t = x ? 0xFF : 0; der(b, 0x01, &t, 1); return; }
    case PLIST_INT: { int64_t i = 0; plist_get_int_val(v, &i); uint8_t t[9]; int n = 8; for (int k = 0; k < 8; k++) t[k] = (uint8_t)(i >> (56 - 8 * k));
      int s = 0; while (s < 7 && ((t[s] == 0 && !(t[s+1] & 0x80)) || (t[s] == 0xFF && (t[s+1] & 0x80)))) s++;
      der(b, 0x02, t + s, n - s); return; }
    case PLIST_STRING: { const char *s = plist_get_string_ptr(v, NULL); der(b, 0x0C, s, strlen(s)); return; }
    case PLIST_ARRAY:
      for (uint32_t i = 0; i < plist_array_get_size(v); i++) ents_der_value(&c, plist_array_get_item(v, i));
      der_buf(b, 0x30, &c); return;
    case PLIST_DICT: {
      uint32_t n = plist_dict_get_size(v); char **keys = calloc(n + 1, sizeof *keys); uint32_t k = 0;
      plist_dict_iter it = NULL; plist_dict_new_iter(v, &it); char *key; plist_t val;
      for (;;) { key = NULL; plist_dict_next_item(v, it, &key, &val); if (!key) break; keys[k++] = key; }
      free(it); qsort(keys, k, sizeof *keys, key_cmp);
      for (uint32_t i = 0; i < k; i++) {
        sl_buf e = {0}; der(&e, 0x0C, keys[i], strlen(keys[i])); ents_der_value(&e, plist_dict_get_item(v, keys[i]));
        der_buf(&c, 0x30, &e); free(keys[i]);
      }
      free(keys); der_buf(b, 0xB0, &c); return; }
    default: return;
  }
}
static void ents_der(plist_t ents, sl_buf *out) {
  sl_buf c = {0}; uint8_t one = 1; der(&c, 0x02, &one, 1); ents_der_value(&c, ents); der_buf(out, 0x70, &c);
}

// ---------------- who signs ----------------
typedef struct { char team[32]; char cn[256]; mbedtls_x509_crt crt; mbedtls_pk_context key; sl_buf chain; uint8_t issuer_buf[512]; mbedtls_x509_buf issuer_ref; } signer_t;

static void name_get(const mbedtls_x509_name *n, const char *oid, size_t ol, char *out, size_t on) {
  out[0] = 0;
  for (; n; n = n->next) if (n->oid.len == ol && !memcmp(n->oid.p, oid, ol)) {
    size_t l = n->val.len < on - 1 ? n->val.len : on - 1; memcpy(out, n->val.p, l); out[l] = 0; return; }
}
static int signer_init(signer_t *s, const uint8_t *cert, size_t cert_n, const char *key_pem) {
  memset(s, 0, sizeof *s); mbedtls_x509_crt_init(&s->crt); mbedtls_pk_init(&s->key);
  if (mbedtls_x509_crt_parse_der(&s->crt, cert, cert_n)) return sl_fail("bad signing certificate");
  if (mbedtls_pk_parse_key(&s->key, (const unsigned char *)key_pem, strlen(key_pem) + 1, NULL, 0, sl_rng, NULL))
    return sl_fail("bad private key");
  name_get(&s->crt.subject, "\x55\x04\x0B", 3, s->team, sizeof s->team);   // OU = team id
  name_get(&s->crt.subject, "\x55\x04\x03", 3, s->cn, sizeof s->cn);       // CN
  if (!s->team[0]) return sl_fail("certificate has no team ID");
  // chain: leaf + matching Apple WWDR intermediate + its root
  sl_buf_put(&s->chain, cert, cert_n);
  const mbedtls_x509_buf *want = &s->crt.issuer_raw;
  for (int pass = 0; pass < 2; pass++) {
    int found = 0;
    for (int i = 0; SL_APPLE_CERTS[i]; i++) {
      mbedtls_x509_crt c; mbedtls_x509_crt_init(&c);
      if (!mbedtls_x509_crt_parse(&c, (const unsigned char *)SL_APPLE_CERTS[i], strlen(SL_APPLE_CERTS[i]) + 1) &&
          c.subject_raw.len == want->len && !memcmp(c.subject_raw.p, want->p, want->len)) {
        sl_buf_put(&s->chain, c.raw.p, c.raw.len); found = 1;
        uint8_t *issuer = s->issuer_buf; size_t il = c.issuer_raw.len < sizeof s->issuer_buf ? c.issuer_raw.len : sizeof s->issuer_buf;
        memcpy(issuer, c.issuer_raw.p, il);
        int selfsigned = c.issuer_raw.len == c.subject_raw.len && !memcmp(c.issuer_raw.p, c.subject_raw.p, il);
        s->issuer_ref.p = issuer; s->issuer_ref.len = il; want = &s->issuer_ref;
        mbedtls_x509_crt_free(&c);
        if (selfsigned) pass = 2;
        break;
      }
      mbedtls_x509_crt_free(&c);
    }
    if (!found) { if (pass == 0) sl_log("warning: no bundled Apple intermediate matches this certificate's issuer"); break; }
  }
  return 0;
}
static void signer_free(signer_t *s) { mbedtls_x509_crt_free(&s->crt); mbedtls_pk_free(&s->key); sl_buf_free(&s->chain); }

static void req_data(sl_buf *b, const void *d, size_t n) {
  sl_buf_be32(b, (uint32_t)n); sl_buf_put(b, d, n); static const uint8_t z[4] = {0}; if (n % 4) sl_buf_put(b, z, 4 - n % 4);
}
static void requirements_blob(const char *ident, const signer_t *s, sl_buf *out) {
  sl_buf e = {0};
  sl_buf_be32(&e, 6); sl_buf_be32(&e, 2); req_data(&e, ident, strlen(ident));                 // and(identifier,
  sl_buf_be32(&e, 6); sl_buf_be32(&e, 15);                                                      //   and(anchor apple generic,
  sl_buf_be32(&e, 6); sl_buf_be32(&e, 11); sl_buf_be32(&e, 0); req_data(&e, "subject.CN", 10);  //     and(leaf[subject.CN] =
  sl_buf_be32(&e, 1); req_data(&e, s->cn, strlen(s->cn));                                       //         CN,
  sl_buf_be32(&e, 14); sl_buf_be32(&e, 1); req_data(&e, OID_WWDR_EXT, sizeof OID_WWDR_EXT); sl_buf_be32(&e, 0); // cert 1[field] exists)))
  uint32_t rl = 12 + (uint32_t)e.n;
  sl_buf_be32(out, 0xfade0c01); sl_buf_be32(out, 20 + rl); sl_buf_be32(out, 1); sl_buf_be32(out, 3); sl_buf_be32(out, 20);
  sl_buf_be32(out, 0xfade0c00); sl_buf_be32(out, rl); sl_buf_be32(out, 1); sl_buf_put(out, e.p, e.n);
  sl_buf_free(&e);
}

static int attr_cmp(const void *a, const void *b) {
  const sl_buf *x = a, *y = b; size_t n = x->n < y->n ? x->n : y->n; int c = memcmp(x->p, y->p, n);
  return c ? c : (int)x->n - (int)y->n;
}
static int build_cms(const signer_t *s, const uint8_t *cd, size_t cdl, sl_buf *out) {
  uint8_t cdh[32]; sl_sha256(cd, cdl, cdh);
  sl_buf at[5] = {{0}}; sl_buf t = {0}, v = {0};
  // contentType
  der(&t, 0x06, OID_CT, sizeof OID_CT); der(&v, 0x06, OID_DATA, sizeof OID_DATA); der_buf(&t, 0x31, &v); der_buf(&at[0], 0x30, &t);
  // signingTime
  { time_t now = time(NULL); struct tm g; gmtime_r(&now, &g); char ts[16]; strftime(ts, sizeof ts, "%y%m%d%H%M%SZ", &g);
    der(&t, 0x06, OID_TIME, sizeof OID_TIME); der(&v, 0x17, ts, strlen(ts)); der_buf(&t, 0x31, &v); der_buf(&at[1], 0x30, &t); }
  // messageDigest
  der(&t, 0x06, OID_MD, sizeof OID_MD); der(&v, 0x04, cdh, 32); der_buf(&t, 0x31, &v); der_buf(&at[2], 0x30, &t);
  // CDHashes (plist)
  { plist_t p = plist_new_dict(), a = plist_new_array(); plist_array_append_item(a, plist_new_data((char *)cdh, 20));
    plist_dict_set_item(p, "cdhashes", a); uint32_t xl; char *x = sl_plist_xml(p, &xl); plist_free(p);
    der(&t, 0x06, OID_CDHASHES, sizeof OID_CDHASHES); der(&v, 0x04, x, xl); free(x); der_buf(&t, 0x31, &v); der_buf(&at[3], 0x30, &t); }
  // CDHashes2
  { sl_buf q = {0}; der(&q, 0x06, OID_SHA256, sizeof OID_SHA256); der(&q, 0x04, cdh, 32); der_buf(&v, 0x30, &q);
    der(&t, 0x06, OID_CDHASHES2, sizeof OID_CDHASHES2); der_buf(&t, 0x31, &v); der_buf(&at[4], 0x30, &t); }
  qsort(at, 5, sizeof at[0], attr_cmp);
  sl_buf attrs = {0}; for (int i = 0; i < 5; i++) { sl_buf_put(&attrs, at[i].p, at[i].n); sl_buf_free(&at[i]); }
  sl_buf toSign = {0}; der(&toSign, 0x31, attrs.p, attrs.n);
  uint8_t h[32]; sl_sha256(toSign.p, toSign.n, h); sl_buf_free(&toSign);
  uint8_t sig[1024]; size_t sl = 0;
  if (mbedtls_pk_sign((mbedtls_pk_context *)&s->key, MBEDTLS_MD_SHA256, h, 32, sig, sizeof sig, &sl, sl_rng, NULL)) {
    sl_buf_free(&attrs); return sl_fail("RSA signing failed"); }
  // SignerInfo
  sl_buf si = {0}, x = {0}, alg = {0};
  uint8_t one = 1; der(&si, 0x02, &one, 1);
  sl_buf_put(&x, s->crt.issuer_raw.p, s->crt.issuer_raw.len); der(&x, 0x02, s->crt.serial.p, s->crt.serial.len); der_buf(&si, 0x30, &x);
  der(&alg, 0x06, OID_SHA256, sizeof OID_SHA256); sl_buf algc = {0}; sl_buf_put(&algc, alg.p, alg.n); der_buf(&si, 0x30, &alg);
  der_buf(&si, 0xA0, &attrs);
  der(&x, 0x06, OID_RSA, sizeof OID_RSA); der(&x, 0x05, NULL, 0); der_buf(&si, 0x30, &x);
  der(&si, 0x04, sig, sl);
  // SignedData
  sl_buf sd = {0}; der(&sd, 0x02, &one, 1);
  sl_buf set = {0}; der(&set, 0x30, algc.p, algc.n); sl_buf_free(&algc); der_buf(&sd, 0x31, &set);
  der(&x, 0x06, OID_DATA, sizeof OID_DATA); der_buf(&sd, 0x30, &x);
  der(&sd, 0xA0, s->chain.p, s->chain.n);
  sl_buf sis = {0}; der_buf(&sis, 0x30, &si); der_buf(&sd, 0x31, &sis);
  sl_buf ci = {0}; der(&ci, 0x06, OID_SIGNED_DATA, sizeof OID_SIGNED_DATA);
  sl_buf sdw = {0}; der_buf(&sdw, 0x30, &sd); der_buf(&ci, 0xA0, &sdw);
  der_buf(out, 0x30, &ci);
  return 0;
}


// ---------------- a few threads ----------------
#define WORKERS 4
typedef struct { void (*fn)(void *arg, size_t i); void *arg; size_t n, step; atomic_size_t next; } par_t;
static void *par_run(void *x) { par_t *p = x; for (;;) { size_t i = atomic_fetch_add(&p->next, p->step); if (i >= p->n) return NULL; size_t e = i + p->step < p->n ? i + p->step : p->n; for (; i < e; i++) p->fn(p->arg, i); } }
static void parallel(size_t n, size_t step, void (*fn)(void *, size_t), void *arg) {
  par_t p = {fn, arg, n, step, 0}; pthread_t t[WORKERS - 1]; int k = 0;
  if (n > step) for (; k < WORKERS - 1; k++) { pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setstacksize(&a, 1 << 20); int bad = pthread_create(&t[k], &a, par_run, &p); pthread_attr_destroy(&a); if (bad) break; }
  par_run(&p); while (k--) pthread_join(t[k], NULL);
}

// ---------------- Mach-O ----------------
#define LC_SEGMENT 0x1
#define LC_SEGMENT_64 0x19
#define LC_CODE_SIGNATURE 0x1d
#define LC_ENCRYPTION_INFO 0x21
#define LC_ENCRYPTION_INFO_64 0x2C
#define PAGE 4096

static int is_macho_file(const char *path) {
  int fd = open(path, O_RDONLY); if (fd < 0) return 0; uint8_t h[8]; ssize_t r = read(fd, h, 8); close(fd); if (r < 8) return 0;
  uint32_t m = rd32(h); if (m == 0xfeedface || m == 0xfeedfacf) return 1;
  m = rbe32(h); if (m == 0xcafebabe || m == 0xcafebabf) { uint32_t n = rbe32(h + 4); return n > 0 && n < 20; }   // (a Java class has a big number there)
  return 0;
}
// Copies n bytes from one file into another.
static int copy_range(int from, uint64_t at, uint64_t n, int to, const char *name) {
  size_t cap = 1 << 20; uint8_t *b = malloc(cap); int rc = 0;
  for (uint64_t p = 0; p < n && !rc;) { size_t k = n - p < cap ? (size_t)(n - p) : cap; ssize_t g = pread(from, b, k, (off_t)(at + p)); if (g <= 0 || write(to, b, (size_t)g) != g) rc = sl_fail("couldn't write %s. This iPhone may be out of space", name); else p += (uint64_t)g; }
  free(b); return rc;
}
typedef struct { uint32_t sub; uint64_t off, len; } part_t;
// Which versions inside a fat file are kept: the ordinary arm64 one when there is one, as it runs everywhere. Otherwise all
// arm64e ones, because each is for other chips (A12 and later, A20 Pro). -1: not fat.
static int parts(int fd, part_t *o, int max) {
  uint8_t h[8 + 32 * 20]; ssize_t r = pread(fd, h, sizeof h, 0); uint32_t m = r >= 8 ? rbe32(h) : 0; if (m != 0xcafebabe && m != 0xcafebabf) return -1;
  int wide = m == 0xcafebabf, sz = wide ? 32 : 20, k = 0; uint32_t n = rbe32(h + 4);
  for (uint32_t i = 0; i < n && 8 + (size_t)sz * (i + 1) <= (size_t)r && k < max; i++) {
    const uint8_t *a = h + 8 + sz * i; if (rbe32(a) != 0x0100000c) continue;
    part_t p = {rbe32(a + 4), wide ? ((uint64_t)rbe32(a + 8) << 32 | rbe32(a + 12)) : rbe32(a + 8), wide ? ((uint64_t)rbe32(a + 16) << 32 | rbe32(a + 20)) : rbe32(a + 12)};
    if ((p.sub & 0xff) < 2) { o[0] = p; return 1; }
    o[k++] = p;
  }
  return k;
}

typedef struct { const uint8_t *map; size_t have, end; uint8_t *slot; } pages_t;
static void page_hash(void *x, size_t i) {
  pages_t *p = x; size_t off = i * PAGE, n = p->end - off < PAGE ? p->end - off : PAGE;
  if (off + n <= p->have) { sl_sha256(p->map + off, n, p->slot + i * 32); return; }
  uint8_t t[PAGE] = {0}; if (off < p->have) memcpy(t, p->map + off, p->have - off); sl_sha256(t, n, p->slot + i * 32);
}

static int sign_one(const signer_t *s, const char *path, const char *ident, plist_t ents, const uint8_t *info_hash, const uint8_t *res_hash) {
  const char *name = strrchr(path, '/') ? strrchr(path, '/') + 1 : path;
  int fd = open(path, O_RDWR), rc = -1; struct stat st; if (fd < 0 || fstat(fd, &st)) { if (fd >= 0) close(fd); return sl_fail("can't open %s", name); }
  size_t len = (size_t)st.st_size; if (len < 32) { close(fd); return sl_fail("%s is not a real program", name); }
  uint8_t *b = mmap(NULL, len, PROT_READ | PROT_WRITE, MAP_PRIVATE, fd, 0); if (b == MAP_FAILED) { close(fd); return sl_fail("can't map %s: %s", name, strerror(errno)); }
  sl_buf req = {0}, ent = {0}, entder = {0}, cms = {0}, sb = {0}; uint8_t *cd = NULL;
  uint32_t magic = rd32(b); int is64 = magic == 0xfeedfacf; size_t hsz = is64 ? 32 : 28; uint32_t ncmds = rd32(b + 16), cmdsz = rd32(b + 20);
  if (magic != 0xfeedface && magic != 0xfeedfacf) { sl_fail("%s is not an iPhone program", name); goto out; }
  if (hsz + (size_t)cmdsz > len) { sl_fail("%s is damaged", name); goto out; }
  size_t cs = 0, le = 0, p = hsz; uint64_t text_off = 0, text_size = 0, min_sect = len;
  for (uint32_t i = 0; i < ncmds; i++) {
    uint32_t cmd = rd32(b + p), sz = rd32(b + p + 4); if (sz < 8 || p + sz > hsz + cmdsz) { sl_fail("%s is damaged", name); goto out; }
    if (cmd == LC_CODE_SIGNATURE) cs = p;
    if ((cmd == LC_ENCRYPTION_INFO || cmd == LC_ENCRYPTION_INFO_64) && sz >= 20 && rd32(b + p + 16)) { sl_fail("%s is encrypted by the App Store", name); goto out; }
    if (cmd == LC_SEGMENT_64 || cmd == LC_SEGMENT) {
      const char *sn = (const char *)b + p + 8; uint64_t fo = is64 ? rd64(b + p + 40) : rd32(b + p + 32), fs = is64 ? rd64(b + p + 48) : rd32(b + p + 36); uint32_t ns = rd32(b + p + (is64 ? 64 : 48));
      if (!strncmp(sn, "__LINKEDIT", 16)) le = p;
      if (!strncmp(sn, "__TEXT", 16)) { text_off = fo; text_size = fs; }
      size_t q = p + (is64 ? 72 : 56);
      for (uint32_t k = 0; k < ns && q + (is64 ? 80 : 68) <= p + sz; k++, q += is64 ? 80 : 68) { uint32_t so = rd32(b + q + (is64 ? 48 : 40)); uint8_t type = rd32(b + q + (is64 ? 64 : 56)) & 0xff; if (so && type != 0x1 && type != 0xC && type != 0x12 && so < min_sect) min_sect = so; }
    }
    p += sz;
  }
  if (!le) { sl_fail("%s has no link data", name); goto out; }
  { uint64_t le_fo = is64 ? rd64(b + le + 40) : rd32(b + le + 32), le_fs = is64 ? rd64(b + le + 48) : rd32(b + le + 36); size_t sigoff;
  if (cs) sigoff = rd32(b + cs + 8);
  else {
    if (hsz + cmdsz + 16 > min_sect) { sl_fail("%s has no room for a signature", name); goto out; }
    cs = hsz + cmdsz; memset(b + cs, 0, 16); wr32(b + cs, LC_CODE_SIGNATURE); wr32(b + cs + 4, 16); wr32(b + 16, ncmds + 1); wr32(b + 20, cmdsz + 16); cmdsz += 16; sigoff = (size_t)((le_fo + le_fs + 15) & ~15ULL);
  }
  if (sigoff > len + 15 || sigoff < le_fo || sigoff > 0xFFFFFFFFull) { sl_fail("%s is damaged (signature position)", name); goto out; }

  requirements_blob(ident, s, &req);
  if (ents) { uint32_t xl; char *x = sl_plist_xml(ents, &xl); sl_buf_be32(&ent, 0xfade7171); sl_buf_be32(&ent, 8 + xl); sl_buf_put(&ent, x, xl); free(x);
    sl_buf d = {0}; ents_der(ents, &d); sl_buf_be32(&entder, 0xfade7172); sl_buf_be32(&entder, 8 + (uint32_t)d.n); sl_buf_put(&entder, d.p, d.n); sl_buf_free(&d); }
  uint32_t nspecial = ents ? 7 : res_hash ? 3 : 2, ncode = (uint32_t)((sigoff + PAGE - 1) / PAGE); size_t idl = strlen(ident) + 1, tml = strlen(s->team) + 1;
  uint32_t hashoff = 88 + (uint32_t)(idl + tml) + nspecial * 32, cdlen = hashoff + ncode * 32; size_t cms_room = s->chain.n + 2500;
  size_t total = (12 + 8 * (ents ? 5 : 3) + cdlen + req.n + ent.n + entder.n + 8 + cms_room + 15) & ~(size_t)15;
  wr32(b + cs + 8, (uint32_t)sigoff); wr32(b + cs + 12, (uint32_t)total);
  { uint64_t fs = sigoff + total - le_fo, pg = is64 ? 0x4000 : 0x1000, vs = (fs + pg - 1) & ~(pg - 1); if (is64) { wr64(b + le + 48, fs); wr64(b + le + 32, vs); } else { wr32(b + le + 36, (uint32_t)fs); wr32(b + le + 28, (uint32_t)vs); } }

  cd = calloc(1, cdlen); uint8_t *slot = cd + hashoff;
  wbe32(cd, 0xfade0c02); wbe32(cd + 4, cdlen); wbe32(cd + 8, 0x20400); wbe32(cd + 16, hashoff); wbe32(cd + 20, 88); wbe32(cd + 24, nspecial); wbe32(cd + 28, ncode); wbe32(cd + 32, (uint32_t)sigoff);
  cd[36] = 32; cd[37] = 2; cd[39] = 12; wbe32(cd + 48, 88 + (uint32_t)idl); wbe64(cd + 64, text_off); wbe64(cd + 72, text_size);
  { uint64_t f = 0; if (rd32(b + 12) == 2) {   // MH_EXECUTE: the main program of an app or extension
    f = 1; plist_t g = ents ? plist_dict_get_item(ents, "get-task-allow") : NULL; uint8_t on = 0; if (g) plist_get_bool_val(g, &on); if (on) f |= 0x10; } wbe64(cd + 80, f); }
  memcpy(cd + 88, ident, idl); memcpy(cd + 88 + idl, s->team, tml);
  if (info_hash) memcpy(slot - 32, info_hash, 32);
  sl_sha256(req.p, req.n, slot - 2 * 32); if (res_hash) memcpy(slot - 3 * 32, res_hash, 32);
  if (ents) { sl_sha256(ent.p, ent.n, slot - 5 * 32); sl_sha256(entder.p, entder.n, slot - 7 * 32); }
  { pages_t pg = {b, len, sigoff, slot}; parallel(ncode, 512, page_hash, &pg); }
  if (build_cms(s, cd, cdlen, &cms)) goto out;
  if (cms.n > cms_room) { sl_fail("the signature for %s came out too big", name); goto out; }

  struct { uint32_t type; const uint8_t *p; size_t n; } bl[5]; int k = 0; sl_buf wrap = {0}; sl_buf_be32(&wrap, 0xfade0b01); sl_buf_be32(&wrap, 8 + (uint32_t)cms.n); sl_buf_put(&wrap, cms.p, cms.n);
  bl[k].type = 0; bl[k].p = cd; bl[k++].n = cdlen; bl[k].type = 2; bl[k].p = req.p; bl[k++].n = req.n;
  if (ents) { bl[k].type = 5; bl[k].p = ent.p; bl[k++].n = ent.n; bl[k].type = 7; bl[k].p = entder.p; bl[k++].n = entder.n; }
  bl[k].type = 0x10000; bl[k].p = wrap.p; bl[k++].n = wrap.n;
  uint32_t off = 12 + 8 * k, used = off; for (int i = 0; i < k; i++) used += (uint32_t)bl[i].n;
  sl_buf_be32(&sb, 0xfade0cc0); sl_buf_be32(&sb, used); sl_buf_be32(&sb, (uint32_t)k);
  for (int i = 0; i < k; i++) { sl_buf_be32(&sb, bl[i].type); sl_buf_be32(&sb, off); off += (uint32_t)bl[i].n; }
  for (int i = 0; i < k; i++) sl_buf_put(&sb, bl[i].p, bl[i].n);
  while (sb.n < total) sl_buf_putc(&sb, 0);
  sl_buf_free(&wrap);
  int bad = pwrite(fd, b, hsz + cmdsz, 0) != (ssize_t)(hsz + cmdsz) || ftruncate(fd, (off_t)sigoff);
  for (size_t w = 0; w < sb.n && !bad;) { ssize_t g = pwrite(fd, sb.p + w, sb.n - w, (off_t)(sigoff + w)); if (g <= 0) bad = 1; else w += (size_t)g; }
  rc = bad ? sl_fail("couldn't write %s. This iPhone may be out of space", name) : 0; }
out:
  munmap(b, len); if (close(fd) && !rc) rc = sl_fail("couldn't save %s", name);
  free(cd); sl_buf_free(&req); sl_buf_free(&ent); sl_buf_free(&entder); sl_buf_free(&cms); sl_buf_free(&sb); return rc;
}

// Signs a program file, each version in it on its own.
static int sign_macho(const signer_t *s, const char *path, const char *ident, plist_t ents, const uint8_t *info_hash, const uint8_t *res_hash) {
  const char *name = strrchr(path, '/') ? strrchr(path, '/') + 1 : path; chmod(path, 0755);
  int fd = open(path, O_RDONLY); if (fd < 0) return sl_fail("can't open %s", name);
  part_t p[8]; int n = parts(fd, p, 8); struct stat st; if (n < 0) { close(fd); return sign_one(s, path, ident, ents, info_hash, res_hash); }
  if (!n || fstat(fd, &st)) { close(fd); return sl_fail("%s has no 64-bit iPhone code in it", name); }
  for (int i = 0; i < n; i++) if (p[i].off > (uint64_t)st.st_size || p[i].len > (uint64_t)st.st_size - p[i].off) { close(fd); return sl_fail("%s is damaged", name); }
  char t[8][4200], all[4200]; int rc = 0, made = 0; snprintf(all, sizeof all, "%s.fat", path);
  for (; made < n && !rc; made++) {
    snprintf(t[made], sizeof t[made], "%s.part%d", path, made); int o = open(t[made], O_RDWR | O_CREAT | O_TRUNC, 0755); if (o < 0) { rc = sl_fail("can't write %s", name); break; }
    rc = copy_range(fd, p[made].off, p[made].len, o, name); if (close(o) && !rc) rc = sl_fail("couldn't save %s", name);
    if (!rc) rc = sign_one(s, t[made], ident, ents, info_hash, res_hash);
  }
  close(fd);
  if (!rc && n == 1) { if (rename(t[0], path)) rc = sl_fail("can't replace %s", name); }
  else if (!rc) {
    uint8_t h[0x4000] = {0}; wbe32(h, 0xcafebabe); wbe32(h + 4, (uint32_t)n); uint64_t at = 0x4000; int o = open(all, O_RDWR | O_CREAT | O_TRUNC, 0755); if (o < 0) rc = sl_fail("can't write %s", name);
    for (int i = 0; i < n && !rc; i++) {
      if (stat(t[i], &st) || at + (uint64_t)st.st_size > 0xFFFFFFFFull) { rc = sl_fail("%s is too big", name); break; }
      uint8_t *a = h + 8 + 20 * i; wbe32(a, 0x0100000c); wbe32(a + 4, p[i].sub); wbe32(a + 8, (uint32_t)at); wbe32(a + 12, (uint32_t)st.st_size); wbe32(a + 16, 14);
      int f = open(t[i], O_RDONLY); if (f < 0 || lseek(o, (off_t)at, SEEK_SET) < 0) rc = sl_fail("can't read %s", name); else rc = copy_range(f, 0, (uint64_t)st.st_size, o, name); if (f >= 0) close(f);
      at = (at + (uint64_t)st.st_size + 0x3fff) & ~0x3fffull;
    }
    if (!rc && pwrite(o, h, sizeof h, 0) != (ssize_t)sizeof h) rc = sl_fail("couldn't write %s. This iPhone may be out of space", name);
    if (o >= 0 && close(o) && !rc) rc = sl_fail("couldn't save %s", name);
    if (!rc && rename(all, path)) rc = sl_fail("can't replace %s", name);
    if (rc) unlink(all);
  }
  for (int i = 0; i < made; i++) unlink(t[i]);
  return rc;
}

// ---------------- bundles + CodeResources ----------------
typedef struct node { struct node *next; char *path; uint8_t h1[20], h2[32]; } node_t;
typedef struct { signer_t s; size_t rootlen; const char *(*ents)(void *, const char *); int (*step)(void *, const char *); void *ctx; node_t *seen[4096]; } job_t;   // seen: files already hashed for an inner bundle
static int key_cmp2(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static uint32_t fnv(const char *p) { uint32_t h = 2166136261u; for (; *p; p++) h = (h ^ (uint8_t)*p) * 16777619u; return h; }
static plist_t read_plist_file(const char *path) { if (access(path, R_OK)) return NULL; sl_buf b = {0}; if (sl_read_file(path, &b)) return NULL; plist_t p = sl_plist_parse(b.p, b.n); sl_buf_free(&b); return p; }
static int ends_with(const char *s, const char *suf) { size_t a = strlen(s), b = strlen(suf); return a >= b && !strcmp(s + a - b, suf); }
static int is_code_bundle(const char *dir) {
  if (!(ends_with(dir, ".framework") || ends_with(dir, ".appex") || ends_with(dir, ".app") || ends_with(dir, ".xpc") || ends_with(dir, ".bundle"))) return 0;
  char ip[4096]; snprintf(ip, sizeof ip, "%s/Info.plist", dir); plist_t p = read_plist_file(ip); if (!p) return 0;
  const char *exe = sl_dict_str(p, "CFBundleExecutable"); int r = 0; if (exe && *exe) { char ep[4096]; snprintf(ep, sizeof ep, "%s/%s", dir, exe); r = is_macho_file(ep); } plist_free(p); return r;
}
static plist_t rule(int optional, int omit, int nested, int weight) {
  plist_t r = plist_new_dict();
  if (nested) plist_dict_set_item(r, "nested", plist_new_bool(1));
  if (omit) plist_dict_set_item(r, "omit", plist_new_bool(1));
  if (optional) plist_dict_set_item(r, "optional", plist_new_bool(1));
  if (weight) plist_dict_set_item(r, "weight", plist_new_real(weight));
  return r;
}
static plist_t rules_v1(void) {
  plist_t r = plist_new_dict();
  plist_dict_set_item(r, "^.*", plist_new_bool(1));
  plist_dict_set_item(r, "^.*\\.lproj/", rule(1, 0, 0, 1000));
  plist_dict_set_item(r, "^.*\\.lproj/locversion.plist$", rule(0, 1, 0, 1100));
  plist_dict_set_item(r, "^Base\\.lproj/", rule(0, 0, 0, 1010));
  plist_dict_set_item(r, "^version.plist$", plist_new_bool(1));
  return r;
}
static plist_t rules_v2(void) {
  plist_t r = plist_new_dict();
  plist_dict_set_item(r, ".*\\.dSYM($|/)", rule(0, 0, 0, 11));
  plist_dict_set_item(r, "^(.*/)?\\.DS_Store$", rule(0, 1, 0, 2000));
  plist_dict_set_item(r, "^.*", plist_new_bool(1));
  plist_dict_set_item(r, "^.*\\.lproj/", rule(1, 0, 0, 1000));
  plist_dict_set_item(r, "^.*\\.lproj/locversion.plist$", rule(0, 1, 0, 1100));
  plist_dict_set_item(r, "^Base\\.lproj/", rule(0, 0, 0, 1010));
  plist_dict_set_item(r, "^Info\\.plist$", rule(0, 1, 0, 20));
  plist_dict_set_item(r, "^PkgInfo$", rule(0, 1, 0, 20));
  plist_dict_set_item(r, "^embedded\\.provisionprofile$", rule(0, 0, 0, 20));
  plist_dict_set_item(r, "^version\\.plist$", rule(0, 0, 0, 20));
  return r;   // iOS seals list nested code file by file; the macOS "nested" rules make iOS 27 reject the app
}
static int is_lproj(const char *rel) {
  const char *p = strstr(rel, ".lproj/"); if (!p) return 0;
  return !(strncmp(rel, "Base.lproj/", 11) == 0);
}


static char **list(const char *dir, int *n) {
  DIR *d = opendir(dir); *n = 0; if (!d) return NULL; struct dirent *e; char **v = NULL; int cap = 0;
  while ((e = readdir(d))) { if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue; if (*n == cap) v = realloc(v, sizeof *v * (size_t)(cap = cap ? cap * 2 : 32)); v[(*n)++] = strdup(e->d_name); }
  closedir(d); if (*n) qsort(v, (size_t)*n, sizeof *v, key_cmp2); return v;
}
static void drop(char **v, int n) { for (int i = 0; i < n; i++) free(v[i]); free(v); }

typedef struct { char *rel, *full; int link; uint8_t h1[20], h2[32]; } file_t;
typedef struct { file_t *v; size_t n, cap; job_t *j; } files_t;
static void gather(files_t *f, const char *root, const char *rel, const char *exe) {
  char dp[4096]; snprintf(dp, sizeof dp, "%s%s%s", root, *rel ? "/" : "", rel); int n; char **v = list(dp, &n);
  for (int i = 0; i < n; i++) {
    char r[4096], full[4096]; snprintf(r, sizeof r, "%s%s%s", rel, *rel ? "/" : "", v[i]); snprintf(full, sizeof full, "%s/%s", root, r); struct stat st;
    if (!strcmp(r, "_CodeSignature") || !strcmp(v[i], ".DS_Store") || (!*rel && exe && !strcmp(v[i], exe)) || lstat(full, &st)) continue;
    if (S_ISDIR(st.st_mode)) { gather(f, root, r, NULL); continue; }
    if (!S_ISREG(st.st_mode) && !S_ISLNK(st.st_mode)) continue;
    if (f->n == f->cap) f->v = realloc(f->v, sizeof *f->v * (f->cap = f->cap ? f->cap * 2 : 256));
    file_t *x = &f->v[f->n++]; memset(x, 0, sizeof *x); x->rel = strdup(r); x->full = strdup(full); x->link = S_ISLNK(st.st_mode);
  }
  drop(v, n);
}
static void hash_one(void *a, size_t i) {
  files_t *f = a; file_t *x = &f->v[i]; if (x->link) return;
  for (node_t *e = f->j->seen[fnv(x->full) & 4095]; e; e = e->next) if (!strcmp(e->path, x->full)) { memcpy(x->h1, e->h1, 20); memcpy(x->h2, e->h2, 32); return; }
  sl_hash_file(x->full, x->h1, x->h2);
}

static int sign_bundle(job_t *j, const char *dir, int is_main);
static int sign_inside(job_t *j, const char *root, const char *rel, const char *exe) {   // every piece of code below here, innermost first
  char dp[4096]; snprintf(dp, sizeof dp, "%s%s%s", root, *rel ? "/" : "", rel); int n, rc = 0; char **v = list(dp, &n);
  for (int i = 0; i < n && !rc; i++) {
    char r[4096], full[4096]; snprintf(r, sizeof r, "%s%s%s", rel, *rel ? "/" : "", v[i]); snprintf(full, sizeof full, "%s/%s", root, r); struct stat st;
    if (!strcmp(r, "_CodeSignature") || (!*rel && exe && !strcmp(v[i], exe)) || lstat(full, &st)) continue;
    if (S_ISDIR(st.st_mode)) rc = is_code_bundle(full) ? sign_bundle(j, full, 0) : sign_inside(j, root, r, NULL);
    else if (S_ISREG(st.st_mode) && is_macho_file(full)) { char id[512]; snprintf(id, sizeof id, "%s", v[i]); char *dot = strrchr(id, '.'); if (dot && dot != id) *dot = 0;
      rc = j->step && j->step(j->ctx, v[i]) ? sl_fail("Cancelled") : sign_macho(&j->s, full, id, NULL, NULL, NULL); }
  }
  drop(v, n); return rc;
}
static int sign_bundle(job_t *j, const char *dir, int is_main) {
  const char *name = strrchr(dir, '/') ? strrchr(dir, '/') + 1 : dir; char ip[4096]; snprintf(ip, sizeof ip, "%s/Info.plist", dir); plist_t info = read_plist_file(ip); if (!info) return sl_fail("%s has no Info.plist", name);
  const char *e0 = sl_dict_str(info, "CFBundleExecutable"), *b0 = sl_dict_str(info, "CFBundleIdentifier"); char exe[512], bid[512]; snprintf(exe, sizeof exe, "%s", e0 ? e0 : ""); snprintf(bid, sizeof bid, "%s", b0 && *b0 ? b0 : name); plist_free(info);
  if (!*exe) return sl_fail("%s doesn't say which program to run", name);
  if (j->step && j->step(j->ctx, name)) return sl_fail("Cancelled");
  if (sign_inside(j, dir, "", exe)) return -1;
  char cs[4096], rp[4096]; snprintf(cs, sizeof cs, "%s/_CodeSignature", dir); snprintf(rp, sizeof rp, "%s/CodeResources", cs); sl_rmrf(cs);
  files_t f = {0}; f.j = j; gather(&f, dir, "", exe); parallel(f.n, 1, hash_one, &f);
  plist_t files = plist_new_dict(), files2 = plist_new_dict();
  for (size_t i = 0; i < f.n; i++) {
    file_t *x = &f.v[i]; const char *r = x->rel;
    if (x->link) { char t[4096]; ssize_t l = readlink(x->full, t, sizeof t - 1); if (l > 0) { t[l] = 0; plist_t v = plist_new_dict(); plist_dict_set_item(v, "symlink", plist_new_string(t)); plist_dict_set_item(files2, r, v); } }
    else {
      int opt = is_lproj(r);
      if (opt) { plist_t v = plist_new_dict(); plist_dict_set_item(v, "hash", plist_new_data((char *)x->h1, 20)); plist_dict_set_item(v, "optional", plist_new_bool(1)); plist_dict_set_item(files, r, v); } else plist_dict_set_item(files, r, plist_new_data((char *)x->h1, 20));
      if (strcmp(r, "Info.plist") && strcmp(r, "PkgInfo")) { plist_t v = plist_new_dict(); plist_dict_set_item(v, "hash", plist_new_data((char *)x->h1, 20)); plist_dict_set_item(v, "hash2", plist_new_data((char *)x->h2, 32)); if (opt) plist_dict_set_item(v, "optional", plist_new_bool(1)); plist_dict_set_item(files2, r, v); }
      if (!is_main) { node_t *nn = malloc(sizeof *nn); uint32_t h = fnv(x->full) & 4095; int dup = 0; for (node_t *q = j->seen[h]; q; q = q->next) if (!strcmp(q->path, x->full)) dup = 1; if (dup) free(nn); else { nn->path = x->full; x->full = NULL; memcpy(nn->h1, x->h1, 20); memcpy(nn->h2, x->h2, 32); nn->next = j->seen[h]; j->seen[h] = nn; } }
    }
    free(x->rel); free(x->full);
  }
  free(f.v);
  plist_t res = plist_new_dict(); plist_dict_set_item(res, "files", files); plist_dict_set_item(res, "files2", files2); plist_dict_set_item(res, "rules", rules_v1()); plist_dict_set_item(res, "rules2", rules_v2());
  sl_mkdirs(cs); uint32_t rl; char *rx = sl_plist_xml(res, &rl); plist_free(res); uint8_t rh[32], ih[32]; sl_sha256(rx, rl, rh); int rc = sl_write_file(rp, rx, rl); free(rx); if (rc) return -1;
  sl_buf ib = {0}; if (sl_read_file(ip, &ib)) return -1; sl_sha256(ib.p, ib.n, ih); sl_buf_free(&ib);
  const char *rel = strlen(dir) > j->rootlen ? dir + j->rootlen + 1 : ""; const char *ex = j->ents ? j->ents(j->ctx, rel) : NULL; plist_t ents = ex ? sl_plist_parse(ex, strlen(ex)) : NULL;
  char ep[4096]; snprintf(ep, sizeof ep, "%s/%s", dir, exe); rc = sign_macho(&j->s, ep, bid, ents, ih, rh); if (ents) plist_free(ents); return rc;
}

int rs_sign(const char *app, const uint8_t *cert, size_t cert_n, const char *key_pem, const char *(*ents)(void *, const char *), int (*step)(void *, const char *), void *ctx) {
  job_t *j = calloc(1, sizeof *j); j->rootlen = strlen(app); j->ents = ents; j->step = step; j->ctx = ctx;
  int rc = signer_init(&j->s, cert, cert_n, key_pem) ? -1 : sign_bundle(j, app, 1);
  signer_free(&j->s); for (int i = 0; i < 4096; i++) for (node_t *q = j->seen[i], *n; q; q = n) { n = q->next; free(q->path); free(q); } free(j); return rc;
}
