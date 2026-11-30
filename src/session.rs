use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::PathBuf;
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::adb::{self, AndroidDevice, DeviceConnection};
use crate::audio::{AudioDecoder, AudioPlayer, AudioRingBuffer};
use crate::config::AppConfig;
use crate::presets::{AudioCodec, EncodingProfile, VideoCodec};
use crate::scrcpy_protocol::{
    self, ScrcpyLaunchOptions, CODEC_ID_AAC, CODEC_ID_OPUS, CODEC_ID_RAW, REMOTE_SERVER_PATH,
};
use crate::video::{LatestFrameSlot, VideoDecoder, VideoMetrics};

pub const MAX_RECONNECT_ATTEMPTS: u8 = 3;
pub const RECONNECT_DELAY_SECS: u64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectingStep {
    PushingServer,
    OpeningTunnel,
    StartingStream,
}

impl ConnectingStep {
    pub fn label(self) -> &'static str {
        match self {
            ConnectingStep::PushingServer => "Pushing streaming server...",
            ConnectingStep::OpeningTunnel => "Opening connection tunnel...",
            ConnectingStep::StartingStream => "Starting video and audio stream...",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioStatus {
    Active(String),
    Muted,
    VideoOnly,
    Off,
}

impl AudioStatus {
    pub fn label(&self) -> String {
        match self {
            AudioStatus::Active(codec) => format!("Audio: {}", codec),
            AudioStatus::Muted => "Audio: Muted".to_string(),
            AudioStatus::VideoOnly => "Video Only".to_string(),
            AudioStatus::Off => "Audio: Off".to_string(),
        }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum SessionPhase {
    Idle,
    Connecting {
        device_model: String,
        step: ConnectingStep,
    },
    Streaming,
    Reconnecting {
        device_model: String,
        endpoint: String,
        is_wifi: bool,
        attempt: u8,
        max_attempts: u8,
        retry_at: Option<Instant>,
        paused: bool,
    },
    Error(String),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum SessionEvent {
    H264Fallback,
    ToastError(String),
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TelemetrySnapshot {
    pub fps: f32,
    pub latency_ms: u32,
    pub bitrate_mbps: f32,
    pub connection: DeviceConnection,
    pub audio_status: AudioStatus,
    pub video_codec_label: String,
    pub audio_levels: (f32, f32),
}

pub struct CastSession {
    pub device: AndroidDevice,
    adb_path: PathBuf,
    server_jar_path: PathBuf,
    server_version: String,
    profile: EncodingProfile,
    stay_awake: bool,
    turn_screen_off: Arc<AtomicBool>,
    clipboard_autosync: Arc<AtomicBool>,
    last_synced_clipboard: Arc<Mutex<String>>,
    clipboard_seq: Arc<AtomicU64>,
    audio_device: Option<String>,
    audio_volume: f32,
    audio_muted: bool,
    audio_sync_offset_ms: i32,

    phase: Arc<Mutex<SessionPhase>>,
    events: Arc<Mutex<Vec<SessionEvent>>>,
    frame_slot: Arc<LatestFrameSlot>,
    video_metrics: Arc<VideoMetrics>,
    audio_ring: Arc<AudioRingBuffer>,
    audio_player: Arc<Mutex<Option<AudioPlayer>>>,
    audio_status: Arc<Mutex<AudioStatus>>,
    active_codec_label: Arc<Mutex<String>>,

    control_stream: Arc<Mutex<Option<TcpStream>>>,
    stop_requested: Arc<AtomicBool>,
    worker_thread: Option<JoinHandle<()>>,
    ctx: egui::Context,
    viewport_id: egui::ViewportId,
}

impl CastSession {
    pub fn start(
        device: AndroidDevice,
        adb_path: PathBuf,
        server_jar_path: PathBuf,
        server_version: String,
        config: &AppConfig,
        ctx: egui::Context,
        viewport_id: egui::ViewportId,
    ) -> Self {
        let profile = config.effective_encoding();
        let phase = Arc::new(Mutex::new(SessionPhase::Connecting {
            device_model: device.model.clone(),
            step: ConnectingStep::PushingServer,
        }));
        let events = Arc::new(Mutex::new(Vec::new()));
        let frame_slot = Arc::new(LatestFrameSlot::new());
        let video_metrics = Arc::new(VideoMetrics::new());
        let audio_ring = Arc::new(AudioRingBuffer::new(
            profile.audio_buffer_ms,
            config.audio_sync_offset_ms,
        ));
        let audio_player = Arc::new(Mutex::new(None));
        let initial_audio_status = if !device.audio_capable() {
            AudioStatus::VideoOnly
        } else if profile.audio_codec == AudioCodec::Off {
            AudioStatus::Off
        } else if config.audio_muted {
            AudioStatus::Muted
        } else {
            AudioStatus::Active(profile.audio_codec.label().to_string())
        };
        let audio_status = Arc::new(Mutex::new(initial_audio_status));
        let active_codec_label = Arc::new(Mutex::new(profile.video_codec.label().to_string()));
        let control_stream = Arc::new(Mutex::new(None));
        let stop_requested = Arc::new(AtomicBool::new(false));

        let mut session = Self {
            device,
            adb_path,
            server_jar_path,
            server_version,
            profile,
            stay_awake: config.stay_awake,
            turn_screen_off: Arc::new(AtomicBool::new(config.turn_screen_off)),
            clipboard_autosync: Arc::new(AtomicBool::new(config.clipboard_autosync)),
            last_synced_clipboard: Arc::new(Mutex::new(String::new())),
            clipboard_seq: Arc::new(AtomicU64::new(1)),
            audio_device: config.audio_output_device.clone(),
            audio_volume: config.audio_volume,
            audio_muted: config.audio_muted,
            audio_sync_offset_ms: config.audio_sync_offset_ms,
            phase,
            events,
            frame_slot,
            video_metrics,
            audio_ring,
            audio_player,
            audio_status,
            active_codec_label,
            control_stream,
            stop_requested,
            worker_thread: None,
            ctx,
            viewport_id,
        };

        session.spawn_worker(0);
        session
    }

    fn spawn_worker(&mut self, initial_attempt: u8) {
        self.stop_requested.store(false, Ordering::SeqCst);

        let device = self.device.clone();
        let adb_path = self.adb_path.clone();
        let server_jar_path = self.server_jar_path.clone();
        let server_version = self.server_version.clone();
        let profile = self.profile.clone();
        let stay_awake = self.stay_awake;
        let turn_screen_off = Arc::clone(&self.turn_screen_off);
        let clipboard_autosync = Arc::clone(&self.clipboard_autosync);
        let last_synced_clipboard = Arc::clone(&self.last_synced_clipboard);
        let clipboard_seq = Arc::clone(&self.clipboard_seq);
        let audio_device = self.audio_device.clone();
        let audio_volume = self.audio_volume;
        let audio_muted = self.audio_muted;

        let phase = Arc::clone(&self.phase);
        let events = Arc::clone(&self.events);
        let frame_slot = Arc::clone(&self.frame_slot);
        let video_metrics = Arc::clone(&self.video_metrics);
        let audio_ring = Arc::clone(&self.audio_ring);
        let audio_player = Arc::clone(&self.audio_player);
        let audio_status = Arc::clone(&self.audio_status);
        let active_codec_label = Arc::clone(&self.active_codec_label);
        let control_stream = Arc::clone(&self.control_stream);
        let stop_requested = Arc::clone(&self.stop_requested);
        let ctx = self.ctx.clone();
        let viewport_id = self.viewport_id;

        let handle = thread::Builder::new()
            .name("drust-cast-session".to_string())
            .spawn(move || {
                let mut attempt = initial_attempt;
                let mut current_codec = profile.video_codec;

                loop {
                    if stop_requested.load(Ordering::SeqCst) {
                        break;
                    }

                    let res = run_single_attempt(
                        &device,
                        &adb_path,
                        &server_jar_path,
                        &server_version,
                        &profile,
                        current_codec,
                        stay_awake,
                        &turn_screen_off,
                        &clipboard_autosync,
                        &last_synced_clipboard,
                        &clipboard_seq,
                        audio_device.as_deref(),
                        audio_volume,
                        audio_muted,
                        &phase,
                        &frame_slot,
                        &video_metrics,
                        &audio_ring,
                        &audio_player,
                        &audio_status,
                        &active_codec_label,
                        &control_stream,
                        &stop_requested,
                        &ctx,
                        viewport_id,
                    );

                    // Always silence audio immediately on disconnect or failure.
                    audio_ring.clear();
                    if let Ok(mut ap) = audio_player.lock() {
                        if let Some(ref mut p) = *ap {
                            p.stop();
                        }
                        *ap = None;
                    }
                    if let Ok(mut cs) = control_stream.lock() {
                        if let Some(ref stream) = *cs {
                            let _ = stream.shutdown(Shutdown::Both);
                        }
                        *cs = None;
                    }

                    if stop_requested.load(Ordering::SeqCst) {
                        break;
                    }

                    // H.265 -> H.264 automatic fallback if H.265 failed before decoding any frames.
                    if current_codec == VideoCodec::H265 && video_metrics.total_frames() == 0 {
                        current_codec = VideoCodec::H264;
                        if let Ok(mut lbl) = active_codec_label.lock() {
                            *lbl = "H.264".to_string();
                        }
                        if let Ok(mut ev) = events.lock() {
                            ev.push(SessionEvent::H264Fallback);
                        }
                        ctx.request_repaint();
                        continue;
                    }

                    if let Err(err_msg) = res {
                        log::warn!("Cast session ended: {}", err_msg);
                    }

                    attempt += 1;
                    if attempt > MAX_RECONNECT_ATTEMPTS {
                        if let Ok(mut p) = phase.lock() {
                            *p = SessionPhase::Reconnecting {
                                device_model: device.model.clone(),
                                endpoint: device.serial.clone(),
                                is_wifi: device.connection.is_wifi(),
                                attempt: MAX_RECONNECT_ATTEMPTS,
                                max_attempts: MAX_RECONNECT_ATTEMPTS,
                                retry_at: None,
                                paused: true,
                            };
                        }
                        ctx.request_repaint();
                        ctx.request_repaint_of(viewport_id);
                        break;
                    }

                    let retry_at = Instant::now() + Duration::from_secs(RECONNECT_DELAY_SECS);
                    if let Ok(mut p) = phase.lock() {
                        *p = SessionPhase::Reconnecting {
                            device_model: device.model.clone(),
                            endpoint: device.serial.clone(),
                            is_wifi: device.connection.is_wifi(),
                            attempt,
                            max_attempts: MAX_RECONNECT_ATTEMPTS,
                            retry_at: Some(retry_at),
                            paused: false,
                        };
                    }
                    ctx.request_repaint();
                    ctx.request_repaint_of(viewport_id);

                    // Wait for countdown while staying responsive to stop_requested.
                    while Instant::now() < retry_at {
                        if stop_requested.load(Ordering::SeqCst) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(150));
                        ctx.request_repaint_of(viewport_id);
                    }
                }
            })
            .ok();

        self.worker_thread = handle;
    }

    pub fn reconnect_now(&mut self) {
        self.stop_worker_only();
        if let Ok(mut p) = self.phase.lock() {
            *p = SessionPhase::Connecting {
                device_model: self.device.model.clone(),
                step: ConnectingStep::PushingServer,
            };
        }
        self.spawn_worker(0);
    }

    pub fn phase(&self) -> SessionPhase {
        self.phase
            .lock()
            .map(|p| p.clone())
            .unwrap_or(SessionPhase::Idle)
    }

    pub fn is_connecting(&self) -> bool {
        matches!(self.phase(), SessionPhase::Connecting { .. })
    }

    pub fn take_latest_frame(&self) -> Option<crate::video::VideoFrame> {
        self.frame_slot.take()
    }

    pub fn drain_events(&self) -> Vec<SessionEvent> {
        self.events
            .lock()
            .map(|mut ev| std::mem::take(&mut *ev))
            .unwrap_or_default()
    }

    pub fn telemetry(&self) -> TelemetrySnapshot {
        let audio_status = self
            .audio_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or(AudioStatus::Off);
        let codec_label = self
            .active_codec_label
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| self.profile.video_codec.label().to_string());
        TelemetrySnapshot {
            fps: self.video_metrics.fps(),
            latency_ms: self.video_metrics.latency_ms(),
            bitrate_mbps: self.video_metrics.bitrate_mbps(),
            connection: self.device.connection,
            audio_status,
            video_codec_label: codec_label,
            audio_levels: self.audio_ring.levels(),
        }
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.audio_volume = volume.clamp(0.0, 1.0);
        if let Ok(ap) = self.audio_player.lock() {
            if let Some(ref player) = *ap {
                player.set_volume(self.audio_volume);
            }
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.audio_muted = muted;
        if let Ok(ap) = self.audio_player.lock() {
            if let Some(ref player) = *ap {
                player.set_muted(muted);
            }
        }
        if let Ok(mut st) = self.audio_status.lock() {
            if muted {
                if matches!(*st, AudioStatus::Active(_)) {
                    *st = AudioStatus::Muted;
                }
            } else if matches!(*st, AudioStatus::Muted) {
                *st = AudioStatus::Active(self.profile.audio_codec.label().to_string());
            }
        }
    }

    pub fn set_sync_offset_ms(&mut self, offset_ms: i32) {
        self.audio_sync_offset_ms = offset_ms.clamp(-200, 200);
        self.audio_ring.set_sync_offset_ms(self.audio_sync_offset_ms);
    }

    pub fn switch_audio_device(&mut self, device_name: Option<String>) {
        self.audio_device = device_name.clone();
        if let Ok(mut ap) = self.audio_player.lock() {
            if let Some(ref mut player) = *ap {
                if let Err(e) = player.switch_device(device_name.as_deref()) {
                    log::warn!("Failed to switch audio output device: {}", e);
                }
            }
        }
    }

    /// Writes raw serialized scrcpy control message bytes cleanly to the live control socket.
    pub fn send_control_bytes(&self, data: &[u8]) {
        if let Ok(mut guard) = self.control_stream.lock() {
            if let Some(ref mut stream) = *guard {
                let _ = stream.write_all(data);
                let _ = stream.flush();
            }
        }
    }

    pub fn send_touch(&self, action: u8, x: i32, y: i32, screen_w: u16, screen_h: u16) {
        let pressure = if action == scrcpy_protocol::AMOTION_EVENT_ACTION_UP {
            0x0000
        } else {
            0xFFFF
        };
        let msg = scrcpy_protocol::build_inject_touch_event_msg(
            action,
            scrcpy_protocol::POINTER_ID_GENERIC_FINGER,
            x,
            y,
            screen_w,
            screen_h,
            pressure,
            0,
            0,
        );
        self.send_control_bytes(&msg);
    }

    pub fn send_scroll(
        &self,
        x: i32,
        y: i32,
        screen_w: u16,
        screen_h: u16,
        hscroll: f32,
        vscroll: f32,
    ) {
        let msg = scrcpy_protocol::build_inject_scroll_event_msg(
            x, y, screen_w, screen_h, hscroll, vscroll, 0,
        );
        self.send_control_bytes(&msg);
    }

    pub fn send_keycode_tap(&self, keycode: u32, metastate: u32) {
        let down = scrcpy_protocol::build_inject_keycode_msg(
            scrcpy_protocol::AKEY_EVENT_ACTION_DOWN,
            keycode,
            0,
            metastate,
        );
        let up = scrcpy_protocol::build_inject_keycode_msg(
            scrcpy_protocol::AKEY_EVENT_ACTION_UP,
            keycode,
            0,
            metastate,
        );
        let mut combined = [0u8; 28];
        combined[..14].copy_from_slice(&down);
        combined[14..].copy_from_slice(&up);
        self.send_control_bytes(&combined);
    }

    pub fn send_text(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut rest = text;
        while !rest.is_empty() {
            let chunk =
                scrcpy_protocol::truncate_utf8_bytes(rest, scrcpy_protocol::MAX_INJECT_TEXT_BYTES);
            if chunk.is_empty() {
                break;
            }
            let msg = scrcpy_protocol::build_inject_text_msg(chunk);
            self.send_control_bytes(&msg);
            rest = &rest[chunk.len()..];
        }
    }

    /// Sends Android Back. When `turn_screen_off` is true, uses `INJECT_KEYCODE(KEYCODE_BACK)`
    /// so the physical Android display never wakes up accidentally.
    pub fn send_back(&self, turn_screen_off: bool) {
        if turn_screen_off {
            self.send_keycode_tap(scrcpy_protocol::KEYCODE_BACK, scrcpy_protocol::AMETA_NONE);
        } else {
            let down = scrcpy_protocol::build_back_or_screen_on_msg(
                scrcpy_protocol::AKEY_EVENT_ACTION_DOWN,
            );
            let up = scrcpy_protocol::build_back_or_screen_on_msg(
                scrcpy_protocol::AKEY_EVENT_ACTION_UP,
            );
            let combined = [down[0], down[1], up[0], up[1]];
            self.send_control_bytes(&combined);
        }
    }

    pub fn send_home(&self) {
        self.send_keycode_tap(scrcpy_protocol::KEYCODE_HOME, scrcpy_protocol::AMETA_NONE);
    }

    pub fn set_clipboard_autosync(&self, enabled: bool) {
        self.clipboard_autosync.store(enabled, Ordering::SeqCst);
    }

    /// Sends current PC text clipboard to Android and pastes immediately (`SET_CLIPBOARD`, `paste=true`).
    /// Falls back to `KEYCODE_V + CTRL` if clipboard sync is disabled or PC clipboard has no text.
    pub fn paste_pc_clipboard(&self) {
        if self.clipboard_autosync.load(Ordering::SeqCst) {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(text) = cb.get_text() {
                    if !text.is_empty() {
                        let capped = scrcpy_protocol::truncate_utf8_bytes(
                            &text,
                            scrcpy_protocol::MAX_CLIPBOARD_BYTES,
                        )
                        .to_string();
                        if let Ok(mut last) = self.last_synced_clipboard.lock() {
                            *last = capped.clone();
                        }
                        let seq = self.clipboard_seq.fetch_add(1, Ordering::Relaxed);
                        let msg = scrcpy_protocol::build_set_clipboard_msg(seq, true, &capped);
                        self.send_control_bytes(&msg);
                        return;
                    }
                }
            }
        }
        self.send_keycode_tap(scrcpy_protocol::KEYCODE_V, scrcpy_protocol::AMETA_CTRL_ON);
    }

    pub fn send_recents(&self) {
        self.send_keycode_tap(
            scrcpy_protocol::KEYCODE_APP_SWITCH,
            scrcpy_protocol::AMETA_NONE,
        );
    }

    pub fn set_turn_screen_off(&mut self, off: bool) {
        self.turn_screen_off.store(off, Ordering::SeqCst);
        let msg = scrcpy_protocol::build_set_display_power_msg(!off);
        self.send_control_bytes(&msg);
        if !off {
            // Xiaomi / HyperOS / Android 15-16 devices often require KEYCODE_WAKEUP (224)
            // alongside POWER_MODE_NORMAL to physically re-light the OLED backlight safely.
            self.send_keycode_tap(scrcpy_protocol::KEYCODE_WAKEUP, scrcpy_protocol::AMETA_NONE);
        }
    }

    fn stop_worker_only(&mut self) {
        self.stop_requested.store(true, Ordering::SeqCst);
        self.audio_ring.clear();
        if let Ok(mut ap) = self.audio_player.lock() {
            if let Some(ref mut player) = *ap {
                player.stop();
            }
            *ap = None;
        }
        if let Ok(mut cs) = self.control_stream.lock() {
            if let Some(ref mut stream) = *cs {
                // Restore phone screen if it was turned off (POWER_MODE_NORMAL + KEYCODE_WAKEUP).
                if self.turn_screen_off.load(Ordering::SeqCst) {
                    let _ = stream.write_all(&scrcpy_protocol::build_set_display_power_msg(true));
                    let wake_down = scrcpy_protocol::build_inject_keycode_msg(
                        scrcpy_protocol::AKEY_EVENT_ACTION_DOWN,
                        scrcpy_protocol::KEYCODE_WAKEUP,
                        0,
                        scrcpy_protocol::AMETA_NONE,
                    );
                    let wake_up = scrcpy_protocol::build_inject_keycode_msg(
                        scrcpy_protocol::AKEY_EVENT_ACTION_UP,
                        scrcpy_protocol::KEYCODE_WAKEUP,
                        0,
                        scrcpy_protocol::AMETA_NONE,
                    );
                    let _ = stream.write_all(&wake_down);
                    let _ = stream.write_all(&wake_up);
                    let _ = stream.flush();
                }
                let _ = stream.shutdown(Shutdown::Both);
            }
            *cs = None;
        }
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
    }

    pub fn stop(&mut self) {
        self.stop_worker_only();
        if let Ok(mut p) = self.phase.lock() {
            *p = SessionPhase::Idle;
        }
    }
}

impl Drop for CastSession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_single_attempt(
    device: &AndroidDevice,
    adb_path: &PathBuf,
    server_jar_path: &PathBuf,
    server_version: &str,
    profile: &EncodingProfile,
    video_codec: VideoCodec,
    stay_awake: bool,
    turn_screen_off: &Arc<AtomicBool>,
    clipboard_autosync: &Arc<AtomicBool>,
    last_synced_clipboard: &Arc<Mutex<String>>,
    clipboard_seq: &Arc<AtomicU64>,
    audio_device: Option<&str>,
    audio_volume: f32,
    audio_muted: bool,
    phase: &Arc<Mutex<SessionPhase>>,
    frame_slot: &Arc<LatestFrameSlot>,
    video_metrics: &Arc<VideoMetrics>,
    audio_ring: &Arc<AudioRingBuffer>,
    audio_player: &Arc<Mutex<Option<AudioPlayer>>>,
    audio_status: &Arc<Mutex<AudioStatus>>,
    active_codec_label: &Arc<Mutex<String>>,
    control_stream_holder: &Arc<Mutex<Option<TcpStream>>>,
    stop_requested: &Arc<AtomicBool>,
    ctx: &egui::Context,
    viewport_id: egui::ViewportId,
) -> Result<(), String> {
    let set_step = |step: ConnectingStep| {
        if let Ok(mut p) = phase.lock() {
            *p = SessionPhase::Connecting {
                device_model: device.model.clone(),
                step,
            };
        }
        ctx.request_repaint();
        ctx.request_repaint_of(viewport_id);
    };

    // Step 1: Push scrcpy-server JAR
    set_step(ConnectingStep::PushingServer);
    adb::push_file(adb_path, &device.serial, server_jar_path, REMOTE_SERVER_PATH)?;
    if stop_requested.load(Ordering::SeqCst) {
        return Ok(());
    }

    // Step 2: Open ADB tunnel forward
    set_step(ConnectingStep::OpeningTunnel);
    let scid = scrcpy_protocol::generate_scid();
    let local_port = scrcpy_protocol::allocate_local_port()?;
    let audio_enabled = device.audio_capable() && profile.audio_codec != AudioCodec::Off;

    let opts = ScrcpyLaunchOptions {
        scid,
        max_size: profile.max_resolution.scrcpy_max_size(),
        max_fps: profile.max_fps,
        video_codec,
        video_bit_rate: profile.video_bitrate_bps(device.connection.is_wifi()),
        audio_enabled,
        audio_codec: profile.audio_codec,
        audio_bit_rate: profile.audio_bitrate_bps(),
        stay_awake,
        clipboard_autosync: clipboard_autosync.load(Ordering::SeqCst),
        turn_screen_off: turn_screen_off.load(Ordering::SeqCst),
    };

    adb::forward_tcp(adb_path, &device.serial, local_port, &opts.abstract_socket_name())?;

    // Guard ensures adb forward and server child are ALWAYS cleaned up on exit.
    struct CleanupGuard {
        adb_path: PathBuf,
        serial: String,
        local_port: u16,
        server_child: Option<Child>,
    }
    impl Drop for CleanupGuard {
        fn drop(&mut self) {
            if let Some(ref mut child) = self.server_child {
                let _ = child.kill();
                let _ = child.wait();
            }
            adb::remove_forward(&self.adb_path, &self.serial, self.local_port);
        }
    }

    let server_args = opts.build_server_args(server_version);
    let mut child = adb::spawn_scrcpy_server(adb_path, &device.serial, REMOTE_SERVER_PATH, &server_args)?;
    if let Some(stderr) = child.stderr.take() {
        crate::diagnostics::spawn_stderr_drain(stderr, "scrcpy-server");
    }
    let mut _cleanup = CleanupGuard {
        adb_path: adb_path.clone(),
        serial: device.serial.clone(),
        local_port,
        server_child: Some(child),
    };

    // Step 3: Connect TCP sockets (video, optional audio, control)
    set_step(ConnectingStep::StartingStream);
    let mut video_socket = connect_with_retry(local_port, stop_requested)?;
    video_socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .ok();
    video_socket.set_nodelay(true).ok();

    let audio_socket = if audio_enabled {
        let sock = connect_socket(local_port)?;
        sock.set_read_timeout(Some(Duration::from_millis(500))).ok();
        sock.set_nodelay(true).ok();
        Some(sock)
    } else {
        None
    };

    let mut ctrl_socket = connect_socket(local_port)?;
    ctrl_socket.set_nodelay(true).ok();

    // Read device metadata (64 bytes) + video codec metadata (12 bytes) on video socket.
    // (Dummy byte was already consumed in `connect_with_retry`.)
    let mut dev_meta_buf = [0u8; 64];
    read_exact_interruptible(&mut video_socket, &mut dev_meta_buf, &[stop_requested])
        .map_err(|e| format!("Failed reading device metadata: {}", e))?;
    let _device_name = scrcpy_protocol::parse_device_meta(&dev_meta_buf);

    let mut video_meta_buf = [0u8; 12];
    read_exact_interruptible(&mut video_socket, &mut video_meta_buf, &[stop_requested])
        .map_err(|e| format!("Failed reading video codec metadata: {}", e))?;
    let _video_meta = scrcpy_protocol::parse_video_codec_meta(&video_meta_buf);

    if let Ok(mut lbl) = active_codec_label.lock() {
        *lbl = video_codec.label().to_string();
    }

    // Apply latest Turn Phone Screen Off state if enabled (preserved across auto-reconnects).
    if turn_screen_off.load(Ordering::SeqCst) {
        let _ = ctrl_socket.write_all(&scrcpy_protocol::build_set_display_power_msg(false));
        let _ = ctrl_socket.flush();
    }
    let ctrl_read_clone = ctrl_socket.try_clone().ok();
    let ctrl_sock_shutdown = ctrl_socket.try_clone().ok();
    if let Ok(mut holder) = control_stream_holder.lock() {
        *holder = Some(ctrl_socket);
    }

    // Start 2-way clipboard threads (Android -> PC reader & PC -> Android watcher).
    let ctrl_stop = Arc::new(AtomicBool::new(false));
    let ctrl_reader_thread = ctrl_read_clone.map(|mut r_sock| {
        let c_stop = Arc::clone(&ctrl_stop);
        let g_stop = Arc::clone(stop_requested);
        let c_enabled = Arc::clone(clipboard_autosync);
        let c_last = Arc::clone(last_synced_clipboard);
        thread::Builder::new()
            .name("drust-ctrl-reader".to_string())
            .spawn(move || {
                while !c_stop.load(Ordering::SeqCst) && !g_stop.load(Ordering::SeqCst) {
                    let mut type_buf = [0u8; 1];
                    if read_exact_interruptible(&mut r_sock, &mut type_buf, &[&c_stop, &g_stop])
                        .is_err()
                    {
                        break;
                    }
                    match type_buf[0] {
                        scrcpy_protocol::SC_DEVICE_MSG_TYPE_CLIPBOARD => {
                            let mut len_buf = [0u8; 4];
                            if read_exact_interruptible(
                                &mut r_sock,
                                &mut len_buf,
                                &[&c_stop, &g_stop],
                            )
                            .is_err()
                            {
                                break;
                            }
                            let len = u32::from_be_bytes(len_buf) as usize;
                            if len == 0 {
                                continue;
                            }
                            if len > scrcpy_protocol::MAX_CLIPBOARD_BYTES * 2 {
                                // Guard against corrupt/excessive allocation.
                                break;
                            }
                            let mut data = vec![0u8; len];
                            if read_exact_interruptible(&mut r_sock, &mut data, &[&c_stop, &g_stop])
                                .is_err()
                            {
                                break;
                            }
                            if c_enabled.load(Ordering::SeqCst) {
                                let raw_text = String::from_utf8_lossy(&data);
                                let text = scrcpy_protocol::truncate_utf8_bytes(
                                    &raw_text,
                                    scrcpy_protocol::MAX_CLIPBOARD_BYTES,
                                )
                                .to_string();
                                if !text.is_empty() {
                                    let is_duplicate = c_last
                                        .lock()
                                        .map(|last| *last == text)
                                        .unwrap_or(false);
                                    if !is_duplicate {
                                        if let Ok(mut last) = c_last.lock() {
                                            *last = text.clone();
                                        }
                                        if let Ok(mut cb) = arboard::Clipboard::new() {
                                            if let Err(e) = cb.set_text(text) {
                                                log::debug!(
                                                    "Failed to write Android clipboard to PC: {}",
                                                    e
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        scrcpy_protocol::SC_DEVICE_MSG_TYPE_ACK_CLIPBOARD => {
                            let mut seq_buf = [0u8; 8];
                            if read_exact_interruptible(
                                &mut r_sock,
                                &mut seq_buf,
                                &[&c_stop, &g_stop],
                            )
                            .is_err()
                            {
                                break;
                            }
                        }
                        scrcpy_protocol::SC_DEVICE_MSG_TYPE_UHID_OUTPUT => {
                            let mut hdr = [0u8; 4];
                            if read_exact_interruptible(&mut r_sock, &mut hdr, &[&c_stop, &g_stop])
                                .is_err()
                            {
                                break;
                            }
                            let len = u16::from_be_bytes([hdr[2], hdr[3]]) as usize;
                            let mut skip = vec![0u8; len];
                            if len > 0
                                && read_exact_interruptible(
                                    &mut r_sock,
                                    &mut skip,
                                    &[&c_stop, &g_stop],
                                )
                                .is_err()
                            {
                                break;
                            }
                        }
                        _ => break,
                    }
                }
            })
            .ok()
    });

    let clip_watch_thread = {
        let c_stop = Arc::clone(&ctrl_stop);
        let g_stop = Arc::clone(stop_requested);
        let c_enabled = Arc::clone(clipboard_autosync);
        let c_last = Arc::clone(last_synced_clipboard);
        let c_seq = Arc::clone(clipboard_seq);
        let c_stream = Arc::clone(control_stream_holder);
        thread::Builder::new()
            .name("drust-clip-watch".to_string())
            .spawn(move || {
                // Seed with current PC clipboard so connecting does not unexpectedly overwrite Android clipboard.
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    if let Ok(initial) = cb.get_text() {
                        let capped = scrcpy_protocol::truncate_utf8_bytes(
                            &initial,
                            scrcpy_protocol::MAX_CLIPBOARD_BYTES,
                        )
                        .to_string();
                        if let Ok(mut last) = c_last.lock() {
                            if last.is_empty() {
                                *last = capped;
                            }
                        }
                    }
                }
                while !c_stop.load(Ordering::SeqCst) && !g_stop.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(500));
                    if c_stop.load(Ordering::SeqCst)
                        || g_stop.load(Ordering::SeqCst)
                        || !c_enabled.load(Ordering::SeqCst)
                    {
                        continue;
                    }
                    let Ok(mut cb) = arboard::Clipboard::new() else {
                        continue;
                    };
                    let Ok(text) = cb.get_text() else {
                        continue;
                    };
                    if text.is_empty() {
                        continue;
                    }
                    let capped = scrcpy_protocol::truncate_utf8_bytes(
                        &text,
                        scrcpy_protocol::MAX_CLIPBOARD_BYTES,
                    )
                    .to_string();
                    let changed = c_last
                        .lock()
                        .map(|mut last| {
                            if *last != capped {
                                *last = capped.clone();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if changed {
                        let seq = c_seq.fetch_add(1, Ordering::Relaxed);
                        let msg = scrcpy_protocol::build_set_clipboard_msg(seq, false, &capped);
                        if let Ok(mut guard) = c_stream.lock() {
                            if let Some(ref mut stream) = *guard {
                                let _ = stream.write_all(&msg);
                                let _ = stream.flush();
                            }
                        }
                    }
                }
            })
            .ok()
    };

    // Start video decoder
    let ctx_for_video = ctx.clone();
    let mut video_decoder = VideoDecoder::spawn(
        video_codec,
        Arc::clone(frame_slot),
        Arc::clone(video_metrics),
        move || {
            // `show_viewport_immediate` renders inside the root `App::update()`,
            // so we must wake BOTH the root viewport and the secondary viewport.
            ctx_for_video.request_repaint();
            ctx_for_video.request_repaint_of(viewport_id);
        },
    )?;

    // Start audio thread & WASAPI player if enabled
    let audio_stop = Arc::new(AtomicBool::new(false));
    let mut audio_sock_shutdown: Option<TcpStream> = None;
    let mut audio_thread: Option<JoinHandle<()>> = None;

    if let Some(mut a_sock) = audio_socket {
        let mut codec_buf = [0u8; 4];
        if read_exact_interruptible(&mut a_sock, &mut codec_buf, &[stop_requested]).is_ok() {
            let codec_id = scrcpy_protocol::parse_audio_codec_meta(&codec_buf);
            let resolved_codec = match codec_id {
                CODEC_ID_OPUS => Some(AudioCodec::Opus),
                CODEC_ID_RAW => Some(AudioCodec::Raw),
                CODEC_ID_AAC => Some(AudioCodec::Aac),
                _ => None, // 0 = disabled, 1 = error on device
            };

            if let Some(ac) = resolved_codec {
                audio_ring.set_target_buffer_ms(profile.audio_buffer_ms);
                audio_ring.clear();

                match AudioPlayer::new(
                    Arc::clone(audio_ring),
                    audio_volume,
                    audio_muted,
                    audio_device.map(|s| s.to_string()),
                ) {
                    Ok(player) => {
                        let out_sample_rate = player.sample_rate();
                        if let Ok(mut ap) = audio_player.lock() {
                            *ap = Some(player);
                        }
                        if let Ok(mut st) = audio_status.lock() {
                            *st = if audio_muted {
                                AudioStatus::Muted
                            } else {
                                AudioStatus::Active(ac.label().to_string())
                            };
                        }
                        audio_sock_shutdown = a_sock.try_clone().ok();
                        let a_ring = Arc::clone(audio_ring);
                        let a_stop = Arc::clone(&audio_stop);
                        let g_stop = Arc::clone(stop_requested);
                        audio_thread = thread::Builder::new()
                            .name("drust-audio-demux".to_string())
                            .spawn(move || {
                                let Ok(mut decoder) =
                                    AudioDecoder::start(ac, a_ring, out_sample_rate)
                                else {
                                    return;
                                };
                                let mut payload_buf = Vec::with_capacity(8192);
                                while !a_stop.load(Ordering::SeqCst)
                                    && !g_stop.load(Ordering::SeqCst)
                                {
                                    let mut hdr_buf = [0u8; 12];
                                    if read_exact_interruptible(
                                        &mut a_sock,
                                        &mut hdr_buf,
                                        &[&a_stop, &g_stop],
                                    )
                                    .is_err()
                                    {
                                        break;
                                    }
                                    let hdr = scrcpy_protocol::parse_packet_header(&hdr_buf);
                                    if hdr.size as usize > 4 * 1024 * 1024 {
                                        break;
                                    }
                                    payload_buf.resize(hdr.size as usize, 0);
                                    if read_exact_interruptible(
                                        &mut a_sock,
                                        &mut payload_buf,
                                        &[&a_stop, &g_stop],
                                    )
                                    .is_err()
                                    {
                                        break;
                                    }
                                    if decoder.feed_packet(&payload_buf, hdr.is_config).is_err() {
                                        break;
                                    }
                                }
                                decoder.stop();
                            })
                            .ok();
                    }
                    Err(e) => {
                        log::warn!("WASAPI audio init failed, continuing video-only: {}", e);
                        if let Ok(mut st) = audio_status.lock() {
                            *st = AudioStatus::VideoOnly;
                        }
                    }
                }
            } else if let Ok(mut st) = audio_status.lock() {
                *st = AudioStatus::VideoOnly;
            }
        }
    } else if let Ok(mut st) = audio_status.lock() {
        *st = if !device.audio_capable() {
            AudioStatus::VideoOnly
        } else {
            AudioStatus::Off
        };
    }

    // Mark session as live!
    if let Ok(mut p) = phase.lock() {
        *p = SessionPhase::Streaming;
    }
    ctx.request_repaint();
    ctx.request_repaint_of(viewport_id);

    // Main video packet demux loop
    let mut payload_buf = Vec::with_capacity(256 * 1024);
    let mut loop_err: Result<(), String> = Ok(());
    let mut seen_initial_config = false;

    while !stop_requested.load(Ordering::SeqCst) {
        let mut hdr_buf = [0u8; 12];
        match read_exact_interruptible(&mut video_socket, &mut hdr_buf, &[stop_requested]) {
            Ok(()) => {}
            Err(e) => {
                loop_err = Err(format!("Video stream disconnected: {}", e));
                break;
            }
        }
        let hdr = scrcpy_protocol::parse_packet_header(&hdr_buf);
        if hdr.size as usize > 16 * 1024 * 1024 {
            loop_err = Err("Invalid video packet size".to_string());
            break;
        }
        payload_buf.resize(hdr.size as usize, 0);
        if let Err(e) =
            read_exact_interruptible(&mut video_socket, &mut payload_buf, &[stop_requested])
        {
            loop_err = Err(format!("Video payload read failed: {}", e));
            break;
        }

        // Seamless zero-disconnect orientation/resolution change handling:
        // When the phone rotates (Portrait <-> Landscape), scrcpy-server keeps all sockets
        // alive and emits a new PACKET_FLAG_CONFIG (SPS/PPS) packet. Respawn only the local
        // FFmpeg video decoder so the new resolution renders in ~40ms with zero audio drop.
        if hdr.is_config {
            if !seen_initial_config {
                seen_initial_config = true;
            } else {
                log::info!(
                    "Mid-stream video config packet ({} bytes); respawning local video decoder seamlessly",
                    payload_buf.len()
                );
                video_decoder.stop();
                let ctx_for_respawn = ctx.clone();
                match VideoDecoder::spawn(
                    video_codec,
                    Arc::clone(frame_slot),
                    Arc::clone(video_metrics),
                    move || {
                        ctx_for_respawn.request_repaint();
                        ctx_for_respawn.request_repaint_of(viewport_id);
                    },
                ) {
                    Ok(fresh_decoder) => {
                        video_decoder = fresh_decoder;
                    }
                    Err(e) => {
                        loop_err = Err(format!(
                            "Failed to respawn video decoder on orientation change: {}",
                            e
                        ));
                        break;
                    }
                }
            }
        }

        video_metrics.record_packet_bytes(payload_buf.len());
        if let Err(e) = video_decoder.write_packet(&payload_buf) {
            loop_err = Err(format!("Video decoder write failed: {}", e));
            break;
        }
    }

    audio_stop.store(true, Ordering::SeqCst);
    ctrl_stop.store(true, Ordering::SeqCst);
    if let Some(ref sock) = audio_sock_shutdown {
        let _ = sock.shutdown(Shutdown::Both);
    }
    if let Some(ref sock) = ctrl_sock_shutdown {
        let _ = sock.shutdown(Shutdown::Both);
    }
    video_decoder.stop();
    if let Some(h) = audio_thread {
        let _ = h.join();
    }
    if let Some(Some(h)) = ctrl_reader_thread {
        let _ = h.join();
    }
    if let Some(h) = clip_watch_thread {
        let _ = h.join();
    }

    loop_err
}

/// Connects to the forwarded scrcpy server port and waits for the 1-byte dummy handshake.
fn connect_with_retry(port: u16, stop_requested: &AtomicBool) -> Result<TcpStream, String> {
    let deadline = Instant::now() + Duration::from_secs(6);
    while Instant::now() < deadline {
        if stop_requested.load(Ordering::SeqCst) {
            return Err("Cancelled".to_string());
        }
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
            stream
                .set_read_timeout(Some(Duration::from_millis(400)))
                .ok();
            let mut dummy = [0u8; 1];
            match stream.read_exact(&mut dummy) {
                Ok(()) => return Ok(stream),
                Err(_) => {
                    // Server hasn't accepted on Android side yet; retry shortly.
                    thread::sleep(Duration::from_millis(80));
                }
            }
        } else {
            thread::sleep(Duration::from_millis(80));
        }
    }
    Err("Timed out waiting for scrcpy-server handshake on device".to_string())
}

fn connect_socket(port: u16) -> Result<TcpStream, String> {
    TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| format!("Failed to connect secondary stream socket: {}", e))
}

fn read_exact_interruptible(
    stream: &mut TcpStream,
    buf: &mut [u8],
    stop_flags: &[&AtomicBool],
) -> std::io::Result<()> {
    let mut offset = 0;
    while offset < buf.len() {
        if stop_flags.iter().any(|f| f.load(Ordering::SeqCst)) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "Stopped",
            ));
        }
        match stream.read(&mut buf[offset..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "EOF",
                ));
            }
            Ok(n) => offset += n,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
