use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Creates a `Command` that never flashes a console window on Windows.
pub fn create_hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceConnection {
    Usb,
    Wifi,
}

impl DeviceConnection {
    pub fn label(self) -> &'static str {
        match self {
            DeviceConnection::Usb => "USB",
            DeviceConnection::Wifi => "Wi-Fi",
        }
    }

    pub fn is_wifi(self) -> bool {
        matches!(self, DeviceConnection::Wifi)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceState {
    Online,
    Unauthorized,
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidDevice {
    pub serial: String,
    pub model: String,
    pub android_version: String,
    pub sdk_version: u32,
    pub connection: DeviceConnection,
    pub state: DeviceState,
}

impl AndroidDevice {
    pub fn audio_capable(&self) -> bool {
        self.state == DeviceState::Online && self.sdk_version >= 30
    }

    pub fn is_android_below_11(&self) -> bool {
        self.state == DeviceState::Online && self.sdk_version > 0 && self.sdk_version < 30
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawDeviceEntry {
    pub serial: String,
    pub state: DeviceState,
    pub model_hint: Option<String>,
    pub connection: DeviceConnection,
}

#[derive(Debug, Clone)]
pub struct DevicePropsCache {
    pub model: String,
    pub android_version: String,
    pub sdk_version: u32,
}

/// Auto-detects `adb.exe` checking custom path, bundled `bin/adb.exe`, `PATH`, and common Windows install directories.
pub fn detect_adb(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(custom) = custom_path {
        let p = PathBuf::from(custom.trim());
        if p.is_file() {
            return Some(p);
        }
    }

    let exe_name = if cfg!(windows) { "adb.exe" } else { "adb" };

    // Prefer bundled `bin/adb.exe` next to `drust-cast.exe` for zero-setup MSI/ZIP distributions.
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            for candidate in [dir.join("bin").join(exe_name), dir.join(exe_name)] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates = vec![
            PathBuf::from(r"C:\Program Files\platform-tools\adb.exe"),
            PathBuf::from(r"C:\platform-tools\adb.exe"),
        ];
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            candidates.push(
                PathBuf::from(local_app_data)
                    .join("Android")
                    .join("Sdk")
                    .join("platform-tools")
                    .join("adb.exe"),
            );
        }
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Resolves `ffmpeg.exe`, preferring a bundled `bin/ffmpeg.exe` next to `drust-cast.exe`
/// before falling back to `ffmpeg` in `PATH`.
pub fn detect_ffmpeg() -> PathBuf {
    let exe_name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            for candidate in [dir.join("bin").join(exe_name), dir.join(exe_name)] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(exe_name)
}

/// Parses `adb devices -l` stdout into structured entries.
pub fn parse_devices_output(output: &str) -> Vec<RawDeviceEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of devices")
            || trimmed.starts_with('*')
        {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let Some(serial) = parts.next() else {
            continue;
        };
        let Some(state_str) = parts.next() else {
            continue;
        };

        let state = match state_str {
            "device" => DeviceState::Online,
            "unauthorized" | "authorizing" => DeviceState::Unauthorized,
            _ => DeviceState::Offline,
        };

        let mut model_hint = None;
        for token in parts {
            if let Some(val) = token.strip_prefix("model:") {
                let clean = val.replace('_', " ").trim().to_string();
                if !clean.is_empty() {
                    model_hint = Some(clean);
                }
            }
        }

        let connection = if serial.contains(':') || serial.contains("_adb-tls-connect") {
            DeviceConnection::Wifi
        } else {
            DeviceConnection::Usb
        };

        entries.push(RawDeviceEntry {
            serial: serial.to_string(),
            state,
            model_hint,
            connection,
        });
    }
    entries
}

/// Extracts the device's IPv4 WLAN address from `ip route` and optional `ip addr show wlan0` output.
pub fn extract_wlan_ip(ip_route_output: &str, ip_addr_output: Option<&str>) -> Option<String> {
    let mut fallback_ip = None;

    for line in ip_route_output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let mut found_src = None;
        for pair in tokens.windows(2) {
            if pair[0] == "src" && is_valid_lan_ipv4(pair[1]) {
                found_src = Some(pair[1].to_string());
                break;
            }
        }
        if let Some(ip) = found_src {
            if line.contains("wlan") || line.contains("swlan") || line.contains("wifi") {
                return Some(ip);
            }
            if fallback_ip.is_none() {
                fallback_ip = Some(ip);
            }
        }
    }

    if let Some(ip) = fallback_ip {
        return Some(ip);
    }

    if let Some(addr_out) = ip_addr_output {
        for line in addr_out.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("inet ") {
                if let Some(cidr) = rest.split_whitespace().next() {
                    let ip = cidr.split('/').next().unwrap_or("");
                    if is_valid_lan_ipv4(ip) {
                        return Some(ip.to_string());
                    }
                }
            }
        }
    }

    None
}

fn is_valid_lan_ipv4(ip: &str) -> bool {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let nums: Result<Vec<u8>, _> = parts.iter().map(|p| p.parse::<u8>()).collect();
    let Ok(octets) = nums else {
        return false;
    };
    // Exclude loopback (127.x.x.x) and unspecified (0.0.0.0)
    octets[0] != 0 && octets[0] != 127
}

pub fn list_devices(
    adb_path: &Path,
    props_cache: &mut HashMap<String, DevicePropsCache>,
) -> Result<Vec<AndroidDevice>, String> {
    let output = create_hidden_command(adb_path)
        .args(["devices", "-l"])
        .output()
        .map_err(|e| format!("Failed to run adb devices: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("adb devices failed: {}", stderr.trim()));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let raw_entries = parse_devices_output(&stdout);

    let mut devices = Vec::with_capacity(raw_entries.len());
    for entry in raw_entries {
        if entry.state == DeviceState::Online {
            let props = if let Some(cached) = props_cache.get(&entry.serial) {
                cached.clone()
            } else {
                let fetched = query_device_props(adb_path, &entry.serial, entry.model_hint.as_deref());
                props_cache.insert(entry.serial.clone(), fetched.clone());
                fetched
            };

            devices.push(AndroidDevice {
                serial: entry.serial,
                model: props.model,
                android_version: props.android_version,
                sdk_version: props.sdk_version,
                connection: entry.connection,
                state: entry.state,
            });
        } else {
            props_cache.remove(&entry.serial);
            devices.push(AndroidDevice {
                serial: entry.serial.clone(),
                model: entry
                    .model_hint
                    .unwrap_or_else(|| "Android Device".to_string()),
                android_version: String::new(),
                sdk_version: 0,
                connection: entry.connection,
                state: entry.state,
            });
        }
    }

    Ok(devices)
}

fn query_device_props(
    adb_path: &Path,
    serial: &str,
    model_hint: Option<&str>,
) -> DevicePropsCache {
    let output = create_hidden_command(adb_path)
        .args([
            "-s",
            serial,
            "shell",
            "getprop ro.build.version.release; echo ---; getprop ro.build.version.sdk; echo ---; getprop ro.product.model",
        ])
        .output();

    if let Ok(out) = output {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            let parts: Vec<&str> = text.split("---").map(|s| s.trim()).collect();
            if parts.len() >= 3 {
                let release = parts[0].to_string();
                let sdk = parts[1].parse::<u32>().unwrap_or(0);
                let model = if !parts[2].is_empty() {
                    parts[2].to_string()
                } else {
                    model_hint.unwrap_or("Android Device").to_string()
                };
                return DevicePropsCache {
                    model,
                    android_version: release,
                    sdk_version: sdk,
                };
            }
        }
    }

    DevicePropsCache {
        model: model_hint.unwrap_or("Android Device").to_string(),
        android_version: String::new(),
        sdk_version: 0,
    }
}

pub fn connect_wifi(adb_path: &Path, endpoint: &str) -> Result<String, String> {
    let output = create_hidden_command(adb_path)
        .args(["connect", endpoint])
        .output()
        .map_err(|e| format!("Failed to run adb connect: {}", e))?;

    let combined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lower = combined.to_lowercase();

    if lower.contains("connected to") || lower.contains("already connected") {
        Ok(endpoint.to_string())
    } else {
        Err(format!(
            "Could not connect to {}. Verify both devices are on the same Wi-Fi network and Wireless Debugging or TCP/IP mode is active.",
            endpoint
        ))
    }
}

pub fn disconnect_wifi(adb_path: &Path, endpoint: &str) -> Result<(), String> {
    let output = create_hidden_command(adb_path)
        .args(["disconnect", endpoint])
        .output()
        .map_err(|e| format!("Failed to run adb disconnect: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// Disconnects any stale `offline` Wi-Fi endpoints left over from a previous network.
pub fn cleanup_offline_wifi_devices(adb_path: &Path) -> usize {
    let Ok(output) = create_hidden_command(adb_path).args(["devices", "-l"]).output() else {
        return 0;
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut removed = 0usize;
    for entry in parse_devices_output(&stdout) {
        if entry.connection == DeviceConnection::Wifi && entry.state == DeviceState::Offline {
            if disconnect_wifi(adb_path, &entry.serial).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}

/// Restarts the local ADB daemon (`kill-server` -> `start-server`) so Windows mDNS
/// re-binds cleanly to the active Wi-Fi interface after switching networks.
pub fn restart_adb_server(adb_path: &Path) -> Result<(), String> {
    let _ = create_hidden_command(adb_path)
        .args(["kill-server"])
        .output();
    thread::sleep(Duration::from_millis(350));
    let start_out = create_hidden_command(adb_path)
        .args(["start-server"])
        .output()
        .map_err(|e| format!("Failed to restart ADB server: {}", e))?;
    if start_out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&start_out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "ADB server failed to restart.".to_string()
        } else {
            err
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub instance_name: String,
    pub service_type: String,
    pub endpoint: String,
    pub host: String,
    pub port: u16,
}

impl MdnsService {
    pub fn is_pairing(&self) -> bool {
        self.service_type.contains("_adb-tls-pairing")
    }

    pub fn is_connect(&self) -> bool {
        self.service_type.contains("_adb-tls-connect")
    }
}

/// Parses output from `adb mdns services`.
/// Example line: `adb-R5CT123456A-aBcDeF	_adb-tls-connect._tcp	192.168.1.50:41235`
pub fn parse_mdns_services(raw: &str) -> Vec<MdnsService> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("List of discovered")
            || trimmed.starts_with('*')
        {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let instance_name = parts[0].to_string();
        let service_type = parts[1].to_string();
        let endpoint_raw = parts[2];
        let Some((host, port_str)) = endpoint_raw.rsplit_once(':') else {
            continue;
        };
        let Ok(port) = port_str.parse::<u16>() else {
            continue;
        };
        if port == 0 || host.is_empty() {
            continue;
        }
        out.push(MdnsService {
            instance_name,
            service_type,
            endpoint: format!("{}:{}", host, port),
            host: host.to_string(),
            port,
        });
    }
    out
}

pub fn list_mdns_services(adb_path: &Path) -> Vec<MdnsService> {
    let Ok(output) = create_hidden_command(adb_path)
        .args(["mdns", "services"])
        .output()
    else {
        return Vec::new();
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_mdns_services(&stdout)
}

/// Pairs an Android 11+ device via Wireless Debugging (`adb pair <ip>:<port> <code>`).
pub fn pair_wifi(adb_path: &Path, endpoint: &str, code: &str) -> Result<String, String> {
    let output = create_hidden_command(adb_path)
        .args(["pair", endpoint, code])
        .output()
        .map_err(|e| format!("Failed to run adb pair: {}", e))?;

    let combined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let trimmed = combined.trim();
    let lower = trimmed.to_lowercase();

    if output.status.success() && lower.contains("successfully paired") {
        Ok(endpoint.to_string())
    } else if !trimmed.is_empty() {
        Err(format!("Pairing failed: {}", trimmed))
    } else {
        Err(format!(
            "Could not pair with {}. Verify Wireless Debugging pairing dialog is still open on your phone.",
            endpoint
        ))
    }
}

/// Finds an `_adb-tls-connect._tcp` endpoint for the given host via `adb mdns services`.
pub fn discover_wifi_connect_endpoint(adb_path: &Path, host: &str) -> Option<String> {
    list_mdns_services(adb_path)
        .into_iter()
        .find(|svc| svc.is_connect() && svc.host == host)
        .map(|svc| svc.endpoint)
}

/// Sanitizes a local filename before pushing into `/sdcard/Download/` on Android.
pub fn sanitize_android_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\'' | '`' | '$' | ';'))
        .collect();
    let trimmed = cleaned.trim().trim_start_matches(['.', '-']);
    if trimmed.is_empty() {
        "drust-file.bin".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Installs or updates an APK on the target Android device (`adb -s <serial> install -r <apk>`).
pub fn install_apk(adb_path: &Path, serial: &str, apk_path: &Path) -> Result<String, String> {
    let file_name = apk_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "app.apk".to_string());

    let output = create_hidden_command(adb_path)
        .args(["-s", serial, "install", "-r"])
        .arg(apk_path)
        .output()
        .map_err(|e| format!("Failed to run adb install for {}: {}", file_name, e))?;

    let combined = format!(
        "{} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let trimmed = combined.trim();
    if output.status.success() && trimmed.to_lowercase().contains("success") {
        Ok(file_name)
    } else {
        let reason = if trimmed.is_empty() {
            "unknown ADB error"
        } else {
            trimmed
        };
        Err(format!("Failed to install {}: {}", file_name, reason))
    }
}

/// Pushes a file to `/sdcard/Download/<sanitized_name>` and triggers Android MediaScanner.
pub fn push_file_to_downloads(
    adb_path: &Path,
    serial: &str,
    local_path: &Path,
) -> Result<String, String> {
    let raw_name = local_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file.bin".to_string());
    let safe_name = sanitize_android_filename(&raw_name);
    let remote_path = format!("/sdcard/Download/{}", safe_name);

    let output = create_hidden_command(adb_path)
        .args(["-s", serial, "push"])
        .arg(local_path)
        .arg(&remote_path)
        .output()
        .map_err(|e| format!("Failed to push {}: {}", safe_name, e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "Failed to push {}: {}",
            safe_name,
            if err.is_empty() { "adb push error" } else { &err }
        ));
    }

    // Notify Android MediaScanner so images/videos appear in Gallery immediately.
    // Pass arguments separately (safe_name already strips shell metacharacters).
    let file_uri = format!("file://{}", remote_path);
    let _ = create_hidden_command(adb_path)
        .args([
            "-s",
            serial,
            "shell",
            "am",
            "broadcast",
            "-a",
            "android.intent.action.MEDIA_SCANNER_SCAN_FILE",
            "-d",
            &file_uri,
        ])
        .output();

    Ok(safe_name)
}

/// Temperature threshold (°C) strictly above which Drust Cast triggers an Overheat reminder.
pub const OVERHEAT_THRESHOLD_C: f32 = 44.0;
/// Hysteresis cooldown threshold (°C) to reset the overheat alert state.
pub const OVERHEAT_RESET_C: f32 = 42.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThermalZone {
    Normal,
    Warm,
    Overheat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatteryThermalInfo {
    pub level_pct: u8,
    pub temp_c: f32,
    pub charging: bool,
}

impl BatteryThermalInfo {
    pub fn thermal_zone(self) -> ThermalZone {
        if self.temp_c > OVERHEAT_THRESHOLD_C {
            ThermalZone::Overheat
        } else if self.temp_c >= 40.0 {
            ThermalZone::Warm
        } else {
            ThermalZone::Normal
        }
    }

    pub fn is_overheat(self) -> bool {
        self.temp_c > OVERHEAT_THRESHOLD_C
    }

    pub fn prefix(self) -> &'static str {
        if self.charging {
            "CHG"
        } else {
            "BAT"
        }
    }
}

/// Parses `adb shell dumpsys battery` output into battery %, temperature (°C), and charging state.
pub fn parse_dumpsys_battery(raw: &str) -> Option<BatteryThermalInfo> {
    let mut level: Option<u8> = None;
    let mut temp_tenths: Option<i32> = None;
    let mut charging = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((key, val)) = trimmed.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "level" => {
                if let Ok(v) = val.parse::<u16>() {
                    level = Some(v.min(100) as u8);
                }
            }
            "temperature" => {
                if let Ok(v) = val.parse::<i32>() {
                    temp_tenths = Some(v);
                }
            }
            "status" => {
                // Android BatteryManager: 2 = CHARGING, 5 = FULL
                if val == "2" {
                    charging = true;
                }
            }
            "AC powered" | "USB powered" | "Wireless powered" => {
                if val.eq_ignore_ascii_case("true") {
                    charging = true;
                }
            }
            _ => {}
        }
    }

    let level_pct = level?;
    let temp_c = temp_tenths? as f32 / 10.0;
    if !(-20.0..=120.0).contains(&temp_c) {
        return None;
    }

    Some(BatteryThermalInfo {
        level_pct,
        temp_c,
        charging,
    })
}

/// Queries live battery & temperature telemetry from an Android device via `dumpsys battery`.
pub fn query_battery_thermal(adb_path: &Path, serial: &str) -> Option<BatteryThermalInfo> {
    let output = create_hidden_command(adb_path)
        .args(["-s", serial, "shell", "dumpsys", "battery"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_dumpsys_battery(&stdout)
}

pub fn switch_usb_to_wifi(adb_path: &Path, serial: &str) -> Result<String, String> {
    let route_out = create_hidden_command(adb_path)
        .args(["-s", serial, "shell", "ip", "route"])
        .output()
        .map_err(|e| format!("Failed to query device IP route: {}", e))?;
    let route_str = String::from_utf8_lossy(&route_out.stdout);

    let mut ip = extract_wlan_ip(&route_str, None);
    if ip.is_none() {
        if let Ok(addr_out) = create_hidden_command(adb_path)
            .args(["-s", serial, "shell", "ip", "addr", "show", "wlan0"])
            .output()
        {
            let addr_str = String::from_utf8_lossy(&addr_out.stdout);
            ip = extract_wlan_ip(&route_str, Some(&addr_str));
        }
    }

    let Some(wlan_ip) = ip else {
        return Err(
            "Phone is not connected to Wi-Fi. Connect both PC and phone to the same Wi-Fi network."
                .to_string(),
        );
    };

    let tcpip_out = create_hidden_command(adb_path)
        .args(["-s", serial, "tcpip", "5555"])
        .output()
        .map_err(|e| format!("Failed to enable TCP/IP mode: {}", e))?;
    if !tcpip_out.status.success() {
        return Err(format!(
            "Failed to enable TCP/IP mode on device: {}",
            String::from_utf8_lossy(&tcpip_out.stderr).trim()
        ));
    }

    // Give adbd on the Android device a moment to restart on port 5555.
    thread::sleep(Duration::from_millis(1200));

    let endpoint = format!("{}:5555", wlan_ip);
    match connect_wifi(adb_path, &endpoint) {
        Ok(ep) => Ok(ep),
        Err(_) => {
            thread::sleep(Duration::from_millis(700));
            connect_wifi(adb_path, &endpoint)
        }
    }
}

pub fn push_file(adb_path: &Path, serial: &str, local: &Path, remote: &str) -> Result<(), String> {
    let output = create_hidden_command(adb_path)
        .args(["-s", serial, "push"])
        .arg(local)
        .arg(remote)
        .output()
        .map_err(|e| format!("Failed to push server binary: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "adb push failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub fn forward_tcp(
    adb_path: &Path,
    serial: &str,
    local_port: u16,
    remote_abstract: &str,
) -> Result<(), String> {
    let output = create_hidden_command(adb_path)
        .args([
            "-s",
            serial,
            "forward",
            &format!("tcp:{}", local_port),
            &format!("localabstract:{}", remote_abstract),
        ])
        .output()
        .map_err(|e| format!("Failed to set up adb forward: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "adb forward failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub fn remove_forward(adb_path: &Path, serial: &str, local_port: u16) {
    let _ = create_hidden_command(adb_path)
        .args(["-s", serial, "forward", "--remove", &format!("tcp:{}", local_port)])
        .output();
}

pub fn spawn_scrcpy_server(
    adb_path: &Path,
    serial: &str,
    remote_jar: &str,
    server_args: &[String],
) -> Result<Child, String> {
    let mut shell_cmd = format!(
        "CLASSPATH={} app_process / com.genymobile.scrcpy.Server",
        remote_jar
    );
    for arg in server_args {
        shell_cmd.push(' ');
        shell_cmd.push_str(arg);
    }

    create_hidden_command(adb_path)
        .args(["-s", serial, "shell", &shell_cmd])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to launch scrcpy-server on device: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_usb_wifi_unauthorized_and_offline_devices() {
        let sample = "\
* daemon not running; starting now at tcp:5037
* daemon started successfully
List of devices attached
29141FDH300A1B         device product:cheetah model:Pixel_7_Pro device:cheetah transport_id:1
192.168.1.42:5555      device product:dm1qxxx model:SM_S911B device:dm1q transport_id:2
R5CT123456A            unauthorized transport_id:3
192.168.1.99:5555      offline transport_id:4
";

        let parsed = parse_devices_output(sample);
        assert_eq!(parsed.len(), 4);

        assert_eq!(parsed[0].serial, "29141FDH300A1B");
        assert_eq!(parsed[0].state, DeviceState::Online);
        assert_eq!(parsed[0].connection, DeviceConnection::Usb);
        assert_eq!(parsed[0].model_hint.as_deref(), Some("Pixel 7 Pro"));

        assert_eq!(parsed[1].serial, "192.168.1.42:5555");
        assert_eq!(parsed[1].state, DeviceState::Online);
        assert_eq!(parsed[1].connection, DeviceConnection::Wifi);
        assert_eq!(parsed[1].model_hint.as_deref(), Some("SM S911B"));

        assert_eq!(parsed[2].serial, "R5CT123456A");
        assert_eq!(parsed[2].state, DeviceState::Unauthorized);
        assert_eq!(parsed[2].connection, DeviceConnection::Usb);

        assert_eq!(parsed[3].serial, "192.168.1.99:5555");
        assert_eq!(parsed[3].state, DeviceState::Offline);
        assert_eq!(parsed[3].connection, DeviceConnection::Wifi);
    }

    #[test]
    fn extracts_wlan_ip_from_ip_route_and_addr() {
        let route = "\
10.0.0.0/24 dev rmnet_data0 proto kernel scope link src 10.0.0.14
192.168.1.0/24 dev wlan0 proto kernel scope link src 192.168.1.42
";
        assert_eq!(
            extract_wlan_ip(route, None),
            Some("192.168.1.42".to_string())
        );

        let empty_route = "127.0.0.0/8 dev lo scope link src 127.0.0.1\n";
        let addr = "\
35: wlan0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet 192.168.50.88/24 brd 192.168.50.255 scope global wlan0
";
        assert_eq!(
            extract_wlan_ip(empty_route, Some(addr)),
            Some("192.168.50.88".to_string())
        );
        assert_eq!(extract_wlan_ip(empty_route, None), None);
    }

    #[test]
    fn parses_mdns_services_and_sanitizes_filenames() {
        let sample = "\
List of discovered mdns services
ADB_WIFI_1A2B3C4D\t_adb-tls-pairing._tcp\t192.168.1.50:37123
adb-R5CT123456A-aBcDeF\t_adb-tls-connect._tcp\t192.168.1.50:41235
";
        let services = parse_mdns_services(sample);
        assert_eq!(services.len(), 2);
        assert!(services[0].is_pairing());
        assert_eq!(services[0].instance_name, "ADB_WIFI_1A2B3C4D");
        assert_eq!(services[0].endpoint, "192.168.1.50:37123");
        assert!(services[1].is_connect());
        assert_eq!(services[1].host, "192.168.1.50");
        assert_eq!(services[1].port, 41235);

        assert_eq!(sanitize_android_filename("game_v1.2.apk"), "game_v1.2.apk");
        assert_eq!(sanitize_android_filename("../evil;rm -rf.png"), "evilrm -rf.png");
        assert_eq!(sanitize_android_filename("..."), "drust-file.bin");
    }

    #[test]
    fn parses_dumpsys_battery_and_thermal_zones() {
        let normal_raw = "\
Current Battery Service state:
  AC powered: false
  USB powered: true
  Wireless powered: false
  status: 2
  level: 84
  scale: 100
  temperature: 385
";
        let info = parse_dumpsys_battery(normal_raw).expect("parse normal");
        assert_eq!(info.level_pct, 84);
        assert!((info.temp_c - 38.5).abs() < 0.01);
        assert!(info.charging);
        assert_eq!(info.thermal_zone(), ThermalZone::Normal);
        assert!(!info.is_overheat());

        // Boundary: 44.0°C is Warm, NOT Overheat (> 44.0°C)
        let boundary_raw = "  level: 50\n  temperature: 440\n";
        let b = parse_dumpsys_battery(boundary_raw).expect("parse boundary");
        assert_eq!(b.thermal_zone(), ThermalZone::Warm);
        assert!(!b.is_overheat());

        // Overheat: 44.1°C+ triggers Overheat
        let hot_raw = "  level: 41\n  temperature: 446\n  status: 3\n";
        let hot = parse_dumpsys_battery(hot_raw).expect("parse hot");
        assert_eq!(hot.thermal_zone(), ThermalZone::Overheat);
        assert!(hot.is_overheat());
        assert!(!hot.charging);

        assert!(parse_dumpsys_battery("garbage output").is_none());
    }
}
