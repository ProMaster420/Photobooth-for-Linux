#!/bin/sh
# Installs Photobooth for Linux for the current user (no sudo needed).
#   ./install.sh               use the AppImage next to this script, or download it
#   ./install.sh FILE.AppImage install that file
#   ./install.sh --uninstall   remove the app (your photos and videos are kept)
set -eu
VERSION=0.1.0
APPID=io.github.promaster420.Photobooth
RELEASE=https://github.com/ProMaster420/photobooth-for-linux/releases/download/v$VERSION-beta
NAME=Photobooth_for_Linux-$VERSION-x86_64.AppImage
DATA=${XDG_DATA_HOME:-$HOME/.local/share}
APP=$HOME/.local/bin/Photobooth-for-Linux.AppImage
ENTRY=$DATA/applications/$APPID.desktop
ICON=$DATA/icons/hicolor/512x512/apps/$APPID.png

if [ "${1:-}" = --uninstall ]; then
    rm -f "$APP" "$ENTRY" "$ICON"
    echo "Photobooth for Linux removed. Your pictures in Photo Booth/ were kept."
    exit 0
fi
[ "$(uname -m)" = x86_64 ] || { echo "Only x86_64 is supported." >&2; exit 1; }

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
source=${1:-$(cd "$(dirname "$0")" && pwd)/$NAME}
if [ ! -f "$source" ]; then
    [ -z "${1:-}" ] || { echo "No such file: $1" >&2; exit 1; }
    echo "Downloading $NAME..."
    curl -fL --retry 3 -o "$tmp/$NAME" "$RELEASE/$NAME"
    curl -fL --retry 3 -o "$tmp/SHA256SUMS" "$RELEASE/SHA256SUMS"
    (cd "$tmp" && sha256sum -c SHA256SUMS)
    source=$tmp/$NAME
fi

mkdir -p "$(dirname "$APP")" "$(dirname "$ENTRY")" "$(dirname "$ICON")"
cp "$source" "$APP.new"
chmod +x "$APP.new"
mv "$APP.new" "$APP"
(cd "$tmp" && "$APP" --appimage-extract "usr/share/icons/hicolor/512x512/apps/$APPID.png" >/dev/null)
cp "$tmp/squashfs-root/usr/share/icons/hicolor/512x512/apps/$APPID.png" "$ICON"
cat > "$ENTRY" <<EOF
[Desktop Entry]
Type=Application
Name=Photobooth for Linux
Comment=Take photos, 4-up strips and videos with effects
Exec="$APP"
Icon=$APPID
Categories=AudioVideo;Video;Photography;
Terminal=false
StartupWMClass=$APPID
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$DATA/icons/hicolor" 2>/dev/null || true
command -v fusermount3 >/dev/null || command -v fusermount >/dev/null \
    || echo "Note: install FUSE (fuse3) so the AppImage can start."
echo "Installed. Open \"Photobooth for Linux\" from your apps."
