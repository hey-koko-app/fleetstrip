#!/bin/bash
# Builds target/release/FleetStrip.app.
#
#   scripts/bundle-macos.sh                  ad-hoc signed, for this Mac
#   SIGN_IDENTITY="Developer ID Application: …" scripts/bundle-macos.sh
#                                            signed for distribution (notarize afterwards)
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
app=target/release/FleetStrip.app
iconset=target/FleetStrip.iconset

cargo build --release
rm -rf "$app" "$iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/fleetstrip "$app/Contents/MacOS/fleetstrip"
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

cargo run --release --quiet --example make-icon -- "$iconset"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/FleetStrip.icns"
rm -rf "$iconset"

if [ -n "${SIGN_IDENTITY:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$app"
else
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"
echo "$app ($version)"
