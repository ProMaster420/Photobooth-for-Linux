#!/bin/sh
# Installs MediaPipe in a private virtualenv and downloads Google's face model.
set -e
here=$(cd "$(dirname "$0")" && pwd)
dir="${XDG_DATA_HOME:-$HOME/.local/share}/photobooth"
model=$dir/face_landmarker.task
sum=64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff
mkdir -p "$dir"

# A working environment is left as it is; anything else is rebuilt from nothing.
if ! "$dir/venv/bin/python" -I -c 'import mediapipe' >/dev/null 2>&1; then
    python3 -m venv --clear "$dir/venv"
    # The versions this release was tested with. Where this Python has no build of one,
    # fall back to letting pip choose the packages around the same MediaPipe.
    "$dir/venv/bin/pip" install --only-binary=:all: --no-deps -r "$here/packaging/requirements.txt" ||
        "$dir/venv/bin/pip" install mediapipe==1.5.0
fi

if ! echo "$sum  $model" | sha256sum -c >/dev/null 2>&1; then
    rm -f "$model"
    # Downloaded beside the real name, so an interrupted download is never taken for the model.
    curl -fL --retry 3 -o "$model.part" \
        https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task
    echo "$sum  $model.part" | sha256sum -c
    mv "$model.part" "$model"
fi
echo "Face tracking is ready. Restart the app."
