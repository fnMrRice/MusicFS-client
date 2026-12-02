# MusicFS Desktop

[简体中文](../README.md) · English

MusicFS Desktop connects to a running MusicFS Server. The interface, server connection and audio player are written in Rust. Eframe and egui draw the native windows, with navigation and playback controls based on the Web design.

![Native Windows track list with source versions and playback controls](screenshots/windows-track-catalog.png)

## Getting started

1. Start an existing MusicFS Server. Open the desktop app and sign in with the server URL and the token supplied by your administrator. The local default is `http://127.0.0.1:8080`. Use HTTPS for remote servers. [Sign-in window](screenshots/windows-remember-login.png)

   By default, sign-in lasts for the current session. Select **Remember token** to keep one login token in your operating system’s credential store. Tokens saved by earlier versions also work. To use the token at a different address, enter the new address and select **Connect and sign in**.

   Select **Stay signed in on this device** to remember the token and reconnect on startup to the last address where you signed in successfully. Signing out turns off automatic sign-in and keeps the token. Clear **Remember token** on the sign-in screen at any time to remove it.

2. If your library is empty, the server operator can open **Settings → Music sources**, add a directory from the server's allowed locations and follow the scan. When connected remotely, the directory picker shows paths on the server.
3. Open the track list to search across all sources. Switch to artists, albums, genres or folders to browse by source. Double-click a track to play. The bottom bar includes the queue, mini player and desktop lyrics. Drag the progress indicator to seek on supported byte-range streams.

On Windows, hover over MusicFS on the taskbar. Use the buttons below the window preview to go back a track, play or pause, or skip to the next track. Right-click the taskbar button or notification area icon to show the main window, control playback or quit. On macOS, use the menu bar icon. Linux desktops with StatusNotifierItem support show a tray menu. The system media controls display the current track and artwork, and work while the main window is minimized.

On Windows, clicking × or pressing Alt+F4 hides the main window and its taskbar button by default. Music keeps playing. Click the MusicFS notification area icon to restore the window. The minimize button still minimizes the window to the taskbar. To stop playback and exit when you close the window, choose **Quit MusicFS** in the appearance and language settings.

## Library and settings

- Playing a song follows its current default source. Expand its source versions to play a specific version now or next, or set and clear a manual default. Different versions of the same song appear separately in the queue. Playlists store songs. Playing a file in the folder browser uses that file's source.
- Review duplicate recording candidates, link or exclude sources, or apply a bulk matching rule. When merging tracks within an album, choose a primary track and resolve titles, aliases, artist credits, genre, year, rating and cover individually.
- Browse the work types enabled by the server, including CD albums, ASMR and radio. Open a work to see its files and tracks. Recommendations show playlist covers grouped by source and offer refresh and history where supported. Sign in to NetEase Cloud Music to open **Daily songs** in the current recommendations. Add songs to a playlist and publish a snapshot from its detail page.
- You can configure import rules, directory watching, album scraper priority and server plugins. Online providers can offer QR sign-in or anonymous lookup. For Apple Music, the app opens MusicFS Web on the same server in your system browser. Sign in there with the same MusicFS server to authorize MusicKit.
- The player decodes MP3, FLAC and WAV. Playback settings include volume, automatic volume leveling and separate fade durations for track changes, pausing and seeking. Under **Effects & Output**, choose the system default or a specific output device, select a layout supported by that device, and adjust the DSP buffer size. The local effects chain supports gain, a ten-band EQ, parametric EQ, compression and reverb. [Audio processing](audio-processing.md)
- The app offers built-in themes. The accent color follows the system by default. Use the palette button to choose Miku green or Tianyi blue. Window and tray icons update with the accent color. The interface can follow the system language or use English, Simplified Chinese, Traditional Chinese or Japanese. Lyrics follow the currently playing source. You can close either auxiliary window while playback continues.

## Build and run

From the repository root, use the [pinned Rust toolchain](../rust-toolchain.toml).

```sh
cargo run --locked --release -p musicfs-desktop
cargo test --locked --workspace
```

Windows builds require MSVC and the Windows SDK. On Windows x64, run `./scripts/package-windows.ps1` with NSIS installed to create the per-user installer under `target/release/`. The installer includes the required Visual C++ runtime. Running the standalone executable requires the x64 Visual C++ runtime on the system.

Linux builds require the system windowing, OpenGL, ALSA and D-Bus development libraries and pkg-config. Install a CJK font to display East Asian text. The **Remember token** option requires a working Secret Service.

## Design documents

- The [desktop validation record](validation/desktop.md) lists Windows x64 device and window checks, isolated server tests and outstanding platform checks.
- [Desktop architecture](architecture.md) and the [implementation plan](implementation.md) cover the client and player. An installable client plugin host and managed server startup are planned.
- [Server integration](implementation/server-integration.md) covers sign-in, playback negotiation, and audio streaming.
- [Audio processing](audio-processing.md) and the [plugin host](plugin-capabilities.md) describe extensions for decoding, effects, and device output.
- The [cross-platform validation plan](implementation/platforms-validation.md) covers packaging and device testing on each operating system.

This project was generated almost entirely by AI and is licensed under the [GNU GPL v3](../LICENSE). See the [MusicFS project](https://github.com/fnMrRice/MusicFS) for other clients.
