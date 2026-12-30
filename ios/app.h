#import <UIKit/UIKit.h>
#import "ruby.h"
NS_ASSUME_NONNULL_BEGIN
typedef NSDictionary<NSString *, id> *Dict;
// answering the engine
void say_ok(uint64_t token, id _Nullable json);
void say_data(uint64_t token, NSData *_Nullable d);
void say_no(uint64_t token, NSString *why);
void note(NSString *fmt, ...) NS_FORMAT_FUNCTION(1, 2);   // a line in RubyStore's log
id _Nullable from_json(NSString *_Nullable s);
NSString *to_json(id _Nullable o);
/// Runs when the engine no longer wants an answer.
void on_cancel(uint64_t token, dispatch_block_t _Nullable f);
void cancel_ask(uint64_t token);
extern NSString *rs_dir;                                   // where RubyStore keeps its things

// net.m
void net_ask(uint64_t token, NSString *what, Dict v, NSData *body);
void net_clean(void);
NSURL *_Nullable to_url(NSString *s);
// device.m: keychain, local network, staying awake, notifications
void secret_ask(uint64_t token, NSString *what, NSString *key, NSData *body);
void bonjour_ask(uint64_t token, NSString *what, Dict v);
void awake(NSString *why, BOOL on);
void notify_ask(NSString *what, Dict v);
void plan_background(void);
void register_background(void);
// main.m
UIViewController *_Nullable top_screen(void);
BOOL in_front(void);
void call_engine(NSString *method, Dict _Nullable p, void (^_Nullable done)(Dict r));
NS_ASSUME_NONNULL_END
