pub mod control_hub;
pub mod icons;
pub mod modals;
pub mod viewport;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::adb::{self, AndroidDevice, DevicePropsCache};
use crate::audio;
use crate::config::{normalize_wifi_endpoint, AppConfig, ViewportMode};
use crate::scrcpy_protocol;
use crate::session::{CastSession, SessionEvent};
use crate::theme::apply_drust_theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NavTab {
    #[default]
    Stage,
    Video,
    Audio,
    Settings,
}

impl NavTab {
    pub const ALL: [NavTab; 4] = [NavTab::Stage, NavTab::Video, NavTab::Audio, NavTab::Settings];

    pub fn label(self) -> &'static str {
        match self {
            NavTab::Stage => "Stage",
            NavTab::Video => "Video",
            NavTab::Audio => "Audio",
            NavTab::Settings => "Settings",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    Green,
    Amber,
    Red,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub tone: ToastTone,
    pub text: String,
    pub created_at: Instant,
    pub auto_dismiss: bool,
}

pub enum BgResult {
    DevicesPolled(Result<Vec<AndroidDevice>, String>),
    WifiConnected {
        endpoint: String,
        result: Result<String, String>,
    },
    UsbSwitchedToWifi {
        serial: String,
        result: Result<String, String>,
    },
    WifiDisconnected {
        endpoint: String,
        result: Result<(), String>,
    },
}

pub enum BgCommand {
    PollNow,
    UpdateAdbPath(Option<PathBuf>),
    ConnectWifi(String),
    SwitchUsbToWifi(String),
    DisconnectWifi(String),
}

pub struct ViewportUiState {
    pub texture: Option<egui::TextureHandle>,
    pub texture_is_docked: Option<bool>,
    pub scale_one_to_one: bool,
    pub hud_pinned: bool,
    pub applied_always_on_top: Option<bool>,
    pub last_display_dims: Option<(u32, u32)>,
    pub last_pointer_pos: Option<egui::Pos2>,
    pub last_pointer_move: Option<Instant>,
    pub touch_state: crate::input::TouchInputState,
}

impl Default for ViewportUiState {
    fn default() -> Self {
        Self {
            texture: None,
            texture_is_docked: None,
            scale_one_to_one: false,
            hud_pinned: false,
            applied_always_on_top: None,
            last_display_dims: None,
            last_pointer_pos: None,
            last_pointer_move: None,
            touch_state: crate::input::TouchInputState::default(),
        }
    }
}

pub struct DrustCastApp {
    pub config: AppConfig,
    pub active_tab: NavTab,
    pub stage_devices_expanded: bool,
    pub adb_path: Option<PathBuf>,
    pub server_jar: Option<(PathBuf, String)>,
    pub devices: Vec<AndroidDevice>,
    pub audio_devices: Vec<String>,
    pub is_scanning: bool,
    pub switching_serial: Option<String>,

    pub active_session: Option<CastSession>,
    pub viewport_id: egui::ViewportId,
    pub viewport_state: ViewportUiState,

    pub toasts: Vec<ToastMessage>,
    next_toast_id: u64,
    pub copied_report_at: Option<Instant>,
    pub video_dirty: bool,
    pub video_saved_at: Option<Instant>,

    // Modals
    pub show_wifi_modal: bool,
    pub wifi_input: String,
    pub wifi_connecting: bool,
    pub wifi_error: Option<String>,

    pub show_adb_modal: bool,

    bg_tx: Sender<BgCommand>,
    bg_rx: Receiver<BgResult>,
}

impl DrustCastApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_drust_theme(&cc.egui_ctx);

        let config = AppConfig::load();
        let adb_path = adb::detect_adb(config.custom_adb_path.as_deref());
        let server_jar = scrcpy_protocol::locate_server_jar();
        let audio_devices = audio::list_output_devices();

        let (cmd_tx, cmd_rx) = mpsc::channel::<BgCommand>();
        let (res_tx, res_rx) = mpsc::channel::<BgResult>();

        let initial_adb = adb_path.clone();
        let poll_ctx = cc.egui_ctx.clone();

        thread::Builder::new()
            .name("drust-adb-poller".to_string())
            .spawn(move || {
                let mut current_adb = initial_adb;
                let mut props_cache: HashMap<String, DevicePropsCache> = HashMap::new();
                let mut last_poll = Instant::now() - Duration::from_secs(10);

                loop {
                    // Check commands with short timeout so we poll every 2 seconds.
                    match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(BgCommand::UpdateAdbPath(new_path)) => {
                            current_adb = new_path;
                            props_cache.clear();
                            last_poll = Instant::now() - Duration::from_secs(10);
                        }
                        Ok(BgCommand::PollNow) => {
                            last_poll = Instant::now() - Duration::from_secs(10);
                        }
                        Ok(BgCommand::ConnectWifi(endpoint)) => {
                            let res = if let Some(ref adb) = current_adb {
                                adb::connect_wifi(adb, &endpoint)
                            } else {
                                Err("ADB is not configured.".to_string())
                            };
                            let _ = res_tx.send(BgResult::WifiConnected {
                                endpoint,
                                result: res,
                            });
                            last_poll = Instant::now() - Duration::from_secs(10);
                            poll_ctx.request_repaint();
                        }
                        Ok(BgCommand::SwitchUsbToWifi(serial)) => {
                            let res = if let Some(ref adb) = current_adb {
                                adb::switch_usb_to_wifi(adb, &serial)
                            } else {
                                Err("ADB is not configured.".to_string())
                            };
                            let _ = res_tx.send(BgResult::UsbSwitchedToWifi {
                                serial,
                                result: res,
                            });
                            last_poll = Instant::now() - Duration::from_secs(10);
                            poll_ctx.request_repaint();
                        }
                        Ok(BgCommand::DisconnectWifi(endpoint)) => {
                            let res = if let Some(ref adb) = current_adb {
                                adb::disconnect_wifi(adb, &endpoint)
                            } else {
                                Err("ADB is not configured.".to_string())
                            };
                            let _ = res_tx.send(BgResult::WifiDisconnected {
                                endpoint,
                                result: res,
                            });
                            last_poll = Instant::now() - Duration::from_secs(10);
                            poll_ctx.request_repaint();
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }

                    if last_poll.elapsed() >= Duration::from_secs(2) {
                        last_poll = Instant::now();
                        if let Some(ref adb) = current_adb {
                            let polled = adb::list_devices(adb, &mut props_cache);
                            let _ = res_tx.send(BgResult::DevicesPolled(polled));
                            poll_ctx.request_repaint();
                        }
                    }
                }
            })
            .ok();

        Self {
            config,
            active_tab: NavTab::Stage,
            stage_devices_expanded: false,
            adb_path,
            server_jar,
            devices: Vec::new(),
            audio_devices,
            is_scanning: true,
            switching_serial: None,
            active_session: None,
            viewport_id: egui::ViewportId::from_hash_of("drust_cast_viewport"),
            viewport_state: ViewportUiState::default(),
            toasts: Vec::new(),
            next_toast_id: 1,
            copied_report_at: None,
            video_dirty: false,
            video_saved_at: None,
            show_wifi_modal: false,
            wifi_input: String::new(),
            wifi_connecting: false,
            wifi_error: None,
            show_adb_modal: false,
            bg_tx: cmd_tx,
            bg_rx: res_rx,
        }
    }

    pub fn push_toast(&mut self, tone: ToastTone, text: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id += 1;
        let auto_dismiss = tone != ToastTone::Red;
        self.toasts.push(ToastMessage {
            id,
            tone,
            text: text.into(),
            created_at: Instant::now(),
            auto_dismiss,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn save_config(&self) {
        if let Err(e) = self.config.save() {
            log::warn!("Could not persist config: {}", e);
        }
    }

    /// Saves video preset & custom encoding changes to disk, and automatically reconnects
    /// the active casting session so the new encoder settings take effect immediately.
    pub fn save_and_apply_video_settings(&mut self, ctx: &egui::Context) {
        self.config.custom_encoding = self.config.custom_encoding.clone().validated();
        self.save_config();
        self.video_dirty = false;
        self.video_saved_at = Some(Instant::now());

        if let Some(device) = self.active_session.as_ref().map(|s| s.device.clone()) {
            log::info!(
                "Video preset saved ({}); reconnecting cast on {}",
                self.config.active_preset.display_name(),
                device.model
            );
            self.stop_casting();
            self.start_casting(device, ctx);
            self.push_toast(
                ToastTone::Green,
                format!(
                    "Saved '{}' — reconnecting cast...",
                    self.config.active_preset.display_name()
                ),
            );
        } else {
            self.push_toast(
                ToastTone::Green,
                format!("Saved '{}' preset.", self.config.active_preset.display_name()),
            );
        }
    }

    /// Discards unsaved video preset/custom edits by restoring the persisted values.
    pub fn discard_video_changes(&mut self) {
        let persisted = AppConfig::load();
        self.config.active_preset = persisted.active_preset;
        self.config.custom_encoding = persisted.custom_encoding;
        self.video_dirty = false;
    }

    pub fn build_report_context(&self) -> crate::diagnostics::ReportContext {
        let adb_status = match &self.adb_path {
            Some(p) => format!("Ready ({})", p.display()),
            None => "Missing".to_string(),
        };
        let server_version = match &self.server_jar {
            Some((_, ver)) => format!("v{}", ver),
            None => "Missing".to_string(),
        };
        let device_summary = if let Some(ref sess) = self.active_session {
            format!(
                "{} ({}, Android {}, serial {}) [ACTIVE]",
                sess.device.model,
                sess.device.connection.label(),
                if sess.device.android_version.is_empty() {
                    "unknown"
                } else {
                    sess.device.android_version.as_str()
                },
                sess.device.serial
            )
        } else if self.devices.is_empty() {
            "None detected".to_string()
        } else {
            let names: Vec<String> = self
                .devices
                .iter()
                .map(|d| format!("{} ({})", d.model, d.connection.label()))
                .collect();
            format!("{} detected: {}", self.devices.len(), names.join(", "))
        };

        crate::diagnostics::ReportContext {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            adb_status,
            server_version,
            device_summary,
            preset_name: self.config.active_preset.display_name().to_string(),
            viewport_mode: self.config.viewport_mode.short_label().to_string(),
        }
    }

    pub fn copy_error_report(&mut self, ctx: &egui::Context) -> String {
        let report_ctx = self.build_report_context();
        let report = crate::diagnostics::build_error_report(&report_ctx);
        ctx.copy_text(report.clone());
        self.copied_report_at = Some(Instant::now());
        report
    }

    pub fn trigger_refresh(&mut self) {
        self.is_scanning = true;
        self.audio_devices = audio::list_output_devices();
        let _ = self.bg_tx.send(BgCommand::PollNow);
    }

    pub fn open_adb_file_picker(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Locate adb.exe")
            .add_filter("ADB Executable", &["exe"])
            .pick_file();

        if let Some(path) = picked {
            let path_str = path.to_string_lossy().to_string();
            self.config.custom_adb_path = Some(path_str);
            self.save_config();
            self.adb_path = Some(path.clone());
            self.show_adb_modal = false;
            self.is_scanning = true;
            let _ = self.bg_tx.send(BgCommand::UpdateAdbPath(Some(path)));
            self.push_toast(ToastTone::Green, "ADB path updated successfully.");
        }
    }

    pub fn reset_custom_adb_path(&mut self) {
        self.config.custom_adb_path = None;
        self.save_config();
        let detected = adb::detect_adb(None);
        self.adb_path = detected.clone();
        self.is_scanning = true;
        let _ = self.bg_tx.send(BgCommand::UpdateAdbPath(detected));
        self.push_toast(ToastTone::Green, "ADB path reset to auto-detect.");
    }

    pub fn toggle_turn_screen_off(&mut self) {
        self.config.turn_screen_off = !self.config.turn_screen_off;
        self.save_config();
        if let Some(ref mut sess) = self.active_session {
            sess.set_turn_screen_off(self.config.turn_screen_off);
        }
    }

    pub fn set_viewport_mode(&mut self, mode: ViewportMode) {
        if self.config.viewport_mode == mode {
            return;
        }
        self.config.viewport_mode = mode;
        self.save_config();
        // Drop GPU texture so the target egui::Context cleanly uploads the next frame.
        self.viewport_state.texture = None;
        self.viewport_state.texture_is_docked = None;
        self.viewport_state.last_display_dims = None;
        self.viewport_state.applied_always_on_top = None;
        self.viewport_state.touch_state = crate::input::TouchInputState::default();
    }

    /// Pulls the latest decoded frame into the active egui::Context (root ctx for Docked,
    /// viewport_ctx for Separate), safely resetting the texture handle on context switch.
    pub fn sync_viewport_texture(&mut self, ctx: &egui::Context, is_docked: bool) {
        if self.viewport_state.texture_is_docked != Some(is_docked) {
            self.viewport_state.texture = None;
            self.viewport_state.last_display_dims = None;
            self.viewport_state.applied_always_on_top = None;
            self.viewport_state.texture_is_docked = Some(is_docked);
        }

        if let Some(ref session) = self.active_session {
            if let Some(frame) = session.take_latest_frame() {
                let color_img =
                    egui::ColorImage::from_rgb([frame.width, frame.height], &frame.rgb);
                match self.viewport_state.texture {
                    Some(ref mut tex) => {
                        tex.set(color_img, egui::TextureOptions::LINEAR);
                    }
                    None => {
                        let tex = ctx.load_texture(
                            "drust_cast_video_frame",
                            color_img,
                            egui::TextureOptions::LINEAR,
                        );
                        self.viewport_state.texture = Some(tex);
                    }
                }
            }
        }
    }

    pub fn start_wifi_connect(&mut self, raw_input: &str) {
        let Some(endpoint) = normalize_wifi_endpoint(raw_input) else {
            self.wifi_error = Some(
                "Enter a valid IP address (e.g. 192.168.1.50 or 192.168.1.50:5555).".to_string(),
            );
            return;
        };
        self.wifi_connecting = true;
        self.wifi_error = None;
        let _ = self.bg_tx.send(BgCommand::ConnectWifi(endpoint));
    }

    pub fn trigger_switch_usb_to_wifi(&mut self, serial: String) {
        self.switching_serial = Some(serial.clone());
        let _ = self.bg_tx.send(BgCommand::SwitchUsbToWifi(serial));
    }

    pub fn trigger_disconnect_wifi(&mut self, endpoint: String) {
        let _ = self.bg_tx.send(BgCommand::DisconnectWifi(endpoint));
    }

    pub fn start_casting(&mut self, device: AndroidDevice, ctx: &egui::Context) {
        if self.active_session.is_some() {
            return;
        }
        let Some(adb_path) = self.adb_path.clone() else {
            self.push_toast(
                ToastTone::Red,
                "ADB not found. Select your adb.exe path to begin.",
            );
            return;
        };
        let Some((jar_path, version)) = self.server_jar.clone() else {
            self.push_toast(
                ToastTone::Red,
                "scrcpy-server binary is missing in assets/scrcpy-server.",
            );
            return;
        };

        self.viewport_state = ViewportUiState::default();
        self.active_tab = NavTab::Stage;
        self.stage_devices_expanded = false;
        let session = CastSession::start(
            device,
            adb_path,
            jar_path,
            version,
            &self.config,
            ctx.clone(),
            self.viewport_id,
        );
        self.active_session = Some(session);
        ctx.request_repaint();
    }

    pub fn stop_casting(&mut self) {
        if let Some(mut session) = self.active_session.take() {
            session.stop();
        }
        self.viewport_state.texture = None;
        self.viewport_state.texture_is_docked = None;
        self.viewport_state.last_display_dims = None;
        self.viewport_state.touch_state = crate::input::TouchInputState::default();
    }

    fn process_background_results(&mut self) {
        while let Ok(msg) = self.bg_rx.try_recv() {
            match msg {
                BgResult::DevicesPolled(res) => {
                    self.is_scanning = false;
                    if let Ok(list) = res {
                        self.devices = list;
                    }
                }
                BgResult::WifiConnected { endpoint, result } => {
                    self.wifi_connecting = false;
                    match result {
                        Ok(ep) => {
                            self.config.add_recent_wifi_ip(&ep);
                            self.save_config();
                            self.show_wifi_modal = false;
                            self.wifi_error = None;
                            self.wifi_input.clear();
                            self.push_toast(
                                ToastTone::Green,
                                format!("Connected to {} over Wi-Fi.", ep),
                            );
                        }
                        Err(err) => {
                            let _ = endpoint;
                            self.wifi_error = Some(err);
                        }
                    }
                }
                BgResult::UsbSwitchedToWifi { serial, result } => {
                    if self.switching_serial.as_deref() == Some(serial.as_str()) {
                        self.switching_serial = None;
                    }
                    match result {
                        Ok(endpoint) => {
                            self.config.add_recent_wifi_ip(&endpoint);
                            self.save_config();
                            self.push_toast(
                                ToastTone::Green,
                                format!(
                                    "Wi-Fi ready ({}). You can safely unplug the USB cable.",
                                    endpoint
                                ),
                            );
                        }
                        Err(err) => {
                            self.push_toast(ToastTone::Red, err);
                        }
                    }
                }
                BgResult::WifiDisconnected { endpoint, result } => {
                    if let Err(err) = result {
                        self.push_toast(
                            ToastTone::Red,
                            format!("Failed to disconnect {}: {}", endpoint, err),
                        );
                    }
                }
            }
        }

        // Drain session events (e.g. H.264 fallback toast)
        let events = self
            .active_session
            .as_ref()
            .map(|s| s.drain_events())
            .unwrap_or_default();
        for ev in events {
            match ev {
                SessionEvent::H264Fallback => {
                    self.push_toast(
                        ToastTone::Amber,
                        "Switched to H.264 / Software decode for compatibility.",
                    );
                }
                SessionEvent::ToastError(msg) => {
                    self.push_toast(ToastTone::Red, msg);
                }
            }
        }

        // Auto-dismiss non-error toasts after 5 seconds.
        self.toasts
            .retain(|t| !t.auto_dismiss || t.created_at.elapsed() < Duration::from_secs(5));
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let toggle_clean_feed = ctx.input(|i| {
            i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::C)
        });
        if toggle_clean_feed {
            self.config.clean_feed = !self.config.clean_feed;
            self.save_config();
        }

        if !self.show_wifi_modal && !self.show_adb_modal && !ctx.wants_keyboard_input() {
            let nav_shortcut = ctx.input(|i| {
                if i.modifiers.ctrl && !i.modifiers.shift && !i.modifiers.alt {
                    if i.key_pressed(egui::Key::Num1) {
                        return Some(NavTab::Stage);
                    }
                    if i.key_pressed(egui::Key::Num2) {
                        return Some(NavTab::Video);
                    }
                    if i.key_pressed(egui::Key::Num3) {
                        return Some(NavTab::Audio);
                    }
                    if i.key_pressed(egui::Key::Num4) {
                        return Some(NavTab::Settings);
                    }
                }
                None
            });
            if let Some(tab) = nav_shortcut {
                self.active_tab = tab;
            }
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.show_wifi_modal {
                self.show_wifi_modal = false;
                self.wifi_error = None;
            }
            if self.show_adb_modal {
                self.show_adb_modal = false;
            }
        }
    }
}

impl eframe::App for DrustCastApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_background_results();
        self.handle_global_shortcuts(ctx);

        // In Combined (Docked) mode, always drain and upload frames to the root context
        // even when viewing Video/Audio/Settings tabs so frames never back up.
        if self.active_session.is_some() && self.config.viewport_mode.is_docked() {
            self.sync_viewport_texture(ctx, true);
        }

        // Render Studio Shell (Left Nav Rail + Top Header + Active Menu)
        control_hub::render_control_hub(self, ctx);

        // Render Modals
        modals::render_modals(self, ctx);

        // Render Separate Casting Viewport (Window 2) ONLY when active & Separate mode
        if self.active_session.is_some() && self.config.viewport_mode == ViewportMode::Separate {
            viewport::render_casting_viewport(self, ctx);
        }

        if let Some(at) = self.copied_report_at {
            if at.elapsed() >= Duration::from_secs(2) {
                self.copied_report_at = None;
            }
        }

        if self.active_session.is_some() {
            // Keep video viewport & telemetry responsive even if Control Hub is unfocused
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.copied_report_at.is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_casting();
        self.save_config();
    }
}
