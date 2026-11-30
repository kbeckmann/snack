#!/bin/sh
# Sample a running Snack every 1 ms while you reproduce a problem (e.g. Cmd-Tab
# many times), then draw flamegraphs of the main thread and of all threads.
#
#   scripts/profile-activation.sh [seconds] [out-dir]
#
# Start Snack first; for readable Rust frames build the profiling profile:
#   cargo build --profile profiling
#   RUST_LOG=snack::activation=debug,info ./target/profiling/snack 2>&1 | tee .tmp/activation.log
set -e
secs=${1:-20}
out=${2:-.tmp/profile}
pid=$(pgrep -x snack | head -1)
[ -n "$pid" ] || { echo "Snack is not running"; exit 1; }
mkdir -p "$out"
stamp=$(date '+%Y%m%d-%H%M%S')
report="$out/sample-$stamp.txt"
echo "Sampling Snack (pid $pid) every 1 ms for $secs s. Cmd-Tab now."
sample "$pid" "$secs" 1 -mayDie -file "$report" >/dev/null
dir=$(dirname "$0")
echo "== main thread"
python3 "$dir/flamegraph.py" "$report" --thread main
echo "== all threads"
python3 "$dir/flamegraph.py" "$report" --thread all | tail -1
