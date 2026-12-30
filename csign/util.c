#include "sl.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <errno.h>
#include <unistd.h>
#include <dirent.h>
#include <pthread.h>
#include <sys/stat.h>
#include <mbedtls/entropy.h>
#include <mbedtls/ctr_drbg.h>
#include <mbedtls/pk.h>
#include <mbedtls/rsa.h>
#include <mbedtls/x509_csr.h>
#include <mbedtls/x509_crt.h>
#ifdef __APPLE__
#include <CommonCrypto/CommonDigest.h>   // uses the chip's SHA instructions
#else
#include <mbedtls/sha1.h>
#include <mbedtls/sha256.h>
#endif

void sl_buf_put(sl_buf *b, const void *d, size_t n) {
  if (b->n + n + 1 > b->cap) { size_t c = b->cap ? b->cap : 256; while (c < b->n + n + 1) c *= 2; b->p = realloc(b->p, c); b->cap = c; }
  if (n) memcpy(b->p + b->n, d, n);
  b->n += n; b->p[b->n] = 0;
}
void sl_buf_putc(sl_buf *b, uint8_t c) { sl_buf_put(b, &c, 1); }
void sl_buf_be32(sl_buf *b, uint32_t v) { uint8_t x[4] = {v >> 24, v >> 16, v >> 8, v}; sl_buf_put(b, x, 4); }
void sl_buf_free(sl_buf *b) { free(b->p); b->p = NULL; b->n = b->cap = 0; }

static __thread char g_err[1024];
static void (*g_log)(const char *);
const char *sl_err(void) { return g_err; }
void sl_set_log(void (*fn)(const char *)) { g_log = fn; }
int sl_fail(const char *fmt, ...) {
  char t[sizeof g_err]; va_list ap; va_start(ap, fmt); vsnprintf(t, sizeof t, fmt, ap); va_end(ap); memcpy(g_err, t, sizeof t); return -1;
}
void sl_log(const char *fmt, ...) { if (!g_log) return; char m[1024]; va_list ap; va_start(ap, fmt); vsnprintf(m, sizeof m, fmt, ap); va_end(ap); g_log(m); }

int sl_read_file(const char *path, sl_buf *out) {
  FILE *f = fopen(path, "rb"); if (!f) return sl_fail("can't open %s: %s", path, strerror(errno));
  char t[65536]; size_t r; while ((r = fread(t, 1, sizeof t, f)) > 0) sl_buf_put(out, t, r);
  if (!out->p) sl_buf_put(out, "", 0);
  fclose(f); return 0;
}
int sl_write_file(const char *path, const void *d, size_t n) {
  FILE *f = fopen(path, "wb"); if (!f) return sl_fail("can't write %s: %s", path, strerror(errno));
  int bad = n && fwrite(d, 1, n, f) != n; bad |= fclose(f) != 0;
  return bad ? sl_fail("couldn't write %s: %s", path, strerror(errno)) : 0;
}
int sl_mkdirs(const char *path) {
  char p[4096]; snprintf(p, sizeof p, "%s", path);
  for (char *s = p + 1; *s; s++) if (*s == '/') { *s = 0; mkdir(p, 0755); *s = '/'; }
  if (mkdir(p, 0755) && errno != EEXIST) return sl_fail("mkdir %s: %s", p, strerror(errno));
  return 0;
}
int sl_rmrf(const char *path) {
  struct stat st; if (lstat(path, &st)) return 0;
  if (!S_ISDIR(st.st_mode)) return unlink(path);
  DIR *d = opendir(path); struct dirent *e;
  if (d) { while ((e = readdir(d))) { if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue; char c[4096]; snprintf(c, sizeof c, "%s/%s", path, e->d_name); sl_rmrf(c); } closedir(d); }
  return rmdir(path);
}

#ifdef __APPLE__
void sl_sha1(const void *d, size_t n, uint8_t out[20]) { CC_SHA1(d, (CC_LONG)n, out); }
void sl_sha256(const void *d, size_t n, uint8_t out[32]) { CC_SHA256(d, (CC_LONG)n, out); }
#define S1 CC_SHA1_CTX
#define S2 CC_SHA256_CTX
#define I1 CC_SHA1_Init
#define I2 CC_SHA256_Init
#define U1(c, d, n) CC_SHA1_Update(c, d, (CC_LONG)(n))
#define U2(c, d, n) CC_SHA256_Update(c, d, (CC_LONG)(n))
#define F1(o, c) CC_SHA1_Final(o, c)
#define F2(o, c) CC_SHA256_Final(o, c)
#else
void sl_sha1(const void *d, size_t n, uint8_t out[20]) { mbedtls_sha1(d, n, out); }
void sl_sha256(const void *d, size_t n, uint8_t out[32]) { mbedtls_sha256(d, n, out, 0); }
#define S1 mbedtls_sha1_context
#define S2 mbedtls_sha256_context
#define I1(c) (mbedtls_sha1_init(c), mbedtls_sha1_starts(c))
#define I2(c) (mbedtls_sha256_init(c), mbedtls_sha256_starts(c, 0))
#define U1(c, d, n) mbedtls_sha1_update(c, d, n)
#define U2(c, d, n) mbedtls_sha256_update(c, d, n)
#define F1(o, c) mbedtls_sha1_finish(c, o)
#define F2(o, c) mbedtls_sha256_finish(c, o)
#endif
void sl_hash_file(const char *path, uint8_t s1[20], uint8_t s2[32]) {   // streamed: big game assets never fill memory
  S1 a; S2 b; I1(&a); I2(&b); FILE *f = fopen(path, "rb");
  if (f) { size_t cap = 1 << 18; uint8_t *t = malloc(cap); size_t r; setvbuf(f, NULL, _IONBF, 0); while ((r = fread(t, 1, cap, f)) > 0) { U1(&a, t, r); U2(&b, t, r); } free(t); fclose(f); }
  F1(s1, &a); F2(s2, &b);
}

static mbedtls_ctr_drbg_context g_drbg; static mbedtls_entropy_context g_ent;
static pthread_once_t g_once = PTHREAD_ONCE_INIT; static pthread_mutex_t g_mx = PTHREAD_MUTEX_INITIALIZER;
static void drbg_init(void) { mbedtls_entropy_init(&g_ent); mbedtls_ctr_drbg_init(&g_drbg); mbedtls_ctr_drbg_seed(&g_drbg, mbedtls_entropy_func, &g_ent, (const unsigned char *)"rubystore", 9); }
int sl_rng(void *u, unsigned char *out, size_t n) {
  (void)u; pthread_once(&g_once, drbg_init); pthread_mutex_lock(&g_mx); int r = 0;
  while (n && !r) { size_t k = n > 1024 ? 1024 : n; r = mbedtls_ctr_drbg_random(&g_drbg, out, k); out += k; n -= k; }
  pthread_mutex_unlock(&g_mx); return r;
}
void sl_random(void *out, size_t n) { sl_rng(NULL, out, n); }

plist_t sl_plist_parse(const void *d, size_t n) { plist_t p = NULL; if (n >= 6 && !memcmp(d, "bplist", 6)) plist_from_bin(d, (uint32_t)n, &p); else plist_from_xml(d, (uint32_t)n, &p); return p; }
char *sl_plist_xml(plist_t p, uint32_t *len) { char *x = NULL; uint32_t l = 0; plist_to_xml(p, &x, &l); if (len) *len = l; return x; }
const char *sl_dict_str(plist_t dict, const char *key) {
  if (!dict || plist_get_node_type(dict) != PLIST_DICT) return NULL;
  plist_t n = plist_dict_get_item(dict, key); return n && plist_get_node_type(n) == PLIST_STRING ? plist_get_string_ptr(n, NULL) : NULL;
}

// ---- signing key + certificate request ----
int rs_make_key_csr(const char *name, char **key_pem, char **csr_pem) {
  mbedtls_pk_context pk; mbedtls_pk_init(&pk); mbedtls_pk_setup(&pk, mbedtls_pk_info_from_type(MBEDTLS_PK_RSA));
  if (mbedtls_rsa_gen_key(mbedtls_pk_rsa(pk), sl_rng, NULL, 2048, 65537)) { mbedtls_pk_free(&pk); return sl_fail("couldn't make a signing key"); }
  unsigned char *buf = calloc(1, 8192); char subj[256]; snprintf(subj, sizeof subj, "C=US,ST=CA,L=Los Angeles,O=%s,CN=%s", name, name);
  mbedtls_pk_write_key_pem(&pk, buf, 8192); *key_pem = strdup((char *)buf);
  mbedtls_x509write_csr csr; mbedtls_x509write_csr_init(&csr); mbedtls_x509write_csr_set_md_alg(&csr, MBEDTLS_MD_SHA256); mbedtls_x509write_csr_set_key(&csr, &pk);
  int r = mbedtls_x509write_csr_set_subject_name(&csr, subj); if (!r) r = mbedtls_x509write_csr_pem(&csr, buf, 8192, sl_rng, NULL);
  mbedtls_x509write_csr_free(&csr); mbedtls_pk_free(&pk);
  if (r) { free(*key_pem); *key_pem = NULL; free(buf); return sl_fail("couldn't make a certificate request (%d)", r); }
  *csr_pem = strdup((char *)buf); free(buf); return 0;
}
int rs_key_matches(const char *key_pem, const uint8_t *der, size_t n) {
  mbedtls_x509_crt c; mbedtls_x509_crt_init(&c); mbedtls_pk_context k; mbedtls_pk_init(&k);
  int ok = !mbedtls_x509_crt_parse_der(&c, der, n) && !mbedtls_pk_parse_key(&k, (const unsigned char *)key_pem, strlen(key_pem) + 1, NULL, 0, sl_rng, NULL) && !mbedtls_pk_check_pair(&c.pk, &k, sl_rng, NULL);
  mbedtls_x509_crt_free(&c); mbedtls_pk_free(&k); return ok;
}
void rs_free(void *p) { free(p); }
