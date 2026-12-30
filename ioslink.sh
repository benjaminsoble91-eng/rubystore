#!/bin/sh
exec clang -target arm64-apple-ios15.0 -isysroot /home/claude/tc/sdks/iPhoneOS16.5.sdk -fuse-ld=lld "$@"
