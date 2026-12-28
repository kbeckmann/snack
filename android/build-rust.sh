#!/bin/sh
# Build the engine and the JNI layer into one library for the phone. Gradle
# runs this; it also works by hand: sh android/build-rust.sh <output folder>
set -eu
cd "$(dirname "$0")/.."
OUT="${1:-$PWD/android/build/engine}"
SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
NDK="${ANDROID_NDK_HOME:-$SDK/ndk/${NDK_VERSION:-30.0.16248370}}"
API="${MIN_SDK:-30}"
TARGET=aarch64-linux-android

# Android Studio does not read the shell's profile. Rustup lives in one of these.
PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
export PATH
fail() { echo "error: $1" >&2; exit 1; }
command -v cargo > /dev/null || fail "cargo is missing; install Rust from https://rustup.rs"
[ -d "$(rustc --print sysroot)/lib/rustlib/$TARGET" ] || fail "Rust cannot build for $TARGET yet; run: rustup target add $TARGET"
TOOLS=$(echo "$NDK"/toolchains/llvm/prebuilt/*/bin)
CLANG="$TOOLS/$TARGET$API-clang"
[ -x "$CLANG" ] || fail "the NDK is missing in $NDK"

# No paths of this computer in the library.
FLAGS="--remap-path-prefix=$PWD=snack --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$(rustc --print sysroot)=rust"
CC_aarch64_linux_android="$CLANG" AR_aarch64_linux_android="$TOOLS/llvm-ar" CFLAGS_aarch64_linux_android="-ffile-prefix-map=$PWD=snack -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=cargo" \
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CLANG" CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="$FLAGS" CARGO_TERM_COLOR=never \
  cargo rustc --locked --release --lib --no-default-features --features mobile --crate-type staticlib \
  --target "$TARGET" --target-dir target/mobile -j "${CARGO_BUILD_JOBS:-6}"

# Only JNI_OnLoad can be seen from outside; it registers the rest.
mkdir -p "$OUT/arm64-v8a"
WORK="$PWD/target/mobile/$TARGET/release"
echo '{ global: JNI_OnLoad; local: *; };' > "$WORK/exports.map"
"$CLANG" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -fvisibility=hidden -fstack-protector-strong -D_FORTIFY_SOURCE=2 -Iinclude -shared \
  android/core/src/main/c/bridge.c "$WORK/libsnack.a" -o "$WORK/libsnack-app.so" \
  -Wl,-soname,libsnack.so -Wl,--version-script="$WORK/exports.map" -Wl,--gc-sections -Wl,--as-needed -Wl,--no-undefined -Wl,-z,relro -Wl,-z,now \
  -Wl,-z,max-page-size=16384 -ldl -lm
"$TOOLS/llvm-strip" --strip-unneeded -o "$OUT/arm64-v8a/libsnack.so" "$WORK/libsnack-app.so"
