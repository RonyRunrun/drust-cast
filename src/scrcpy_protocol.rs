use std::fs;
use std::io::Read;
use std::net::TcpListener;
use std::path::PathBuf;

use crate::presets::{AudioCodec, VideoCodec};

pub const DEFAULT_SCRCPY_VERSION: &str = "3.3.4";
pub const REMOTE_SERVER_PATH: &str = "/data/local/tmp/scrcpy-server.jar";

/// Packet header flag bits defined by scrcpy protocol v2/v3.
pub const PACKET_FLAG_CONFIG: u64 = 1 << 63;
pub const PACKET_FLAG_KEYFRAME: u64 = 1 << 62;
pub const PACKET_PTS_MASK: u64 = PACKET_FLAG_KEYFRAME - 1;

/// Control message types defined by scrcpy-server v3.3.4.
pub const SC_CONTROL_MSG_TYPE_INJECT_KEYCODE: u8 = 0;
pub const SC_CONTROL_MSG_TYPE_INJECT_TEXT: u8 = 1;
pub const SC_CONTROL_MSG_TYPE_INJECT_TOUCH_EVENT: u8 = 2;
pub const SC_CONTROL_MSG_TYPE_INJECT_SCROLL_EVENT: u8 = 3;
pub const SC_CONTROL_MSG_TYPE_BACK_OR_SCREEN_ON: u8 = 4;
/// Control message type for setting Android clipboard (and optional instant paste).
pub const SC_CONTROL_MSG_TYPE_SET_CLIPBOARD: u8 = 9;
/// Control message type for toggling Android display power (`0` = off, `1` = on).
pub const SC_CONTROL_MSG_TYPE_SET_DISPLAY_POWER: u8 = 10;

/// Device-to-client message types sent over the scrcpy control socket.
pub const SC_DEVICE_MSG_TYPE_CLIPBOARD: u8 = 0;
pub const SC_DEVICE_MSG_TYPE_ACK_CLIPBOARD: u8 = 1;
pub const SC_DEVICE_MSG_TYPE_UHID_OUTPUT: u8 = 2;

/// Maximum UTF-8 byte length synced via clipboard (256 KB safety cap).
pub const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;

/// Generic finger pointer ID (`u64::MAX`) for universal touch compatibility across Android apps & games.
pub const POINTER_ID_GENERIC_FINGER: u64 = 0xFFFF_FFFF_FFFF_FFFF;

/// Maximum UTF-8 byte length per `INJECT_TEXT` control packet.
pub const MAX_INJECT_TEXT_BYTES: usize = 300;

/// Android `MotionEvent` actions.
pub const AMOTION_EVENT_ACTION_DOWN: u8 = 0;
pub const AMOTION_EVENT_ACTION_UP: u8 = 1;
pub const AMOTION_EVENT_ACTION_MOVE: u8 = 2;

/// Android `KeyEvent` actions.
pub const AKEY_EVENT_ACTION_DOWN: u8 = 0;
pub const AKEY_EVENT_ACTION_UP: u8 = 1;

/// Android `KeyEvent` metastate flags.
pub const AMETA_NONE: u32 = 0;
pub const AMETA_SHIFT_ON: u32 = 0x0001 | 0x0040;
pub const AMETA_CTRL_ON: u32 = 0x1000 | 0x2000;

/// Android `KeyEvent` keycodes.
#[allow(dead_code)]
pub const KEYCODE_HOME: u32 = 3;
#[allow(dead_code)]
pub const KEYCODE_BACK: u32 = 4;
#[allow(dead_code)]
pub const KEYCODE_WAKEUP: u32 = 224;
#[allow(dead_code)]
pub const KEYCODE_DPAD_UP: u32 = 19;
#[allow(dead_code)]
pub const KEYCODE_DPAD_DOWN: u32 = 20;
#[allow(dead_code)]
pub const KEYCODE_DPAD_LEFT: u32 = 21;
#[allow(dead_code)]
pub const KEYCODE_DPAD_RIGHT: u32 = 22;
#[allow(dead_code)]
pub const KEYCODE_A: u32 = 29;
#[allow(dead_code)]
pub const KEYCODE_B: u32 = 30;
#[allow(dead_code)]
pub const KEYCODE_C: u32 = 31;
#[allow(dead_code)]
pub const KEYCODE_H: u32 = 36;
#[allow(dead_code)]
pub const KEYCODE_S: u32 = 47;
#[allow(dead_code)]
pub const KEYCODE_V: u32 = 50;
#[allow(dead_code)]
pub const KEYCODE_X: u32 = 52;
#[allow(dead_code)]
pub const KEYCODE_Z: u32 = 54;
#[allow(dead_code)]
pub const KEYCODE_TAB: u32 = 61;
#[allow(dead_code)]
pub const KEYCODE_ENTER: u32 = 66;
#[allow(dead_code)]
pub const KEYCODE_DEL: u32 = 67;
#[allow(dead_code)]
pub const KEYCODE_PAGE_UP: u32 = 92;
#[allow(dead_code)]
pub const KEYCODE_PAGE_DOWN: u32 = 93;
#[allow(dead_code)]
pub const KEYCODE_FORWARD_DEL: u32 = 112;
#[allow(dead_code)]
pub const KEYCODE_MOVE_HOME: u32 = 122;
#[allow(dead_code)]
pub const KEYCODE_MOVE_END: u32 = 123;
#[allow(dead_code)]
pub const KEYCODE_APP_SWITCH: u32 = 187;

/// Codec IDs transmitted in big-endian ASCII (4 bytes) by scrcpy-server.
#[allow(dead_code)]
pub const CODEC_ID_H264: u32 = u32::from_be_bytes(*b"h264");
#[allow(dead_code)]
pub const CODEC_ID_H265: u32 = u32::from_be_bytes(*b"h265");
pub const CODEC_ID_OPUS: u32 = u32::from_be_bytes(*b"opus");
pub const CODEC_ID_AAC: u32 = u32::from_be_bytes(*b"aac\0");
pub const CODEC_ID_RAW: u32 = u32::from_be_bytes(*b"raw\0");

#[derive(Debug, Clone)]
pub struct ScrcpyLaunchOptions {
    pub scid: u32,
    pub max_size: u32,
    pub max_fps: u32,
    pub video_codec: VideoCodec,
    pub video_bit_rate: u32,
    pub audio_enabled: bool,
    pub audio_codec: AudioCodec,
    pub audio_bit_rate: u32,
    pub stay_awake: bool,
    pub clipboard_autosync: bool,
    #[allow(dead_code)]
    pub turn_screen_off: bool,
}

impl ScrcpyLaunchOptions {
    /// Returns the abstract socket name (`scrcpy_<8-hex-scid>`).
    pub fn abstract_socket_name(&self) -> String {
        format!("scrcpy_{:08x}", self.scid)
    }

    /// Builds minimal CLI arguments passed to `com.genymobile.scrcpy.Server`.
    ///
    /// IMPORTANT (Samsung One UI / Android 11-15 bug): Samsung's `CCodec::customConfigVideoEncoder()`
    /// copies `/proc/self/cmdline` into a fixed 256-byte stack buffer, crashing `app_process` with
    /// `SIGABRT: stack corruption detected (-fstack-protector)` if the cmdline exceeds ~255 bytes.
    /// Therefore we omit every flag that already matches `scrcpy-server` v3.3.4 built-in defaults
    /// (`video=true`, `audio=true`, `control=true`, `cleanup=true`, `send_*_meta=true`,
    /// `send_dummy_byte=true`, `video_codec=h264`, `audio_codec=opus`, `clipboard_autosync=true`,
    /// `power_off_on_close=false`, `stay_awake=false`).
    pub fn build_server_args(&self, server_version: &str) -> Vec<String> {
        let mut args = vec![
            server_version.to_string(),
            format!("scid={:08x}", self.scid),
            "tunnel_forward=true".to_string(),
            format!("video_bit_rate={}", self.video_bit_rate),
            format!("max_fps={}", self.max_fps),
        ];

        if self.video_codec != VideoCodec::H264 {
            args.push(format!("video_codec={}", self.video_codec.scrcpy_arg()));
        }

        if self.max_size > 0 {
            args.push(format!("max_size={}", self.max_size));
        }

        if !self.audio_enabled {
            args.push("audio=false".to_string());
        } else if let Some(codec_arg) = self.audio_codec.scrcpy_arg() {
            if self.audio_codec != AudioCodec::Opus {
                args.push(format!("audio_codec={}", codec_arg));
            }
            if self.audio_codec != AudioCodec::Raw && self.audio_bit_rate != 128_000 {
                args.push(format!("audio_bit_rate={}", self.audio_bit_rate));
            }
        }

        if self.stay_awake {
            args.push("stay_awake=true".to_string());
        }

        if !self.clipboard_autosync {
            args.push("clipboard_autosync=false".to_string());
        }

        args
    }
}

/// Locates the bundled `scrcpy-server` binary and its matching version string.
pub fn locate_server_jar() -> Option<(PathBuf, String)> {
    let mut candidates = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join("scrcpy-server"));
            candidates.push(dir.join("scrcpy-server"));
            // Handle running from `target/debug` or `target/release`
            if let Some(target_dir) = dir.parent() {
                if let Some(project_root) = target_dir.parent() {
                    candidates.push(project_root.join("assets").join("scrcpy-server"));
                }
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join("scrcpy-server"));
    }

    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets").join("scrcpy-server"));

    for path in candidates {
        if path.is_file() {
            let version_path = path.with_extension("version");
            let version = fs::read_to_string(&version_path)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| DEFAULT_SCRCPY_VERSION.to_string());
            return Some((path, version));
        }
    }

    None
}

/// Generates a random-enough 31-bit non-negative SCID (scrcpy requires positive 31-bit hex).
pub fn generate_scid() -> u32 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() ^ (d.as_secs() as u32))
        .unwrap_or(0x1234_5678);
    (nanos & 0x7FFF_FFFF).max(1)
}

/// Allocates an available localhost TCP port for `adb forward`.
pub fn allocate_local_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to allocate local TCP port: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect local port: {}", e))?
        .port();
    Ok(port)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoCodecMeta {
    pub codec_id: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub pts_us: u64,
    pub is_config: bool,
    pub is_keyframe: bool,
    pub size: u32,
}

pub fn parse_device_meta(buf: &[u8; 64]) -> String {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).trim().to_string()
}

pub fn parse_video_codec_meta(buf: &[u8; 12]) -> VideoCodecMeta {
    let codec_id = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let width = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let height = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    VideoCodecMeta {
        codec_id,
        width,
        height,
    }
}

pub fn parse_audio_codec_meta(buf: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*buf)
}

pub fn parse_packet_header(buf: &[u8; 12]) -> PacketHeader {
    let pts_and_flags = u64::from_be_bytes([
        buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
    ]);
    let size = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    PacketHeader {
        pts_us: pts_and_flags & PACKET_PTS_MASK,
        is_config: (pts_and_flags & PACKET_FLAG_CONFIG) != 0,
        is_keyframe: (pts_and_flags & PACKET_FLAG_KEYFRAME) != 0,
        size,
    }
}

#[allow(dead_code)]
pub fn read_packet_header<R: Read>(reader: &mut R) -> std::io::Result<PacketHeader> {
    let mut buf = [0u8; 12];
    reader.read_exact(&mut buf)?;
    Ok(parse_packet_header(&buf))
}

/// Builds the 2-byte scrcpy control message to turn the Android display off or on.
pub fn build_set_display_power_msg(power_on: bool) -> [u8; 2] {
    [
        SC_CONTROL_MSG_TYPE_SET_DISPLAY_POWER,
        if power_on { 1 } else { 0 },
    ]
}

/// Builds the 14-byte `SC_CONTROL_MSG_TYPE_INJECT_KEYCODE` (type 0) message:
/// `[0, action(u8), keycode(u32 BE), repeat(u32 BE), metastate(u32 BE)]`.
pub fn build_inject_keycode_msg(
    action: u8,
    keycode: u32,
    repeat: u32,
    metastate: u32,
) -> [u8; 14] {
    let mut buf = [0u8; 14];
    buf[0] = SC_CONTROL_MSG_TYPE_INJECT_KEYCODE;
    buf[1] = action;
    buf[2..6].copy_from_slice(&keycode.to_be_bytes());
    buf[6..10].copy_from_slice(&repeat.to_be_bytes());
    buf[10..14].copy_from_slice(&metastate.to_be_bytes());
    buf
}

/// Safely truncates a UTF-8 string to at most `max_bytes` bytes on a valid char boundary.
pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Builds the `1 + 4 + len` byte `SC_CONTROL_MSG_TYPE_INJECT_TEXT` (type 1) message:
/// `[1, len(u32 BE), utf8_bytes...]` truncated safely at <= 300 UTF-8 bytes.
pub fn build_inject_text_msg(text: &str) -> Vec<u8> {
    let truncated = truncate_utf8_bytes(text, MAX_INJECT_TEXT_BYTES);
    let bytes = truncated.as_bytes();
    let mut buf = Vec::with_capacity(1 + 4 + bytes.len());
    buf.push(SC_CONTROL_MSG_TYPE_INJECT_TEXT);
    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(bytes);
    buf
}

/// Builds the 32-byte `SC_CONTROL_MSG_TYPE_INJECT_TOUCH_EVENT` (type 2) message:
/// `[2, action(u8), pointer_id(u64 BE), x(i32 BE), y(i32 BE), screen_w(u16 BE), screen_h(u16 BE), pressure(u16 BE), action_button(u32 BE), buttons(u32 BE)]`.
#[allow(clippy::too_many_arguments)]
pub fn build_inject_touch_event_msg(
    action: u8,
    pointer_id: u64,
    x: i32,
    y: i32,
    screen_w: u16,
    screen_h: u16,
    pressure: u16,
    action_button: u32,
    buttons: u32,
) -> [u8; 32] {
    let mut buf = [0u8; 32];
    buf[0] = SC_CONTROL_MSG_TYPE_INJECT_TOUCH_EVENT;
    buf[1] = action;
    buf[2..10].copy_from_slice(&pointer_id.to_be_bytes());
    buf[10..14].copy_from_slice(&x.to_be_bytes());
    buf[14..18].copy_from_slice(&y.to_be_bytes());
    buf[18..20].copy_from_slice(&screen_w.to_be_bytes());
    buf[20..22].copy_from_slice(&screen_h.to_be_bytes());
    buf[22..24].copy_from_slice(&pressure.to_be_bytes());
    buf[24..28].copy_from_slice(&action_button.to_be_bytes());
    buf[28..32].copy_from_slice(&buttons.to_be_bytes());
    buf
}

/// Converts a normalized float in `[-1.0, 1.0]` to scrcpy v2/v3 signed 16-bit fixed-point `[-32767, 32767]`.
pub fn float_to_i16_fixed_point(value: f32) -> i16 {
    let clamped = value.clamp(-1.0, 1.0);
    (clamped * 32767.0).round() as i16
}

/// Builds the 21-byte `SC_CONTROL_MSG_TYPE_INJECT_SCROLL_EVENT` (type 3) message:
/// `[3, x(i32 BE), y(i32 BE), screen_w(u16 BE), screen_h(u16 BE), hscroll(i16 BE), vscroll(i16 BE), buttons(u32 BE)]`.
pub fn build_inject_scroll_event_msg(
    x: i32,
    y: i32,
    screen_w: u16,
    screen_h: u16,
    hscroll: f32,
    vscroll: f32,
    buttons: u32,
) -> [u8; 21] {
    let mut buf = [0u8; 21];
    buf[0] = SC_CONTROL_MSG_TYPE_INJECT_SCROLL_EVENT;
    buf[1..5].copy_from_slice(&x.to_be_bytes());
    buf[5..9].copy_from_slice(&y.to_be_bytes());
    buf[9..11].copy_from_slice(&screen_w.to_be_bytes());
    buf[11..13].copy_from_slice(&screen_h.to_be_bytes());
    buf[13..15].copy_from_slice(&float_to_i16_fixed_point(hscroll).to_be_bytes());
    buf[15..17].copy_from_slice(&float_to_i16_fixed_point(vscroll).to_be_bytes());
    buf[17..21].copy_from_slice(&buttons.to_be_bytes());
    buf
}

/// Builds the 2-byte `SC_CONTROL_MSG_TYPE_BACK_OR_SCREEN_ON` (type 4) message:
/// `[4, action(u8)]`.
pub fn build_back_or_screen_on_msg(action: u8) -> [u8; 2] {
    [SC_CONTROL_MSG_TYPE_BACK_OR_SCREEN_ON, action]
}

/// Builds the `SC_CONTROL_MSG_TYPE_SET_CLIPBOARD` (type 9) message for scrcpy-server v3.3.4:
/// `[9, sequence(u64 BE), paste(u8), len(u32 BE), utf8_bytes...]` capped at `MAX_CLIPBOARD_BYTES`.
pub fn build_set_clipboard_msg(sequence: u64, paste: bool, text: &str) -> Vec<u8> {
    let truncated = truncate_utf8_bytes(text, MAX_CLIPBOARD_BYTES);
    let bytes = truncated.as_bytes();
    let mut buf = Vec::with_capacity(1 + 8 + 1 + 4 + bytes.len());
    buf.push(SC_CONTROL_MSG_TYPE_SET_CLIPBOARD);
    buf.extend_from_slice(&sequence.to_be_bytes());
    buf.push(if paste { 1 } else { 0 });
    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(bytes);
    buf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_device_meta_and_codec_headers() {
        let mut device_buf = [0u8; 64];
        let name = b"Pixel 7 Pro";
        device_buf[..name.len()].copy_from_slice(name);
        assert_eq!(parse_device_meta(&device_buf), "Pixel 7 Pro");

        let mut video_meta = [0u8; 12];
        video_meta[0..4].copy_from_slice(b"h264");
        video_meta[4..8].copy_from_slice(&1080u32.to_be_bytes());
        video_meta[8..12].copy_from_slice(&2400u32.to_be_bytes());
        let parsed = parse_video_codec_meta(&video_meta);
        assert_eq!(parsed.codec_id, CODEC_ID_H264);
        assert_eq!(parsed.width, 1080);
        assert_eq!(parsed.height, 2400);

        assert_eq!(parse_audio_codec_meta(b"opus"), CODEC_ID_OPUS);
        assert_eq!(parse_audio_codec_meta(b"raw\0"), CODEC_ID_RAW);
    }

    #[test]
    fn parses_packet_header_config_keyframe_and_pts() {
        let mut raw = [0u8; 12];
        let flags_pts = PACKET_FLAG_KEYFRAME | 1_234_567u64;
        raw[0..8].copy_from_slice(&flags_pts.to_be_bytes());
        raw[8..12].copy_from_slice(&4096u32.to_be_bytes());

        let hdr = parse_packet_header(&raw);
        assert!(!hdr.is_config);
        assert!(hdr.is_keyframe);
        assert_eq!(hdr.pts_us, 1_234_567);
        assert_eq!(hdr.size, 4096);

        let mut cfg_raw = [0u8; 12];
        cfg_raw[0..8].copy_from_slice(&PACKET_FLAG_CONFIG.to_be_bytes());
        cfg_raw[8..12].copy_from_slice(&28u32.to_be_bytes());
        let cfg_hdr = parse_packet_header(&cfg_raw);
        assert!(cfg_hdr.is_config);
        assert!(!cfg_hdr.is_keyframe);
        assert_eq!(cfg_hdr.pts_us, 0);
        assert_eq!(cfg_hdr.size, 28);
    }

    #[test]
    fn builds_display_power_control_message_and_args() {
        assert_eq!(build_set_display_power_msg(false), [10, 0]);
        assert_eq!(build_set_display_power_msg(true), [10, 1]);

        let opts = ScrcpyLaunchOptions {
            scid: 0x0abc_def1,
            max_size: 1920,
            max_fps: 60,
            video_codec: VideoCodec::H264,
            video_bit_rate: 8_000_000,
            audio_enabled: true,
            audio_codec: AudioCodec::Opus,
            audio_bit_rate: 128_000,
            stay_awake: true,
            clipboard_autosync: true,
            turn_screen_off: false,
        };
        assert_eq!(opts.abstract_socket_name(), "scrcpy_0abcdef1");
        let args = opts.build_server_args("3.3.4");
        assert_eq!(args[0], "3.3.4");
        assert!(args.contains(&"tunnel_forward=true".to_string()));
        assert!(args.contains(&"max_size=1920".to_string()));
        assert!(args.contains(&"stay_awake=true".to_string()));
        // Default flags must be omitted to stay strictly under Samsung's 256-byte CCodec cmdline buffer.
        assert!(!args.contains(&"video_codec=h264".to_string()));
        assert!(!args.contains(&"audio_codec=opus".to_string()));
        assert!(!args.contains(&"clipboard_autosync=true".to_string()));
        let full_cmdline = format!(
            "app_process / com.genymobile.scrcpy.Server {}",
            args.join(" ")
        );
        assert!(
            full_cmdline.len() < 240,
            "cmdline too long for Samsung CCodec ({} bytes): {}",
            full_cmdline.len(),
            full_cmdline
        );
    }

    #[test]
    fn encodes_all_five_phase2_control_messages_exact_big_endian() {
        // 1. INJECT_KEYCODE (14 bytes)
        let kc = build_inject_keycode_msg(AKEY_EVENT_ACTION_DOWN, KEYCODE_BACK, 0, AMETA_CTRL_ON);
        assert_eq!(kc.len(), 14);
        assert_eq!(kc[0], SC_CONTROL_MSG_TYPE_INJECT_KEYCODE);
        assert_eq!(kc[1], AKEY_EVENT_ACTION_DOWN);
        assert_eq!(u32::from_be_bytes([kc[2], kc[3], kc[4], kc[5]]), KEYCODE_BACK);
        assert_eq!(u32::from_be_bytes([kc[6], kc[7], kc[8], kc[9]]), 0);
        assert_eq!(
            u32::from_be_bytes([kc[10], kc[11], kc[12], kc[13]]),
            AMETA_CTRL_ON
        );

        // 2. INJECT_TEXT (1 + 4 + len bytes, UTF-8 safe truncation <= 300 bytes)
        let txt = build_inject_text_msg("Halo!");
        assert_eq!(txt.len(), 1 + 4 + 5);
        assert_eq!(txt[0], SC_CONTROL_MSG_TYPE_INJECT_TEXT);
        assert_eq!(u32::from_be_bytes([txt[1], txt[2], txt[3], txt[4]]), 5);
        assert_eq!(&txt[5..], b"Halo!");

        let long_utf8 = "🚀".repeat(100); // 400 bytes, 4 bytes per char
        let trunc = build_inject_text_msg(&long_utf8);
        let trunc_len = u32::from_be_bytes([trunc[1], trunc[2], trunc[3], trunc[4]]) as usize;
        assert!(trunc_len <= MAX_INJECT_TEXT_BYTES);
        assert_eq!(trunc_len, 300); // 75 * 4
        assert!(std::str::from_utf8(&trunc[5..]).is_ok());

        // 3. INJECT_TOUCH_EVENT (32 bytes)
        let touch = build_inject_touch_event_msg(
            AMOTION_EVENT_ACTION_DOWN,
            POINTER_ID_GENERIC_FINGER,
            540,
            1200,
            1080,
            2400,
            0xFFFF,
            0,
            0,
        );
        assert_eq!(touch.len(), 32);
        assert_eq!(touch[0], SC_CONTROL_MSG_TYPE_INJECT_TOUCH_EVENT);
        assert_eq!(touch[1], AMOTION_EVENT_ACTION_DOWN);
        assert_eq!(
            u64::from_be_bytes(touch[2..10].try_into().unwrap()),
            POINTER_ID_GENERIC_FINGER
        );
        assert_eq!(i32::from_be_bytes(touch[10..14].try_into().unwrap()), 540);
        assert_eq!(i32::from_be_bytes(touch[14..18].try_into().unwrap()), 1200);
        assert_eq!(u16::from_be_bytes([touch[18], touch[19]]), 1080);
        assert_eq!(u16::from_be_bytes([touch[20], touch[21]]), 2400);
        assert_eq!(u16::from_be_bytes([touch[22], touch[23]]), 0xFFFF);
        assert_eq!(u32::from_be_bytes(touch[24..28].try_into().unwrap()), 0);
        assert_eq!(u32::from_be_bytes(touch[28..32].try_into().unwrap()), 0);

        // 4. INJECT_SCROLL_EVENT (21 bytes)
        let scroll = build_inject_scroll_event_msg(300, 600, 1080, 2400, -0.5, 1.0, 0);
        assert_eq!(scroll.len(), 21);
        assert_eq!(scroll[0], SC_CONTROL_MSG_TYPE_INJECT_SCROLL_EVENT);
        assert_eq!(i32::from_be_bytes(scroll[1..5].try_into().unwrap()), 300);
        assert_eq!(i32::from_be_bytes(scroll[5..9].try_into().unwrap()), 600);
        assert_eq!(u16::from_be_bytes([scroll[9], scroll[10]]), 1080);
        assert_eq!(u16::from_be_bytes([scroll[11], scroll[12]]), 2400);
        assert_eq!(i16::from_be_bytes([scroll[13], scroll[14]]), -16384);
        assert_eq!(i16::from_be_bytes([scroll[15], scroll[16]]), 32767);
        assert_eq!(u32::from_be_bytes(scroll[17..21].try_into().unwrap()), 0);

        // 5. BACK_OR_SCREEN_ON (2 bytes)
        let back = build_back_or_screen_on_msg(AKEY_EVENT_ACTION_UP);
        assert_eq!(back, [SC_CONTROL_MSG_TYPE_BACK_OR_SCREEN_ON, AKEY_EVENT_ACTION_UP]);
    }

    #[test]
    fn encodes_set_clipboard_message_with_utf8_cap() {
        let msg = build_set_clipboard_msg(42, true, "Drust Cast!");
        assert_eq!(msg[0], SC_CONTROL_MSG_TYPE_SET_CLIPBOARD);
        assert_eq!(u64::from_be_bytes(msg[1..9].try_into().unwrap()), 42);
        assert_eq!(msg[9], 1);
        assert_eq!(u32::from_be_bytes(msg[10..14].try_into().unwrap()), 11);
        assert_eq!(&msg[14..], b"Drust Cast!");

        let oversized = "a".repeat(MAX_CLIPBOARD_BYTES + 500);
        let capped = build_set_clipboard_msg(1, false, &oversized);
        assert_eq!(capped[9], 0);
        let len = u32::from_be_bytes(capped[10..14].try_into().unwrap()) as usize;
        assert_eq!(len, MAX_CLIPBOARD_BYTES);
    }
}
