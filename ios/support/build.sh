#!/bin/bash
# Builds the two small libraries RubyStore can add to apps it signs.
set -e; cd "$(dirname "$0")"; SDK=/home/claude/tc/sdks/iPhoneOS16.5.sdk
CC="clang -target arm64-apple-ios13.0 -isysroot $SDK -fuse-ld=lld -fobjc-arc -Os -fvisibility=hidden -Wall -Wno-unused-command-line-argument -Wno-nullability-completeness -dynamiclib -Wl,-dead_strip"
$CC -install_name @executable_path/Frameworks/RubyHook.dylib -o RubyHook.dylib RubyHook.m -framework Foundation
$CC -install_name @executable_path/Frameworks/RubyFix.dylib -o RubyFix.dylib RubyFix.m swap.m -framework Foundation -framework Security
llvm-strip -x RubyHook.dylib RubyFix.dylib 2>/dev/null || true; ls -la *.dylib
