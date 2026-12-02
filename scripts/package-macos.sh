#!/usr/bin/env bash
# Build a universal (Apple silicon + Intel) Wordmill.app and zip it as
# dist/Wordmill-<version>-macos.zip. Runs locally or in the release workflow.
# The app is not code-signed, so macOS asks for confirmation the first time
# it is opened (right-click > Open).
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets=(aarch64-apple-darwin x86_64-apple-darwin)
target_dir=$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')

rustup target add "${targets[@]}" >/dev/null
for t in "${targets[@]}"; do
  cargo build --release --locked --target "$t"
done

app=dist/Wordmill.app
rm -rf dist && mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/Wordmill" \
  "$target_dir/aarch64-apple-darwin/release/Wordmill" \
  "$target_dir/x86_64-apple-darwin/release/Wordmill"

# App icon from the splash artwork.
iconset=$(mktemp -d)/Wordmill.iconset
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/splash.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/splash.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Wordmill.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Wordmill</string>
  <key>CFBundleDisplayName</key><string>Wordmill</string>
  <key>CFBundleIdentifier</key><string>com.github.rakmaster.wordmill</string>
  <key>CFBundleExecutable</key><string>Wordmill</string>
  <key>CFBundleIconFile</key><string>Wordmill</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Wordmill book</string>
      <key>CFBundleTypeExtensions</key><array><string>novel</string></array>
      <key>CFBundleTypeRole</key><string>Editor</string>
    </dict>
  </array>
</dict>
</plist>
PLIST

zip="dist/Wordmill-${version}-macos.zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
