// RubyStore's code signer, in C. Called from the Rust engine (core/src/sign.rs).
#ifndef SL_H
#define SL_H
#include <stddef.h>
#include <stdint.h>
#include <plist/plist.h>

typedef struct { uint8_t *p; size_t n, cap; } sl_buf;
void sl_buf_put(sl_buf *b, const void *d, size_t n);
void sl_buf_putc(sl_buf *b, uint8_t c);
void sl_buf_be32(sl_buf *b, uint32_t v);
void sl_buf_free(sl_buf *b);
const char *sl_err(void);                 // last error on this thread
int sl_fail(const char *fmt, ...);        // sets it, returns -1
void sl_log(const char *fmt, ...);
void sl_set_log(void (*fn)(const char *msg));
int sl_read_file(const char *path, sl_buf *out);
int sl_write_file(const char *path, const void *d, size_t n);
int sl_mkdirs(const char *path);
int sl_rmrf(const char *path);
void sl_sha1(const void *d, size_t n, uint8_t out[20]);
void sl_sha256(const void *d, size_t n, uint8_t out[32]);
void sl_hash_file(const char *path, uint8_t s1[20], uint8_t s2[32]);
int sl_rng(void *unused, unsigned char *out, size_t n);
void sl_random(void *out, size_t n);
plist_t sl_plist_parse(const void *d, size_t n);
char *sl_plist_xml(plist_t p, uint32_t *len);
const char *sl_dict_str(plist_t dict, const char *key);

// ---- called from Rust ----
// Signs every piece of code in an unpacked app, innermost first, and seals each bundle.
// ents(ctx, rel): entitlements XML for a bundle (rel "" is the app itself), NULL for none; valid until the next call.
// step(ctx, name): before each binary; nonzero cancels.
int rs_sign(const char *app, const uint8_t *cert, size_t cert_n, const char *key_pem,
            const char *(*ents)(void *ctx, const char *rel), int (*step)(void *ctx, const char *name), void *ctx);
int rs_unzip_app(const char *ipa, const char *dir, char *app_dir_out, size_t n, int (*step)(void *ctx, int pct), void *ctx);
int rs_zip_app(const char *app_dir, const char *ipa_out, int level, int (*step)(void *ctx, int pct), void *ctx);
int rs_make_key_csr(const char *name, char **key_pem, char **csr_pem);          // free() both
int rs_key_matches(const char *key_pem, const uint8_t *cert, size_t n);         // 1 yes, 0 no
void rs_free(void *p);
#endif
