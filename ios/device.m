// What only iOS can do for the engine: the keychain, the local network, staying awake, notifications, background time.
#import "app.h"
#import <AVFoundation/AVFoundation.h>
#import <BackgroundTasks/BackgroundTasks.h>
#import <Network/Network.h>
#import <Security/Security.h>
#import <UserNotifications/UserNotifications.h>
#import <arpa/inet.h>
#import <ifaddrs.h>
#import <net/if.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"   // NSNetService: old, still there, and what iOS 27's pairing is known to work with

// ---------------------------------------------------------------- keychain
// Readable after the first unlock, so background refreshing works; never leaves this iPhone. Some certificates come
// without keychain access: then secrets go to a protected file only RubyStore can read.
static NSDictionary *item(NSString *k) { return @{ (id)kSecClass: (id)kSecClassGenericPassword, (id)kSecAttrService: @"RubyStore", (id)kSecAttrAccount: k }; }
static NSString *vault(NSString *k) { NSString *d = [rs_dir stringByAppendingPathComponent:@"vault"]; [NSFileManager.defaultManager createDirectoryAtPath:d withIntermediateDirectories:YES attributes:@{ NSFileProtectionKey: NSFileProtectionCompleteUntilFirstUserAuthentication } error:nil]; [[NSURL fileURLWithPath:d] setResourceValue:@YES forKey:NSURLIsExcludedFromBackupKey error:nil]; return [d stringByAppendingPathComponent:[[[k dataUsingEncoding:NSUTF8StringEncoding] base64EncodedStringWithOptions:0] stringByReplacingOccurrencesOfString:@"/" withString:@"_"]]; }
static void secret_now(uint64_t token, NSString *what, NSString *k, NSData *body) {
  if ([what isEqual:@"secret.get"]) {
    NSMutableDictionary *q = item(k).mutableCopy; q[(id)kSecReturnData] = @YES; CFTypeRef r = NULL; OSStatus st = SecItemCopyMatching((CFDictionaryRef)q, &r); NSData *d = st == errSecSuccess ? CFBridgingRelease(r) : [NSData dataWithContentsOfFile:vault(k)];
    if (st != errSecSuccess && st != errSecItemNotFound && !d) note(@"Keychain: reading answered %d", (int)st);
    say_data(token, d);
  } else if ([what isEqual:@"secret.set"]) {
    NSDictionary *v = @{ (id)kSecValueData: body, (id)kSecAttrAccessible: (id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly }; OSStatus st = SecItemUpdate((CFDictionaryRef)item(k), (CFDictionaryRef)v);
    if (st != errSecSuccess) { if (st != errSecItemNotFound) SecItemDelete((CFDictionaryRef)item(k)); NSMutableDictionary *a = item(k).mutableCopy; [a addEntriesFromDictionary:v]; st = SecItemAdd((CFDictionaryRef)a, NULL); }
    if (st == errSecSuccess) { [NSFileManager.defaultManager removeItemAtPath:vault(k) error:nil]; say_ok(token, nil); return; }
    NSError *e; if ([body writeToFile:vault(k) options:NSDataWritingAtomic | NSDataWritingFileProtectionCompleteUntilFirstUserAuthentication error:&e]) { note(@"Keychain: answered %d, using a protected file instead", (int)st); say_ok(token, nil); } else say_no(token, [NSString stringWithFormat:@"keychain %d, %@", (int)st, e.localizedDescription]);
  } else { SecItemDelete((CFDictionaryRef)item(k)); [NSFileManager.defaultManager removeItemAtPath:vault(k) error:nil]; say_ok(token, nil); }
}
void secret_ask(uint64_t token, NSString *what, NSString *k, NSData *body) { static dispatch_queue_t q; static dispatch_once_t o; dispatch_once(&o, ^{ q = dispatch_queue_create("ruby.keychain", DISPATCH_QUEUE_SERIAL); }); dispatch_async(q, ^{ @autoreleasepool { secret_now(token, what, k, body); } }); }

// ---------------------------------------------------------------- local network
/// Raises iOS's local network question and waits for the answer. iOS can report "denied" before the question is even
/// on screen, so a denial only counts once it outlasts the question.
@interface RSLocalNet : NSObject { nw_browser_t _b; nw_listener_t _l; void (^_done)(BOOL); BOOL _denied, _away; NSUInteger _turn; id _o1, _o2; }
@end
@implementation RSLocalNet
- (void)ask:(void (^)(BOOL))done {
  _done = [done copy]; nw_parameters_t p = nw_parameters_create_secure_tcp(NW_PARAMETERS_DISABLE_PROTOCOL, NW_PARAMETERS_DEFAULT_CONFIGURATION); nw_parameters_set_include_peer_to_peer(p, true); __weak RSLocalNet *me = self;
  _l = nw_listener_create(p); if (_l) { nw_listener_set_advertise_descriptor(_l, nw_advertise_descriptor_create_bonjour_service([NSString stringWithFormat:@"rubystore-%u", arc4random()].UTF8String, "_rubystore._tcp", NULL)); nw_listener_set_new_connection_handler(_l, ^(nw_connection_t c) { nw_connection_cancel(c); }); nw_listener_set_queue(_l, dispatch_get_main_queue()); nw_listener_start(_l); }
  _b = nw_browser_create(nw_browse_descriptor_create_bonjour_service("_rubystore._tcp", NULL), p); nw_browser_set_queue(_b, dispatch_get_main_queue());
  nw_browser_set_state_changed_handler(_b, ^(nw_browser_state_t st, nw_error_t e) { [me state:st error:e]; });
  nw_browser_set_browse_results_changed_handler(_b, ^(nw_browse_result_t old, nw_browse_result_t new, bool batch) { if (new) [me finish:YES]; });
  _o1 = [NSNotificationCenter.defaultCenter addObserverForName:UIApplicationWillResignActiveNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) { [me resigned]; }];
  _o2 = [NSNotificationCenter.defaultCenter addObserverForName:UIApplicationDidBecomeActiveNotification object:nil queue:NSOperationQueue.mainQueue usingBlock:^(NSNotification *n) { [me back]; }];
  nw_browser_start(_b); dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 90 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ [me finish:NO]; });
}
- (void)state:(nw_browser_state_t)st error:(nw_error_t)e {
  if (st == nw_browser_state_failed) { [self finish:NO]; return; } if (st == nw_browser_state_ready) { _denied = NO; _away = NO; _turn++; return; }
  if (e && nw_error_get_error_domain(e) == nw_error_domain_dns && nw_error_get_error_code(e) == -65570 && !_denied) { _denied = YES; _away = NO; [self deny:2]; }
}
- (void)resigned { if (_denied) { _away = YES; _turn++; } }
- (void)back { if (_denied && _away) { _away = NO; [self deny:4]; } }
- (void)deny:(double)secs { NSUInteger t = ++_turn; if (UIApplication.sharedApplication.applicationState != UIApplicationStateActive) { _away = YES; return; } dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(secs * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ if (t == self->_turn && self->_denied) [self finish:NO]; }); }
- (void)finish:(BOOL)ok { if (!_done) return; void (^d)(BOOL) = _done; _done = nil; _turn++; if (_o1) [NSNotificationCenter.defaultCenter removeObserver:_o1]; if (_o2) [NSNotificationCenter.defaultCenter removeObserver:_o2]; _o1 = _o2 = nil; if (_b) nw_browser_cancel(_b); if (_l) nw_listener_cancel(_l); _b = nil; _l = nil; d(ok); }
@end

static BOOL own_address(NSData *a) {
  const struct sockaddr *s = a.bytes; struct ifaddrs *l = NULL, *i; BOOL hit = NO; if (getifaddrs(&l)) return NO;
  for (i = l; i && !hit; i = i->ifa_next) { if (!i->ifa_addr || i->ifa_addr->sa_family != s->sa_family) continue;
    if (s->sa_family == AF_INET) hit = ((struct sockaddr_in *)i->ifa_addr)->sin_addr.s_addr == ((const struct sockaddr_in *)s)->sin_addr.s_addr;
    else if (s->sa_family == AF_INET6) { struct in6_addr x = ((struct sockaddr_in6 *)i->ifa_addr)->sin6_addr, y = ((const struct sockaddr_in6 *)s)->sin6_addr; if (IN6_IS_ADDR_LINKLOCAL(&x)) x.s6_addr[2] = x.s6_addr[3] = 0; if (IN6_IS_ADDR_LINKLOCAL(&y)) y.s6_addr[2] = y.s6_addr[3] = 0; hit = !memcmp(&x, &y, 16); } }
  freeifaddrs(l); return hit;
}
/// Announces RubyStore to Settings, and finds the port of this iPhone's own pairing service.
@interface RSBonjour : NSObject <NSNetServiceDelegate, NSNetServiceBrowserDelegate> { NSNetService *_mine; uint64_t _pub, _find; NSUInteger _tries; NSNetServiceBrowser *_br; NSMutableArray *_seen; NSMutableOrderedSet *_ports; }
@property RSLocalNet *ask; @end
@implementation RSBonjour
+ (RSBonjour *)shared { static RSBonjour *b; static dispatch_once_t o; dispatch_once(&o, ^{ b = [RSBonjour new]; }); return b; }
- (void)publish:(Dict)v token:(uint64_t)t {
  [self stop]; __weak RSBonjour *me = self; self.ask = [RSLocalNet new]; _pub = t;
  [self.ask ask:^(BOOL ok) { me.ask = nil; if (!ok) { [me published:@"local network access is off for RubyStore"]; return; } [me announce:v]; }];
}
- (void)announce:(Dict)v {
  if (!_pub) return; NSMutableDictionary *txt = [NSMutableDictionary new]; for (NSArray *kv in v[@"txt"]) if (kv.count == 2) txt[kv[0]] = [[kv[1] description] dataUsingEncoding:NSUTF8StringEncoding];
  NSString *type = v[@"type"]; if (![type hasSuffix:@"."]) type = [type stringByAppendingString:@"."]; _tries = 0;
  _mine = [[NSNetService alloc] initWithDomain:@"" type:type name:v[@"name"] port:[v[@"port"] intValue]]; _mine.delegate = self; [_mine setTXTRecordData:[NSNetService dataFromTXTRecordDictionary:txt]]; [_mine publish];
  uint64_t t = _pub; dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{ if (t && self->_pub == t) [self published:nil]; });   // no word either way: go on, Settings will show whether it worked
}
- (void)published:(NSString *)err { uint64_t t = _pub; _pub = 0; if (!t) return; if (err) { [self stop]; say_no(t, err); } else say_ok(t, @{}); }
- (void)netServiceDidPublish:(NSNetService *)s { [self published:nil]; }
- (void)netService:(NSNetService *)s didNotPublish:(NSDictionary<NSString *, NSNumber *> *)e {
  if (_tries++ < 3 && s == _mine) { dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{ if (s == self->_mine) [s publish]; }); return; } [self published:[NSString stringWithFormat:@"Bonjour %@", e[NSNetServicesErrorCode]]];
}
- (void)stop { uint64_t t = _pub; _pub = 0; if (t) say_no(t, @"stopped"); [_mine stop]; _mine.delegate = nil; _mine = nil; }
- (void)find:(double)secs token:(uint64_t)t {
  [self found]; _find = t; _seen = [NSMutableArray new]; _ports = [NSMutableOrderedSet new]; _br = [NSNetServiceBrowser new]; _br.delegate = self; [_br searchForServicesOfType:@"_remotepairing._tcp." inDomain:@"local."];
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)((secs > 0 ? secs : 3) * NSEC_PER_SEC)), dispatch_get_main_queue(), ^{ if (self->_find == t) [self found]; });
}
- (void)found { uint64_t t = _find; _find = 0; [_br stop]; _br.delegate = nil; _br = nil; for (NSNetService *s in _seen) { s.delegate = nil; [s stop]; } _seen = nil; if (t) say_ok(t, @{ @"ports": _ports.array ?: @[] }); }
- (void)netServiceBrowser:(NSNetServiceBrowser *)b didFindService:(NSNetService *)s moreComing:(BOOL)m { [_seen addObject:s]; s.delegate = self; [s resolveWithTimeout:3]; }
- (void)netServiceDidResolveAddress:(NSNetService *)s { for (NSData *a in s.addresses) if (own_address(a) && s.port > 0) { [_ports addObject:@(s.port)]; if (_find) [self found]; return; } }
@end
void bonjour_ask(uint64_t token, NSString *what, Dict v) {
  RSBonjour *b = RSBonjour.shared; if ([what isEqual:@"bonjour.publish"]) [b publish:v token:token]; else if ([what isEqual:@"bonjour.rp"]) [b find:[v[@"secs"] doubleValue] token:token]; else [b stop];
}

// ---------------------------------------------------------------- staying awake
/// iOS suspends an app seconds after it leaves the screen. While something is under way RubyStore plays silence, mixed
/// under whatever else is playing, and stops the moment it is done.
@interface RSAwake : NSObject { NSMutableSet<NSString *> *_why; AVAudioEngine *_e; AVAudioPlayerNode *_p; BOOL _cut; UIBackgroundTaskIdentifier _bt; }
@end
@implementation RSAwake
+ (RSAwake *)shared { static RSAwake *a; static dispatch_once_t o; dispatch_once(&o, ^{ a = [RSAwake new]; }); return a; }
- (instancetype)init {
  if ((self = [super init])) {
    _why = [NSMutableSet new]; _bt = UIBackgroundTaskInvalid; NSNotificationCenter *c = NSNotificationCenter.defaultCenter; __weak RSAwake *me = self; NSOperationQueue *q = NSOperationQueue.mainQueue;
    [c addObserverForName:AVAudioSessionInterruptionNotification object:nil queue:q usingBlock:^(NSNotification *n) { RSAwake *s = me; if (!s) return; if ([n.userInfo[AVAudioSessionInterruptionTypeKey] unsignedIntegerValue] == AVAudioSessionInterruptionTypeBegan) s->_cut = YES; else { s->_cut = NO; [s again]; } }];
    for (NSString *w in @[ AVAudioEngineConfigurationChangeNotification, AVAudioSessionRouteChangeNotification, UIApplicationDidBecomeActiveNotification ]) [c addObserverForName:w object:nil queue:q usingBlock:^(NSNotification *n) { [me again]; }];
    [c addObserverForName:AVAudioSessionMediaServicesWereResetNotification object:nil queue:q usingBlock:^(NSNotification *n) { RSAwake *s = me; if (!s) return; s->_e = nil; s->_p = nil; s->_cut = NO; [s again]; }];
    [c addObserverForName:UIApplicationDidEnterBackgroundNotification object:nil queue:q usingBlock:^(NSNotification *n) { [me grace]; }];
  }
  return self;
}
- (void)why:(NSString *)w on:(BOOL)on { BOOL had = _why.count > 0; if (on) [_why addObject:w]; else [_why removeObject:w]; if (_why.count && !had) { [self play]; [self grace]; } else if (!_why.count && had) [self quiet]; UIApplication.sharedApplication.idleTimerDisabled = _why.count > 0; }
- (void)again { if (_why.count && !_cut && !(_e.isRunning && _p.isPlaying)) [self play]; }
- (BOOL)play {
  AVAudioSession *s = AVAudioSession.sharedInstance; NSError *e; if (![s setCategory:AVAudioSessionCategoryPlayback mode:AVAudioSessionModeDefault options:AVAudioSessionCategoryOptionMixWithOthers error:&e] || ![s setActive:YES error:&e]) { note(@"Staying awake: %@", e.localizedDescription); return NO; }
  @try {
    [_p stop]; [_e stop]; if (!_e) { _e = [AVAudioEngine new]; _p = [AVAudioPlayerNode new]; [_e attachNode:_p]; }
    AVAudioFormat *f = [_e.outputNode inputFormatForBus:0]; if (f.sampleRate <= 0 || f.channelCount == 0) return NO; [_e connect:_p to:_e.mainMixerNode format:f];
    AVAudioPCMBuffer *b = [[AVAudioPCMBuffer alloc] initWithPCMFormat:f frameCapacity:(AVAudioFrameCount)f.sampleRate]; if (!b) return NO; b.frameLength = b.frameCapacity; if (![_e startAndReturnError:&e]) { note(@"Staying awake: %@", e.localizedDescription); return NO; }
    [_p scheduleBuffer:b atTime:nil options:AVAudioPlayerNodeBufferLoops completionHandler:nil]; [_p play]; return YES;
  } @catch (NSException *x) { note(@"Staying awake: %@", x.reason); _e = nil; _p = nil; return NO; }
}
- (void)quiet { [_p stop]; [_e stop]; [AVAudioSession.sharedInstance setActive:NO withOptions:AVAudioSessionSetActiveOptionNotifyOthersOnDeactivation error:nil]; [self letGo]; }
- (void)grace { if (!_why.count || _bt != UIBackgroundTaskInvalid) return; __weak RSAwake *me = self; _bt = [UIApplication.sharedApplication beginBackgroundTaskWithName:@"RubyStore" expirationHandler:^{ [me letGo]; }]; }
- (void)letGo { if (_bt != UIBackgroundTaskInvalid) { UIBackgroundTaskIdentifier t = _bt; _bt = UIBackgroundTaskInvalid; [UIApplication.sharedApplication endBackgroundTask:t]; } }
@end
void awake(NSString *why, BOOL on) { [RSAwake.shared why:why on:on]; }

// ---------------------------------------------------------------- notifications
static void post(NSString *ident, NSString *title, NSString *body, NSTimeInterval after) {
  UNMutableNotificationContent *c = [UNMutableNotificationContent new]; c.title = title ?: @"RubyStore"; c.body = body ?: @""; c.sound = UNNotificationSound.defaultSound; if (@available(iOS 15.0, *)) if ([ident isEqual:@"pair"] || [ident isEqual:@"ask"]) c.interruptionLevel = UNNotificationInterruptionLevelActive;
  UNNotificationTrigger *t = after > 0.5 ? [UNTimeIntervalNotificationTrigger triggerWithTimeInterval:after repeats:NO] : nil; [UNUserNotificationCenter.currentNotificationCenter addNotificationRequest:[UNNotificationRequest requestWithIdentifier:ident content:c trigger:t] withCompletionHandler:nil];
}
static NSArray *reminders;   // the ones the engine wants, kept so they can be planned once notifications are allowed
static void plan_reminders(void) { int i = 0; for (NSDictionary *r in reminders) { double t = [r[@"at"] doubleValue] - NSDate.date.timeIntervalSince1970; if (t > 1) post([NSString stringWithFormat:@"remind.%d", i++], r[@"title"], r[@"body"], t); } }
static void may_notify(BOOL settings, dispatch_block_t then) {
  UNUserNotificationCenter *c = UNUserNotificationCenter.currentNotificationCenter;
  [c getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *s) {
    if (s.authorizationStatus == UNAuthorizationStatusNotDetermined) { [c requestAuthorizationWithOptions:UNAuthorizationOptionAlert | UNAuthorizationOptionSound completionHandler:^(BOOL ok, NSError *e) { if (ok) dispatch_async(dispatch_get_main_queue(), ^{ plan_reminders(); if (then) then(); }); }]; return; }
    if (s.authorizationStatus == UNAuthorizationStatusDenied) { if (settings) dispatch_async(dispatch_get_main_queue(), ^{ [UIApplication.sharedApplication openURL:[NSURL URLWithString:UIApplicationOpenSettingsURLString] options:@{} completionHandler:nil]; }); return; } if (then) dispatch_async(dispatch_get_main_queue(), then);
  }];
}
void notify_ask(NSString *what, Dict v) {
  UNUserNotificationCenter *c = UNUserNotificationCenter.currentNotificationCenter;
  if ([what isEqual:@"notify.ask"]) { may_notify([v[@"settings"] boolValue], nil); return; }
  if ([what isEqual:@"notify.drop"]) { if (v[@"id"]) { [c removeDeliveredNotificationsWithIdentifiers:@[ v[@"id"] ]]; [c removePendingNotificationRequestsWithIdentifiers:@[ v[@"id"] ]]; } return; }
  if ([what isEqual:@"notify"]) { double after = [v[@"now"] boolValue] ? 0 : [v[@"after"] doubleValue]; may_notify(NO, ^{ post(v[@"id"] ?: @"note", v[@"title"], v[@"body"], after); }); return; }
  // remind: replaces every reminder that was planned before
  BOOL ask = [v[@"ask"] boolValue]; reminders = v[@"list"]; [c getPendingNotificationRequestsWithCompletionHandler:^(NSArray<UNNotificationRequest *> *p) {
    NSMutableArray *old = [NSMutableArray new]; for (UNNotificationRequest *r in p) if ([r.identifier hasPrefix:@"remind."]) [old addObject:r.identifier]; [c removePendingNotificationRequestsWithIdentifiers:old];
    dispatch_async(dispatch_get_main_queue(), ^{ if (ask && in_front()) may_notify(NO, ^{ plan_reminders(); }); else plan_reminders(); });
  }];
}

// ---------------------------------------------------------------- background time
static NSString *const SHORT = @"com.mymculture.rubystore.refresh", *const LONG = @"com.mymculture.rubystore.renew";
static BOOL may_plan(NSString *i) { return [[NSBundle.mainBundle objectForInfoDictionaryKey:@"BGTaskSchedulerPermittedIdentifiers"] containsObject:i]; }
static void run_background(BGTask *t) {
  __block BOOL over = NO; void (^end)(BOOL) = ^(BOOL ok) { if (over) return; over = YES; plan_background(); [t setTaskCompletedWithSuccess:ok]; }; t.expirationHandler = ^{ dispatch_async(dispatch_get_main_queue(), ^{ note(@"iOS ended the background time"); end(NO); }); };
  dispatch_async(dispatch_get_main_queue(), ^{ note(@"Running in the background (%@)", [t isKindOfClass:BGProcessingTask.class] ? @"long" : @"short"); ruby_stale(); call_engine(@"bg", @{}, ^(Dict r) { end([r[@"ok"][@"ok"] boolValue]); }); });
}
void register_background(void) { for (NSString *i in @[ SHORT, LONG ]) if (may_plan(i)) [BGTaskScheduler.sharedScheduler registerForTaskWithIdentifier:i usingQueue:dispatch_get_main_queue() launchHandler:^(BGTask *t) { run_background(t); }]; }
void plan_background(void) {
  if (may_plan(SHORT)) { BGAppRefreshTaskRequest *r = [[BGAppRefreshTaskRequest alloc] initWithIdentifier:SHORT]; r.earliestBeginDate = [NSDate dateWithTimeIntervalSinceNow:3 * 3600]; [BGTaskScheduler.sharedScheduler submitTaskRequest:r error:nil]; }
  if (may_plan(LONG)) { BGProcessingTaskRequest *r = [[BGProcessingTaskRequest alloc] initWithIdentifier:LONG]; r.requiresNetworkConnectivity = YES; r.earliestBeginDate = [NSDate dateWithTimeIntervalSinceNow:8 * 3600]; [BGTaskScheduler.sharedScheduler submitTaskRequest:r error:nil]; }
}
