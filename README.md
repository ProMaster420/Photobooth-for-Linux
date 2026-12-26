<p align="center"><img src="docs/logo.png" width="180" alt="Photobooth for Linux logo"></p>
<h1 align="center">Photobooth for Linux</h1>
<p align="center">Photos, 4-up strips and videos with live effects and face tracking.<br><b>Beta 0.1.0</b> · by ProMaster420/jynxt</p>

## Install

Download `Photobooth_for_Linux-0.1.0-x86_64.AppImage`, `install.sh` and `SHA256SUMS` from the
[latest release](https://github.com/ProMaster420/photobooth-for-linux/releases) into one folder, then:

```sh
sh install.sh
```

This adds the app to your menu. To run it without installing:

```sh
chmod +x Photobooth_for_Linux-0.1.0-x86_64.AppImage
./Photobooth_for_Linux-0.1.0-x86_64.AppImage
```

Remove it with `sh install.sh --uninstall`. Face tracking is included; there is nothing else to set up.

**Needs:** x86_64 Linux with glibc 2.39 or newer (current Arch, CachyOS, Fedora 40+, Ubuntu 24.04+),
a webcam, OpenGL ES, PipeWire or PulseAudio for sound, and FUSE (`fuse3`).

## Features

- Photo, 4-up and video capture with countdown, flash and a filmstrip
- Colour and distortion effects on the GPU; drag on the preview to move a distortion
- Face effects that follow several people
- Camera, aspect ratio, resolution, frame rate and video format settings; light and dark looks
- Saves to `~/Pictures/Photo Booth/`

## Beta notes

Please [report problems](https://github.com/ProMaster420/photobooth-for-linux/issues) with your distro,
GPU and webcam. **Camera → Face tracking debug** shows frame rates and the graphics renderer.
Face tracking runs on the CPU if the GPU path is not available.

## Run from source (Arch / CachyOS)

```sh
sudo pacman -S --needed rust gtk4 gstreamer gst-plugins-{base,good,bad,ugly} gst-libav gst-plugin-gtk4 gst-plugin-pipewire
./setup-face-tracking.sh
cargo run --release
```

## Build the AppImage (Ubuntu 24.04, Rust 1.89)

```sh
sudo apt install build-essential curl file patchelf desktop-file-utils librsvg2-common cargo-1.89 rustc-1.89 \
  libgtk-4-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-{tools,plugins-base,plugins-good,plugins-bad,plugins-ugly,libav,gl,pipewire,pulseaudio,alsa}
RUSTC=rustc-1.89 CARGO=cargo-1.89 packaging/build-appimage.sh
```

## Credits

- Tux was created by Larry Ewing (lewing@isc.tamu.edu) with The GIMP.
- Face tracking by [MediaPipe](https://github.com/google-ai-edge/mediapipe); video by GStreamer; interface in GTK 4.
- See [THIRD-PARTY.md](THIRD-PARTY.md) for what the AppImage bundles.

This is an independent project. It is not affiliated with or endorsed by Apple.
