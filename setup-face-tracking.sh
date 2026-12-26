#!/bin/sh
# Installs MediaPipe in a private virtualenv and downloads Google's face model.
set -e
dir="${XDG_DATA_HOME:-$HOME/.local/share}/photobooth"
mkdir -p "$dir"
python3 -m venv "$dir/venv"
"$dir/venv/bin/pip" install --upgrade mediapipe
curl -fL -o "$dir/face_landmarker.task" \
  https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task
echo "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff  $dir/face_landmarker.task" | sha256sum -c
echo "Face tracking is ready. Restart the app."
