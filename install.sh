#!/bin/sh
# Builds and installs Photobooth for Linux for the current user (no sudo needed).
#   ./install.sh               build from this folder, install, and set up face tracking
#   ./install.sh --uninstall   remove the app (your photos and face data are kept)
set -eu
APPID=io.github.promaster420.Photobooth
ROOT=$(cd "$(dirname "$0")" && pwd)
DATA=${XDG_DATA_HOME:-$HOME/.local/share}
BIN=$HOME/.local/bin/photobooth
ENTRY=$DATA/applications/$APPID.desktop
ICON=$DATA/icons/hicolor/512x512/apps/$APPID.png
SINK=$DATA/gstreamer-1.0/plugins/libgstgtk4.so
SINK_MARK=$DATA/photobooth/installed-gtk4-sink.sha256

if [ "${1:-}" = --uninstall ]; then
    rm -f "$BIN" "$ENTRY" "$ICON"
    # The video plugin goes only if this script put it there and nothing has replaced it since.
    if [ -f "$SINK_MARK" ] && sha256sum -c "$SINK_MARK" >/dev/null 2>&1; then rm -f "$SINK"; fi
    rm -f "$SINK_MARK"
    echo "Photobooth for Linux removed. Your pictures and face tracking data were kept."
    exit 0
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "Cargo is not installed. Install Rust from https://rustup.rs and the build packages listed in README.md." >&2
    exit 1
fi

echo "Building Photobooth for Linux..."
(cd "$ROOT" && cargo build --release --locked)
BINARY=$ROOT/target/release/photobooth
[ -x "$BINARY" ] || { echo "Build did not make $BINARY." >&2; exit 1; }

# Ubuntu 24.04 has no gstreamer1.0-gtk4 package. Build the plugin for this user when it is missing.
if ! { command -v gst-inspect-1.0 >/dev/null 2>&1 && gst-inspect-1.0 gtk4paintablesink >/dev/null 2>&1; }; then
    echo "GStreamer GTK4 sink not found. Building the gst-plugin-gtk4 plugin..."
    sink_crate=$ROOT/build/tools/gtk4sink.crate
    sink_src=$ROOT/build/sink
    sink_target=$ROOT/build/sink/target
    mkdir -p "$ROOT/build/tools"
    sink_sum="a4cb890d0df1814d2f61ad7d5a4db8ec4fed0e2ac287af26d3c342be1dfae75b  $sink_crate"
    # Fetched again unless the checksum matches, so a broken download does not stick.
    echo "$sink_sum" | sha256sum -c >/dev/null 2>&1 || curl -fL --retry 3 -o "$sink_crate" \
        https://static.crates.io/crates/gst-plugin-gtk4/gst-plugin-gtk4-0.13.7.crate
    echo "$sink_sum" | sha256sum -c >/dev/null
    rm -rf "$sink_src" && mkdir -p "$sink_src"
    tar -xzf "$sink_crate" -C "$sink_src" --strip-components=1
    (cd "$sink_src" && CARGO_TARGET_DIR="$sink_target" cargo build --release --quiet)
    mkdir -p "$DATA/gstreamer-1.0/plugins"
    install -m 644 "$sink_target/release/libgstgtk4.so" "$SINK"
fi
# Remember a plugin built from this folder (now or by an earlier version), for --uninstall.
if cmp -s "$SINK" "$ROOT/build/sink/target/release/libgstgtk4.so"; then
    mkdir -p "$DATA/photobooth"
    sha256sum "$SINK" > "$SINK_MARK"
fi

mkdir -p "$(dirname "$BIN")" "$(dirname "$ENTRY")" "$(dirname "$ICON")"
install -m 755 "$BINARY" "$BIN"
install -m 644 "$ROOT/docs/logo.png" "$ICON"
cat > "$ENTRY" <<EOF
[Desktop Entry]
Type=Application
Name=Photobooth for Linux
Comment=Take photos, 4-up strips and videos with effects
Exec="$BIN"
Icon=$APPID
Categories=AudioVideo;Video;Photography;
Terminal=false
StartupWMClass=$APPID
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA/applications" 2>/dev/null || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -qtf "$DATA/icons/hicolor" 2>/dev/null || true
case ":${PATH:-}:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "Note: add $HOME/.local/bin to your PATH to run \"photobooth\" in a terminal." ;;
esac
# Face tracking: run the setup now, unless a working one is already there.
FACE=$DATA/photobooth
model_ok() {
    echo "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff  $FACE/face_landmarker.task" |
        sha256sum -c >/dev/null 2>&1
}
face_error() { "$FACE/venv/bin/python" -I -c 'import mediapipe' 2>&1; }
face_ready() { face_error >/dev/null && model_ok; }
face_failed=
if face_ready; then
    echo "Face tracking is already set up."
else
    case $(face_error || true) in
        *"cannot open shared object file"*)
            face_failed=1 ;; # a system library is missing; downloading it all again would not help
        *)
            echo "Setting up face tracking (downloads MediaPipe and the face model)..."
            if ! sh "$ROOT/setup-face-tracking.sh" || ! face_ready; then face_failed=1; fi ;;
    esac
fi

echo "Installed. Open \"Photobooth for Linux\" from your apps, or run: $BIN"
if [ -n "$face_failed" ]; then
    echo "Face tracking could not be set up, so face effects are not available yet." >&2
    case $(face_error || true) in
        *"cannot open shared object file"*)
            echo "A system library is missing: $(face_error | tail -n 1)" >&2
            echo "Install it, then run this script again." >&2 ;;
        *)
            echo "Check your internet connection and that Python 3 (with venv) and curl are installed," >&2
            echo "then run this script again." >&2 ;;
    esac
fi
