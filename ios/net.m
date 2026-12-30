// Everything RubyStore says to the internet: requests, downloads and the sign-in helper's WebSocket.
#import "app.h"

NSURL *to_url(NSString *s) {
  s = [s stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
  NSURL *u = [NSURL URLWithString:s];
  if (!u) {   // sources often publish links with spaces or accents in them
    NSMutableCharacterSet *ok = [NSMutableCharacterSet characterSetWithCharactersInString:@"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._~:/?#[]@!$&'()*+,;=%"];
    NSString *e = [s stringByAddingPercentEncodingWithAllowedCharacters:ok]; u = e ? [NSURL URLWithString:e] : nil;
  }
  return u.host.length ? u : nil;
}

@interface RSTrip : NSObject
@property uint64_t token; @property BOOL redirect; @property (nullable) NSMutableData *body; @property (nullable, copy) NSString *dest; @property (nullable) NSError *moveError; @property BOOL socket, open; @property CFAbsoluteTime told;
@end
@implementation RSTrip
@end

@interface RSNet : NSObject <NSURLSessionDataDelegate, NSURLSessionDownloadDelegate, NSURLSessionWebSocketDelegate>
@property NSURLSession *session; @property NSMapTable<NSURLSessionTask *, RSTrip *> *trips; @property NSMutableDictionary<NSNumber *, NSURLSessionWebSocketTask *> *sockets; @property NSOperationQueue *queue;
@end
@implementation RSNet
+ (RSNet *)shared { static RSNet *n; static dispatch_once_t o; dispatch_once(&o, ^{ n = [RSNet new]; }); return n; }
- (instancetype)init {
  if ((self = [super init])) {
    _trips = [NSMapTable mapTableWithKeyOptions:NSMapTableStrongMemory | NSMapTableObjectPointerPersonality valueOptions:NSMapTableStrongMemory]; _sockets = [NSMutableDictionary new]; _queue = [NSOperationQueue new]; _queue.maxConcurrentOperationCount = 1; _queue.qualityOfService = NSQualityOfServiceUserInitiated;
    _session = [NSURLSession sessionWithConfiguration:[self plain] delegate:self delegateQueue:_queue];
  }
  return self;
}
- (NSURLSessionConfiguration *)plain {
    NSURLSessionConfiguration *c = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    c.HTTPShouldSetCookies = NO; c.HTTPCookieAcceptPolicy = NSHTTPCookieAcceptPolicyNever; c.HTTPCookieStorage = nil; c.URLCache = nil; c.requestCachePolicy = NSURLRequestReloadIgnoringLocalCacheData; c.waitsForConnectivity = NO; c.HTTPMaximumConnectionsPerHost = 6; return c;
}
/// Apple's sign-in and developer servers have answered reused connections with errors, so each request there gets its own.
- (NSURLSession *)sessionFor:(NSURL *)u { return [@[ @"gsa.apple.com", @"developerservices2.apple.com" ] containsObject:u.host.lowercaseString] ? [NSURLSession sessionWithConfiguration:[self plain] delegate:self delegateQueue:_queue] : _session; }
- (void)go:(NSURLSessionTask *)t trip:(RSTrip *)p { [_queue addOperationWithBlock:^{ [self.trips setObject:p forKey:t]; on_cancel(p.token, ^{ [t cancel]; }); [t resume]; }]; }

static NSString *reason(NSError *e) {
  switch (e.code) { case NSURLErrorNotConnectedToInternet: case NSURLErrorDataNotAllowed: case NSURLErrorInternationalRoamingOff: case NSURLErrorCallIsActive: return [@"offline:" stringByAppendingString:e.localizedDescription ?: @""]; default: return e.localizedDescription ?: @"unknown error"; }
}
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)t willPerformHTTPRedirection:(NSHTTPURLResponse *)r newRequest:(NSURLRequest *)q completionHandler:(void (^)(NSURLRequest *))go { go([self.trips objectForKey:t].redirect ? q : nil); }
- (void)URLSession:(NSURLSession *)s dataTask:(NSURLSessionDataTask *)t didReceiveData:(NSData *)d {
  RSTrip *p = [self.trips objectForKey:t]; [p.body appendData:d]; if (p.body.length > (64u << 20)) [t cancel];   // nothing RubyStore asks for this way is that big
}
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didWriteData:(int64_t)n totalBytesWritten:(int64_t)done totalBytesExpectedToWrite:(int64_t)total {
  RSTrip *p = [self.trips objectForKey:t]; CFAbsoluteTime now = CFAbsoluteTimeGetCurrent(); if (!p || (now - p.told < 0.1 && done != total)) return; p.told = now; ruby_progress(p.token, (uint64_t)done, total > 0 ? (uint64_t)total : 0);
}
- (void)URLSession:(NSURLSession *)s downloadTask:(NSURLSessionDownloadTask *)t didFinishDownloadingToURL:(NSURL *)f {
  RSTrip *p = [self.trips objectForKey:t]; if (!p.dest) return; NSURL *d = [NSURL fileURLWithPath:p.dest]; [NSFileManager.defaultManager removeItemAtURL:d error:nil]; NSError *e; if (![NSFileManager.defaultManager moveItemAtURL:f toURL:d error:&e]) p.moveError = e;
}
- (void)URLSession:(NSURLSession *)s webSocketTask:(NSURLSessionWebSocketTask *)t didOpenWithProtocol:(NSString *)pr { RSTrip *p = [self.trips objectForKey:t]; if (p.open) return; p.open = YES; self.sockets[@(t.taskIdentifier)] = t; say_ok(p.token, @{ @"id": @(t.taskIdentifier) }); }
- (void)URLSession:(NSURLSession *)s task:(NSURLSessionTask *)t didCompleteWithError:(NSError *)e {
  RSTrip *p = [self.trips objectForKey:t]; if (!p) return; [self.trips removeObjectForKey:t]; on_cancel(p.token, nil);
  if (p.socket) { [self.sockets removeObjectForKey:@(t.taskIdentifier)]; if (!p.open) say_no(p.token, e ? reason(e) : @"the connection closed"); return; }
  if (e) { say_no(p.token, reason(e)); return; }
  NSHTTPURLResponse *r = [t.response isKindOfClass:NSHTTPURLResponse.class] ? (id)t.response : nil; NSInteger st = r ? r.statusCode : 0;
  if (p.dest) { if (p.moveError) { say_no(p.token, p.moveError.localizedDescription); return; } say_ok(p.token, @{ @"status": @(st), @"name": t.response.suggestedFilename ?: @"", @"type": t.response.MIMEType ?: @"" }); return; }
  NSMutableDictionary *h = [NSMutableDictionary new]; [r.allHeaderFields enumerateKeysAndObjectsUsingBlock:^(id k, id v, BOOL *stop) { h[[k description]] = [v description]; }];
  NSData *head = [NSJSONSerialization dataWithJSONObject:@{ @"status": @(st), @"url": t.response.URL.absoluteString ?: @"", @"headers": h } options:0 error:nil] ?: [NSData data];
  uint32_t n = CFSwapInt32HostToBig((uint32_t)head.length); NSMutableData *o = [NSMutableData dataWithBytes:&n length:4]; [o appendData:head]; [o appendData:p.body ?: [NSData data]]; say_data(p.token, o);
}
@end

void net_ask(uint64_t token, NSString *what, Dict v, NSData *body) {
  RSNet *n = RSNet.shared;
  if ([what isEqual:@"http"] || [what isEqual:@"download"] || [what isEqual:@"ws.open"]) {
    NSURL *u = to_url(v[@"url"] ?: @""); if (!u) { say_no(token, @"That link is not valid."); return; }
    RSTrip *p = [RSTrip new]; p.token = token; p.redirect = YES; NSMutableURLRequest *q = [NSMutableURLRequest requestWithURL:u]; double secs = [v[@"secs"] doubleValue]; q.timeoutInterval = secs > 0 ? secs : 45;
    if ([what isEqual:@"http"]) {
      q.HTTPMethod = v[@"method"] ?: @"GET"; for (NSArray *h in v[@"headers"]) if ([h isKindOfClass:NSArray.class] && h.count == 2) [q setValue:h[1] forHTTPHeaderField:h[0]];
      if (body.length) q.HTTPBody = body; p.redirect = ![v[@"redirect"] isEqual:@NO]; p.body = [NSMutableData new]; NSURLSession *s = [n sessionFor:u]; [n go:[s dataTaskWithRequest:q] trip:p]; if (s != n.session) [n.queue addOperationWithBlock:^{ [s finishTasksAndInvalidate]; }];
    } else if ([what isEqual:@"download"]) { q.timeoutInterval = 90; p.dest = v[@"dest"]; [n go:[n.session downloadTaskWithRequest:q] trip:p]; }
    else { p.socket = YES; [n go:[n.session webSocketTaskWithRequest:q] trip:p]; }
    return;
  }
  [n.queue addOperationWithBlock:^{
    NSNumber *k = @([v[@"id"] unsignedLongLongValue]); NSURLSessionWebSocketTask *t = n.sockets[k];
    if ([what isEqual:@"ws.close"]) { [t cancelWithCloseCode:NSURLSessionWebSocketCloseCodeNormalClosure reason:nil]; [n.sockets removeObjectForKey:k]; return; }
    if (!t) { say_no(token, @"the connection closed"); return; }
    if ([what isEqual:@"ws.send"]) [t sendMessage:[[NSURLSessionWebSocketMessage alloc] initWithString:v[@"text"] ?: @""] completionHandler:^(NSError *e) { if (e) say_no(token, reason(e)); else say_ok(token, @{}); }];
    else [t receiveMessageWithCompletionHandler:^(NSURLSessionWebSocketMessage *m, NSError *e) { if (e || !m) { say_no(token, e ? reason(e) : @"the connection closed"); return; } NSString *s = m.string ?: [[NSString alloc] initWithData:m.data ?: [NSData data] encoding:NSUTF8StringEncoding]; say_ok(token, @{ @"text": s ?: @"" }); }];
  }];
}
void net_clean(void) { [NSURLCache.sharedURLCache removeAllCachedResponses]; }
