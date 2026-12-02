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

use crate::adb::{
    self, AndroidDevice, BatteryThermalInfo, DevicePropsCache, DeviceState, MdnsService,
};
use crate::audio;
use crate::config::{
    extract_endpoint_host, normalize_pairing_code, normalize_pairing_endpoint,
    normalize_wifi_endpoint, AppConfig, ViewportMode,
};
use crate::scrcpy_protocol;
use crate::session::{CastSession, SessionEvent};
use crate::theme::{apply_drust_theme, DrustColors};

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
    Blue,
    Amber,
    Red,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WifiModalTab {
    #[default]
    Connect,
    Pair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PairMode {
    #[default]
    Code,
    Qr,
}

#[derive(Debug, Clone)]
pub struct QrPairSession {
    pub service_name: String,
    pub password: String,
    pub payload: String,
}

impl QrPairSession {
    pub fn generate(nonce: u64) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let mut x = nanos ^ nonce.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next_u64 = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let sid = next_u64() & 0xFFFF_FFFF;
        // Official Android Studio Wireless Debugging QR prefix (`studio-...`) for universal OEM compatibility (including Xiaomi HyperOS).
        let service_name = format!("studio-{:08x}", sid);
        const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
        let mut password = String::with_capacity(10);
        for _ in 0..10 {
            let idx = (next_u64() as usize) % ALPHABET.len();
            password.push(ALPHABET[idx] as char);
        }
        let payload = format!("WIFI:T:ADB;S:{};P:{};;", service_name, password);
        Self {
            service_name,
            password,
            payload,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DropClassification {
    pub apk_count: usize,
    pub file_count: usize,
    pub folder_count: usize,
}

pub fn classify_dropped_paths(paths: &[PathBuf]) -> DropClassification {
    let mut out = DropClassification::default();
    for p in paths {
        if p.is_dir() {
            out.folder_count += 1;
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("apk"))
            .unwrap_or(false)
        {
            out.apk_count += 1;
        } else {
            out.file_count += 1;
        }
    }
    out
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
    WifiPaired {
        host: Option<String>,
        auto_connected_endpoint: Option<String>,
        result: Result<String, String>,
    },
    TransferProgress(String),
    TransferFinished {
        installed: Vec<String>,
        pushed: Vec<String>,
        errors: Vec<String>,
    },
    BatteryThermalPolled(Option<BatteryThermalInfo>),
    MdnsServicesPolled(Vec<MdnsService>),
    AdbServerReset(Result<(), String>),
}

pub enum BgCommand {
    RefreshWithCleanup,
    ResetAdbServer,
    UpdateAdbPath(Option<PathBuf>),
    SetActiveCastSerial(Option<String>),
    SetWifiModalOpen(bool),
    ConnectWifi(String),
    PairWifi {
        endpoint: String,
        code: String,
    },
    SetQrPairWatch(Option<(String, String)>),
    SwitchUsbToWifi(String),
    DisconnectWifi(String),
    TransferFiles {
        serial: String,
        device_model: String,
        paths: Vec<PathBuf>,
    },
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
    pub wifi_modal_tab: WifiModalTab,
    pub wifi_pair_mode: PairMode,
    pub wifi_input: String,
    pub wifi_pair_endpoint_input: String,
    pub wifi_pair_code_input: String,
    pub wifi_connecting: bool,
    pub wifi_pairing: bool,
    pub wifi_error: Option<String>,
    pub qr_pair_session: QrPairSession,
    pub qr_pair_watching: bool,
    pub wifi_modal_mdns_watching: bool,
    pub mdns_connect_services: Vec<MdnsService>,
    pub qr_mdns_status: String,
    qr_nonce: u64,

    pub show_adb_modal: bool,
    pub adb_resetting: bool,
    pub transfer_in_progress: Option<String>,
    pub battery_thermal: Option<BatteryThermalInfo>,
    pub overheat_alert_active: bool,
    last_overheat_toast_at: Option<Instant>,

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
                let mut qr_watch: Option<(String, String)> = None;
                let mut wifi_modal_open = false;
                let mut last_mdns_poll = Instant::now() - Duration::from_secs(10);
                let mut active_cast_serial: Option<String> = None;
                let mut last_battery_poll = Instant::now() - Duration::from_secs(10);

                loop {
                    // Check commands with short timeout so we poll every 2 seconds.
                    match cmd_rx.recv_timeout(Duration::from_millis(200)) {
                        Ok(BgCommand::UpdateAdbPath(new_path)) => {
                            current_adb = new_path;
                            props_cache.clear();
                            last_poll = Instant::now() - Duration::from_secs(10);
                        }
                        Ok(BgCommand::SetActiveCastSerial(serial)) => {
                            active_cast_serial = serial;
                            last_battery_poll = Instant::now() - Duration::from_secs(10);
                        }
                        Ok(BgCommand::SetWifiModalOpen(is_open)) => {
                            wifi_modal_open = is_open;
                            if is_open {
                                last_mdns_poll = Instant::now() - Duration::from_secs(10);
                            }
                        }
                        Ok(BgCommand::RefreshWithCleanup) => {
                            if let Some(ref adb) = current_adb {
                                let removed = adb::cleanup_offline_wifi_devices(adb);
                                if removed > 0 {
                                    log::info!(
                                        "Cleaned up {} stale offline Wi-Fi device(s) on refresh",
                                        removed
                                    );
                                }
                            }
                            last_poll = Instant::now() - Duration::from_secs(10);
                            last_mdns_poll = Instant::now() - Duration::from_secs(10);
                        }
                        Ok(BgCommand::ResetAdbServer) => {
                            let res = if let Some(ref adb) = current_adb {
                                props_cache.clear();
                                adb::restart_adb_server(adb)
                            } else {
                                Err("ADB is not configured.".to_string())
                            };
                            let _ = res_tx.send(BgResult::AdbServerReset(res));
                            last_poll = Instant::now() - Duration::from_secs(10);
                            last_mdns_poll = Instant::now() - Duration::from_secs(10);
                            poll_ctx.request_repaint();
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
                        Ok(BgCommand::PairWifi { endpoint, code }) => {
                            let host = extract_endpoint_host(&endpoint).map(|s| s.to_string());
                            let (res, auto_conn) = if let Some(ref adb) = current_adb {
                                match adb::pair_wifi(adb, &endpoint, &code) {
                                    Ok(ep) => {
                                        thread::sleep(Duration::from_millis(700));
                                        let discovered = host
                                            .as_deref()
                                            .and_then(|h| adb::discover_wifi_connect_endpoint(adb, h));
                                        let connected = discovered.and_then(|conn_ep| {
                                            adb::connect_wifi(adb, &conn_ep).ok()
                                        });
                                        (Ok(ep), connected)
                                    }
                                    Err(e) => (Err(e), None),
                                }
                            } else {
                                (Err("ADB is not configured.".to_string()), None)
                            };
                            let _ = res_tx.send(BgResult::WifiPaired {
                                host,
                                auto_connected_endpoint: auto_conn,
                                result: res,
                            });
                            last_poll = Instant::now() - Duration::from_secs(10);
                            poll_ctx.request_repaint();
                        }
                        Ok(BgCommand::SetQrPairWatch(watch)) => {
                            qr_watch = watch;
                            last_mdns_poll = Instant::now() - Duration::from_secs(10);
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
                        Ok(BgCommand::TransferFiles {
                            serial,
                            device_model,
                            paths,
                        }) => {
                            let Some(adb_for_xfer) = current_adb.clone() else {
                                let _ = res_tx.send(BgResult::TransferFinished {
                                    installed: Vec::new(),
                                    pushed: Vec::new(),
                                    errors: vec!["ADB is not configured.".to_string()],
                                });
                                poll_ctx.request_repaint();
                                continue;
                            };
                            let tx_clone = res_tx.clone();
                            let ctx_clone = poll_ctx.clone();
                            let _ = thread::Builder::new()
                                .name("drust-file-transfer".to_string())
                                .spawn(move || {
                                    let mut installed = Vec::new();
                                    let mut pushed = Vec::new();
                                    let mut errors = Vec::new();

                                    for path in paths {
                                        if path.is_dir() {
                                            continue;
                                        }
                                        let name = path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| "file".to_string());
                                        let is_apk = path
                                            .extension()
                                            .and_then(|e| e.to_str())
                                            .map(|e| e.eq_ignore_ascii_case("apk"))
                                            .unwrap_or(false);

                                        if is_apk {
                                            let _ = tx_clone.send(BgResult::TransferProgress(
                                                format!("Installing {} on {}...", name, device_model),
                                            ));
                                            ctx_clone.request_repaint();
                                            match adb::install_apk(&adb_for_xfer, &serial, &path) {
                                                Ok(n) => installed.push(n),
                                                Err(e) => errors.push(e),
                                            }
                                        } else {
                                            let _ = tx_clone.send(BgResult::TransferProgress(
                                                format!(
                                                    "Pushing {} to /sdcard/Download/...",
                                                    name
                                                ),
                                            ));
                                            ctx_clone.request_repaint();
                                            match adb::push_file_to_downloads(
                                                &adb_for_xfer,
                                                &serial,
                                                &path,
                                            ) {
                                                Ok(n) => pushed.push(n),
                                                Err(e) => errors.push(e),
                                            }
                                        }
                                    }

                                    let _ = tx_clone.send(BgResult::TransferFinished {
                                        installed,
                                        pushed,
                                        errors,
                                    });
                                    ctx_clone.request_repaint();
                                });
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }

                    let mdns_interval = if wifi_modal_open || qr_watch.is_some() {
                        Some(Duration::from_millis(1200))
                    } else if active_cast_serial.is_none() {
                        Some(Duration::from_secs(4))
                    } else {
                        None
                    };
                    if let Some(interval) = mdns_interval {
                        if last_mdns_poll.elapsed() >= interval {
                            last_mdns_poll = Instant::now();
                            if let Some(ref adb) = current_adb {
                                let services = adb::list_mdns_services(adb);
                                let _ = res_tx.send(BgResult::MdnsServicesPolled(services.clone()));

                                if let Some((ref svc_name, ref pass)) = qr_watch.clone() {
                                    let matched = services
                                        .iter()
                                        .find(|s| s.is_pairing() && s.instance_name == *svc_name)
                                        .or_else(|| services.iter().find(|s| s.is_pairing()));
                                    if let Some(svc) = matched {
                                        log::info!(
                                            "ADB mDNS pairing service discovered: {} at {}",
                                            svc.instance_name,
                                            svc.endpoint
                                        );
                                        let host = Some(svc.host.clone());
                                        let pair_res = adb::pair_wifi(adb, &svc.endpoint, pass);
                                        qr_watch = None;
                                        let auto_conn = if pair_res.is_ok() {
                                            thread::sleep(Duration::from_millis(700));
                                            adb::discover_wifi_connect_endpoint(adb, &svc.host)
                                                .and_then(|ep| adb::connect_wifi(adb, &ep).ok())
                                        } else {
                                            None
                                        };
                                        let _ = res_tx.send(BgResult::WifiPaired {
                                            host,
                                            auto_connected_endpoint: auto_conn,
                                            result: pair_res,
                                        });
                                        last_poll = Instant::now() - Duration::from_secs(10);
                                    }
                                }
                                poll_ctx.request_repaint();
                            }
                        }
                    }

                    if let Some(ref serial) = active_cast_serial {
                        if last_battery_poll.elapsed() >= Duration::from_secs(5) {
                            last_battery_poll = Instant::now();
                            if let Some(ref adb) = current_adb {
                                let info = adb::query_battery_thermal(adb, serial);
                                let _ = res_tx.send(BgResult::BatteryThermalPolled(info));
                                poll_ctx.request_repaint();
                            }
                        }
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
            wifi_modal_tab: WifiModalTab::Connect,
            wifi_pair_mode: PairMode::Code,
            wifi_input: String::new(),
            wifi_pair_endpoint_input: String::new(),
            wifi_pair_code_input: String::new(),
            wifi_connecting: false,
            wifi_pairing: false,
            wifi_error: None,
            qr_pair_session: QrPairSession::generate(1),
            qr_pair_watching: false,
            wifi_modal_mdns_watching: false,
            mdns_connect_services: Vec::new(),
            qr_mdns_status: "Listening via ADB mDNS — Scan on Android Wireless Debugging"
                .to_string(),
            qr_nonce: 2,
            show_adb_modal: false,
            adb_resetting: false,
            transfer_in_progress: None,
            battery_thermal: None,
            overheat_alert_active: false,
            last_overheat_toast_at: None,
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
        let _ = self.bg_tx.send(BgCommand::RefreshWithCleanup);
    }

    pub fn trigger_reset_adb_server(&mut self) {
        if self.active_session.is_some() || self.adb_resetting {
            return;
        }
        self.adb_resetting = true;
        self.is_scanning = true;
        self.mdns_connect_services.clear();
        self.push_toast(
            ToastTone::Blue,
            "Restarting ADB & refreshing Wi-Fi mDNS discovery...",
        );
        let _ = self.bg_tx.send(BgCommand::ResetAdbServer);
    }

    pub fn unconnected_mdns_connect_services(&self) -> Vec<MdnsService> {
        filter_unconnected_mdns_services(&self.mdns_connect_services, &self.devices)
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

    pub fn start_wifi_pair(&mut self, raw_endpoint: &str, raw_code: &str) {
        let Some(endpoint) = normalize_pairing_endpoint(raw_endpoint) else {
            self.wifi_error = Some(
                "Enter a valid pairing IP:PORT (e.g. 192.168.1.50:37123). Port is required."
                    .to_string(),
            );
            return;
        };
        let Some(code) = normalize_pairing_code(raw_code) else {
            self.wifi_error = Some(
                "Enter a valid 6-digit Wireless Debugging pairing code (e.g. 482910).".to_string(),
            );
            return;
        };
        self.wifi_pairing = true;
        self.wifi_error = None;
        let _ = self.bg_tx.send(BgCommand::PairWifi { endpoint, code });
    }

    pub fn set_qr_pair_watch(&mut self, enabled: bool) {
        if enabled {
            if !self.qr_pair_watching {
                self.qr_pair_watching = true;
                let _ = self.bg_tx.send(BgCommand::SetQrPairWatch(Some((
                    self.qr_pair_session.service_name.clone(),
                    self.qr_pair_session.password.clone(),
                ))));
            }
        } else if self.qr_pair_watching {
            self.qr_pair_watching = false;
            let _ = self.bg_tx.send(BgCommand::SetQrPairWatch(None));
        }
    }

    pub fn regenerate_qr_pair(&mut self) {
        self.qr_nonce = self.qr_nonce.wrapping_add(1);
        self.qr_pair_session = QrPairSession::generate(self.qr_nonce);
        self.wifi_error = None;
        if self.qr_pair_watching {
            let _ = self.bg_tx.send(BgCommand::SetQrPairWatch(Some((
                self.qr_pair_session.service_name.clone(),
                self.qr_pair_session.password.clone(),
            ))));
        }
    }

    pub fn set_wifi_modal_mdns_watch(&mut self, open: bool) {
        if self.wifi_modal_mdns_watching != open {
            self.wifi_modal_mdns_watching = open;
            let _ = self.bg_tx.send(BgCommand::SetWifiModalOpen(open));
        }
    }

    pub fn close_wifi_modal(&mut self) {
        self.show_wifi_modal = false;
        self.wifi_error = None;
        self.set_qr_pair_watch(false);
        self.set_wifi_modal_mdns_watch(false);
    }

    pub fn resolve_drop_target_device(&self) -> Option<(String, String)> {
        if let Some(ref session) = self.active_session {
            return Some((session.device.serial.clone(), session.device.model.clone()));
        }
        self.devices
            .iter()
            .find(|d| d.state == DeviceState::Online)
            .map(|d| (d.serial.clone(), d.model.clone()))
    }

    /// Renders the Obsidian Glass + Ice Cyan drag-and-drop overlay when files are hovered
    /// and dispatches background APK install / `/sdcard/Download/` push on drop.
    pub fn handle_file_drop_and_overlay(&mut self, ctx: &egui::Context, overlay_rect: egui::Rect) {
        let hovered_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .hovered_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        let hovered_any = ctx.input(|i| !i.raw.hovered_files.is_empty());

        if hovered_any {
            let target = self.resolve_drop_target_device();
            let class = classify_dropped_paths(&hovered_paths);
            let total_count = ctx.input(|i| i.raw.hovered_files.len());

            let (badge, title, accent_color) = if target.is_none() {
                (
                    "NO ONLINE DEVICE",
                    "Connect or start casting a device first".to_string(),
                    DrustColors::STATUS_AMBER,
                )
            } else if class.apk_count > 0 && class.file_count == 0 {
                (
                    "APK AUTO-INSTALL",
                    format!(
                        "Drop to Install APK ({} {})",
                        class.apk_count,
                        if class.apk_count == 1 { "file" } else { "files" }
                    ),
                    DrustColors::ACCENT_TEXT,
                )
            } else if class.apk_count > 0 && class.file_count > 0 {
                (
                    "APK & FILE TRANSFER",
                    format!("Drop to Install & Push ({} files)", class.apk_count + class.file_count),
                    DrustColors::ACCENT_TEXT,
                )
            } else {
                let n = if class.file_count > 0 {
                    class.file_count
                } else {
                    total_count
                };
                (
                    "FILE TRANSFER",
                    format!(
                        "Drop to Push to /sdcard/Download/ ({} {})",
                        n,
                        if n == 1 { "file" } else { "files" }
                    ),
                    DrustColors::ACCENT_TEXT,
                )
            };

            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drust_file_drop_overlay"),
            ));
            painter.rect_filled(overlay_rect, egui::Rounding::same(8.0), DrustColors::BG_HUD);
            painter.rect_stroke(
                overlay_rect.shrink(4.0),
                egui::Rounding::same(10.0),
                egui::Stroke::new(2.0_f32, accent_color),
            );

            let card_w = (overlay_rect.width() - 48.0).clamp(240.0, 380.0);
            let card_h = 136.0;
            let card_rect = egui::Rect::from_center_size(
                overlay_rect.center(),
                egui::vec2(card_w, card_h),
            );
            painter.rect_filled(
                card_rect,
                egui::Rounding::same(12.0),
                DrustColors::BG_SURFACE,
            );
            painter.rect_stroke(
                card_rect,
                egui::Rounding::same(12.0),
                egui::Stroke::new(1.5_f32, accent_color),
            );

            let cx = card_rect.center().x;
            painter.text(
                egui::pos2(cx, card_rect.top() + 26.0),
                egui::Align2::CENTER_CENTER,
                badge,
                egui::FontId::proportional(11.0),
                accent_color,
            );
            painter.text(
                egui::pos2(cx, card_rect.top() + 58.0),
                egui::Align2::CENTER_CENTER,
                title,
                egui::FontId::proportional(15.0),
                DrustColors::TEXT_PRIMARY,
            );
            painter.text(
                egui::pos2(cx, card_rect.top() + 86.0),
                egui::Align2::CENTER_CENTER,
                "APKs install via ADB · Other files push to /sdcard/Download/",
                egui::FontId::proportional(11.0),
                DrustColors::TEXT_SECONDARY,
            );
            if let Some((ref serial, ref model)) = target {
                painter.text(
                    egui::pos2(cx, card_rect.top() + 112.0),
                    egui::Align2::CENTER_CENTER,
                    format!("Target: {} ({})", model, serial),
                    egui::FontId::proportional(11.0),
                    DrustColors::STATUS_GREEN,
                );
            }
        }

        let dropped_paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped_paths.is_empty() {
            let Some((serial, device_model)) = self.resolve_drop_target_device() else {
                self.push_toast(
                    ToastTone::Amber,
                    "Connect an online Android device before dropping files or APKs.",
                );
                return;
            };
            let class = classify_dropped_paths(&dropped_paths);
            if class.folder_count > 0 && class.apk_count == 0 && class.file_count == 0 {
                self.push_toast(
                    ToastTone::Amber,
                    "Folders are not supported yet — drop individual files or APKs.",
                );
                return;
            }
            if class.folder_count > 0 {
                self.push_toast(
                    ToastTone::Amber,
                    format!(
                        "Skipped {} folder(s); transferring remaining file(s)...",
                        class.folder_count
                    ),
                );
            }
            let valid_files: Vec<PathBuf> = dropped_paths
                .into_iter()
                .filter(|p| !p.is_dir())
                .collect();
            if !valid_files.is_empty() {
                self.transfer_in_progress = Some(format!(
                    "Transferring {} file(s) to {}...",
                    valid_files.len(),
                    device_model
                ));
                self.push_toast(
                    ToastTone::Blue,
                    format!(
                        "Transferring {} file(s) to {}...",
                        valid_files.len(),
                        device_model
                    ),
                );
                let _ = self.bg_tx.send(BgCommand::TransferFiles {
                    serial,
                    device_model,
                    paths: valid_files,
                });
            }
        }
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
        self.battery_thermal = None;
        self.overheat_alert_active = false;
        self.last_overheat_toast_at = None;
        let serial_for_poll = device.serial.clone();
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
        let _ = self
            .bg_tx
            .send(BgCommand::SetActiveCastSerial(Some(serial_for_poll)));
        ctx.request_repaint();
    }

    pub fn stop_casting(&mut self) {
        if let Some(mut session) = self.active_session.take() {
            session.stop();
        }
        let _ = self.bg_tx.send(BgCommand::SetActiveCastSerial(None));
        self.battery_thermal = None;
        self.overheat_alert_active = false;
        self.last_overheat_toast_at = None;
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
                BgResult::WifiPaired {
                    host,
                    auto_connected_endpoint,
                    result,
                } => {
                    self.wifi_pairing = false;
                    self.qr_pair_watching = false;
                    match result {
                        Ok(paired_ep) => {
                            self.wifi_error = None;
                            self.wifi_pair_endpoint_input.clear();
                            self.wifi_pair_code_input.clear();
                            if let Some(conn_ep) = auto_connected_endpoint {
                                self.config.add_recent_wifi_ip(&conn_ep);
                                self.save_config();
                                self.show_wifi_modal = false;
                                self.push_toast(
                                    ToastTone::Green,
                                    format!("Paired & connected to {} over Wi-Fi!", conn_ep),
                                );
                            } else {
                                self.wifi_modal_tab = WifiModalTab::Connect;
                                if let Some(h) = host {
                                    self.wifi_input = format!("{}:", h);
                                }
                                self.push_toast(
                                    ToastTone::Green,
                                    format!(
                                        "Paired with {}! Enter the Wireless Debugging connect port to connect.",
                                        paired_ep
                                    ),
                                );
                            }
                        }
                        Err(err) => {
                            self.wifi_error = Some(err);
                        }
                    }
                }
                BgResult::TransferProgress(msg) => {
                    self.transfer_in_progress = Some(msg);
                }
                BgResult::TransferFinished {
                    installed,
                    pushed,
                    errors,
                } => {
                    self.transfer_in_progress = None;
                    if !installed.is_empty() {
                        let msg = if installed.len() == 1 {
                            format!("Installed {} successfully.", installed[0])
                        } else {
                            format!("Installed {} APKs successfully.", installed.len())
                        };
                        self.push_toast(ToastTone::Green, msg);
                    }
                    if !pushed.is_empty() {
                        let msg = if pushed.len() == 1 {
                            format!("Pushed {} to /sdcard/Download/.", pushed[0])
                        } else {
                            format!("Pushed {} files to /sdcard/Download/.", pushed.len())
                        };
                        self.push_toast(ToastTone::Green, msg);
                    }
                    for err in errors {
                        self.push_toast(ToastTone::Red, err);
                    }
                }
                BgResult::BatteryThermalPolled(info_opt) => {
                    if self.active_session.is_none() {
                        continue;
                    }
                    if let Some(info) = info_opt {
                        self.battery_thermal = Some(info);
                        let now = Instant::now();
                        if should_trigger_overheat_alert(
                            info.temp_c,
                            &mut self.overheat_alert_active,
                            &mut self.last_overheat_toast_at,
                            now,
                        ) {
                            let model = self
                                .active_session
                                .as_ref()
                                .map(|s| s.device.model.clone())
                                .unwrap_or_else(|| "Phone".to_string());
                            self.push_toast(
                                ToastTone::Red,
                                format!(
                                    "Overheat Warning: {} reached {:.1}°C (> {:.0}°C)! Enable Screen Off or lower bitrate to cool down.",
                                    model,
                                    info.temp_c,
                                    adb::OVERHEAT_THRESHOLD_C
                                ),
                            );
                        }
                    }
                }
                BgResult::MdnsServicesPolled(services) => {
                    let mut connects: Vec<MdnsService> = Vec::new();
                    let mut pairing_count = 0usize;
                    for svc in services {
                        if svc.is_pairing() {
                            pairing_count += 1;
                        } else if svc.is_connect()
                            && !connects.iter().any(|c| c.endpoint == svc.endpoint)
                        {
                            connects.push(svc);
                        }
                    }
                    self.mdns_connect_services = connects;
                    let conn_count = self.mdns_connect_services.len();
                    self.qr_mdns_status = if pairing_count > 0 {
                        "Pairing service detected — completing ADB handshake...".to_string()
                    } else if conn_count > 0 {
                        format!(
                            "ADB mDNS active ({} Wi-Fi {} found) — waiting for QR scan...",
                            conn_count,
                            if conn_count == 1 { "device" } else { "devices" }
                        )
                    } else {
                        "ADB mDNS listening — scan QR on Android Wireless Debugging".to_string()
                    };
                }
                BgResult::AdbServerReset(res) => {
                    self.adb_resetting = false;
                    match res {
                        Ok(()) => {
                            self.push_toast(
                                ToastTone::Green,
                                "ADB mDNS refreshed — scanning for Wi-Fi & USB devices.",
                            );
                        }
                        Err(err) => {
                            self.push_toast(ToastTone::Red, err);
                        }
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
                self.close_wifi_modal();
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

        // Handle Drag-and-Drop Files & APKs on main window
        self.handle_file_drop_and_overlay(ctx, ctx.screen_rect());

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

/// Filters mDNS `_adb-tls-connect._tcp` services to those not already online in `adb devices`.
pub fn filter_unconnected_mdns_services(
    services: &[MdnsService],
    devices: &[AndroidDevice],
) -> Vec<MdnsService> {
    services
        .iter()
        .filter(|svc| {
            svc.is_connect()
                && !devices.iter().any(|d| {
                    d.state == DeviceState::Online
                        && (d.serial == svc.endpoint || d.serial.starts_with(&svc.instance_name))
                })
        })
        .cloned()
        .collect()
}

/// Evaluates whether an overheat reminder toast should fire (`temp_c > 44.0°C`).
/// Enforces a 90-second anti-spam cooldown while overheating and resets hysteresis at `<= 42.5°C`.
pub fn should_trigger_overheat_alert(
    temp_c: f32,
    alert_active: &mut bool,
    last_toast_at: &mut Option<Instant>,
    now: Instant,
) -> bool {
    const COOLDOWN: Duration = Duration::from_secs(90);
    if temp_c > adb::OVERHEAT_THRESHOLD_C {
        let should_fire = if !*alert_active {
            true
        } else {
            last_toast_at
                .map(|prev| now.saturating_duration_since(prev) >= COOLDOWN)
                .unwrap_or(true)
        };
        *alert_active = true;
        if should_fire {
            *last_toast_at = Some(now);
        }
        should_fire
    } else {
        if temp_c <= adb::OVERHEAT_RESET_C {
            *alert_active = false;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overheat_alert_enforces_44c_threshold_hysteresis_and_cooldown() {
        let mut active = false;
        let mut last = None;
        let t0 = Instant::now();

        // 44.0°C is NOT overheat
        assert!(!should_trigger_overheat_alert(44.0, &mut active, &mut last, t0));
        assert!(!active);

        // 44.1°C triggers immediately
        assert!(should_trigger_overheat_alert(44.1, &mut active, &mut last, t0));
        assert!(active);

        // 30s later still 45.0°C -> suppressed by 90s cooldown
        assert!(!should_trigger_overheat_alert(
            45.0,
            &mut active,
            &mut last,
            t0 + Duration::from_secs(30)
        ));

        // 91s later still 44.5°C -> fires reminder again
        assert!(should_trigger_overheat_alert(
            44.5,
            &mut active,
            &mut last,
            t0 + Duration::from_secs(91)
        ));

        // Dip to 43.0°C does NOT reset hysteresis (> 42.5°C)
        assert!(!should_trigger_overheat_alert(
            43.0,
            &mut active,
            &mut last,
            t0 + Duration::from_secs(100)
        ));
        assert!(active);

        // Cool down to 42.5°C resets hysteresis -> next >44.0°C fires immediately
        assert!(!should_trigger_overheat_alert(
            42.5,
            &mut active,
            &mut last,
            t0 + Duration::from_secs(110)
        ));
        assert!(!active);
        assert!(should_trigger_overheat_alert(
            44.2,
            &mut active,
            &mut last,
            t0 + Duration::from_secs(115)
        ));
    }

    #[test]
    fn qr_pair_session_generates_valid_adb_wifi_payload() {
        let s1 = QrPairSession::generate(1);
        let s2 = QrPairSession::generate(2);
        assert!(s1.service_name.starts_with("studio-"));
        assert_eq!(s1.password.len(), 10);
        assert_eq!(
            s1.payload,
            format!("WIFI:T:ADB;S:{};P:{};;", s1.service_name, s1.password)
        );
        assert_ne!(s1.payload, s2.payload);
    }

    #[test]
    fn classifies_dropped_apks_files_and_folders() {
        let dir = std::env::temp_dir();
        let paths = vec![
            PathBuf::from("game.apk"),
            PathBuf::from("PATCH.APK"),
            PathBuf::from("screenshot.png"),
            dir,
        ];
        let c = classify_dropped_paths(&paths);
        assert_eq!(c.apk_count, 2);
        assert_eq!(c.file_count, 1);
        assert_eq!(c.folder_count, 1);
    }

    #[test]
    fn filters_out_already_online_mdns_devices() {
        let services = vec![
            MdnsService {
                instance_name: "adb-AAA-111".to_string(),
                service_type: "_adb-tls-connect._tcp".to_string(),
                endpoint: "192.168.1.20:41000".to_string(),
                host: "192.168.1.20".to_string(),
                port: 41000,
            },
            MdnsService {
                instance_name: "adb-BBB-222".to_string(),
                service_type: "_adb-tls-connect._tcp".to_string(),
                endpoint: "192.168.1.25:42000".to_string(),
                host: "192.168.1.25".to_string(),
                port: 42000,
            },
        ];
        let devices = vec![AndroidDevice {
            serial: "adb-AAA-111._adb-tls-connect._tcp".to_string(),
            model: "Xiaomi".to_string(),
            android_version: "16".to_string(),
            sdk_version: 36,
            connection: adb::DeviceConnection::Wifi,
            state: DeviceState::Online,
        }];
        let remaining = filter_unconnected_mdns_services(&services, &devices);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].endpoint, "192.168.1.25:42000");
    }
}
