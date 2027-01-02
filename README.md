<p align="center"><img src="docs/logo.png" width="180" alt="Photobooth for Linux logo"></p>
<h1 align="center">Photobooth for Linux</h1>
<p align="center">Photos, 4-up strips and videos with live effects and face tracking.<br><b>Release v1.0.0</b> · by ProMaster420/jynxt</p>

## Install

Install the app from source with one of the ways below.
Every way needs Rust and the system packages listed under [Build packages](#build-packages).

### 1. Install script (adds the app to your menu)

Install the [build packages](#build-packages), then run this in the project folder:

```sh
sh install.sh
```

The script builds the app with Cargo and installs it for your user only (no sudo):
the command `~/.local/bin/photobooth`, a menu entry and an icon.
It also sets up [face tracking](#face-tracking), so face effects work as soon as you open the app.
The first time, this needs an internet connection and about 600 MB of disk space.

Remove the app with `sh install.sh --uninstall`. Your pictures and the face tracking files in
`~/.local/share/photobooth` are kept.

### 2. Cargo install

```sh
cargo install --path . --locked
```

This puts `photobooth` in `~/.cargo/bin`. It does not add a menu entry or icon.

### 3. Build and copy by hand

```sh
cargo build --release --locked
install -Dm755 target/release/photobooth ~/.local/bin/photobooth
```

Then run `photobooth`. Make sure `~/.local/bin` is in your `PATH`.

### 4. Run from source without installing

```sh
cargo run --release --locked
```

Ways 2, 3 and 4 need the GStreamer GTK 4 sink from your distro: `gst-plugin-gtk4` on Arch,
`gstreamer1-plugin-gtk4` on Fedora, and `gstreamer1.0-gtk4` on newer Ubuntu and Debian releases.
Ubuntu 24.04 does not have that package; `sh install.sh` builds it for you.

### Build packages

You need Rust (stable), GTK 4 (4.12 or newer) and GStreamer with the GTK 4 sink,
PipeWire and ffmpeg plugins. Face tracking also needs Python 3 with `venv`, and `curl`.

**Arch / CachyOS**

```sh
sudo pacman -S --needed rust gtk4 gstreamer gst-plugins-{base,good,bad,ugly} gst-libav gst-plugin-gtk4 gst-plugin-pipewire python curl
```

**Ubuntu / Debian**

```sh
sudo apt install build-essential pkg-config curl python3-venv libgtk-4-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-{tools,plugins-base,plugins-good,plugins-bad,plugins-ugly,libav,gl,pipewire,pulseaudio,alsa}
```

On Ubuntu 24.04:

- Its `rustc` can be too old. If Cargo fails about the lock file or asks for a newer compiler,
  install Rust with [rustup](https://rustup.rs).
- It has no `gstreamer1.0-gtk4` package. `sh install.sh` builds that plugin into
  `~/.local/share/gstreamer-1.0/plugins` for you. For the other ways, install `gstreamer1.0-gtk4`
  (newer Ubuntu and Debian releases have it) or build `gst-plugin-gtk4` 0.13.7 from source.

**Fedora**

```sh
sudo dnf install gcc pkgconf-pkg-config gtk4-devel gstreamer1-devel gstreamer1-plugins-base-devel \
  gstreamer1-plugins-base gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugins-bad-free-extras \
  gstreamer1-plugins-ugly-free gstreamer1-plugin-libav gstreamer1-plugin-gtk4 pipewire-gstreamer rust cargo python3 curl
```

### Face tracking

`sh install.sh` sets this up for you: it installs MediaPipe 1.5.0 in a private Python environment in
`~/.local/share/photobooth` and downloads Google's face model. Running the script again skips
this step if it already works, and repairs it if it does not (for example after a Python upgrade).

If you installed another way (2, 3 or 4), run it once yourself:

```sh
sh setup-face-tracking.sh
```

The rest of the app works without face tracking.

## Features

- Photo, 4-up and video capture with countdown, flash and a filmstrip
- Colour and distortion effects on the GPU; drag on the preview to move a distortion
- Face effects that follow several people
- Camera, aspect ratio, resolution, frame rate and video format settings; light and dark looks
- Saves to `~/Pictures/Photo Booth/`

## Problems

Please [report problems](https://github.com/ProMaster420/photobooth-for-linux/issues) with your distro,
GPU and webcam. **Camera → Face tracking debug** shows frame rates and the graphics renderer.
Face tracking runs on the CPU if the GPU path is not available.

## Credits

- Tux was created by Larry Ewing (lewing@isc.tamu.edu) with The GIMP.
- Face tracking by [MediaPipe](https://github.com/google-ai-edge/mediapipe); video by GStreamer; interface in GTK 4.
- See [THIRD-PARTY.md](THIRD-PARTY.md) for the third-party software the app uses.

This is an independent project. It is not affiliated with or endorsed by Apple.
