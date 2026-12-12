#!/usr/bin/env bash
# Builds target/release/eay-sweep.app so macOS treats eay-sweep as its own app:
# it can be added under Privacy & Security > Full Disk Access, and the Finder
# automation prompt (Empty Trash) is attributed to it instead of the terminal.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build --release -p sweep-desktop
version=$(cargo pkgid -p sweep-desktop | sed 's/.*[#@]//')
app=target/release/eay-sweep.app

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/eay-sweep "$app/Contents/MacOS/eay-sweep"
cp assets/eay-sweep.icns "$app/Contents/Resources/eay-sweep.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>eay-sweep</string>
  <key>CFBundleIdentifier</key><string>com.eaycorp.eay-sweep</string>
  <key>CFBundleName</key><string>eay-sweep</string>
  <key>CFBundleDisplayName</key><string>eay-sweep</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>eay-sweep</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppleEventsUsageDescription</key><string>eay-sweep asks Finder to empty the Trash.</string>
</dict>
</plist>
PLIST

# Ad-hoc signature. shortcut: privacy grants are tied to the signature, so macOS may ask
# again after a rebuild; sign with a Developer ID once the app is distributed.
# Ad-hoc by default. macOS ties a Full Disk Access grant to the signature, and an ad-hoc
# signature changes on every build; sign with a real identity to keep the grant, e.g.
#   SIGN_IDENTITY="Apple Development: Name (TEAMID)" ./scripts/bundle-macos.sh
# (list them with: security find-identity -v -p codesigning)
codesign --force --sign "${SIGN_IDENTITY:--}" "$app"
echo "$app"
