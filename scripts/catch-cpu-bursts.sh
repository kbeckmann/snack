#!/bin/sh
# Watch a running Snack and capture a `sample` profile whenever it burns CPU.
#
#   scripts/catch-cpu-bursts.sh [threshold-percent] [out-dir]
#
# Every 2 s it compares Snack's cumulative CPU time; when the last interval
# exceeded the threshold (default 30%), it samples the process for 3 s and
# writes the full report plus a one-line summary of the hottest frames.
# `ps` %CPU is a decaying average and lags reality; cumulative time does not.
threshold=${1:-30}
out=${2:-"$HOME/Library/Logs/snack-energy"}
mkdir -p "$out"
summary="$out/bursts.log"
captures=0

cpu_seconds() {
    # TIME is [[dd-]hh:]mm:ss.cc
    ps -o time= -p "$1" 2>/dev/null | awk -F'[-:]' '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'
}

echo "$(date '+%F %T') watching (threshold ${threshold}%)" >> "$summary"
while [ "$captures" -lt 100 ]; do
    pid=$(pgrep -x snack | head -1)
    if [ -z "$pid" ]; then sleep 10; continue; fi
    before=$(cpu_seconds "$pid"); sleep 2; after=$(cpu_seconds "$pid")
    [ -z "$before" ] || [ -z "$after" ] && continue
    percent=$(echo "$before $after" | awk '{ printf "%d", ($2 - $1) * 50 }')
    [ "$percent" -lt "$threshold" ] && continue
    stamp=$(date '+%Y%m%d-%H%M%S')
    report="$out/sample-$stamp.txt"
    sample "$pid" 3 -file "$report" >/dev/null 2>&1
    captures=$((captures + 1))
    hot=$(sed -n '/Sort by top of stack/,/^$/p' "$report" | sed -n '2,6p' | sed 's/  */ /g' | tr '\n' '|')
    echo "$(date '+%F %T') pid=$pid cpu=${percent}% report=$report top:$hot" >> "$summary"
done
