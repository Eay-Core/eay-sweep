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

# Pass SIGN_IDENTITY (e.g. "Developer ID Application: ...") to sign with hardened runtime and
# a secure timestamp, as Apple notarization needs. Without it a local build is signed with an
# "Apple Development" certificate if there is one, else ad-hoc. macOS ties Full Disk Access to
# the exact build when it is signed ad-hoc, so every rebuild loses it while Settings shows it on.
identity="${SIGN_IDENTITY:--}"
if [ "$identity" != "-" ]; then
  codesign --force --deep --options runtime --timestamp --sign "$identity" "$app"
  codesign --verify --strict --verbose=2 "$app"
else
  dev=$(security find-identity -v -p codesigning | awk '/Apple Development/ {print $2}' | sort | head -1)
  codesign --force --sign "${dev:--}" "$app"
fi
echo "$app"
