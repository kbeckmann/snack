#!/bin/sh
# Make the app icon from icon/snack.svg. iOS rounds the corners itself and
# wants no transparency, so the picture fills the square.
set -eu
cd "$(dirname "$0")/.."
work="$PWD/.tmp/icon"
mkdir -p "$work"
sed 's/ rx="230"//' icon/snack.svg > "$work/icon.svg"
qlmanage -t -s 1024 -o "$work" "$work/icon.svg" > /dev/null
# JPEG has no transparency; going through it drops the channel.
sips -s format jpeg -s formatOptions 100 "$work/icon.svg.png" --out "$work/icon.jpg" > /dev/null
sips -s format png "$work/icon.jpg" --out ios/Snack/Assets.xcassets/AppIcon.appiconset/icon.png > /dev/null
