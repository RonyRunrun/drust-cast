use std::fs;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::presets::{EncodingProfile, PresetId};

pub const MAX_RECENT_WIFI_IPS: usize = 3;

pub fn default_support_email() -> String {
    "masronfast@gmail.com".to_string()
}

pub fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ViewportMode {
    #[default]
    Docked,
    Separate,
}

impl ViewportMode {
    pub fn short_label(self) -> &'static str {
        match self {
            ViewportMode::Docked => "Combined",
            ViewportMode::Separate => "Separate",
        }
    }

    pub fn is_docked(self) -> bool {
        matches!(self, ViewportMode::Docked)
    }

    pub fn toggled(self) -> Self {
        match self {
            ViewportMode::Docked => ViewportMode::Separate,
            ViewportMode::Separate => ViewportMode::Docked,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScreenOrientation {
    #[default]
    Auto,
    Portrait,
    Landscape,
}

impl ScreenOrientation {
    pub const ALL: [ScreenOrientation; 3] = [
        ScreenOrientation::Auto,
        ScreenOrientation::Portrait,
        ScreenOrientation::Landscape,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ScreenOrientation::Auto => "Auto",
            ScreenOrientation::Portrait => "Portrait",
            ScreenOrientation::Landscape => "Landscape",
        }
    }

    /// Computes effective clockwise quarter-turns (`0..4`) to apply on GPU for an incoming frame.
    pub fn effective_quarter_turns(self, frame_w: f32, frame_h: f32, extra_turns: u8) -> u8 {
        let base = match self {
            ScreenOrientation::Auto => 0,
            ScreenOrientation::Portrait => {
                if frame_w > frame_h {
                    3 // 90 deg CCW -> upright portrait
                } else {
                    0
                }
            }
            ScreenOrientation::Landscape => {
                if frame_h > frame_w {
                    1 // 90 deg CW -> landscape
                } else {
                    0
                }
            }
        };
        (base + (extra_turns % 4)) % 4
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub active_preset: PresetId,
    pub custom_encoding: EncodingProfile,
    pub audio_output_device: Option<String>,
    pub audio_volume: f32,
    pub audio_muted: bool,
    pub audio_sync_offset_ms: i32,
    pub turn_screen_off: bool,
    pub stay_awake: bool,
    #[serde(default = "default_true")]
    pub clipboard_autosync: bool,
    pub clean_feed: bool,
    pub always_on_top: bool,
    pub viewport_mode: ViewportMode,
    pub screen_orientation: ScreenOrientation,
    pub rotation_quarter_turns: u8,
    pub custom_adb_path: Option<String>,
    pub recent_wifi_ips: Vec<String>,
    #[serde(default = "default_support_email")]
    pub support_email: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            active_preset: PresetId::LiveStreamPro,
            custom_encoding: EncodingProfile::for_preset(PresetId::LiveStreamPro),
            audio_output_device: None,
            audio_volume: 0.8,
            audio_muted: false,
            audio_sync_offset_ms: 0,
            turn_screen_off: false,
            stay_awake: true,
            clipboard_autosync: true,
            clean_feed: false,
            always_on_top: false,
            viewport_mode: ViewportMode::Docked,
            screen_orientation: ScreenOrientation::Auto,
            rotation_quarter_turns: 0,
            custom_adb_path: None,
            recent_wifi_ips: Vec::new(),
            support_email: default_support_email(),
        }
    }
}

impl AppConfig {
    pub fn default_config_path() -> Option<PathBuf> {
        ProjectDirs::from("com", "DrustCast", "DrustCast")
            .map(|dirs| dirs.config_dir().join("config.json"))
    }

    pub fn load() -> Self {
        if let Some(path) = Self::default_config_path() {
            Self::load_from_path(&path)
        } else {
            Self::default()
        }
    }

    pub fn load_from_path(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<AppConfig>(&raw) {
                Ok(mut cfg) => {
                    cfg.sanitize();
                    cfg
                }
                Err(err) => {
                    log::warn!("Failed to parse config at {}: {}", path.display(), err);
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = Self::default_config_path() else {
            return Err("Could not resolve config directory".to_string());
        };
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory: {}", e))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {}", e))?;
        fs::write(path, json).map_err(|e| format!("Failed to write config: {}", e))
    }

    pub fn sanitize(&mut self) {
        self.custom_encoding = self.custom_encoding.clone().validated();
        self.audio_volume = self.audio_volume.clamp(0.0, 1.0);
        self.audio_sync_offset_ms = self.audio_sync_offset_ms.clamp(-200, 200);
        self.rotation_quarter_turns %= 4;
        self.recent_wifi_ips.truncate(MAX_RECENT_WIFI_IPS);
        if self.support_email.trim().is_empty() {
            self.support_email = default_support_email();
        }
    }

    pub fn effective_encoding(&self) -> EncodingProfile {
        match self.active_preset {
            PresetId::Custom => self.custom_encoding.clone().validated(),
            preset => EncodingProfile::for_preset(preset),
        }
    }

    pub fn add_recent_wifi_ip(&mut self, endpoint: &str) {
        let normalized = match normalize_wifi_endpoint(endpoint) {
            Some(ep) => ep,
            None => return,
        };
        self.recent_wifi_ips.retain(|item| item != &normalized);
        self.recent_wifi_ips.insert(0, normalized);
        self.recent_wifi_ips.truncate(MAX_RECENT_WIFI_IPS);
    }
}

/// Normalizes user-entered Wi-Fi endpoints (`192.168.1.50` -> `192.168.1.50:5555`).
/// Rejects option-like hosts (leading `-`) and shell/invalid host characters.
pub fn normalize_wifi_endpoint(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }

    let (host, port) = if let Some((h, port_str)) = trimmed.rsplit_once(':') {
        let parsed_port: u16 = port_str.parse().ok()?;
        if parsed_port == 0 {
            return None;
        }
        (h, parsed_port)
    } else {
        (trimmed, 5555u16)
    };

    if !is_valid_host(host) {
        return None;
    }

    Some(format!("{}:{}", host, port))
}

fn is_valid_host(host: &str) -> bool {
    if host.is_empty() || host.starts_with('-') || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    host.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// Validates a Wireless Debugging pairing endpoint (`IP:PAIR_PORT`).
/// Unlike `normalize_wifi_endpoint`, an explicit non-zero port is required.
pub fn normalize_pairing_endpoint(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.contains(char::is_whitespace) {
        return None;
    }
    let (host, port_str) = trimmed.rsplit_once(':')?;
    let parsed_port: u16 = port_str.parse().ok()?;
    if parsed_port == 0 || !is_valid_host(host) {
        return None;
    }
    Some(format!("{}:{}", host, parsed_port))
}

/// Validates a 6-digit Android Wireless Debugging pairing code (allows spaces/hyphens).
pub fn normalize_pairing_code(input: &str) -> Option<String> {
    let digits: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(digits)
    } else {
        None
    }
}

/// Extracts the host/IP portion of a normalized `host:port` endpoint.
pub fn extract_endpoint_host(endpoint: &str) -> Option<&str> {
    let (host, _) = endpoint.trim().rsplit_once(':')?;
    if is_valid_host(host) {
        Some(host)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_wifi_ips_deduplicate_and_cap_at_three() {
        let mut cfg = AppConfig::default();
        cfg.add_recent_wifi_ip("192.168.1.10");
        cfg.add_recent_wifi_ip("192.168.1.11:5555");
        cfg.add_recent_wifi_ip("192.168.1.12:5555");
        cfg.add_recent_wifi_ip("192.168.1.13:40123");
        assert_eq!(
            cfg.recent_wifi_ips,
            vec![
                "192.168.1.13:40123".to_string(),
                "192.168.1.12:5555".to_string(),
                "192.168.1.11:5555".to_string(),
            ]
        );

        // Re-adding an existing IP moves it to the top.
        cfg.add_recent_wifi_ip("192.168.1.11:5555");
        assert_eq!(cfg.recent_wifi_ips[0], "192.168.1.11:5555");
        assert_eq!(cfg.recent_wifi_ips.len(), 3);
    }

    #[test]
    fn normalize_wifi_endpoint_handles_default_and_explicit_ports() {
        assert_eq!(
            normalize_wifi_endpoint("192.168.1.50"),
            Some("192.168.1.50:5555".to_string())
        );
        assert_eq!(
            normalize_wifi_endpoint(" 192.168.1.50:37891 "),
            Some("192.168.1.50:37891".to_string())
        );
        assert_eq!(normalize_wifi_endpoint(""), None);
        assert_eq!(normalize_wifi_endpoint("192.168.1.50:0"), None);
        assert_eq!(normalize_wifi_endpoint("192.168.1.50:notaport"), None);
        assert_eq!(normalize_wifi_endpoint("--flag"), None);
        assert_eq!(normalize_wifi_endpoint("-e:5555"), None);
        assert_eq!(normalize_wifi_endpoint("bad;host:5555"), None);
        assert_eq!(normalize_wifi_endpoint("192.168.1.1/24"), None);
        assert_eq!(normalize_wifi_endpoint(".192.168.1.1"), None);
        assert_eq!(
            normalize_wifi_endpoint("pixel-7.local:5555"),
            Some("pixel-7.local:5555".to_string())
        );
    }

    #[test]
    fn config_round_trip_save_and_load() {
        let temp_path = std::env::temp_dir().join("drust_cast_test_config.json");
        let _ = fs::remove_file(&temp_path);

        let mut cfg = AppConfig::default();
        cfg.active_preset = PresetId::UltraLowLatency;
        cfg.audio_volume = 0.65;
        cfg.audio_sync_offset_ms = -25;
        cfg.turn_screen_off = true;
        cfg.add_recent_wifi_ip("192.168.0.42");

        cfg.save_to_path(&temp_path).expect("save config");
        let loaded = AppConfig::load_from_path(&temp_path);
        let _ = fs::remove_file(&temp_path);

        assert_eq!(loaded.active_preset, PresetId::UltraLowLatency);
        assert!((loaded.audio_volume - 0.65).abs() < 0.001);
        assert_eq!(loaded.audio_sync_offset_ms, -25);
        assert_eq!(loaded.turn_screen_off, true);
        assert_eq!(loaded.recent_wifi_ips, vec!["192.168.0.42:5555"]);
    }

    #[test]
    fn screen_orientation_computes_effective_quarter_turns() {
        assert_eq!(ScreenOrientation::Auto.effective_quarter_turns(1080.0, 1920.0, 0), 0);
        assert_eq!(ScreenOrientation::Auto.effective_quarter_turns(1920.0, 1080.0, 1), 1);
        // Portrait mode leaves upright frames at 0 and rotates landscape frames 270 deg CW (90 CCW).
        assert_eq!(ScreenOrientation::Portrait.effective_quarter_turns(1080.0, 1920.0, 0), 0);
        assert_eq!(ScreenOrientation::Portrait.effective_quarter_turns(1920.0, 1080.0, 0), 3);
        // Landscape mode rotates portrait frames 90 deg CW and leaves landscape frames at 0.
        assert_eq!(ScreenOrientation::Landscape.effective_quarter_turns(1080.0, 1920.0, 0), 1);
        assert_eq!(ScreenOrientation::Landscape.effective_quarter_turns(1920.0, 1080.0, 0), 0);
        // Extra 180 deg flip works on top of Landscape.
        assert_eq!(ScreenOrientation::Landscape.effective_quarter_turns(1920.0, 1080.0, 2), 2);
    }

    #[test]
    fn viewport_mode_persists_and_defaults_to_docked() {
        let temp_path = std::env::temp_dir().join("drust_cast_test_viewport_mode.json");
        let _ = fs::remove_file(&temp_path);

        // Legacy config JSON without viewport_mode field defaults cleanly to Docked.
        fs::write(&temp_path, r#"{"audio_volume": 0.75}"#).expect("write legacy config");
        let legacy_loaded = AppConfig::load_from_path(&temp_path);
        assert_eq!(legacy_loaded.viewport_mode, ViewportMode::Docked);

        // Round-trip Separate mode.
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.viewport_mode, ViewportMode::Docked);
        cfg.viewport_mode = ViewportMode::Separate;
        cfg.save_to_path(&temp_path).expect("save Separate");
        let loaded_sep = AppConfig::load_from_path(&temp_path);
        assert_eq!(loaded_sep.viewport_mode, ViewportMode::Separate);

        // Round-trip back to Docked mode.
        cfg.viewport_mode = cfg.viewport_mode.toggled();
        assert_eq!(cfg.viewport_mode, ViewportMode::Docked);
        cfg.save_to_path(&temp_path).expect("save Docked");
        let loaded_docked = AppConfig::load_from_path(&temp_path);
        assert_eq!(loaded_docked.viewport_mode, ViewportMode::Docked);

        let _ = fs::remove_file(&temp_path);
    }

    #[test]
    fn pairing_validators_and_clipboard_default() {
        assert_eq!(
            normalize_pairing_endpoint("192.168.1.50:37123"),
            Some("192.168.1.50:37123".to_string())
        );
        assert_eq!(normalize_pairing_endpoint("192.168.1.50"), None);
        assert_eq!(normalize_pairing_endpoint("-bad:37123"), None);
        assert_eq!(normalize_pairing_endpoint("192.168.1.50:0"), None);

        assert_eq!(
            normalize_pairing_code("482 910"),
            Some("482910".to_string())
        );
        assert_eq!(
            normalize_pairing_code("482-910"),
            Some("482910".to_string())
        );
        assert_eq!(normalize_pairing_code("12345"), None);
        assert_eq!(normalize_pairing_code("12345a"), None);

        assert_eq!(extract_endpoint_host("192.168.1.50:37123"), Some("192.168.1.50"));
        assert!(AppConfig::default().clipboard_autosync);
    }
}
