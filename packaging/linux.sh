#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
root=$(mktemp -d)
mkdir -p dist "$root/DEBIAN" "$root/usr/share/applications"
install -Dm755 target/release/hover "$root/usr/bin/hover"
install -Dm644 docs/logo.png "$root/usr/share/icons/hicolor/128x128/apps/hover.png"
cat > "$root/DEBIAN/control" <<'EOF'
Package: hover-spotify-remote
Version: 0.1.0
Architecture: amd64
Maintainer: MaxenceBoucquez <94040730+MaxenceBoucquez@users.noreply.github.com>
Depends: libc6 (>= 2.35), libgcc-s1, libdbus-1-3, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libxcb1, libxrandr2, libxi6, libxcursor1, libgl1, libegl1, libwayland-client0, libfontconfig1, xdg-utils
Recommends: gnome-keyring
Description: Hover floating remote for Spotify Connect
EOF
cat > "$root/usr/share/applications/hover.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Hover
Exec=/usr/bin/hover
Icon=hover
Terminal=false
Categories=AudioVideo;Audio;
EOF
pkg=dist/Hover-Linux-amd64.deb
dpkg-deb --root-owner-group --build "$root" "$pkg"
dpkg-deb --info "$pkg"
dpkg-deb --contents "$pkg"
