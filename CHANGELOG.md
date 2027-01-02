# Changelog

## 1.0.0
- The window opens at once; thumbnails of saved files load afterwards.
- Launching the app again shows the open window instead of starting a second one.
- Starting and saving a video no longer freezes the interface.
- The shutter is disabled while no camera is working.
- If face tracking stops working, the app says so and withdraws the face effects.
- The face tracker no longer imports Python files from the folder it was started in.
- The install script sets up face tracking with tested versions, and uninstall only removes
  the video plugin it installed itself.
- The AppImage build uses fixed, checked downloads.

## 0.2.1 beta
- Videos recorded in the same minute no longer share a thumbnail and duration.
- Exporting a file over itself no longer empties it.
- A recording that fails, for example on a full disk, now stops and says why.
- The install script sets up face tracking.

## 0.2.0 beta
- The install script now builds the app from source and adds it to your menu.
- More install ways in the README: install script, cargo install, manual build and run from source.

## 0.1.0 beta
- First public release: capture modes, effects, face tracking, settings, About window.
- Face tracking setup script and a per-user installer.
