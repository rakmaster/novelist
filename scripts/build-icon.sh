#!/usr/bin/env bash
# Redraw the app icon and compile it into assets/icon/, which is checked in so
# the release build does not need Xcode. Needs Xcode 26 (actool) and Swift.
#   assets/icon/Wordmill.icon   Icon Composer document; open it to tune the glass
#   assets/icon/Assets.car      the compiled icon, for macOS 26 and later
#   assets/icon/Wordmill.icns   the flat icon, for older macOS
# Pass --keep to compile the existing Wordmill.icon after editing it in Icon
# Composer, instead of redrawing it.
set -euo pipefail
cd "$(dirname "$0")/.."

out=assets/icon
work=$(mktemp -d)
python3 scripts/icon/make_icon.py "$work"
if [[ "${1:-}" != --keep ]]; then
  rm -rf "$out/Wordmill.icon"
  cp -R "$work/Wordmill.icon" "$out/"
fi

# Flat .icns from flat.svg, drawn by AppKit.
swiftc -O scripts/icon/render.swift -o "$work/render"
iconset="$work/Wordmill.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  "$work/render" "$work/flat.svg" "$iconset/icon_${s}x${s}.png" $s
  "$work/render" "$work/flat.svg" "$iconset/icon_${s}x${s}@2x.png" $((s * 2))
done
iconutil -c icns "$iconset" -o "$out/Wordmill.icns"

# Glass icon. actool also writes its own .icns; the flat one above is used instead.
mkdir -p "$work/car"
xcrun actool "$out/Wordmill.icon" --compile "$work/car" --app-icon Wordmill \
  --platform macosx --target-device mac --minimum-deployment-target 11.0 \
  --output-partial-info-plist "$work/partial.plist" --errors --warnings >/dev/null
cp "$work/car/Assets.car" "$out/Assets.car"
ls -l "$out"
