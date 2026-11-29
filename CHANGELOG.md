# Changelog

All notable changes to **Drust Cast** are documented in this file.

## [0.1.0] — 2026-11-29

### Added
- **Core Casting Engine (Rust):** Native `eframe`/`egui` desktop client communicating with `scrcpy-server` v3.3.4 over USB (`adb forward`) and Wi-Fi (`adb tcpip` / Wireless Debugging), with 1-click **Switch USB → Wi-Fi**.
- **Low-Latency Video & Seamless Rotation:** Zero-buffer H.264/H.265 decoding with single-slot latest-frame drop policy, automatic H.265 → H.264 fallback, and seamless mid-stream Portrait ↔ Landscape rotation without dropping the connection or audio.
- **Studio-Grade PC Audio (Android 11+):** Native Windows WASAPI (`cpal`) playback with single-lock batch callbacks, jitter pre-fill cushion, native sample-rate matching, 5 encoding presets (`Live Stream Pro` Opus 192k default), mute/volume, Sync Offset (`-200ms` to `+200ms`), and a real-time 14-LED Stereo Audio VU Meter (L/R).
- **Obsidian Glass & Ice Cyan UI:** Framed 4-menu studio shell (`Stage`, `Video`, `Audio`, `Settings`), live-switchable **Combined (In-App)** vs **Separate Window (OBS)** modes, **Clean Feed Mode (`Ctrl+Shift+C`)**, **Always on Top**, and live GPU orientation controls (`Auto`, `Portrait`, `Landscape`, `Rotate 90°`).
- **Direct Mouse & Keyboard Control:** Full touch tap/drag/swipe, right-click Back, middle-click Home, scroll wheel, UTF-8 text typing, Android navigation shortcuts, exact inverse rotation coordinate mapping, and 1-click **Screen Off** with safe `KEYCODE_WAKEUP` restore.
- **Error Management & Diagnostics:** Global crash handler with Windows popup + crash logs, persistent rotating logger (`drust-cast.log`), safe non-blocking subprocess stderr capture, and 1-click **Copy Report** / **Email Report** / **Open Logs Folder** in Settings.
