// RubyHook: what jailbreak tweaks call to change an app, for apps that run without a jailbreak.
// Objective-C methods are swapped for real. C functions are redirected where the app and its libraries call them
// (their import tables), since code itself cannot be rewritten on a normal iPhone.
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#import <dlfcn.h>
#import <mach/mach.h>
#import <mach-o/dyld.h>
#import <mach-o/loader.h>
#import <mach-o/nlist.h>
#import <pthread.h>

#define EXPORT __attribute__((visibility("default")))

EXPORT void MSHookMessageEx(Class c, SEL s, IMP n, IMP *o) {
  if (!c || !s || !n) return;
  Method m = class_getInstanceMethod(c, s); if (!m) { if (o) *o = NULL; return; }
  const char *t = method_getTypeEncoding(m); IMP was = method_getImplementation(m);
  if (class_addMethod(c, s, n, t)) { if (o) *o = was; return; }          // inherited: only this class changes
  IMP p = class_replaceMethod(c, s, n, t); if (o) *o = p ?: was;
}
EXPORT void MSHookClassPair(Class t, Class h, Class o) {
  unsigned n = 0; Method *l = class_copyMethodList(h, &n);
  for (unsigned i = 0; i < n; i++) { SEL s = method_getName(l[i]); IMP was = NULL; MSHookMessageEx(t, s, method_getImplementation(l[i]), &was); if (o && was) class_addMethod(o, s, was, method_getTypeEncoding(l[i])); }
  free(l);
}

// ---- C functions: every pointer to `from` in every image's import tables becomes `to` ----
typedef struct { void *from, *to; } swap_t; static swap_t g_swaps[256]; static int g_n; static pthread_mutex_t g_mx = PTHREAD_MUTEX_INITIALIZER;
static void *strip(void *p) { return (void *)((uintptr_t)p & 0x0000000FFFFFFFFFull); }
static void patch(const struct mach_header *mh, intptr_t slide, void *from, void *to) {
  if (mh->magic != MH_MAGIC_64) return; const struct load_command *lc = (void *)((const char *)mh + sizeof(struct mach_header_64));
  for (uint32_t i = 0; i < mh->ncmds; i++, lc = (void *)((const char *)lc + lc->cmdsize)) {
    if (lc->cmd != LC_SEGMENT_64) continue; const struct segment_command_64 *sg = (void *)lc; if (strncmp(sg->segname, "__DATA", 6) && strncmp(sg->segname, "__AUTH", 6)) continue;
    const struct section_64 *sc = (void *)(sg + 1);
    for (uint32_t k = 0; k < sg->nsects; k++) {
      uint32_t ty = sc[k].flags & SECTION_TYPE; if (ty != S_LAZY_SYMBOL_POINTERS && ty != S_NON_LAZY_SYMBOL_POINTERS && strncmp(sc[k].sectname, "__got", 5)) continue;
      void **p = (void **)(sc[k].addr + slide); size_t n = sc[k].size / sizeof(void *);
      for (size_t j = 0; j < n; j++) if (strip(p[j]) == from) {
        vm_address_t page = (vm_address_t)&p[j] & ~(vm_page_size - 1);
        if (vm_protect(mach_task_self(), page, vm_page_size, 0, VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY) == KERN_SUCCESS) p[j] = to;
      }
    }
  }
}
static int ours(const struct mach_header *mh) { static const void *me; if (!me) { Dl_info d; if (dladdr((void *)ours, &d)) me = d.dli_fbase; } return mh == me; }
static void on_image(const struct mach_header *mh, intptr_t slide) { if (ours(mh)) return; pthread_mutex_lock(&g_mx); for (int i = 0; i < g_n; i++) patch(mh, slide, g_swaps[i].from, g_swaps[i].to); pthread_mutex_unlock(&g_mx); }
EXPORT void MSHookFunction(void *from, void *to, void **orig) {
  if (!from || !to) return; from = strip(from); if (orig) *orig = from;
  pthread_mutex_lock(&g_mx); int first = !g_n; if (g_n < 256) g_swaps[g_n++] = (swap_t){from, to}; pthread_mutex_unlock(&g_mx);
  if (first) _dyld_register_func_for_add_image(on_image); else for (uint32_t i = 0; i < _dyld_image_count(); i++) if (!ours(_dyld_get_image_header(i))) patch(_dyld_get_image_header(i), _dyld_get_image_vmaddr_slide(i), from, to);
}
EXPORT void MSHookMemory(void *t, const void *d, size_t n) { if (vm_protect(mach_task_self(), (vm_address_t)t, n, 0, VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY) == KERN_SUCCESS) memcpy(t, d, n); }
EXPORT const void *MSGetImageByName(const char *f) { for (uint32_t i = 0; f && i < _dyld_image_count(); i++) { const char *n = _dyld_get_image_name(i); if (n && (!strcmp(n, f) || (strrchr(n, '/') && strrchr(f, '/') && !strcmp(strrchr(n, '/'), strrchr(f, '/'))))) return _dyld_get_image_header(i); } return NULL; }
EXPORT void *MSFindSymbol(const void *image, const char *name) {
  for (uint32_t i = 0; name && i < _dyld_image_count(); i++) {
    const struct mach_header *mh = _dyld_get_image_header(i); if (image && mh != image) continue; if (mh->magic != MH_MAGIC_64) continue; intptr_t slide = _dyld_get_image_vmaddr_slide(i);
    const struct load_command *lc = (void *)((const char *)mh + sizeof(struct mach_header_64)); const struct symtab_command *st = NULL; const struct segment_command_64 *le = NULL;
    for (uint32_t k = 0; k < mh->ncmds; k++, lc = (void *)((const char *)lc + lc->cmdsize)) { if (lc->cmd == LC_SYMTAB) st = (void *)lc; if (lc->cmd == LC_SEGMENT_64 && !strcmp(((struct segment_command_64 *)lc)->segname, SEG_LINKEDIT)) le = (void *)lc; }
    if (st && le) { const char *base = (const char *)(le->vmaddr + slide - le->fileoff); const struct nlist_64 *s = (void *)(base + st->symoff); const char *str = base + st->stroff; for (uint32_t k = 0; k < st->nsyms; k++) if ((s[k].n_type & N_TYPE) == N_SECT && !strcmp(str + s[k].n_un.n_strx, name)) return (void *)(s[k].n_value + slide); }
  }
  return dlsym(RTLD_DEFAULT, name[0] == '_' ? name + 1 : name);
}
// libhooker and ElleKit names some tweaks use
struct LHFunctionHook { void *function; void *replacement; void **oldptr; void *options; };
EXPORT int LHHookFunctions(const struct LHFunctionHook *h, int n) { for (int i = 0; i < n; i++) MSHookFunction(h[i].function, h[i].replacement, h[i].oldptr); return n; }
EXPORT int LBHookMessage(Class c, SEL s, void *n, void *o) { MSHookMessageEx(c, s, (IMP)n, (IMP *)o); return 0; }
