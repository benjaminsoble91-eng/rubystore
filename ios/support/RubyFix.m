// RubyFix: keeps an app working under a new signature. App groups and shared keychain groups carry the signer's team
// in their name; the app keeps asking for the names it was built with and gets the ones it now has. When there is no
// group at all it gets a private folder instead of nothing, which many apps crash on.
#import <Foundation/Foundation.h>
#import <Security/Security.h>
#import <objc/runtime.h>
#import <objc/message.h>
#import <dlfcn.h>

extern void ruby_swap(void *from, void *to);
static NSDictionary *g_groups; static NSString *g_old, *g_new; static BOOL g_nocloud;

static NSString *group(NSString *g) { if (![g isKindOfClass:NSString.class]) return nil; NSString *n = g_groups[g]; if (n) return n; return nil; }
static NSURL *folder(NSString *g) {
  NSURL *u = [[NSFileManager.defaultManager URLsForDirectory:NSLibraryDirectory inDomains:NSUserDomainMask].firstObject URLByAppendingPathComponent:[@"Shared/" stringByAppendingString:g] isDirectory:YES];
  for (NSString *s in @[@"Library/Caches", @"Library/Preferences"]) [NSFileManager.defaultManager createDirectoryAtURL:[u URLByAppendingPathComponent:s] withIntermediateDirectories:YES attributes:nil error:nil];
  return u;
}
static NSURL *(*o_container)(id, SEL, NSString *);
static NSURL *n_container(id s, SEL c, NSString *g) { NSString *m = group(g); NSURL *u = o_container(s, c, m.length ? m : g); return u ?: (m ? folder(g) : nil); }
static id (*o_suite)(id, SEL, NSString *);
static id n_suite(id s, SEL c, NSString *n) { NSString *m = group(n); return o_suite(s, c, m ? (m.length ? m : [@"ruby." stringByAppendingString:n]) : n); }
static void swizzle(Class c, SEL s, IMP n, void *o) { Method m = class_getInstanceMethod(c, s); if (!m) return; *(IMP *)o = method_getImplementation(m); if (!class_addMethod(c, s, n, method_getTypeEncoding(m))) method_setImplementation(m, n); }

// ---- keychain ----
static CFDictionaryRef fixed(CFDictionaryRef q, BOOL drop) CF_RETURNS_RETAINED {
  NSMutableDictionary *d = [(__bridge NSDictionary *)q mutableCopy]; NSString *g = d[(__bridge id)kSecAttrAccessGroup];
  if ([g isKindOfClass:NSString.class]) { if (drop) [d removeObjectForKey:(__bridge id)kSecAttrAccessGroup]; else if (g_old.length && [g hasPrefix:[g_old stringByAppendingString:@"."]]) d[(__bridge id)kSecAttrAccessGroup] = [g_new stringByAppendingString:[g substringFromIndex:g_old.length]]; else { NSString *m = group(g); if (m.length) d[(__bridge id)kSecAttrAccessGroup] = m; } }
  return (CFDictionaryRef)CFBridgingRetain(d);
}
static BOOL grouped(CFDictionaryRef q) { return q && CFDictionaryContainsKey(q, kSecAttrAccessGroup); }
#define RETRY(call) CFDictionaryRef d = fixed(q, NO); OSStatus r = call; CFRelease(d); if (r == errSecMissingEntitlement) { d = fixed(q, YES); r = call; CFRelease(d); } return r
static OSStatus k_add(CFDictionaryRef q, CFTypeRef *o) { if (!grouped(q)) return SecItemAdd(q, o); RETRY(SecItemAdd(d, o)); }
static OSStatus k_get(CFDictionaryRef q, CFTypeRef *o) { if (!grouped(q)) return SecItemCopyMatching(q, o); RETRY(SecItemCopyMatching(d, o)); }
static OSStatus k_del(CFDictionaryRef q) { if (!grouped(q)) return SecItemDelete(q); RETRY(SecItemDelete(d)); }
static OSStatus k_set(CFDictionaryRef q, CFDictionaryRef c) { if (!grouped(q) && !grouped(c)) return SecItemUpdate(q, c); CFDictionaryRef d = fixed(q, NO), e = fixed(c, NO); OSStatus r = SecItemUpdate(d, e); CFRelease(d); CFRelease(e); if (r == errSecMissingEntitlement) { d = fixed(q, YES); e = fixed(c, YES); r = SecItemUpdate(d, e); CFRelease(d); CFRelease(e); } return r; }

// ---- file picker: under a certificate for one app ID, iOS hands over copies only ----
static id (*o_pick)(id, SEL, NSArray *, BOOL); static id n_pick(id s, SEL c, NSArray *t, BOOL copy) { return o_pick(s, c, t, YES); }
static id (*o_pick1)(id, SEL, NSArray *); static id n_pick1(id s, SEL c, NSArray *t) { return o_pick(s, NSSelectorFromString(@"initForOpeningContentTypes:asCopy:"), t, YES); }

static id none(id s, SEL c) { return nil; }
static id none1(id s, SEL c, id a) { return nil; }

__attribute__((constructor)) static void ruby_fix(void) {
  @autoreleasepool {
    NSDictionary *d = [NSBundle.mainBundle objectForInfoDictionaryKey:@"RubyStore"]; if (![d isKindOfClass:NSDictionary.class]) return;
    g_groups = d[@"Groups"]; g_old = d[@"OldTeam"]; g_new = d[@"Team"]; g_nocloud = [d[@"NoCloud"] boolValue];
    if (g_groups.count) { swizzle(NSFileManager.class, @selector(containerURLForSecurityApplicationGroupIdentifier:), (IMP)n_container, &o_container); swizzle(NSUserDefaults.class, @selector(initWithSuiteName:), (IMP)n_suite, &o_suite); }
    ruby_swap((void *)SecItemAdd, (void *)k_add); ruby_swap((void *)SecItemCopyMatching, (void *)k_get); ruby_swap((void *)SecItemDelete, (void *)k_del); ruby_swap((void *)SecItemUpdate, (void *)k_set);
    if ([d[@"Picker"] boolValue]) { Class p = NSClassFromString(@"UIDocumentPickerViewController"); if (p) { swizzle(p, NSSelectorFromString(@"initForOpeningContentTypes:asCopy:"), (IMP)n_pick, &o_pick); if (o_pick) swizzle(p, NSSelectorFromString(@"initForOpeningContentTypes:"), (IMP)n_pick1, &o_pick1); } }
    if (g_nocloud) {   // asking for iCloud without its entitlement stops an app dead; "not signed in" does not
      Class ck = NSClassFromString(@"CKContainer"); if (ck) { Class m = object_getClass(ck); IMP o; swizzle(m, NSSelectorFromString(@"defaultContainer"), (IMP)none, &o); swizzle(m, NSSelectorFromString(@"containerWithIdentifier:"), (IMP)none1, &o); }
      IMP o; swizzle(NSFileManager.class, @selector(ubiquityIdentityToken), (IMP)none, &o); swizzle(NSFileManager.class, @selector(URLForUbiquityContainerIdentifier:), (IMP)none1, &o);
    }
  }
}
