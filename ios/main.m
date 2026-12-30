// RubyStore's app shell: one web view with the screens, the engine behind it, and the parts only UIKit can do.
#import "app.h"
#import <PhotosUI/PhotosUI.h>
#import <Network/Network.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <UserNotifications/UserNotifications.h>
#import <WebKit/WebKit.h>
#import <objc/message.h>
#import <objc/runtime.h>
#import <sys/utsname.h>

NSString *rs_dir;
static BOOL ui_up;                       // the screens are drawn and listening
static NSString *last_state;             // the newest state, while nobody is looking
static NSMutableDictionary<NSNumber *, void (^)(Dict)> *own_calls;
static uint64_t own_id = 1ull << 50;     // above anything the screens count to

// ---------------------------------------------------------------- talking to the engine
id from_json(NSString *s) { NSData *d = [s dataUsingEncoding:NSUTF8StringEncoding]; return d ? [NSJSONSerialization JSONObjectWithData:d options:NSJSONReadingFragmentsAllowed error:nil] : nil; }
NSString *to_json(id o) { NSData *d = o ? [NSJSONSerialization dataWithJSONObject:o options:NSJSONWritingFragmentsAllowed error:nil] : nil; return d ? [[NSString alloc] initWithData:d encoding:NSUTF8StringEncoding] : @"null"; }
void say_data(uint64_t t, NSData *d) { if (t) ruby_answer(t, true, d.bytes, d.length); }
void say_ok(uint64_t t, id j) { say_data(t, j ? [to_json(j) dataUsingEncoding:NSUTF8StringEncoding] : nil); }
void say_no(uint64_t t, NSString *w) { NSData *d = [(w ?: @"unknown error") dataUsingEncoding:NSUTF8StringEncoding]; if (t) ruby_answer(t, false, d.bytes, d.length); }
void note(NSString *f, ...) { va_list a; va_start(a, f); NSString *s = [[NSString alloc] initWithFormat:f arguments:a]; va_end(a); ruby_log(s.UTF8String); }
void call_engine(NSString *m, Dict p, void (^done)(Dict)) { uint64_t i = 0; if (done) { i = ++own_id; own_calls[@(i)] = done; } ruby_call(i, m.UTF8String, to_json(p ?: @{}).UTF8String); }

static NSMutableDictionary<NSNumber *, dispatch_block_t> *cancels; static NSMutableSet<NSNumber *> *cancelled; static NSObject *cancel_lock;
void on_cancel(uint64_t t, dispatch_block_t f) { BOOL now = NO; @synchronized(cancel_lock) { if (!f) [cancels removeObjectForKey:@(t)]; else if ([cancelled containsObject:@(t)]) { [cancelled removeObject:@(t)]; now = YES; } else cancels[@(t)] = f; } if (now) f(); }
void cancel_ask(uint64_t t) { dispatch_block_t f; @synchronized(cancel_lock) { f = cancels[@(t)]; [cancels removeObjectForKey:@(t)]; if (!f) { if (cancelled.count > 200) [cancelled removeAllObjects]; [cancelled addObject:@(t)]; } } if (f) f(); }

@class RSScreen; static __weak RSScreen *screen;
UIViewController *top_screen(void) { UIViewController *v = (id)screen; while (v.presentedViewController && !v.presentedViewController.isBeingDismissed) v = v.presentedViewController; return v; }
BOOL in_front(void) { return UIApplication.sharedApplication.applicationState == UIApplicationStateActive; }
static NSString *incoming(void) { NSString *d = [rs_dir stringByAppendingPathComponent:[NSString stringWithFormat:@"work/in-%@", NSUUID.UUID.UUIDString]]; [NSFileManager.defaultManager createDirectoryAtPath:d withIntermediateDirectories:YES attributes:nil error:nil]; return d; }
/// Copies a file someone chose to where the engine may read it.
static NSString *bring_in(NSURL *u, NSError **err) {
  BOOL ok = [u startAccessingSecurityScopedResource]; NSString *to = [incoming() stringByAppendingPathComponent:u.lastPathComponent.length ? u.lastPathComponent : @"file"]; __block NSError *e = nil, *ce = nil; __block BOOL done = NO;
  [[[NSFileCoordinator alloc] initWithFilePresenter:nil] coordinateReadingItemAtURL:u options:NSFileCoordinatorReadingWithoutChanges error:&ce byAccessor:^(NSURL *n) { done = [NSFileManager.defaultManager copyItemAtURL:n toURL:[NSURL fileURLWithPath:to] error:&e]; }];
  if (ok) [u stopAccessingSecurityScopedResource]; if (!done && err) *err = e ?: ce; return done ? to : nil;
}

// ---------------------------------------------------------------- choosing files and pictures
@interface RSPicker : NSObject <UIDocumentPickerDelegate, PHPickerViewControllerDelegate, UIAdaptivePresentationControllerDelegate> @property uint64_t token; @property NSString *kind; @end
static RSPicker *picking;
@implementation RSPicker
- (void)end:(NSArray *)files { uint64_t t = self.token; self.token = 0; if (picking == self) picking = nil; if (t) say_ok(t, @{ @"files": files }); }
- (void)fail:(NSString *)w { uint64_t t = self.token; self.token = 0; if (picking == self) picking = nil; if (t) say_no(t, w); }
- (void)files {
  // Always a copy. With a certificate made for one app ID, iOS will not hand over the original, and says nothing: Open just does nothing.
  UTType *fw = [UTType typeWithIdentifier:@"com.apple.framework"]; NSArray *types = [self.kind isEqual:@"image"] ? @[ UTTypeImage ] : [self.kind isEqual:@"tweak"] && fw ? @[ UTTypeItem, fw ] : @[ UTTypeItem ];
  UIDocumentPickerViewController *p = [[UIDocumentPickerViewController alloc] initForOpeningContentTypes:types asCopy:YES];
  p.delegate = self; p.allowsMultipleSelection = [@[ @"app", @"cert", @"tweak" ] containsObject:self.kind]; p.shouldShowFileExtensions = YES; [top_screen() presentViewController:p animated:YES completion:nil];
}
- (void)photos { PHPickerConfiguration *c = [PHPickerConfiguration new]; c.filter = PHPickerFilter.imagesFilter; PHPickerViewController *p = [[PHPickerViewController alloc] initWithConfiguration:c]; p.delegate = self; [top_screen() presentViewController:p animated:YES completion:^{ p.presentationController.delegate = self; }]; }
- (void)start {
  if (![self.kind isEqual:@"image"]) { [self files]; return; }
  UIAlertController *a = [UIAlertController alertControllerWithTitle:nil message:nil preferredStyle:UIAlertControllerStyleActionSheet]; __weak RSPicker *me = self;
  [a addAction:[UIAlertAction actionWithTitle:@"Photos" style:UIAlertActionStyleDefault handler:^(id x) { [me photos]; }]]; [a addAction:[UIAlertAction actionWithTitle:@"Files" style:UIAlertActionStyleDefault handler:^(id x) { [me files]; }]]; [a addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:^(id x) { [me end:@[]]; }]];
  UIView *v = top_screen().view; a.popoverPresentationController.sourceView = v; a.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(v.bounds), CGRectGetMidY(v.bounds), 1, 1); a.popoverPresentationController.permittedArrowDirections = 0; [top_screen() presentViewController:a animated:YES completion:nil];
}
- (void)documentPickerWasCancelled:(UIDocumentPickerViewController *)c { [self end:@[]]; }
- (void)presentationControllerDidDismiss:(UIPresentationController *)c { [self end:@[]]; }
- (void)documentPicker:(UIDocumentPickerViewController *)c didPickDocumentsAtURLs:(NSArray<NSURL *> *)urls {
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    NSMutableArray *o = [NSMutableArray new]; NSError *e; for (NSURL *u in urls) { NSString *f = bring_in(u, &e); if ([u.path containsString:@"/tmp/"] || [u.path containsString:@"Inbox/"]) [NSFileManager.defaultManager removeItemAtURL:u error:nil]; if (f) [o addObject:@{ @"name": f.lastPathComponent, @"path": f }]; }
    if (!o.count && e) { [self fail:[NSString stringWithFormat:@"iOS did not hand over that file. %@", e.localizedDescription]]; return; }
    if ([self.kind isEqual:@"image"]) { UIImage *i = [UIImage imageWithContentsOfFile:o.firstObject[@"path"] ?: @""]; [self picture:i]; return; } dispatch_async(dispatch_get_main_queue(), ^{ [self end:o]; });
  });
}
- (void)picker:(PHPickerViewController *)p didFinishPicking:(NSArray<PHPickerResult *> *)r {
  [p dismissViewControllerAnimated:YES completion:nil]; NSItemProvider *i = r.firstObject.itemProvider; if (!i || ![i canLoadObjectOfClass:UIImage.class]) { if (i) [self fail:@"That picture could not be opened."]; else [self end:@[]]; return; }
  [i loadObjectOfClass:UIImage.class completionHandler:^(id img, NSError *e) { [self picture:img]; }];
}
/// Any picture, as a square PNG.
- (void)picture:(UIImage *)i {
  if (![i isKindOfClass:UIImage.class] || i.size.width < 1 || i.size.height < 1) { [self fail:@"That picture could not be opened."]; return; }
  CGFloat px = MIN(1024, MIN(i.size.width, i.size.height) * i.scale); UIGraphicsImageRendererFormat *f = [UIGraphicsImageRendererFormat new]; f.scale = 1; f.preferredRange = UIGraphicsImageRendererFormatRangeStandard; f.opaque = YES; CGFloat k = px / MIN(i.size.width, i.size.height); CGSize s = CGSizeMake(i.size.width * k, i.size.height * k);
  NSData *d = [[[UIGraphicsImageRenderer alloc] initWithSize:CGSizeMake(px, px) format:f] PNGDataWithActions:^(UIGraphicsImageRendererContext *c) { [UIColor.whiteColor setFill]; [c fillRect:CGRectMake(0, 0, px, px)]; [i drawInRect:CGRectMake((px - s.width) / 2, (px - s.height) / 2, s.width, s.height)]; }];
  NSString *to = [incoming() stringByAppendingPathComponent:@"icon.png"]; if (![d writeToFile:to atomically:YES]) { [self fail:@"That picture could not be saved."]; return; } dispatch_async(dispatch_get_main_queue(), ^{ [self end:@[ @{ @"name": @"icon.png", @"path": to } ]]; });
}
@end

// ---------------------------------------------------------------- small jobs for the engine
static BOOL launch_bundle(NSString *b) {
  Class c = NSClassFromString(@"LSApplicationWorkspace"); SEL d = NSSelectorFromString(@"defaultWorkspace"), o = NSSelectorFromString(@"openApplicationWithBundleID:"); if (!c || ![c respondsToSelector:d]) return NO;
  id w = ((id (*)(id, SEL))objc_msgSend)(c, d); return [w respondsToSelector:o] && ((BOOL (*)(id, SEL, id))objc_msgSend)(w, o, b);
}
static void open_url(NSString *s, void (^done)(BOOL)) { NSURL *u = [NSURL URLWithString:s]; if (!u) { done(NO); return; } [UIApplication.sharedApplication openURL:u options:@{} completionHandler:done]; }
/// Whether an app is here in this version, as far as iOS tells RubyStore. nil when it will not say.
static id is_installed(NSString *b, NSString *v) {
  Class c = NSClassFromString(@"LSApplicationProxy"); SEL f = NSSelectorFromString(@"applicationProxyForIdentifier:"); if (!c || ![c respondsToSelector:f]) return nil;
  @try { id p = ((id (*)(id, SEL, id))objc_msgSend)(c, f, b); SEL i = NSSelectorFromString(@"isInstalled"); if (!p || ![p respondsToSelector:i] || !((BOOL (*)(id, SEL))objc_msgSend)(p, i)) return nil; NSString *have = [p valueForKey:@"shortVersionString"]; return !v.length || !have || [have isEqual:v] ? @YES : nil; } @catch (NSException *e) { return nil; }
}
static NSArray *vpn_apps(void) { NSMutableArray *o = [NSMutableArray new]; for (NSArray *x in @[ @[ @"LocalDevVPN", @"localdevvpn://" ], @[ @"Shadowrocket", @"shadowrocket://" ], @[ @"StosVPN", @"stosvpn://" ] ]) if ([UIApplication.sharedApplication canOpenURL:[NSURL URLWithString:x[1]]]) [o addObject:x[0]]; return o; }
static void share_file(uint64_t t, NSString *path) {
  UIActivityViewController *a = [[UIActivityViewController alloc] initWithActivityItems:@[ [NSURL fileURLWithPath:path ?: @""] ] applicationActivities:nil]; UIView *v = top_screen().view; a.popoverPresentationController.sourceView = v; a.popoverPresentationController.sourceRect = CGRectMake(CGRectGetMidX(v.bounds), CGRectGetMaxY(v.bounds) - 60, 1, 1);
  a.completionWithItemsHandler = ^(UIActivityType x, BOOL ok, NSArray *r, NSError *e) { if (e) say_no(t, e.localizedDescription); else say_ok(t, @{ @"done": @(ok) }); }; [top_screen() presentViewController:a animated:YES completion:nil];
}
static void prompt(uint64_t t, Dict v) {
  UIAlertController *a = [UIAlertController alertControllerWithTitle:v[@"title"] message:v[@"text"] preferredStyle:UIAlertControllerStyleAlert]; [a addTextFieldWithConfigurationHandler:^(UITextField *f) { f.secureTextEntry = [v[@"secure"] boolValue]; f.autocorrectionType = UITextAutocorrectionTypeNo; f.autocapitalizationType = UITextAutocapitalizationTypeNone; }]; __weak UIAlertController *w = a;
  [a addAction:[UIAlertAction actionWithTitle:@"Cancel" style:UIAlertActionStyleCancel handler:^(id x) { say_ok(t, @{ @"text": NSNull.null }); }]]; UIAlertAction *ok = [UIAlertAction actionWithTitle:v[@"ok"] ?: @"OK" style:UIAlertActionStyleDefault handler:^(id x) { say_ok(t, @{ @"text": w.textFields.firstObject.text ?: @"" }); }]; [a addAction:ok]; a.preferredAction = ok; [top_screen() presentViewController:a animated:YES completion:nil];
}
static void ask_main(uint64_t t, NSString *w, Dict v) {
  UIApplication *app = UIApplication.sharedApplication;
  if ([w isEqual:@"pick"]) { if (picking) [picking end:@[]]; picking = [RSPicker new]; picking.token = t; picking.kind = v[@"kind"] ?: @"app"; [picking start]; }
  else if ([w isEqual:@"prompt"]) prompt(t, v);
  else if ([w isEqual:@"share"]) share_file(t, v[@"path"]);
  else if ([w isEqual:@"open.url"]) open_url(v[@"url"] ?: @"", ^(BOOL ok) { if (ok) say_ok(t, @{}); else say_no(t, @"iOS refused the link"); });
  else if ([w isEqual:@"open.app"]) {
    NSString *u = v[@"url"], *s = v[@"scheme"]; void (^fin)(BOOL) = ^(BOOL ok) { if (ok) say_ok(t, @{}); else say_no(t, @"iOS did not open it"); };
    // A handover link has no substitute: without it the new copy would not know what to fetch.
    if (u.length) { open_url(u, ^(BOOL ok) { if (ok) fin(YES); else fin(![u containsString:@"://handover"] && launch_bundle(v[@"bundle"])); }); return; } if (launch_bundle(v[@"bundle"])) { fin(YES); return; } if (s.length) open_url([s stringByAppendingString:@"://"], fin); else fin(NO);
  }
  else if ([w isEqual:@"open.settings"]) { BOOL own = [v[@"at"] isEqual:@"app"]; open_url(own ? UIApplicationOpenSettingsURLString : @"App-prefs:", ^(BOOL ok) { if (ok || own) say_ok(t, @{}); else open_url(UIApplicationOpenSettingsURLString, ^(BOOL k) { say_ok(t, @{}); }); }); }
  else if ([w isEqual:@"open.vpn"]) { NSString *n = vpn_apps().firstObject; NSString *u = [n isEqual:@"LocalDevVPN"] ? @"localdevvpn://enable?scheme=rubystore" : [n isEqual:@"Shadowrocket"] ? @"shadowrocket://" : [n isEqual:@"StosVPN"] ? @"stosvpn://" : nil; if (!u) { say_no(t, @"none installed"); return; } open_url(u, ^(BOOL ok) { if (ok) say_ok(t, @{}); else say_no(t, @"it did not open"); }); }
  else if ([w isEqual:@"installed"]) say_ok(t, @{ @"yes": is_installed(v[@"bundle"], v[@"version"]) ?: NSNull.null });
  else if ([w isEqual:@"icon"]) { NSString *k = v[@"k"]; [app setAlternateIconName:[k isEqual:@"round"] ? nil : k completionHandler:^(NSError *e) { if (e) say_no(t, e.localizedDescription); else say_ok(t, @{}); }]; }
  else if ([w isEqual:@"status"]) {
    BOOL bg = app.backgroundRefreshStatus == UIBackgroundRefreshStatusAvailable; NSNumber *f; [[NSURL fileURLWithPath:NSHomeDirectory()] getResourceValue:&f forKey:NSURLVolumeAvailableCapacityForImportantUsageKey error:nil];
    [UNUserNotificationCenter.currentNotificationCenter getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *s) { say_ok(t, @{ @"notify": s.authorizationStatus == UNAuthorizationStatusDenied ? @NO : s.authorizationStatus == UNAuthorizationStatusNotDetermined ? NSNull.null : @YES, @"bg": @(bg), @"free": f ?: NSNull.null }); }];
  }
  else if ([w hasPrefix:@"bonjour."]) bonjour_ask(t, w, v);
  else if ([w isEqual:@"stay"]) awake(v[@"why"] ?: @"job", [v[@"on"] boolValue]); else if ([w isEqual:@"busy"]) awake(@"busy", [v[@"on"] boolValue]);
  else if ([w hasPrefix:@"notify"] || [w isEqual:@"remind"]) notify_ask(w, v);
  else if ([w isEqual:@"copy"]) UIPasteboard.generalPasteboard.string = v[@"text"] ?: @"";
  else if ([w isEqual:@"clean"]) { net_clean(); NSFileManager *m = NSFileManager.defaultManager; for (NSString *f in [m contentsOfDirectoryAtPath:NSTemporaryDirectory() error:nil]) [m removeItemAtPath:[NSTemporaryDirectory() stringByAppendingPathComponent:f] error:nil]; }
  else if ([w isEqual:@"exit"]) dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 1200 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{ SEL s = NSSelectorFromString(@"suspend"); if ([app respondsToSelector:s]) ((void (*)(id, SEL))objc_msgSend)(app, s); dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 700 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{ exit(0); }); });
  else if (t) say_no(t, [@"unknown request " stringByAppendingString:w]);
}
static void on_ask(uint64_t t, const char *what, const char *json, const uint8_t *body, size_t n) {
  @autoreleasepool {
    NSString *w = @(what); Dict v = from_json(@(json)); if (![v isKindOfClass:NSDictionary.class]) v = @{}; NSData *b = n ? [NSData dataWithBytes:body length:n] : [NSData data];
    if ([w isEqual:@"cancel"]) cancel_ask([v[@"token"] unsignedLongLongValue]); else if ([w isEqual:@"http"] || [w isEqual:@"download"] || [w hasPrefix:@"ws."]) net_ask(t, w, v, b); else if ([w hasPrefix:@"secret."]) secret_ask(t, w, v[@"k"] ?: @"", b);
    else dispatch_async(dispatch_get_main_queue(), ^{ ask_main(t, w, v); });
  }
}

// ---------------------------------------------------------------- the screens
@interface RSScreen : UIViewController <WKURLSchemeHandler, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate, UIScrollViewDelegate>
@property WKWebView *web; @property (nullable) UIView *cover; @property NSHashTable *live; @property NSUInteger loads; @property BOOL lightBar; @property UIImpactFeedbackGenerator *firm; @property UISelectionFeedbackGenerator *tick;
- (void)js:(NSString *)s;
@end
static void emit(NSString *kind, NSString *json) { if (ui_up) [screen js:[NSString stringWithFormat:@"Ruby.emit('%@',%@)", kind, json]]; }
static void on_push(const char *kind, const char *json) {
  @autoreleasepool {
    NSString *k = @(kind), *j = @(json); if (!k || !j) return;
    dispatch_async(dispatch_get_main_queue(), ^{
      if ([k isEqual:@"reply"]) { Dict d = from_json(j); NSNumber *i = d[@"id"]; if (![i isKindOfClass:NSNumber.class] || i.unsignedLongLongValue == 0) return; void (^f)(Dict) = own_calls[i]; if (f) { [own_calls removeObjectForKey:i]; f(d); } else [screen js:[NSString stringWithFormat:@"Ruby.reply(%@,%@)", i, j]]; return; }
      if ([k isEqual:@"state"]) { if (UIApplication.sharedApplication.applicationState == UIApplicationStateBackground) { last_state = j; return; } last_state = nil; }
      emit(k, j);
    });
  }
}
@implementation RSScreen
- (void)loadView {
  WKWebViewConfiguration *c = [WKWebViewConfiguration new]; c.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore; [c setURLSchemeHandler:self forURLScheme:@"ruby"]; [c.userContentController addScriptMessageHandler:self name:@"ruby"]; c.dataDetectorTypes = WKDataDetectorTypeNone; c.allowsInlineMediaPlayback = YES; c.suppressesIncrementalRendering = YES;
  WKWebView *w = [[WKWebView alloc] initWithFrame:UIScreen.mainScreen.bounds configuration:c]; w.navigationDelegate = self; w.UIDelegate = self; w.allowsLinkPreview = NO; w.allowsBackForwardNavigationGestures = NO; w.opaque = NO; w.backgroundColor = UIColor.systemBackgroundColor; w.scrollView.backgroundColor = UIColor.clearColor;
  w.scrollView.contentInsetAdjustmentBehavior = UIScrollViewContentInsetAdjustmentNever; w.scrollView.scrollEnabled = NO; w.scrollView.bounces = NO; w.scrollView.delegate = self; w.scrollView.showsVerticalScrollIndicator = NO;
  UIView *v = [UIView new]; v.backgroundColor = UIColor.systemBackgroundColor; w.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight; w.frame = v.bounds; [v addSubview:w]; self.view = v; self.web = w; UIView *c2 = [[UIView alloc] initWithFrame:v.bounds]; c2.autoresizingMask = w.autoresizingMask; c2.backgroundColor = [[NSUserDefaults.standardUserDefaults stringForKey:@"skin"] isEqual:@"rain"] ? [UIColor colorWithRed:0.184 green:0.29 blue:0.345 alpha:1] : UIColor.systemBackgroundColor; [v addSubview:c2]; self.cover = c2; self.live = [NSHashTable weakObjectsHashTable]; screen = self; self.firm = [[UIImpactFeedbackGenerator alloc] initWithStyle:UIImpactFeedbackStyleMedium]; self.tick = [UISelectionFeedbackGenerator new];
  [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(keys:) name:UIKeyboardWillChangeFrameNotification object:nil]; [NSNotificationCenter.defaultCenter addObserver:self selector:@selector(keysGone:) name:UIKeyboardWillHideNotification object:nil]; [self load];
}
- (void)load {
  ui_up = NO; NSUInteger n = ++self.loads; [self.web loadRequest:[NSURLRequest requestWithURL:[NSURL URLWithString:@"ruby://app/index.html"]]];
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ if (!ui_up && n == self.loads) [self stuck]; });
}
- (void)uncover { UIView *c = self.cover; self.cover = nil; [UIView animateWithDuration:0.22 animations:^{ c.alpha = 0; } completion:^(BOOL f) { [c removeFromSuperview]; }]; }
/// The screens never reported in. Better a way out than an empty app.
- (void)stuck {
  if (!in_front()) { dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ if (!ui_up) [self stuck]; }); return; }
  note(@"The screens did not start"); [self uncover]; UIAlertController *a = [UIAlertController alertControllerWithTitle:@"The app did not start properly" message:@"Try again. If it keeps happening, share the log so it can be fixed." preferredStyle:UIAlertControllerStyleAlert];
  [a addAction:[UIAlertAction actionWithTitle:@"Share the log" style:UIAlertActionStyleDefault handler:^(id x) { call_engine(@"logs.share", nil, ^(Dict r) { [self load]; }); }]]; UIAlertAction *g = [UIAlertAction actionWithTitle:@"Try again" style:UIAlertActionStyleDefault handler:^(id x) { [self load]; }]; [a addAction:g]; a.preferredAction = g; [top_screen() presentViewController:a animated:YES completion:nil];
}
- (void)viewDidLayoutSubviews { [super viewDidLayoutSubviews]; self.web.frame = self.view.bounds; self.cover.frame = self.view.bounds; }
- (void)js:(NSString *)s { [self.web evaluateJavaScript:s completionHandler:nil]; }
- (UIStatusBarStyle)preferredStatusBarStyle { return self.lightBar ? UIStatusBarStyleLightContent : UIStatusBarStyleDarkContent; }
- (UIInterfaceOrientationMask)supportedInterfaceOrientations { return UIDevice.currentDevice.userInterfaceIdiom == UIUserInterfaceIdiomPad ? UIInterfaceOrientationMaskAll : UIInterfaceOrientationMaskPortrait; }
- (void)scrollViewDidScroll:(UIScrollView *)s { if (!CGPointEqualToPoint(s.contentOffset, CGPointZero)) s.contentOffset = CGPointZero; }   // the page itself never moves; its lists do
- (UIView *)viewForZoomingInScrollView:(UIScrollView *)s { return nil; }
- (void)keys:(NSNotification *)n { CGRect r = [self.view convertRect:[n.userInfo[UIKeyboardFrameEndUserInfoKey] CGRectValue] fromCoordinateSpace:UIScreen.mainScreen.coordinateSpace]; CGFloat h = CGRectIntersection(r, self.view.bounds).size.height; if (CGRectGetMinY(r) >= CGRectGetMaxY(self.view.bounds) - 1) h = 0; emit(@"keyboard", [NSString stringWithFormat:@"{\"h\":%d}", (int)ceil(h)]); }
- (void)keysGone:(NSNotification *)n { emit(@"keyboard", @"{\"h\":0}"); }

// what the screens ask of the app itself; everything else goes to the engine
- (void)userContentController:(WKUserContentController *)u didReceiveScriptMessage:(WKScriptMessage *)m {
  if (!m.frameInfo.isMainFrame || !([m.frameInfo.securityOrigin.protocol isEqual:@"ruby"] || [self.web.URL.scheme isEqual:@"ruby"]) || ![m.body isKindOfClass:NSString.class]) return; Dict d = from_json(m.body); if (![d isKindOfClass:NSDictionary.class]) return; NSString *w = d[@"m"]; Dict p = [d[@"p"] isKindOfClass:NSDictionary.class] ? d[@"p"] : @{}; if (![w isKindOfClass:NSString.class]) return;
  if ([w isEqual:@"haptic"]) { if ([p[@"k"] isEqual:@"firm"]) { [self.firm impactOccurredWithIntensity:0.8]; [self.firm prepare]; } else { [self.tick selectionChanged]; [self.tick prepare]; } return; }
  if ([w isEqual:@"ready"]) { ui_up = YES; if (last_state) { NSString *s = last_state; last_state = nil; emit(@"state", s); } [self uncover]; return; }
  if ([w isEqual:@"oops"]) { note(@"Screens: %@", p[@"text"]); return; }
  if ([w isEqual:@"look"]) { NSString *t = p[@"theme"]; if ([p[@"skin"] isKindOfClass:NSString.class]) [NSUserDefaults.standardUserDefaults setObject:p[@"skin"] forKey:@"skin"]; UIUserInterfaceStyle s = [t isEqual:@"dark"] ? UIUserInterfaceStyleDark : [t isEqual:@"light"] ? UIUserInterfaceStyleLight : UIUserInterfaceStyleUnspecified; if (self.view.window && self.view.window.overrideUserInterfaceStyle != s) self.view.window.overrideUserInterfaceStyle = s; BOOL l = [p[@"bar"] isEqual:@"light"]; if (l != self.lightBar) { self.lightBar = l; [UIView animateWithDuration:0.2 animations:^{ [self setNeedsStatusBarAppearanceUpdate]; }]; } return; }
  uint64_t i = [d[@"id"] isKindOfClass:NSNumber.class] ? [d[@"id"] unsignedLongLongValue] : 0; ruby_call(i, w.UTF8String, to_json(p).UTF8String);
}

// ruby://app/… : the screens themselves, and app icons
static NSString *kind_of(NSString *f) { static NSDictionary *m; static dispatch_once_t o; dispatch_once(&o, ^{ m = @{ @"html": @"text/html; charset=utf-8", @"css": @"text/css; charset=utf-8", @"js": @"text/javascript; charset=utf-8", @"png": @"image/png", @"svg": @"image/svg+xml", @"woff2": @"font/woff2", @"jpg": @"image/jpeg" }; }); return m[f.pathExtension.lowercaseString] ?: @"application/octet-stream"; }
- (void)webView:(WKWebView *)w startURLSchemeTask:(id<WKURLSchemeTask>)t {
  [self.live addObject:t]; NSString *p = t.request.URL.path ?: @"/"; NSFileManager *m = NSFileManager.defaultManager; NSString *f;
  if ([p hasPrefix:@"/icon/"]) { NSString *n = p.lastPathComponent; f = [[rs_dir stringByAppendingPathComponent:@"icons"] stringByAppendingPathComponent:n]; if (![m fileExistsAtPath:f]) f = [[rs_dir stringByAppendingPathComponent:@"tweaks"] stringByAppendingPathComponent:n]; }
  else { NSString *root = [NSBundle.mainBundle.bundlePath stringByAppendingPathComponent:@"ui"]; f = [root stringByAppendingPathComponent:p].stringByStandardizingPath; if (![f hasPrefix:[root.stringByStandardizingPath stringByAppendingString:@"/"]]) f = nil; }
  dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{
    NSData *d = f ? [NSData dataWithContentsOfFile:f options:NSDataReadingMappedIfSafe error:nil] : nil; NSMutableDictionary *h = @{ @"Content-Type": kind_of(f ?: @""), @"Content-Length": @(d.length).stringValue, @"Cache-Control": @"no-store" }.mutableCopy;
    if ([f.pathExtension isEqual:@"html"]) h[@"Content-Security-Policy"] = @"default-src 'none'; script-src 'self' ruby:; style-src 'self' ruby: 'unsafe-inline'; font-src 'self' ruby:; img-src 'self' ruby: https: data: blob:; form-action 'none'; base-uri 'none'";
    NSHTTPURLResponse *r = [[NSHTTPURLResponse alloc] initWithURL:t.request.URL statusCode:d ? 200 : 404 HTTPVersion:@"HTTP/1.1" headerFields:h];
    dispatch_async(dispatch_get_main_queue(), ^{ if (![self.live containsObject:t]) return; [self.live removeObject:t]; @try { [t didReceiveResponse:r]; [t didReceiveData:d ?: [NSData data]]; [t didFinish]; } @catch (NSException *e) { note(@"Serving %@: %@", p, e.reason); } });
  });
}
- (void)webView:(WKWebView *)w stopURLSchemeTask:(id<WKURLSchemeTask>)t { [self.live removeObject:t]; }
- (void)webView:(WKWebView *)w decidePolicyForNavigationAction:(WKNavigationAction *)a decisionHandler:(void (^)(WKNavigationActionPolicy))go { go([a.request.URL.scheme isEqual:@"ruby"] ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel); }
- (WKWebView *)webView:(WKWebView *)w createWebViewWithConfiguration:(WKWebViewConfiguration *)c forNavigationAction:(WKNavigationAction *)a windowFeatures:(WKWindowFeatures *)f { return nil; }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)w { note(@"iOS closed the screens to save memory; opening them again"); [self load]; }
- (void)webView:(WKWebView *)w didFailProvisionalNavigation:(WKNavigation *)n withError:(NSError *)e { note(@"Loading the screens: %@", e.localizedDescription); }
@end

// ---------------------------------------------------------------- app and window
@interface RSApp : UIResponder <UIApplicationDelegate, UNUserNotificationCenterDelegate> @end
@interface RSScene : UIResponder <UIWindowSceneDelegate> @property (nonatomic, strong) UIWindow *window; @property NSDate *left; @end

static NSString *crash_file(void) { return [rs_dir stringByAppendingPathComponent:@"crash.txt"]; }
static void on_exception(NSException *e) { [[NSString stringWithFormat:@"%@: %@\n%@", e.name, e.reason, [e.callStackSymbols componentsJoinedByString:@"\n"]] writeToFile:crash_file() atomically:YES encoding:NSUTF8StringEncoding error:nil]; }
static void nw_watch(void) {
  static nw_path_monitor_t m; m = nw_path_monitor_create(); static BOOL first = YES; static NSUInteger turn; nw_path_monitor_set_queue(m, dispatch_get_main_queue());
  nw_path_monitor_set_update_handler(m, ^(nw_path_t p) { if (first) { first = NO; return; } NSUInteger t = ++turn; dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 700 * NSEC_PER_MSEC), dispatch_get_main_queue(), ^{ if (t == turn && UIApplication.sharedApplication.applicationState != UIApplicationStateBackground) call_engine(@"net", nil, nil); }); }); nw_path_monitor_start(m);
}
@implementation RSApp
- (BOOL)application:(UIApplication *)a didFinishLaunchingWithOptions:(NSDictionary *)o {
  NSFileManager *m = NSFileManager.defaultManager; rs_dir = [[m URLForDirectory:NSApplicationSupportDirectory inDomain:NSUserDomainMask appropriateForURL:nil create:YES error:nil].path stringByAppendingPathComponent:@"RubyStore"];
  [m createDirectoryAtPath:rs_dir withIntermediateDirectories:YES attributes:@{ NSFileProtectionKey: NSFileProtectionCompleteUntilFirstUserAuthentication } error:nil]; for (NSString *d in @[ @"files", @"work", @"sources" ]) { NSURL *u = [NSURL fileURLWithPath:[rs_dir stringByAppendingPathComponent:d]]; [m createDirectoryAtURL:u withIntermediateDirectories:YES attributes:nil error:nil]; [u setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil]; }
  own_calls = [NSMutableDictionary new]; cancels = [NSMutableDictionary new]; cancelled = [NSMutableSet new]; cancel_lock = [NSObject new]; struct utsname un; uname(&un); NSBundle *b = NSBundle.mainBundle;
  Dict cfg = @{ @"dir": rs_dir, @"version": [b objectForInfoDictionaryKey:@"CFBundleShortVersionString"] ?: @"1.0", @"build": @([[b objectForInfoDictionaryKey:@"CFBundleVersion"] intValue]), @"os": UIDevice.currentDevice.systemVersion, @"model": [NSString stringWithFormat:@"%@ (%s)", UIDevice.currentDevice.model, un.machine], @"bundle": b.bundleIdentifier ?: @"", @"home": [b objectForInfoDictionaryKey:@"CFBundleDisplayName"] ?: @"RubyStore", @"path": b.bundlePath, @"support": [b.bundlePath stringByAppendingPathComponent:@"support"] };
  ruby_start(to_json(cfg).UTF8String, on_ask, on_push); NSString *c = [NSString stringWithContentsOfFile:crash_file() encoding:NSUTF8StringEncoding error:nil]; if (c) { note(@"RubyStore stopped unexpectedly last time: %@", c); [m removeItemAtPath:crash_file() error:nil]; } NSSetUncaughtExceptionHandler(on_exception);
  UNUserNotificationCenter.currentNotificationCenter.delegate = self; register_background(); nw_watch(); return YES;
}
- (UISceneConfiguration *)application:(UIApplication *)a configurationForConnectingSceneSession:(UISceneSession *)s options:(UISceneConnectionOptions *)o { UISceneConfiguration *c = [[UISceneConfiguration alloc] initWithName:nil sessionRole:s.role]; c.delegateClass = RSScene.class; return c; }
- (void)userNotificationCenter:(UNUserNotificationCenter *)c willPresentNotification:(UNNotification *)n withCompletionHandler:(void (^)(UNNotificationPresentationOptions))done { done(in_front() ? 0 : UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionSound); }
- (void)userNotificationCenter:(UNUserNotificationCenter *)c didReceiveNotificationResponse:(UNNotificationResponse *)r withCompletionHandler:(void (^)(void))done { done(); }
@end

@implementation RSScene
- (void)scene:(UIScene *)s willConnectToSession:(UISceneSession *)x options:(UISceneConnectionOptions *)o {
  if (![s isKindOfClass:UIWindowScene.class]) return; self.window = [[UIWindow alloc] initWithWindowScene:(UIWindowScene *)s]; self.window.tintColor = [UIColor colorWithRed:0.69 green:0 blue:0.21 alpha:1]; self.window.rootViewController = [RSScreen new]; [self.window makeKeyAndVisible]; [self take:o.URLContexts];
}
- (void)scene:(UIScene *)s openURLContexts:(NSSet<UIOpenURLContext *> *)c { [self take:c]; }
- (void)take:(NSSet<UIOpenURLContext *> *)c {
  for (UIOpenURLContext *x in c) { NSURL *u = x.URL; if (!u.isFileURL) { call_engine(@"link", @{ @"url": u.absoluteString ?: @"" }, nil); continue; }
    dispatch_async(dispatch_get_global_queue(QOS_CLASS_USER_INITIATED, 0), ^{ NSError *e; NSString *f = bring_in(u, &e); if ([u.path containsString:@"/Inbox/"]) [NSFileManager.defaultManager removeItemAtURL:u error:nil]; dispatch_async(dispatch_get_main_queue(), ^{ if (f) call_engine(@"opened", @{ @"name": f.lastPathComponent, @"path": f }, nil); else { note(@"Opening %@: %@", u.lastPathComponent, e.localizedDescription); emit(@"toast", to_json(@{ @"text": @"iOS did not hand over that file." })); } }); }); }
}
- (void)sceneDidBecomeActive:(UIScene *)s { if (last_state) { NSString *j = last_state; last_state = nil; emit(@"state", j); } call_engine(@"active", @{ @"bgOff": @(UIApplication.sharedApplication.backgroundRefreshStatus != UIBackgroundRefreshStatusAvailable), @"vpnApps": vpn_apps() }, nil); }
- (void)sceneWillEnterForeground:(UIScene *)s { if (self.left && -self.left.timeIntervalSinceNow > 8) ruby_stale(); self.left = nil; }
- (void)sceneDidEnterBackground:(UIScene *)s { self.left = NSDate.date; call_engine(@"inactive", nil, nil); plan_background(); }
@end

int main(int argc, char *argv[]) {
  @autoreleasepool {
    signal(SIGPIPE, SIG_IGN);   // a peer hanging up is an answer, not a reason to stop
    // No bar with arrows above the keyboard: every field here stands alone.
    Class k = NSClassFromString(@"WKContentView"); Method m = k ? class_getInstanceMethod(k, @selector(inputAccessoryView)) : NULL; if (m) { IMP n = imp_implementationWithBlock(^id(id s) { return nil; }); if (!class_addMethod(k, @selector(inputAccessoryView), n, method_getTypeEncoding(m))) method_setImplementation(m, n); }
    return UIApplicationMain(argc, argv, nil, NSStringFromClass(RSApp.class));
  }
}
