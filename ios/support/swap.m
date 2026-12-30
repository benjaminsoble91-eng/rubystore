// Redirects calls to a C function through every image's import table (shared by RubyFix).
#import <mach/mach.h>
#import <mach-o/dyld.h>
#import <mach-o/loader.h>
#import <dlfcn.h>
#import <string.h>
static struct { void *from, *to; } g[16]; static int n; static const void *me;
static void *strip(void *p) { return (void *)((uintptr_t)p & 0x0000000FFFFFFFFFull); }
static void one(const struct mach_header *mh, intptr_t slide) {
  if (mh == me || mh->magic != MH_MAGIC_64 || (mh->flags & MH_DYLIB_IN_CACHE)) return; const struct load_command *lc = (void *)((const char *)mh + sizeof(struct mach_header_64));
  for (uint32_t i = 0; i < mh->ncmds; i++, lc = (void *)((const char *)lc + lc->cmdsize)) {
    if (lc->cmd != LC_SEGMENT_64) continue; const struct segment_command_64 *s = (void *)lc; if (strncmp(s->segname, "__DATA", 6) && strncmp(s->segname, "__AUTH", 6)) continue; const struct section_64 *c = (void *)(s + 1);
    for (uint32_t k = 0; k < s->nsects; k++) { uint32_t t = c[k].flags & SECTION_TYPE; if (t != S_LAZY_SYMBOL_POINTERS && t != S_NON_LAZY_SYMBOL_POINTERS && strncmp(c[k].sectname, "__got", 5)) continue; void **p = (void **)(c[k].addr + slide);
      for (size_t j = 0; j < c[k].size / sizeof(void *); j++) for (int q = 0; q < n; q++) if (strip(p[j]) == g[q].from) { vm_address_t pg = (vm_address_t)&p[j] & ~(vm_page_size - 1); if (vm_protect(mach_task_self(), pg, vm_page_size, 0, VM_PROT_READ | VM_PROT_WRITE | VM_PROT_COPY) == KERN_SUCCESS) p[j] = g[q].to; } }
  }
}
void ruby_swap(void *from, void *to) { Dl_info d; if (!me && dladdr((void *)ruby_swap, &d)) me = d.dli_fbase; if (n < 16) { g[n].from = strip(from); g[n++].to = to; } if (n == 1) _dyld_register_func_for_add_image(one); else for (uint32_t i = 0; i < _dyld_image_count(); i++) one(_dyld_get_image_header(i), _dyld_get_image_vmaddr_slide(i)); }
