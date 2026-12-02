#!/bin/bash
set -euo pipefail
version="$1"
out="$2"
angle="$3"
root="$(cd "$(dirname "$0")/.." && pwd)"
work="$(mktemp -d)"
app="$work/dmg/AppEmulon.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/licenses"
cp "$root/target/release/appemulon" "$root/target/release/appemulon-launcher" "$app/Contents/MacOS/"
cp -a "$angle"/*.dylib "$app/Contents/MacOS/"
cp "$root/README.md" "$root/LICENSE" "$app/Contents/Resources/"
cp "$root/third_party/unicorn-engine-sys/COPYING" "$app/Contents/Resources/licenses/Unicorn-COPYING.txt"
cp "$root"/crates/appemulon/assets/OFL-*.txt "$app/Contents/Resources/licenses/"
sed "s/@VERSION@/$version/g" "$root/packaging/Info.plist" > "$app/Contents/Info.plist"
icon="$work/AppEmulon.iconset"
mkdir -p "$icon"
src="$root/crates/appemulon/assets/appemulon-icon-256.png"
for s in 16 32 128 256 512; do
  sips -z "$s" "$s" "$src" --out "$icon/icon_${s}x${s}.png" > /dev/null
  d=$((s * 2))
  sips -z "$d" "$d" "$src" --out "$icon/icon_${s}x${s}@2x.png" > /dev/null
done
iconutil -c icns "$icon" -o "$app/Contents/Resources/AppEmulon.icns"
otool -L "$app/Contents/MacOS"/*.dylib "$app/Contents/MacOS/appemulon"
codesign --force --deep --sign - "$app"
ln -s /Applications "$work/dmg/Applications"
mkdir -p "$(dirname "$out")"
hdiutil create -volname AppEmulon -srcfolder "$work/dmg" -ov -format UDZO "$out"
