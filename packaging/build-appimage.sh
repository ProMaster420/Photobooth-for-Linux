#!/bin/bash
# Builds dist/Photobooth_for_Linux-<version>-x86_64.AppImage with face tracking included.
# Run on Ubuntu 24.04 with the packages listed under "Building" in README.md.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
APPID=io.github.promaster420.Photobooth
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
TOOLS=${TOOLS:-$ROOT/build/tools}
APPDIR=$ROOT/build/AppDir
CARGO=${CARGO:-cargo}
TARGET=${CARGO_TARGET_DIR:-$ROOT/target}
SYS=/usr/lib/x86_64-linux-gnu
PY_TAG=20261215 PY_VERSION=3.12.16 SINK_VERSION=0.13.7
MODEL_SHA=64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff

# Every download is a fixed version with a known checksum. It is saved under a temporary name
# first, so an interrupted download is fetched again instead of being used.
fetch() { # name url sha256
    echo "$3  $TOOLS/$1" | sha256sum -c --status 2>/dev/null && return
    curl -fL --retry 3 -o "$TOOLS/$1.part" "$2"
    echo "$3  $TOOLS/$1.part" | sha256sum -c --quiet
    mv "$TOOLS/$1.part" "$TOOLS/$1"
}
mkdir -p "$TOOLS" dist
fetch python.tar.gz "https://github.com/astral-sh/python-build-standalone/releases/download/$PY_TAG/cpython-$PY_VERSION+$PY_TAG-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz" \
    482ab7e324d42b0701f9ae88a8a86e9591b84a9a89d69e91d760796474609aad
fetch linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
fetch linuxdeploy-plugin-gtk.sh https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/87d45fbe85bfcb31d885c4c66baba34b26443997/linuxdeploy-plugin-gtk.sh \
    2e5ca25dd35816e963f37f4e98479c928eea841dc75aed1314cb6cccee136207
fetch appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch runtime-x86_64 https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
fetch face_landmarker.task https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task \
    "$MODEL_SHA"
fetch gtk4sink.crate "https://static.crates.io/crates/gst-plugin-gtk4/gst-plugin-gtk4-$SINK_VERSION.crate" \
    a4cb890d0df1814d2f61ad7d5a4db8ec4fed0e2ac287af26d3c342be1dfae75b
chmod +x "$TOOLS/linuxdeploy" "$TOOLS/appimagetool" "$TOOLS/linuxdeploy-plugin-gtk.sh"

"$CARGO" build --release --locked
rm -rf "$APPDIR" && mkdir -p "$ROOT/build/sink"
tar -xzf "$TOOLS/gtk4sink.crate" -C "$ROOT/build/sink" --strip-components=1
(cd "$ROOT/build/sink" && CARGO_TARGET_DIR="$ROOT/build/sink/target" "$CARGO" build --release --quiet)

mkdir -p "$APPDIR"/usr/{bin,lib/gstreamer-1.0,share/photobooth/venv/bin}
cp "$TARGET/release/photobooth" "$(command -v gst-launch-1.0)" "$APPDIR/usr/bin/"
for p in coreelements videotestsrc audiotestsrc videoconvertscale videofilter videocrop video4linux2 pipewire \
         jpeg png opengl cairo isomp4 matroska vpx opus audioconvert audioresample autodetect pulseaudio alsa \
         x264 x265 openh264 videoparsersbad audioparsers libav inter playback typefindfunctions app va nvcodec voaacenc; do
  cp "$SYS/gstreamer-1.0/libgst$p.so" "$APPDIR/usr/lib/gstreamer-1.0/"
done
cp "$ROOT/build/sink/target/release/libgstgtk4.so" "$APPDIR/usr/lib/gstreamer-1.0/"
cp "$SYS/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" "$APPDIR/usr/lib/"

cat > "$ROOT/build/$APPID.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Photobooth for Linux
Comment=Take photos, 4-up strips and videos with effects
Exec=photobooth
Icon=$APPID
Categories=AudioVideo;Video;Photography;
Terminal=false
StartupWMClass=$APPID
EOF
cp docs/logo.png "$ROOT/build/$APPID.png"

export APPIMAGE_EXTRACT_AND_RUN=1 DEPLOY_GTK_VERSION=4 NO_STRIP=1
export PATH="$TOOLS:$PATH" LD_LIBRARY_PATH="$APPDIR/usr/lib"
# Libraries that must match the running system stay outside the bundle.
"$TOOLS/linuxdeploy" --appdir "$APPDIR" --plugin gtk \
  --executable "$APPDIR/usr/bin/photobooth" --executable "$APPDIR/usr/bin/gst-launch-1.0" \
  --executable "$APPDIR/usr/lib/gst-plugin-scanner" --deploy-deps-only "$APPDIR/usr/lib/gstreamer-1.0" \
  --desktop-file "$ROOT/build/$APPID.desktop" --icon-file "$ROOT/build/$APPID.png" \
  --exclude-library 'libpipewire*' --exclude-library 'libpulse*' --exclude-library 'libva*' \
  --exclude-library 'libwayland*'
unset LD_LIBRARY_PATH
# These must match the system's drivers and servers, and some are pulled in despite the exclude list.
rm -f "$APPDIR"/usr/lib/libva*.so* "$APPDIR"/usr/lib/libpulse*.so* "$APPDIR"/usr/lib/libwayland*.so*
# Keep native Wayland and let the app pick its own light or dark look.
sed -i '/GDK_BACKEND/d; /GTK_THEME/d' "$APPDIR"/apprun-hooks/*gtk*.sh

# Face tracking: a private Python with MediaPipe, plus Google's face model.
tar -xzf "$TOOLS/python.tar.gz" -C "$APPDIR/usr"
PY="$APPDIR/usr/python/bin/python3"
"$PY" -m pip install --quiet --no-deps --no-compile -r packaging/requirements.txt
SITE="$APPDIR/usr/python/lib/python3.12/site-packages"
rm -rf "$SITE"/pip "$SITE"/pip-* "$APPDIR"/usr/python/include "$APPDIR"/usr/python/share
find "$APPDIR/usr/python" -depth -type d \( -name tests -o -name __pycache__ -o -name test \) -exec rm -rf {} +
ln -s ../../../../python/bin/python3 "$APPDIR/usr/share/photobooth/venv/bin/python"
cp "$TOOLS/face_landmarker.task" "$APPDIR/usr/share/photobooth/"
cp THIRD-PARTY.md "$APPDIR/usr/share/photobooth/"

cat > "$APPDIR/apprun-hooks/photobooth.sh" <<'EOF'
export GST_PLUGIN_SYSTEM_PATH_1_0="$APPDIR/usr/lib/gstreamer-1.0"
export GST_PLUGIN_PATH_1_0=""
export GST_PLUGIN_SCANNER="$APPDIR/usr/lib/gst-plugin-scanner"
export GST_REGISTRY_1_0="${XDG_CACHE_HOME:-$HOME/.cache}/photobooth/gst-registry.bin"
export PHOTOBOOTH_DATA="$APPDIR/usr/share/photobooth"
export PATH="$APPDIR/usr/bin:$PATH"
export PYTHONNOUSERSITE=1
export PYTHONDONTWRITEBYTECODE=1
# Read cursor theme, size and fonts from the desktop through its portal: the bundled GLib cannot load
# the host's settings module, so without this the cursor falls back to a default one.
export GDK_DEBUG="${GDK_DEBUG:+$GDK_DEBUG,}portals"
unset PYTHONPATH PYTHONHOME
EOF
# AppRun only sources the hooks it knows about, so add ours.
grep -q photobooth.sh "$APPDIR/AppRun" || sed -i '/^exec /i source "$this_dir"/apprun-hooks/photobooth.sh' "$APPDIR/AppRun"

# appimagetool packs the folder as it is; running linuxdeploy again would re-add excluded libraries.
rm -f "$APPDIR"/usr/lib/libva*.so* "$APPDIR"/usr/lib/libpulse*.so* "$APPDIR"/usr/lib/libwayland*.so*
ARCH=x86_64 "$TOOLS/appimagetool" --runtime-file "$TOOLS/runtime-x86_64" "$APPDIR" "dist/Photobooth_for_Linux-$VERSION-x86_64.AppImage"
(cd dist && sha256sum ./*.AppImage > SHA256SUMS)
ls -lh dist
