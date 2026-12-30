#!/bin/bash
# Builds RubyStore.ipa from Linux. usage: ios/build.sh [version] [build]
set -e; cd "$(dirname "$0")/.."; R=$PWD; . ./iosenv.sh; VER=${1:-1.0}; BUILD=${2:-1}; O=$R/out; APP=$O/Payload/RubyStore.app
(cd core && cargo build --release --target aarch64-apple-ios -Zbuild-std=std,panic_unwind 2>&1 | tee /tmp/ruby/build.log | grep -E "^error|Finished" -A9); grep -q "Finished" /tmp/ruby/build.log || { echo "The engine did not build"; exit 1; }
[ -e "$O/Payload" ] && mv "$O/Payload" "$(mktemp -d /tmp/ruby/old-XXXXXX)/"; mkdir -p "$APP/support" "$APP/ui/img" $O/obj
F="-target arm64-apple-ios15.0 -isysroot $SDKROOT -fobjc-arc -fmodules -Os -Wall -Wextra -Werror -Wno-unused-parameter"
for f in main device net; do clang $F -c ios/$f.m -o $O/obj/$f.o; done
clang -target arm64-apple-ios15.0 -isysroot $SDKROOT -fuse-ld=lld -Wl,-x -Wl,-S -Wl,-adhoc_codesign -Wl,-map,$O/RubyStore.map -o "$APP/RubyStore" $O/obj/{main,device,net}.o core/target/aarch64-apple-ios/release/librubycore.a -Wl,-dead_strip -Wl,-headerpad,0x1000 -lobjc -lc++ -lresolv \
  -framework UIKit -framework WebKit -framework Foundation -framework CoreFoundation -framework CoreGraphics -framework Security -framework SystemConfiguration -framework Network -framework AVFoundation -framework PhotosUI -framework UniformTypeIdentifiers -framework UserNotifications -framework BackgroundTasks
python3 ios/plist.py "$APP/Info.plist" "$VER" "$BUILD"; printf 'APPL????' > "$APP/PkgInfo"; cp ios/icons/Icon-*.png "$APP/"; cp ios/support/{RubyHook,RubyFix}.dylib "$APP/support/"
cp ui/{index.html,app.css,gem.js,core.js,views.js,views2.js,rain.js,rain.css} "$APP/ui/"; cp ui/img/*.png "$APP/ui/img/"; cp ui/jost.woff2 ui/jost-OFL.txt "$APP/ui/"
find "$APP" -name '*.js' -o -name '*.css' -o -name '*.html' | xargs chmod 644; chmod 755 "$APP/RubyStore"
(cd $O && python3 "$R/ios/pack.py" Payload "RubyStore.ipa"); ls -la "$O/RubyStore.ipa"
