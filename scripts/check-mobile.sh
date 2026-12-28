#!/bin/sh
# Check the engine for phone apps on this computer: its unit tests, then the C
# interface from a small C program, with Clang's address and thread checkers.
# Needs no phone, simulator or account. Everything stays in .tmp/ and target/.
#
#   sh scripts/check-mobile.sh
set -eu
cd "$(dirname "$0")/.."
FEATURES="--no-default-features --features mobile"
JOBS="${JOBS:-6}"
OUT="$PWD/.tmp/mobile"
rm -rf "$OUT"
mkdir -p "$OUT/home"

# shellcheck disable=SC2086
cargo test --offline --locked -j "$JOBS" --lib $FEATURES --target-dir target/mobile
# shellcheck disable=SC2086
LIBS=$(cargo rustc --offline --locked -j "$JOBS" --lib $FEATURES --target-dir target/mobile --crate-type staticlib \
  -- --print native-static-libs 2>&1 | sed -n 's/^note: native-static-libs: //p' | tail -1)
[ -n "$LIBS" ] || LIBS="-liconv -lSystem -lc -lm"
# The system library is linked anyway, and naming it twice warns.
LIBS=$(printf "%s" "$LIBS" | sed "s/-lSystem//g")

for checker in address,undefined thread; do
  # shellcheck disable=SC2086
  cc -std=c11 -Wall -Wextra -Werror -g -fsanitize="$checker" -Iinclude tests/mobile/bridge.c \
    target/mobile/debug/libsnack.a $LIBS -o "$OUT/bridge"
  mkdir -p "$OUT/$checker"
  echo "== C interface with -fsanitize=$checker"
  HOME="$OUT/home" "$OUT/bridge" "$OUT/$checker"
done
