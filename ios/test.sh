#!/bin/sh
# Test the parts of the app that need no screen, on this Mac, with the real
# engine. Needs no phone, simulator or account.
set -eu
cd "$(dirname "$0")/.."
OUT="$PWD/.tmp/ios-test"
rm -rf "$OUT"
mkdir -p "$OUT/home" "$OUT/run"
cargo rustc --locked -j "${JOBS:-6}" --lib --no-default-features --features mobile --target-dir target/mobile --crate-type staticlib
swiftc -swift-version 5 -strict-concurrency=complete -sanitize=thread -g -module-cache-path "$OUT/modules" \
  -import-objc-header include/snack.h -o "$OUT/test" \
  ios/Snack/Engine/*.swift ios/Snack/Panels/PanelLayout.swift ios/Snack/Chat/ScrollMath.swift ios/Tests/main.swift \
  target/mobile/debug/libsnack.a -liconv
HOME="$OUT/home" "$OUT/test" "$OUT/run"
