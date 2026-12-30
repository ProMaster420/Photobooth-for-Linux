# Third-party software

Photobooth for Linux uses these third-party components:

- GTK 4 and GLib (LGPL) for the window and interface.
- GStreamer and its plugins (LGPL) for the camera and video. x264 and x265 are GPL;
  FFmpeg is used through gst-libav.
- Rust crates from crates.io: gtk4-rs and gstreamer-rs (MIT).
- Face tracking: MediaPipe and its face landmarker model (Apache 2.0), plus Python,
  NumPy, OpenCV and their dependencies. `setup-face-tracking.sh` installs these under
  `~/.local/share/photobooth`. They are not part of this repository.

Sources are available from the projects and distributions named above.
