#!/bin/bash
# Build a local Apple silicon preview. Distribution signing is a separate step.
set -euo pipefail
binary=${1:?Pass the compiled Rustidian executable}
bundle=${2:?Pass a new Rustidian.app path}
version=$("$binary" --version | awk '$1 == "Rustidian" { print $2 }')
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
mkdir "$bundle"
contents="$bundle/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "$binary" "$contents/MacOS/rustidian"
swiftc -O src/macos_picker.swift -o "$contents/MacOS/rustidian-picker"
codesign --force --sign - "$contents/MacOS/rustidian-picker"
cp -R demo-vault "$contents/Resources/"
cp LICENSE THIRD_PARTY_NOTICES.txt "$contents/Resources/"
cp assets/fonts/LICENSE* "$contents/Resources/"
icons=$(mktemp -d)
trap 'rm -rf "$icons"' EXIT
mkdir "$icons/Rustidian.iconset"
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        suffix=""
        if [[ $scale == 2 ]]; then suffix="@2x"; fi
        sips -z "$((size*scale))" "$((size*scale))" assets/brand/rustidian.png \
            --out "$icons/Rustidian.iconset/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icons/Rustidian.iconset" -o "$contents/Resources/Rustidian.icns"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Rustidian</string>
  <key>CFBundleIdentifier</key><string>com.masihmoafi.rustidian</string>
  <key>CFBundleExecutable</key><string>rustidian</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>Rustidian</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>com.masihmoafi.rustidian.link</string>
      <key>CFBundleURLSchemes</key>
      <array>
        <string>rustidian</string>
        <string>obsidian</string>
      </array>
    </dict>
  </array>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
