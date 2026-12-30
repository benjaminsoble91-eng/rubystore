// Unpacking and packing apps (miniz). Streams every file, keeps permissions and links, refuses anything that would land outside the folder.
#include "sl.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <dirent.h>
#include <unistd.h>
#include <sys/stat.h>
#include "miniz.h"
extern mz_uint32 sl_mz_ext_attr;

static int bad_component(const char *name) {   // absolute paths and ".." parts
  if (name[0] == '/') return 1;
  for (const char *p = name; *p;) { const char *e = strchr(p, '/'); size_t l = e ? (size_t)(e - p) : strlen(p); if (l == 2 && p[0] == '.' && p[1] == '.') return 1; if (!e) break; p = e + 1; }
  return 0;
}
static int link_escapes(const char *name, const char *target) {
  if (target[0] == '/' || !*target) return 1;
  int depth = 0; for (const char *p = name; *p; p++) if (*p == '/') depth++;
  for (const char *p = target; *p;) { const char *e = strchr(p, '/'); size_t l = e ? (size_t)(e - p) : strlen(p);
    if (l == 2 && p[0] == '.' && p[1] == '.') { if (--depth < 0) return 1; } else if (l && !(l == 1 && p[0] == '.')) depth++;
    if (!e) break;
    p = e + 1; }
  return 0;
}
int rs_unzip_app(const char *ipa, const char *dir, char *app_dir, size_t n, int (*step)(void *, int), void *ctx) {
  mz_zip_archive z; memset(&z, 0, sizeof z);
  if (!mz_zip_reader_init_file(&z, ipa, 0)) return sl_fail("this isn't a valid app file");
  sl_rmrf(dir); sl_mkdirs(dir); app_dir[0] = 0; int rc = 0, last = -1; mz_uint cnt = mz_zip_reader_get_num_files(&z);
  uint64_t total = 1, done = 0;
  for (mz_uint i = 0; i < cnt; i++) { mz_zip_archive_file_stat st; if (mz_zip_reader_file_stat(&z, i, &st)) total += st.m_uncomp_size; }
  for (int pass = 0; pass < 2 && !rc; pass++)       // links go last, so nothing can write through one
  for (mz_uint i = 0; i < cnt && !rc; i++) {
    mz_zip_archive_file_stat st; if (!mz_zip_reader_file_stat(&z, i, &st)) continue; const char *name = st.m_filename;
    if (bad_component(name)) { sl_log("Skipped an unsafe path in the app file: %s", name); continue; }
    if (strncmp(name, "Payload/", 8)) continue;       // iTunes leftovers and other junk stay out
    uint32_t mode = (st.m_external_attr >> 16) & 0xFFFF; int islink = (mode & 0170000) == 0120000; if (islink != pass) continue;
    char out[4096]; if (snprintf(out, sizeof out, "%s/%s", dir, name) >= (int)sizeof out) { rc = sl_fail("a path in this app is too long"); break; }
    if (!app_dir[0]) { const char *e = strstr(name + 8, ".app/"); if (e && !memchr(name + 8, '/', e - name - 8)) snprintf(app_dir, n, "%s/%.*s", dir, (int)(e + 4 - name), name); }
    if (mz_zip_reader_is_file_a_directory(&z, i)) { sl_mkdirs(out); continue; }
    char parent[4096]; snprintf(parent, sizeof parent, "%s", out); char *s = strrchr(parent, '/'); if (s) { *s = 0; sl_mkdirs(parent); }
    unlink(out);
    if (islink) {
      size_t sz = 0; void *d = mz_zip_reader_extract_to_heap(&z, i, &sz, 0); if (!d) { rc = sl_fail("couldn't unpack %s", name); break; }
      char t[4096]; size_t l = sz < sizeof t - 1 ? sz : sizeof t - 1; memcpy(t, d, l); t[l] = 0; mz_free(d);
      if (link_escapes(name, t)) { sl_log("Skipped a link that points outside the app: %s", name); continue; }
      if (symlink(t, out)) rc = sl_fail("couldn't unpack %s", name);
    } else {
      if (!mz_zip_reader_extract_to_file(&z, i, out, 0)) { rc = sl_fail("couldn't unpack %s. This iPhone may be out of space, or the file is damaged", strrchr(name, '/') + 1); break; }
      chmod(out, mode & 0111 ? 0755 : 0644);   // some packers store owner-only files, which iOS could then not read (icons go blank)
      done += st.m_uncomp_size; int pct = (int)(100 * done / total); if (step && pct != last) { last = pct; if (step(ctx, pct)) rc = sl_fail("Cancelled"); }
    }
  }
  mz_zip_reader_end(&z);
  if (!rc && !app_dir[0]) return sl_fail("there's no app inside this file");
  return rc;
}

typedef struct { mz_zip_archive z; uint64_t total, done; int last, level; int (*step)(void *, int); void *ctx; } pack_t;
static uint64_t tree_size(const char *p) {
  struct stat st; if (lstat(p, &st)) return 0; if (!S_ISDIR(st.st_mode)) return (uint64_t)st.st_size; uint64_t n = 0; DIR *d = opendir(p); struct dirent *e;
  if (d) { while ((e = readdir(d))) { if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue; char c[4096]; snprintf(c, sizeof c, "%s/%s", p, e->d_name); n += tree_size(c); } closedir(d); } return n;
}
static int add_dir(pack_t *k, const char *full, const char *rel) {
  DIR *d = opendir(full); if (!d) return sl_fail("can't read %s", full); struct dirent *e; int rc = 0;
  char dn[4096]; snprintf(dn, sizeof dn, "%s/", rel); sl_mz_ext_attr = (mz_uint32)(040755) << 16; mz_zip_writer_add_mem_ex_v2(&k->z, dn, NULL, 0, NULL, 0, 0, 0, 0, NULL, NULL, 0, NULL, 0);
  while ((e = readdir(d)) && !rc) {
    if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
    char f[4096], r[4096]; snprintf(f, sizeof f, "%s/%s", full, e->d_name); snprintf(r, sizeof r, "%s/%s", rel, e->d_name); struct stat st; if (lstat(f, &st)) continue;
    if (S_ISDIR(st.st_mode)) { rc = add_dir(k, f, r); continue; }
    sl_mz_ext_attr = (mz_uint32)(S_ISREG(st.st_mode) ? 0100000 | (st.st_mode & 0111 ? 0755 : 0644) : st.st_mode & 0xFFFF) << 16;
    if (S_ISLNK(st.st_mode)) { char t[4096]; ssize_t l = readlink(f, t, sizeof t); if (l > 0 && !mz_zip_writer_add_mem_ex_v2(&k->z, r, t, (size_t)l, NULL, 0, 0, 0, 0, NULL, NULL, 0, NULL, 0)) rc = sl_fail("couldn't pack %s", r); }
    else if (S_ISREG(st.st_mode) && !mz_zip_writer_add_file(&k->z, r, f, NULL, 0, k->level | MZ_ZIP_FLAG_WRITE_HEADER_SET_SIZE)) rc = sl_fail("couldn't pack %s. This iPhone may be out of space", e->d_name);
    k->done += (uint64_t)st.st_size; int pct = (int)(100 * k->done / k->total); if (!rc && k->step && pct != k->last) { k->last = pct; if (k->step(k->ctx, pct)) rc = sl_fail("Cancelled"); }
  }
  closedir(d); return rc;
}
int rs_zip_app(const char *app_dir, const char *ipa_out, int level, int (*step)(void *, int), void *ctx) {
  pack_t *k = calloc(1, sizeof *k); k->level = level; k->step = step; k->ctx = ctx; k->last = -1; k->total = tree_size(app_dir) + 1; unlink(ipa_out);
  if (!mz_zip_writer_init_file_v2(&k->z, ipa_out, 0, k->total > 0xF0000000ull ? MZ_ZIP_FLAG_WRITE_ZIP64 : 0)) { free(k); return sl_fail("couldn't create the signed app. This iPhone may be out of space"); }
  const char *base = strrchr(app_dir, '/'); base = base ? base + 1 : app_dir; char rel[1024]; snprintf(rel, sizeof rel, "Payload/%s", base);
  sl_mz_ext_attr = (mz_uint32)(040755) << 16; mz_zip_writer_add_mem(&k->z, "Payload/", NULL, 0, 0);
  int rc = add_dir(k, app_dir, rel); sl_mz_ext_attr = 0;
  if (!mz_zip_writer_finalize_archive(&k->z) && !rc) rc = sl_fail("couldn't finish the signed app. This iPhone may be out of space");
  mz_zip_writer_end(&k->z); free(k); if (rc) unlink(ipa_out); return rc;
}
