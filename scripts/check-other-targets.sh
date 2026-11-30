#!/bin/sh
# Type-check Snack for Linux and Windows from macOS:
#   rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-msvc
#   sh scripts/check-other-targets.sh
# `cargo check` never links, so the C parts of dependencies (ring, SQLite)
# are "compiled" by stand-ins that write empty objects and archives.
set -e
cd "$(dirname "$0")/.."
tools="target/check-tools"; mkdir -p "$tools"
cat > "$tools/cc" <<'CC'
#!/bin/sh
out=""; pre=0; src=""; prev=""
for a in "$@"; do
  case "$prev" in -o) out="$a";; esac
  case "$a" in -E) pre=1;; /Fo*|-Fo*) out="${a#?Fo}";; *.c|*.S|*.s|*.cc) src="$a";; esac
  prev="$a"
done
if [ $pre = 1 ]; then exec clang -E -x c "$src"; fi
[ -n "$out" ] && exec clang --target=x86_64-unknown-linux-gnu -c -x c /dev/null -o "$out"
exit 0
CC
cat > "$tools/ar" <<'AR'
#!/bin/sh
# lib.exe style (-out:FILE objects) for MSVC targets; plain ar otherwise.
out=""; objs=""
for a in "$@"; do
  case "$a" in /OUT:*|-OUT:*|-out:*|/out:*) out="${a#?[Oo][Uu][Tt]:}";; *.o|*.obj) objs="$objs $a";; esac
done
# No symbol index: the objects are not Mach-O, and nothing is linked.
case "$1" in s) exit 0;; esac
if [ -z "$out" ]; then op=$(printf %s "$1" | tr -d s)S; shift; exec /usr/bin/ar "$op" "$@"; fi
rm -f "$out"; exec /usr/bin/ar rcS "$out" $objs
AR
chmod +x "$tools/cc" "$tools/ar"
for target in x86_64-unknown-linux-gnu x86_64-pc-windows-msvc; do
  var=$(echo "$target" | tr '-' '_')
  echo "== $target"
  env "CC_$var=$PWD/$tools/cc" "AR_$var=$PWD/$tools/ar" cargo check --locked --target "$target" --all-targets
done
