# Changelog

All notable changes to **Drust Cast** are documented in this file.

## [0.2.1] — 2026-12-02

### Fixed
- **Samsung Android 15 / One UI 7 Casting Crash (`stack corruption detected`):** Trimmed redundant default CLI flags passed to `scrcpy-server` v3.3.4 so the full `app_process` command line stays under `~170` bytes — completely preventing Samsung's 256-byte `CCodec::customConfigVideoEncoder()` stack buffer overflow (`SIGABRT` / endless reconnect loop) on devices such as Samsung Galaxy A14 (`SM-A145F`).

### Added
- **Seamless Multi-Network Wi-Fi Reconnect (Office ↔ Home):**
  - **Idle Stage Auto-Discovery:** Automatically polls `adb mdns services` every 4 seconds when idle and surfaces already-paired Android 11+ Wireless Debugging devices right on the main **Stage** with a 1-click **`Connect Wi-Fi`** card — no QR re-pairing needed when switching Wi-Fi networks.
  - **1-Click `Reset ADB mDNS`:** Restarts the local ADB daemon asynchronously from the Stage empty state or Wi-Fi modal so Windows refreshes mDNS bindings cleanly on the new Wi-Fi interface.
  - **Stale `offline` Wi-Fi Ghost Cleanup:** Clicking **Refresh** automatically disconnects stale offline Wi-Fi endpoints left over from previous networks.
  - **Direct 1-Click Connect in QR Tab:** Displays clickable **`Connect <IP:PORT>`** buttons directly inside `Pair Device → QR Code` whenever an already-paired device is detected on the network.

## [0.2.0] — 2026-11-30

### Added
- **In-App Wireless Pairing (Android 11+):** Upgraded `Connect via Wi-Fi` modal with a dedicated **Pair Device** tab supporting both **6-Digit Pairing Code** (`IP:PAIR_PORT` + 6-digit code) and **QR Code Pairing** (`WIFI:T:ADB;S:studio-...;P:...;;`) with automatic `adb mdns services` discovery and **1-Click Connect** for discovered Wireless Debugging devices.
- **2-Way Clipboard Sync (PC ↔ Android):** Real-time bidirectional text clipboard sync via `scrcpy-server` v3.3.4 with echo-loop prevention, 256 KB UTF-8 safety cap, instant **`Ctrl+V`** PC clipboard paste on the casting canvas, and a **`Clipboard Auto-Sync`** privacy toggle in Settings.
- **Drag-and-Drop File & APK Transfer:** Drag `.apk` files onto the Combined Stage or Separate Viewport to auto-install (`adb install -r`), or drop images/videos/documents to push directly to `/sdcard/Download/` with automatic Android MediaScanner refresh — complete with an Obsidian Glass + Ice Cyan drop overlay and non-blocking transfer toasts.
- **Live Battery & Thermal Monitor (°C) + Overheat Guard (`> 44°C`):** Real-time non-blocking battery %, charging state, and temperature readout in the Left Sidebar `Live Status` card, Floating Glass Control Dock, and Separate Viewport Hover HUD — with semantic color zones (Normal `<40°C`, Warm `40–44°C`, Overheat `>44°C`) and an automatic Overheat Reminder toast (90s anti-spam cooldown + `<=42.5°C` hysteresis reset).

### Improved
- **Live Status Card Polish:** Fixed-height pixel-aligned layout for the battery/thermal pill, 14-LED stereo VU meter, and solid coral-crimson `Stop` button.
- **Visible App Version:** Window title bar and sidebar brand header now display the live app version (`v0.2.0`).

## [0.1.0] — 2026-11-29

### Added
- **Core Casting Engine (Rust):** Native `eframe`/`egui` desktop client communicating with `scrcpy-server` v3.3.4 over USB (`adb forward`) and Wi-Fi (`adb tcpip` / Wireless Debugging), with 1-click **Switch USB → Wi-Fi**.
- **Low-Latency Video & Seamless Rotation:** Zero-buffer H.264/H.265 decoding with single-slot latest-frame drop policy, automatic H.265 → H.264 fallback, and seamless mid-stream Portrait ↔ Landscape rotation without dropping the connection or audio.
- **Studio-Grade PC Audio (Android 11+):** Native Windows WASAPI (`cpal`) playback with single-lock batch callbacks, jitter pre-fill cushion, native sample-rate matching, 5 encoding presets (`Live Stream Pro` Opus 192k default), mute/volume, Sync Offset (`-200ms` to `+200ms`), and a real-time 14-LED Stereo Audio VU Meter (L/R).
- **Obsidian Glass & Ice Cyan UI:** Framed 4-menu studio shell (`Stage`, `Video`, `Audio`, `Settings`), live-switchable **Combined (In-App)** vs **Separate Window (OBS)** modes, **Clean Feed Mode (`Ctrl+Shift+C`)**, **Always on Top**, and live GPU orientation controls (`Auto`, `Portrait`, `Landscape`, `Rotate 90°`).
- **Direct Mouse & Keyboard Control:** Full touch tap/drag/swipe, right-click Back, middle-click Home, scroll wheel, UTF-8 text typing, Android navigation shortcuts, exact inverse rotation coordinate mapping, and 1-click **Screen Off** with safe `KEYCODE_WAKEUP` restore.
- **Error Management & Diagnostics:** Global crash handler with Windows popup + crash logs, persistent rotating logger (`drust-cast.log`), safe non-blocking subprocess stderr capture, and 1-click **Copy Report** / **Email Report** / **Open Logs Folder** in Settings.
