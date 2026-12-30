#import <UIKit/UIKit.h>
@interface D : UIResponder <UIApplicationDelegate> @property UIWindow *window; @end
@implementation D - (BOOL)application:(UIApplication *)a didFinishLaunchingWithOptions:(NSDictionary *)o { self.window = [UIWindow new]; self.window.rootViewController = [UIViewController new]; [self.window makeKeyAndVisible]; return YES; } @end
int main(int c, char **v) { @autoreleasepool { return UIApplicationMain(c, v, nil, @"D"); } }
