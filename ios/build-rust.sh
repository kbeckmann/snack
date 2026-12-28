#!/bin/sh
# Build the engine for the phone. Xcode runs this before it links the app;
# it also works by hand: sh ios/build-rust.sh
set -eu
cd "$(dirname "$0")/.."

platform="${PLATFORM_NAME:-iphoneos}"
case "$platform" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "error: the engine is not built for $platform" >&2; exit 1 ;;
esac
minimum="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"

# Xcode does not read the shell's profile. Rustup lives in one of these.
PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"
export PATH
command -v cargo > /dev/null || { echo "error: cargo is missing; install Rust from https://rustup.rs" >&2; exit 1; }
sysroot="$(rustc --print sysroot)"
if [ ! -d "$sysroot/lib/rustlib/$target" ]; then
  echo "error: Rust cannot build for $target yet; run: rustup target add $target" >&2
  exit 1
fi

# Xcode's settings are for the phone, but cargo also builds tools that run on
# this Mac, so it gets a clean environment.
exec env -i HOME="$HOME" PATH="$PATH" USER="${USER:-}" TMPDIR="${TMPDIR:-/tmp}" DEVELOPER_DIR="${DEVELOPER_DIR:-$(xcode-select -p)}" \
  IPHONEOS_DEPLOYMENT_TARGET="$minimum" CARGO_TERM_COLOR=never ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} \
  cargo rustc --locked --release --lib --no-default-features --features mobile --crate-type staticlib \
  --target "$target" --target-dir target/mobile ${CARGO_BUILD_JOBS:+-j "$CARGO_BUILD_JOBS"}
