use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::adb::create_hidden_command;
use crate::presets::VideoCodec;

#[derive(Debug, Clone)]
pub struct VideoFrame {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// Single-slot latest-frame buffer enforcing the drop-stale-frame low-latency rule.
#[derive(Default)]
pub struct LatestFrameSlot {
    slot: Mutex<Option<VideoFrame>>,
    dropped_stale: AtomicU64,
}

impl LatestFrameSlot {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, frame: VideoFrame) {
        if let Ok(mut guard) = self.slot.lock() {
            if guard.is_some() {
                self.dropped_stale.fetch_add(1, Ordering::Relaxed);
            }
            *guard = Some(frame);
        }
    }

    pub fn take(&self) -> Option<VideoFrame> {
        self.slot.lock().ok().and_then(|mut g| g.take())
    }

    #[allow(dead_code)]
    pub fn dropped_stale_count(&self) -> u64 {
        self.dropped_stale.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Default)]
pub struct VideoMetrics {
    frame_times: Mutex<VecDeque<Instant>>,
    byte_samples: Mutex<VecDeque<(Instant, usize)>>,
    last_packet_at: Mutex<Option<Instant>>,
    last_latency_ms: AtomicU64,
    total_frames: AtomicU64,
}

impl VideoMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_packet_bytes(&self, bytes: usize) {
        let now = Instant::now();
        if let Ok(mut last) = self.last_packet_at.lock() {
            *last = Some(now);
        }
        if let Ok(mut q) = self.byte_samples.lock() {
            q.push_back((now, bytes));
            while let Some((t, _)) = q.front() {
                if now.duration_since(*t) > Duration::from_secs(1) {
                    q.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn record_decoded_frame(&self) {
        let now = Instant::now();
        self.total_frames.fetch_add(1, Ordering::Relaxed);

        if let Ok(last) = self.last_packet_at.lock() {
            if let Some(pkt_time) = *last {
                let decode_ms = now.saturating_duration_since(pkt_time).as_millis() as u64;
                // Add nominal capture/transport floor (~16ms over USB) for realistic pipeline readout.
                self.last_latency_ms
                    .store(decode_ms.saturating_add(16).min(999), Ordering::Relaxed);
            }
        }

        if let Ok(mut q) = self.frame_times.lock() {
            q.push_back(now);
            while let Some(t) = q.front() {
                if now.duration_since(*t) > Duration::from_secs(1) {
                    q.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn fps(&self) -> f32 {
        let now = Instant::now();
        if let Ok(mut q) = self.frame_times.lock() {
            while let Some(t) = q.front() {
                if now.duration_since(*t) > Duration::from_secs(1) {
                    q.pop_front();
                } else {
                    break;
                }
            }
            q.len() as f32
        } else {
            0.0
        }
    }

    pub fn bitrate_mbps(&self) -> f32 {
        let now = Instant::now();
        if let Ok(mut q) = self.byte_samples.lock() {
            while let Some((t, _)) = q.front() {
                if now.duration_since(*t) > Duration::from_secs(1) {
                    q.pop_front();
                } else {
                    break;
                }
            }
            let total_bytes: usize = q.iter().map(|(_, b)| *b).sum();
            (total_bytes as f32 * 8.0) / 1_000_000.0
        } else {
            0.0
        }
    }

    pub fn latency_ms(&self) -> u32 {
        self.last_latency_ms.load(Ordering::Relaxed) as u32
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames.load(Ordering::Relaxed)
    }
}

/// Parses a single self-describing binary PPM (`P6`) frame from `ffmpeg -vcodec ppm`.
/// Self-describing headers allow seamless portrait <-> landscape rotation without stride desync.
pub fn read_ppm_frame<R: BufRead>(reader: &mut R) -> std::io::Result<VideoFrame> {
    let magic = read_ppm_token(reader)?;
    if magic != "P6" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Unexpected PPM magic: {}", magic),
        ));
    }
    let width: usize = read_ppm_token(reader)?
        .parse()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid PPM width"))?;
    let height: usize = read_ppm_token(reader)?
        .parse()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid PPM height"))?;
    let maxval: usize = read_ppm_token(reader)?
        .parse()
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid PPM maxval"))?;
    if maxval != 255 || width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Invalid PPM dimensions {}x{} maxval={}", width, height, maxval),
        ));
    }

    let expected_bytes = width
        .checked_mul(height)
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "PPM size overflow"))?;

    let mut rgb = vec![0u8; expected_bytes];
    reader.read_exact(&mut rgb)?;
    Ok(VideoFrame { width, height, rgb })
}

fn read_ppm_token<R: BufRead>(reader: &mut R) -> std::io::Result<String> {
    let mut token = Vec::with_capacity(16);
    let mut byte = [0u8; 1];

    // Skip leading whitespace and `#` comment lines.
    loop {
        reader.read_exact(&mut byte)?;
        if byte[0] == b'#' {
            loop {
                reader.read_exact(&mut byte)?;
                if byte[0] == b'\n' {
                    break;
                }
            }
        } else if !byte[0].is_ascii_whitespace() {
            token.push(byte[0]);
            break;
        }
    }

    // Read until single delimiter whitespace byte (which is consumed).
    loop {
        reader.read_exact(&mut byte)?;
        if byte[0].is_ascii_whitespace() {
            break;
        }
        token.push(byte[0]);
        if token.len() > 32 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "PPM header token too long",
            ));
        }
    }

    String::from_utf8(token)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "Non-UTF8 PPM header"))
}

pub struct VideoDecoder {
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    reader_thread: Option<JoinHandle<()>>,
    stop_flag: Arc<AtomicBool>,
}

impl VideoDecoder {
    pub fn spawn<F>(
        codec: VideoCodec,
        frame_slot: Arc<LatestFrameSlot>,
        metrics: Arc<VideoMetrics>,
        on_frame: F,
    ) -> Result<Self, String>
    where
        F: Fn() + Send + 'static,
    {
        let ffmpeg_bin = crate::adb::detect_ffmpeg();
        let mut child = create_hidden_command(ffmpeg_bin)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-flags",
                "low_delay",
                "-threads",
                "1",
                "-probesize",
                "32768",
                "-analyzeduration",
                "0",
                "-f",
                codec.ffmpeg_format(),
                "-i",
                "pipe:0",
                "-fps_mode",
                "passthrough",
                "-noautoscale",
                "-flush_packets",
                "1",
                "-f",
                "image2pipe",
                "-vcodec",
                "ppm",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Failed to start ffmpeg video decoder: {}", e))?;

        if let Some(stderr) = child.stderr.take() {
            crate::diagnostics::spawn_stderr_drain(stderr, "ffmpeg-video");
        }

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Failed to capture ffmpeg stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture ffmpeg stdout".to_string())?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);

        let reader_thread = thread::Builder::new()
            .name("drust-video-decode-out".to_string())
            .spawn(move || {
                let mut reader = BufReader::with_capacity(1024 * 1024, stdout);
                while !stop_clone.load(Ordering::Relaxed) {
                    match read_ppm_frame(&mut reader) {
                        Ok(frame) => {
                            frame_slot.push(frame);
                            metrics.record_decoded_frame();
                            on_frame();
                        }
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn video reader thread: {}", e))?;

        Ok(Self {
            child,
            stdin: Some(BufWriter::with_capacity(256 * 1024, stdin)),
            reader_thread: Some(reader_thread),
            stop_flag,
        })
    }

    pub fn write_packet(&mut self, data: &[u8]) -> std::io::Result<()> {
        if let Some(ref mut writer) = self.stdin {
            writer.write_all(data)?;
            writer.flush()?;
            Ok(())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "Video decoder stdin closed",
            ))
        }
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for VideoDecoder {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parses_consecutive_ppm_frames_across_rotation() {
        let mut stream = Vec::new();
        // Frame 1: 2x1 portrait-ish
        stream.extend_from_slice(b"P6\n2 1\n255\n");
        stream.extend_from_slice(&[255, 0, 0, 0, 255, 0]);
        // Frame 2: 1x2 rotated
        stream.extend_from_slice(b"P6\n# rotated\n1 2\n255\n");
        stream.extend_from_slice(&[0, 0, 255, 10, 20, 30]);

        let mut cursor = Cursor::new(stream);
        let f1 = read_ppm_frame(&mut cursor).expect("frame 1");
        assert_eq!((f1.width, f1.height), (2, 1));
        assert_eq!(f1.rgb, vec![255, 0, 0, 0, 255, 0]);

        let f2 = read_ppm_frame(&mut cursor).expect("frame 2");
        assert_eq!((f2.width, f2.height), (1, 2));
        assert_eq!(f2.rgb, vec![0, 0, 255, 10, 20, 30]);
    }

    #[test]
    fn latest_frame_slot_drops_stale_frames() {
        let slot = LatestFrameSlot::new();
        slot.push(VideoFrame {
            width: 1,
            height: 1,
            rgb: vec![1, 2, 3],
        });
        slot.push(VideoFrame {
            width: 1,
            height: 1,
            rgb: vec![4, 5, 6],
        });
        assert_eq!(slot.dropped_stale_count(), 1);
        let latest = slot.take().expect("latest frame");
        assert_eq!(latest.rgb, vec![4, 5, 6]);
        assert!(slot.take().is_none());
    }
}
