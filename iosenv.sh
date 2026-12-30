# Cross-compiling for iPhone from Linux
export SDKROOT=/home/claude/tc/sdks/iPhoneOS16.5.sdk
export IPHONEOS_DEPLOYMENT_TARGET=15.0
IOSF="-target arm64-apple-ios15.0 -isysroot $SDKROOT"
export CC_aarch64_apple_ios=clang CXX_aarch64_apple_ios=clang++ AR_aarch64_apple_ios=llvm-ar
export CFLAGS_aarch64_apple_ios="$IOSF" CXXFLAGS_aarch64_apple_ios="$IOSF"
export CARGO_TARGET_AARCH64_APPLE_IOS_LINKER=/home/claude/ruby/ioslink.sh
export RUSTC_BOOTSTRAP=1
