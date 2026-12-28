#!/bin/sh
# Test the parts of the app that need no phone, on this computer, with the real
# engine. Needs no emulator and no account. `sh android/test.sh bridge` tests
# only the JNI layer and needs just Rust and a JDK, no Android tools.
set -eu
cd "$(dirname "$0")/.."
OUT="$PWD/.tmp/android-test"
rm -rf "$OUT"
mkdir -p "$OUT/home" "$OUT/run" "$OUT/logic" "$OUT/classes"
# The one inside Android Studio has no jni.h.
JDK="${JDK:-$(/usr/libexec/java_home)}"
LIBRARY="$OUT/libsnack.dylib"

cargo rustc --offline --locked -j "${JOBS:-6}" --lib --no-default-features --features mobile --target-dir target/mobile --crate-type staticlib
cc -std=c11 -Wall -Wextra -Werror -g -fvisibility=hidden -Iinclude -I"$JDK/include" -I"$JDK/include/darwin" \
  -dynamiclib android/core/src/main/c/bridge.c target/mobile/debug/libsnack.a -liconv -framework CoreFoundation -o "$LIBRARY"

echo "== JNI layer, with the JVM's own checks"
"$JDK/bin/javac" -Xlint:all,-restricted -Werror -d "$OUT/classes" android/core/src/main/java/org/snack/snack/engine/Native.java \
  android/core/src/test/java/org/snack/snack/engine/BridgeTest.java
HOME="$OUT/home" "$JDK/bin/java" -Xcheck:jni --enable-native-access=ALL-UNNAMED -cp "$OUT/classes" \
  org.snack.snack.engine.BridgeTest "$LIBRARY" "$OUT/run" > "$OUT/bridge.txt" 2>&1 || { tail -40 "$OUT/bridge.txt"; exit 1; }
cat "$OUT/bridge.txt"
# The checks only warn.
if grep -qiE "WARNING|FATAL" "$OUT/bridge.txt"; then echo "The JVM found mistakes in the JNI layer"; exit 1; fi
[ "${1:-}" != bridge ] || exit 0

echo "== The app's logic"
STUDIO="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
if [ -z "${JAVA_HOME:-}" ] && [ -d "$STUDIO" ]; then export JAVA_HOME="$STUDIO"; fi
(cd android && ./gradlew --console=plain -q :core:testClasspath) > "$OUT/classpath.txt"
CLASSES=$(sed -n 's/^CLASSPATH=//p' "$OUT/classpath.txt")
HOME="$OUT/home" "$JDK/bin/java" -Xcheck:jni --enable-native-access=ALL-UNNAMED -cp "$CLASSES" \
  org.snack.snack.LogicTestKt "$LIBRARY" "$OUT/logic"
