#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(mktemp -d)
app="$root/Hover.app"
mkdir -p dist "$app/Contents/MacOS" "$app/Contents/Resources" "$root/Hover.iconset"
install -m755 target/release/hover "$app/Contents/MacOS/Hover"
for n in 16 32 128 256 512; do
  for scale in 1 2; do
    suffix=""
    if [[ $scale == 2 ]]; then suffix=@2x; fi
    sips -z "$((n*scale))" "$((n*scale))" packaging/Assets/Icon310.png --out "$root/Hover.iconset/icon_${n}x${n}${suffix}.png" >/dev/null
  done
done
iconutil -c icns "$root/Hover.iconset" -o "$app/Contents/Resources/Hover.icns"
cat > "$app/Contents/Info.plist" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Hover</string>
<key>CFBundleName</key><string>Hover</string>
<key>CFBundleIdentifier</key><string>com.maxenceboucquez.hover</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>Hover.icns</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
pkg="dist/Hover-macOS-$(uname -m).pkg"
pkgbuild --component "$app" --install-location /Applications --identifier com.maxenceboucquez.hover --version 0.1.0 "$pkg"
pkgutil --payload-files "$pkg" | grep 'Contents/MacOS/Hover'
