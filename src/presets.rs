use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresetId {
    LiveStreamPro,
    UltraLowLatency,
    HighQuality,
    WifiSaver,
    Custom,
}

impl Default for PresetId {
    fn default() -> Self {
        Self::LiveStreamPro
    }
}

impl PresetId {
    pub const ALL: [PresetId; 5] = [
        PresetId::LiveStreamPro,
        PresetId::UltraLowLatency,
        PresetId::HighQuality,
        PresetId::WifiSaver,
        PresetId::Custom,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            PresetId::LiveStreamPro => "Live Stream Pro",
            PresetId::UltraLowLatency => "Ultra Low-Latency",
            PresetId::HighQuality => "High Quality",
            PresetId::WifiSaver => "Wi-Fi Saver",
            PresetId::Custom => "Custom",
        }
    }

    pub fn is_default(self) -> bool {
        matches!(self, PresetId::LiveStreamPro)
    }

    pub fn summary(self) -> &'static str {
        match self {
            PresetId::LiveStreamPro => "1080p 60fps · H.264 · 8 / 6 Mbps · Opus 192k",
            PresetId::UltraLowLatency => "720p 60fps · H.264 · 6 / 5 Mbps · Opus 160k",
            PresetId::HighQuality => "1440p 60fps · H.265 · 16 / 10 Mbps · Opus 256k",
            PresetId::WifiSaver => "720p 30fps · H.264 · 4 Mbps · Opus 128k",
            PresetId::Custom => "Configure resolution, FPS, codec, bitrate, audio",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaxResolution {
    Native,
    P1440,
    P1080,
    P720,
}

impl MaxResolution {
    pub const ALL: [MaxResolution; 4] = [
        MaxResolution::Native,
        MaxResolution::P1440,
        MaxResolution::P1080,
        MaxResolution::P720,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MaxResolution::Native => "Native",
            MaxResolution::P1440 => "1440p",
            MaxResolution::P1080 => "1080p",
            MaxResolution::P720 => "720p",
        }
    }

    /// Maximum dimension passed to scrcpy-server (`max_size=0` means native).
    pub fn scrcpy_max_size(self) -> u32 {
        match self {
            MaxResolution::Native => 0,
            MaxResolution::P1440 => 2560,
            MaxResolution::P1080 => 1920,
            MaxResolution::P720 => 1280,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoCodec {
    H264,
    H265,
}

impl VideoCodec {
    pub fn label(self) -> &'static str {
        match self {
            VideoCodec::H264 => "H.264",
            VideoCodec::H265 => "H.265",
        }
    }

    pub fn scrcpy_arg(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::H265 => "h265",
        }
    }

    pub fn ffmpeg_format(self) -> &'static str {
        match self {
            VideoCodec::H264 => "h264",
            VideoCodec::H265 => "hevc",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioCodec {
    Opus,
    Raw,
    Aac,
    Off,
}

impl AudioCodec {
    pub const ALL: [AudioCodec; 4] = [
        AudioCodec::Opus,
        AudioCodec::Raw,
        AudioCodec::Aac,
        AudioCodec::Off,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AudioCodec::Opus => "Opus",
            AudioCodec::Raw => "RAW",
            AudioCodec::Aac => "AAC",
            AudioCodec::Off => "Off",
        }
    }

    pub fn scrcpy_arg(self) -> Option<&'static str> {
        match self {
            AudioCodec::Opus => Some("opus"),
            AudioCodec::Raw => Some("raw"),
            AudioCodec::Aac => Some("aac"),
            AudioCodec::Off => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodingProfile {
    pub max_resolution: MaxResolution,
    pub max_fps: u32,
    pub video_codec: VideoCodec,
    pub video_bitrate_usb_mbps: u32,
    pub video_bitrate_wifi_mbps: u32,
    pub audio_codec: AudioCodec,
    pub audio_bitrate_kbps: u32,
    pub audio_buffer_ms: u32,
}

impl Default for EncodingProfile {
    fn default() -> Self {
        Self::for_preset(PresetId::LiveStreamPro)
    }
}

impl EncodingProfile {
    pub const ALLOWED_FPS: [u32; 4] = [30, 60, 90, 120];
    pub const MIN_VIDEO_BITRATE_MBPS: u32 = 2;
    pub const MAX_VIDEO_BITRATE_MBPS: u32 = 32;
    pub const MIN_AUDIO_BUFFER_MS: u32 = 20;
    pub const MAX_AUDIO_BUFFER_MS: u32 = 100;

    pub fn for_preset(preset: PresetId) -> Self {
        match preset {
            PresetId::LiveStreamPro => Self {
                max_resolution: MaxResolution::P1080,
                max_fps: 60,
                video_codec: VideoCodec::H264,
                video_bitrate_usb_mbps: 8,
                video_bitrate_wifi_mbps: 6,
                audio_codec: AudioCodec::Opus,
                audio_bitrate_kbps: 192,
                audio_buffer_ms: 60,
            },
            PresetId::UltraLowLatency => Self {
                max_resolution: MaxResolution::P720,
                max_fps: 60,
                video_codec: VideoCodec::H264,
                video_bitrate_usb_mbps: 6,
                video_bitrate_wifi_mbps: 5,
                audio_codec: AudioCodec::Opus,
                audio_bitrate_kbps: 160,
                audio_buffer_ms: 40,
            },
            PresetId::HighQuality => Self {
                max_resolution: MaxResolution::P1440,
                max_fps: 60,
                video_codec: VideoCodec::H265,
                video_bitrate_usb_mbps: 16,
                video_bitrate_wifi_mbps: 10,
                audio_codec: AudioCodec::Opus,
                audio_bitrate_kbps: 256,
                audio_buffer_ms: 60,
            },
            PresetId::WifiSaver => Self {
                max_resolution: MaxResolution::P720,
                max_fps: 30,
                video_codec: VideoCodec::H264,
                video_bitrate_usb_mbps: 4,
                video_bitrate_wifi_mbps: 4,
                audio_codec: AudioCodec::Opus,
                audio_bitrate_kbps: 128,
                audio_buffer_ms: 75,
            },
            PresetId::Custom => Self::for_preset(PresetId::LiveStreamPro),
        }
    }

    pub fn video_bitrate_bps(&self, is_wifi: bool) -> u32 {
        let mbps = if is_wifi {
            self.video_bitrate_wifi_mbps
        } else {
            self.video_bitrate_usb_mbps
        };
        mbps.clamp(Self::MIN_VIDEO_BITRATE_MBPS, Self::MAX_VIDEO_BITRATE_MBPS) * 1_000_000
    }

    pub fn audio_bitrate_bps(&self) -> u32 {
        self.audio_bitrate_kbps.clamp(64, 320) * 1_000
    }

    /// Clamps custom user values into valid ranges so invalid configs never break launch.
    pub fn validated(mut self) -> Self {
        if !Self::ALLOWED_FPS.contains(&self.max_fps) {
            self.max_fps = 60;
        }
        self.video_bitrate_usb_mbps = self
            .video_bitrate_usb_mbps
            .clamp(Self::MIN_VIDEO_BITRATE_MBPS, Self::MAX_VIDEO_BITRATE_MBPS);
        self.video_bitrate_wifi_mbps = self
            .video_bitrate_wifi_mbps
            .clamp(Self::MIN_VIDEO_BITRATE_MBPS, Self::MAX_VIDEO_BITRATE_MBPS);
        self.audio_buffer_ms = self
            .audio_buffer_ms
            .clamp(Self::MIN_AUDIO_BUFFER_MS, Self::MAX_AUDIO_BUFFER_MS);
        self.audio_bitrate_kbps = self.audio_bitrate_kbps.clamp(64, 320);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_defaults_match_ba_spec() {
        let pro = EncodingProfile::for_preset(PresetId::LiveStreamPro);
        assert_eq!(pro.max_resolution, MaxResolution::P1080);
        assert_eq!(pro.max_fps, 60);
        assert_eq!(pro.video_codec, VideoCodec::H264);
        assert_eq!(pro.video_bitrate_bps(false), 8_000_000);
        assert_eq!(pro.video_bitrate_bps(true), 6_000_000);
        assert_eq!(pro.audio_codec, AudioCodec::Opus);
        assert_eq!(pro.audio_bitrate_bps(), 192_000);
        assert_eq!(pro.audio_buffer_ms, 60);

        let ull = EncodingProfile::for_preset(PresetId::UltraLowLatency);
        assert_eq!(ull.max_resolution, MaxResolution::P720);
        assert_eq!(ull.video_bitrate_bps(false), 6_000_000);
        assert_eq!(ull.video_bitrate_bps(true), 5_000_000);
        assert_eq!(ull.audio_buffer_ms, 40);

        let hq = EncodingProfile::for_preset(PresetId::HighQuality);
        assert_eq!(hq.max_resolution, MaxResolution::P1440);
        assert_eq!(hq.video_codec, VideoCodec::H265);
        assert_eq!(hq.video_bitrate_bps(false), 16_000_000);
        assert_eq!(hq.video_bitrate_bps(true), 10_000_000);

        let saver = EncodingProfile::for_preset(PresetId::WifiSaver);
        assert_eq!(saver.max_fps, 30);
        assert_eq!(saver.video_bitrate_bps(true), 4_000_000);
        assert_eq!(saver.audio_buffer_ms, 75);
    }

    #[test]
    fn custom_profile_validation_clamps_out_of_range_values() {
        let invalid = EncodingProfile {
            max_resolution: MaxResolution::Native,
            max_fps: 240,
            video_codec: VideoCodec::H264,
            video_bitrate_usb_mbps: 100,
            video_bitrate_wifi_mbps: 0,
            audio_codec: AudioCodec::Raw,
            audio_bitrate_kbps: 10,
            audio_buffer_ms: 5,
        };
        let valid = invalid.validated();
        assert_eq!(valid.max_fps, 60);
        assert_eq!(valid.video_bitrate_usb_mbps, 32);
        assert_eq!(valid.video_bitrate_wifi_mbps, 2);
        assert_eq!(valid.audio_bitrate_kbps, 64);
        assert_eq!(valid.audio_buffer_ms, 20);
    }
}
