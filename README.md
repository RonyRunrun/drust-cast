<div align="center">

# Drust Cast

**Ultra-low-latency Android-to-PC screen & audio casting built in native Rust — crafted for YouTube & TikTok live streamers and mobile gamers.**

[![Release](https://img.shields.io/badge/release-v0.2.1-22D3EE?style=flat-square)](https://github.com/RonyRunrun/drust-cast/releases)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6?style=flat-square)](https://github.com/RonyRunrun/drust-cast/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-34D399?style=flat-square)](./LICENSE)

</div>

---

## Why Drust Cast?

Many Android mirroring tools suffer from **noticeable video delay**, **audio desync**, **missing internal PC audio**, or **heavy CPU usage** when running alongside OBS Studio or TikTok LIVE Studio.

**Drust Cast** was built from the ground up in **native Rust** to solve those exact pain points:
- **No permanent APK** installed on your Android phone (pushes a lightweight server on demand via ADB and cleans up automatically).
- **Minimal CPU & RAM footprint** — zero Garbage Collection pauses so your live stream stays silky smooth at 60 FPS.
- **Internal Android 11+ Audio straight to PC (WASAPI)** — route directly to your headphones or Virtual Audio Cable for OBS, complete with a real-time **14-LED Stereo VU Meter (L/R)** and **Sync Offset (`-200ms` to `+200ms`)**.
- **Seamless Rotation (Zero Disconnect)** — switch from Portrait to a Landscape game without dropping the connection or interrupting audio.

---

## Key Features

- **USB & Wi-Fi Ready:**
  - Auto-discovers connected USB devices in real time.
  - **1-Click Switch USB → Wi-Fi** (works great even when your PC is on **Ethernet LAN** and your phone is on **Wi-Fi** on the same router).
  - Direct **Connect Wi-Fi (`IP:PORT`)** modal with recent IP history.
- **Obsidian Glass & Ice Cyan UI (4 Clean Menus):**
  - **`Stage`** — Devices, quick orientation, and live cinema stage.
  - **`Video`** — 5 streamer encoding presets + Custom encoder controls with **Save & Reconnect**.
  - **`Audio`** — WASAPI output device selector, Master Volume/Mute, Sync Offset, and Live Stereo VU Meter.
  - **`Settings`** — Viewport Mode, Streamer Controls, ADB path picker, and Diagnostics.
- **Live-Switchable Dual Viewport Mode:**
  - **Combined (In-App):** Clean single-window setup with a Floating Glass Control Dock.
  - **Separate Window (OBS):** Dedicated **`Drust Cast - Viewport`** window with **Clean Feed Mode (`Ctrl+Shift+C`)** for zero-crop OBS / TikTok LIVE Studio Window Capture, **Always on Top**, and auto Portrait ↔ Landscape window resizing.
- **Full Mouse & Keyboard Control:**
  - Direct left-click tap & drag/swipe (game-compatible touch injection), right-click **Back**, middle-click **Home**, scroll wheel, full UTF-8 typing, and Android navigation shortcuts — accurately mapped across all rotations (`0° / 90° / 180° / 270°`).
- **1-Click Physical Screen Off:**
  - Turn off your phone's physical OLED screen while casting and controlling from PC (reduces heat & battery drain), with safe `KEYCODE_WAKEUP` restore when turning it back on or stopping.
- **Built-In Diagnostics & Crash Reporting:**
  - Persistent rotating logs, native Windows crash popup + crash report file, and 1-click **Copy Report** / **Email Report**.
- **In-App Wireless Pairing (Android 11+):**
  - Pair directly from the **Connect via Wi-Fi → Pair Device** tab via **6-Digit Code** or **QR Code** (`adb mdns services`), plus **1-Click Connect** for discovered Wireless Debugging devices.
- **2-Way Clipboard Sync & Drag-and-Drop File/APK:**
  - Automatic bidirectional PC ↔ Android text clipboard sync (`Ctrl+V` instant paste, privacy toggle in Settings) and drag-and-drop onto the stage to auto-install `.apk` files or push media/documents to `/sdcard/Download/`.
- **Live Battery & Thermal Monitor (°C) + Overheat Guard:**
  - Real-time battery %, charging state, and temperature readout in the sidebar, Floating Dock, and Viewport HUD — with an automatic **Overheat Reminder above 44°C**.

---

## Built-In Encoding Presets

| Preset | Resolution | FPS | Video Codec | Video Bitrate (USB / Wi-Fi) | Audio | Jitter Buffer |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Live Stream Pro** *(Default)* | 1080p | 60 | H.264 | 8 / 6 Mbps | Opus 192 kbps | 60 ms |
| **Ultra Low-Latency** | 720p | 60 | H.264 | 6 / 5 Mbps | Opus 160 kbps | 40 ms |
| **High Quality** | 1440p | 60 | H.265 *(auto H.264 fallback)* | 16 / 10 Mbps | Opus 256 kbps | 60 ms |
| **Wi-Fi Saver** | 720p | 30 | H.264 | 4 / 4 Mbps | Opus 128 kbps | 75 ms |
| **Custom** | Native–720p | 30–120 | H.264 / H.265 | 2–32 Mbps | Opus / RAW / AAC / Off | 20–100 ms |

---

## Requirements

- **OS:** Windows 10 / 11 (64-bit)
- **Android:** USB Debugging enabled (**Android 11+** for internal PC audio; Android < 11 gracefully runs video-only)
- **Dependencies:**
  - **Using the `.msi` Installer (Recommended):** **None!** `adb` and `ffmpeg` are already bundled inside (`Zero-Setup`).
  - **Using the Portable `.zip`:** [Android Platform Tools (`adb.exe`)](https://developer.android.com/tools/releases/platform-tools) and [FFmpeg](https://ffmpeg.org/download.html) (`ffmpeg.exe`) in `PATH`.

---

## Quick Start (Windows)

### Option 1: All-in-One Installer (`.msi`) — Recommended (Zero Setup)
1. Download **`DrustCast-v0.2.1-windows-x64.msi`** from [**GitHub Releases**](https://github.com/RonyRunrun/drust-cast/releases).
2. Double-click the `.msi` to install (includes `drust-cast.exe`, `scrcpy-server`, `adb`, and `ffmpeg`, plus Start Menu & Desktop shortcuts).
3. Enable **Developer Options → USB Debugging** on your Android phone and plug it in via USB.
4. Open **Drust Cast** and click **Start Casting**.

### Option 2: Portable Archive (`.zip`) — Lightweight
1. Download and extract **`DrustCast-v0.2.1-windows-x64.zip`** from [**GitHub Releases**](https://github.com/RonyRunrun/drust-cast/releases) (keep the `assets/` folder next to `drust-cast.exe`).
2. Make sure `adb` and `ffmpeg` are available in your system `PATH`.
3. Launch `drust-cast.exe` and click **Start Casting**.

### Connecting Over Wi-Fi (Including PC on LAN + Phone on Wi-Fi)
- **Fastest Way:** Connect via USB briefly → click **Switch to Wi-Fi** on your device card → unplug USB once the Wi-Fi card appears!
- **Cable-Free (Android 11+ Wireless Debugging):** Pair once via `adb pair <IP>:<PAIR_PORT>`, then click **Connect Wi-Fi** in Drust Cast and enter `<IP>:<PORT>`.

### OBS Studio / TikTok LIVE Studio Setup
1. Switch to **Separate** mode (click **Combined / Separate** in the Top Bar or **Pop Out** in the Floating Dock).
2. Add a **Window Capture** source in OBS / TikTok LIVE Studio and choose **`Drust Cast - Viewport`**.
3. Press **`Ctrl+Shift+C`** to toggle **Clean Feed Mode** (zero HUD, zero cropping).

---

## Keyboard & Mouse Controls

| Action | Shortcut / Input |
| :--- | :--- |
| Tap / Drag / Swipe | Left Click / Drag on screen |
| Android Back | Right Click, `Esc`, or `Alt+B` |
| Android Home | Middle Click or `Alt+H` |
| Android Recents (App Switch) | `Alt+S` |
| Scroll | Mouse Wheel |
| Text Input & Editing | Type directly, `Enter`, `Backspace`, `Delete`, `Tab`, Arrows, `Ctrl+A/C/V/X` |
| Toggle Clean Feed Mode (OBS) | `Ctrl+Shift+C` |
| Switch Menu Tabs (`Stage` / `Video` / `Audio` / `Settings`) | `Ctrl+1` – `Ctrl+4` |

---

## Troubleshooting

- **ADB Not Found:** Click the red `ADB Missing` pill in the Top Bar and select your `adb.exe` file.
- **No Audio on PC:** Ensure your phone is running **Android 11 or newer**, and check your selected output device in the **Audio** tab.
- **Wi-Fi Won't Connect (PC on LAN + Phone on Wi-Fi):** Make sure both are on the same router (not Guest Wi-Fi / AP Isolation disabled) and your Windows network profile is set to **Private**.
- **Found a New Bug?** Go to **Settings → Diagnostics & Error Report** and click **Copy Report** or **Email Report** (`masronfast@gmail.com`), or open a [GitHub Issue](https://github.com/RonyRunrun/drust-cast/issues).

---

## Build from Source

Requires [Rust](https://rustup.rs/) (stable `x86_64-pc-windows-msvc`):

```powershell
git clone https://github.com/RonyRunrun/drust-cast.git
cd drust-cast
cargo test
cargo build --release
```

Output binary: `target/release/drust-cast.exe`.

---

## Roadmap Highlights

- Game Keymapper Overlay (WASD + Mouse Aim + Hotkeys)
- Instant Replay 30s Clip Buffer & Panic Privacy Shield (`Ctrl+Shift+P`)
- Phone as 4K Low-Latency Facecam (`camera` source) & Multi-Device Cast
- Direct Spout2 / Virtual Camera Output for OBS Studio

---

## Contributing

Contributions, bug reports, and feature ideas are welcome! See [CONTRIBUTING.md](./CONTRIBUTING.md) to get started.

## Credits & License

Licensed under the **Apache License, Version 2.0** — see [LICENSE](./LICENSE) and [NOTICE](./NOTICE).

Drust Cast bundles the unmodified prebuilt **`scrcpy-server` (v3.3.4)** device-side capture server from **[Genymobile/scrcpy](https://github.com/Genymobile/scrcpy)** (Apache License 2.0). Huge thanks to Romain Vimont and the `scrcpy` community!
