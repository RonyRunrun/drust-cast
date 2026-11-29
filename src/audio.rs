use std::collections::VecDeque;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};

use crate::adb::create_hidden_command;
use crate::presets::AudioCodec;

pub const SCRCPY_AUDIO_SAMPLE_RATE: u32 = 48_000;
pub const SCRCPY_AUDIO_CHANNELS: usize = 2;
const FADE_FRAMES: u32 = 96; // ~2ms clickless fade-in/out

struct RingState {
    samples: VecDeque<f32>,
    buffering: bool,
    fade_in_remaining: u32,
    last_frame: (f32, f32),
}

/// Lock-free real-time stereo peak level meter with perceptual scaling and
/// fast-attack / smooth-decay ballistics for 60fps UI VU meters.
pub struct AudioLevelMeter {
    left_bits: AtomicU32,
    right_bits: AtomicU32,
}

impl AudioLevelMeter {
    pub fn new() -> Self {
        Self {
            left_bits: AtomicU32::new(0.0_f32.to_bits()),
            right_bits: AtomicU32::new(0.0_f32.to_bits()),
        }
    }

    /// Updates the smoothed L/R meter levels from linear batch peak amplitudes (`0.0..=1.0`).
    pub fn update_from_peaks(&self, peak_l: f32, peak_r: f32) {
        let target_l = if peak_l <= 0.0005 {
            0.0
        } else {
            peak_l.clamp(0.0, 1.0).powf(0.55).clamp(0.0, 1.0)
        };
        let target_r = if peak_r <= 0.0005 {
            0.0
        } else {
            peak_r.clamp(0.0, 1.0).powf(0.55).clamp(0.0, 1.0)
        };

        let prev_l = f32::from_bits(self.left_bits.load(Ordering::Relaxed));
        let prev_r = f32::from_bits(self.right_bits.load(Ordering::Relaxed));

        let next_l = if target_l > prev_l {
            prev_l * 0.30 + target_l * 0.70
        } else {
            prev_l * 0.82 + target_l * 0.18
        };
        let next_r = if target_r > prev_r {
            prev_r * 0.30 + target_r * 0.70
        } else {
            prev_r * 0.82 + target_r * 0.18
        };

        let clean_l = if next_l < 0.002 { 0.0 } else { next_l };
        let clean_r = if next_r < 0.002 { 0.0 } else { next_r };

        self.left_bits.store(clean_l.to_bits(), Ordering::Relaxed);
        self.right_bits.store(clean_r.to_bits(), Ordering::Relaxed);
    }

    pub fn reset(&self) {
        self.left_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
        self.right_bits.store(0.0_f32.to_bits(), Ordering::Relaxed);
    }

    pub fn levels(&self) -> (f32, f32) {
        (
            f32::from_bits(self.left_bits.load(Ordering::Relaxed)),
            f32::from_bits(self.right_bits.load(Ordering::Relaxed)),
        )
    }
}

/// Thread-safe stereo f32 ringbuffer with jitter pre-fill, clickless underrun recovery,
/// single-lock batch pops, configurable sync offset, automatic drift guard, and live VU meter.
pub struct AudioRingBuffer {
    state: Mutex<RingState>,
    sample_rate: AtomicU32,
    target_buffer_ms: AtomicU32,
    sync_offset_ms: AtomicI32,
    level_meter: AudioLevelMeter,
}

impl AudioRingBuffer {
    pub fn new(target_buffer_ms: u32, sync_offset_ms: i32) -> Self {
        Self {
            state: Mutex::new(RingState {
                samples: VecDeque::with_capacity(48_000),
                buffering: true,
                fade_in_remaining: 0,
                last_frame: (0.0, 0.0),
            }),
            sample_rate: AtomicU32::new(SCRCPY_AUDIO_SAMPLE_RATE),
            target_buffer_ms: AtomicU32::new(target_buffer_ms.clamp(20, 120)),
            sync_offset_ms: AtomicI32::new(sync_offset_ms.clamp(-200, 200)),
            level_meter: AudioLevelMeter::new(),
        }
    }

    pub fn update_levels(&self, peak_l: f32, peak_r: f32) {
        self.level_meter.update_from_peaks(peak_l, peak_r);
    }

    pub fn levels(&self) -> (f32, f32) {
        self.level_meter.levels()
    }

    pub fn set_sample_rate(&self, rate: u32) {
        if rate > 0 {
            self.sample_rate.store(rate, Ordering::Relaxed);
        }
    }

    pub fn set_target_buffer_ms(&self, ms: u32) {
        self.target_buffer_ms
            .store(ms.clamp(20, 120), Ordering::Relaxed);
    }

    pub fn set_sync_offset_ms(&self, ms: i32) {
        self.sync_offset_ms
            .store(ms.clamp(-200, 200), Ordering::Relaxed);
    }

    /// Computes effective target buffer length in interleaved stereo samples.
    pub fn effective_target_samples(&self) -> usize {
        let rate = self.sample_rate.load(Ordering::Relaxed) as usize;
        let base_ms = self.target_buffer_ms.load(Ordering::Relaxed) as i32;
        let offset_ms = self.sync_offset_ms.load(Ordering::Relaxed);
        let eff_ms = (base_ms + offset_ms).clamp(20, 300) as usize;
        (rate * eff_ms / 1000) * SCRCPY_AUDIO_CHANNELS
    }

    /// Pushes interleaved stereo f32 samples and enforces the 2.5x drift guard.
    pub fn push_interleaved(&self, input: &[f32]) {
        if input.is_empty() {
            return;
        }
        let target = self.effective_target_samples();
        let rate = self.sample_rate.load(Ordering::Relaxed) as usize;
        let min_ceiling = (rate * 80 / 1000) * SCRCPY_AUDIO_CHANNELS;
        let max_allowed = target.saturating_mul(5).saturating_div(2).max(min_ceiling);

        if let Ok(mut st) = self.state.lock() {
            st.samples.extend(input.iter().copied());
            if st.buffering && st.samples.len() >= target {
                st.buffering = false;
                st.fade_in_remaining = FADE_FRAMES;
            }
            if st.samples.len() > max_allowed {
                // Drop oldest excess pairs to stay synced with live video without channel inversion.
                let mut drop_count = st.samples.len().saturating_sub(target);
                drop_count -= drop_count % SCRCPY_AUDIO_CHANNELS;
                st.samples.drain(..drop_count);
                st.fade_in_remaining = FADE_FRAMES;
            }
        }
    }

    /// Pops a full batch of stereo frames in a SINGLE mutex lock for lock-free-like WASAPI callbacks.
    /// Applies smooth fade-in on buffer recovery and smooth fade-out on underrun (zero clicks/pops).
    pub fn pop_stereo_batch(&self, out: &mut Vec<(f32, f32)>, frame_count: usize) {
        out.clear();
        if frame_count == 0 {
            return;
        }
        if let Ok(mut st) = self.state.lock() {
            if st.buffering {
                out.resize(frame_count, (0.0, 0.0));
                st.last_frame = (0.0, 0.0);
                return;
            }

            let mut underrun_fade_idx: u32 = 0;
            for _ in 0..frame_count {
                if st.samples.len() >= 2 {
                    let mut l = st.samples.pop_front().unwrap_or(0.0);
                    let mut r = st.samples.pop_front().unwrap_or(0.0);
                    if st.fade_in_remaining > 0 {
                        let progress =
                            1.0 - (st.fade_in_remaining as f32 / FADE_FRAMES as f32);
                        l *= progress;
                        r *= progress;
                        st.fade_in_remaining -= 1;
                    }
                    st.last_frame = (l, r);
                    out.push((l, r));
                } else {
                    // Enter re-buffering hysteresis so we build a clean jitter cushion instead of stuttering.
                    st.buffering = true;
                    if underrun_fade_idx < 32 {
                        let scale = 1.0 - (underrun_fade_idx as f32 / 32.0);
                        out.push((st.last_frame.0 * scale, st.last_frame.1 * scale));
                        underrun_fade_idx += 1;
                    } else {
                        st.last_frame = (0.0, 0.0);
                        out.push((0.0, 0.0));
                    }
                }
            }
        } else {
            out.resize(frame_count, (0.0, 0.0));
        }
    }

    /// Reads a single stereo frame (used by unit tests).
    #[allow(dead_code)]
    pub fn pop_stereo_frame(&self) -> (f32, f32) {
        let mut batch = Vec::with_capacity(1);
        self.pop_stereo_batch(&mut batch, 1);
        batch.first().copied().unwrap_or((0.0, 0.0))
    }

    pub fn clear(&self) {
        if let Ok(mut st) = self.state.lock() {
            st.samples.clear();
            st.buffering = true;
            st.fade_in_remaining = 0;
            st.last_frame = (0.0, 0.0);
        }
        self.level_meter.reset();
    }

    #[allow(dead_code)]
    pub fn len_samples(&self) -> usize {
        self.state.lock().map(|s| s.samples.len()).unwrap_or(0)
    }
}

/// Enumerates available Windows WASAPI (cpal) playback device names.
pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devices) = host.output_devices() {
        for dev in devices {
            if let Ok(name) = dev.name() {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

enum AudioThreadCmd {
    SwitchDevice(Option<String>),
    Stop,
}

/// Thread-safe handle to a WASAPI playback stream hosted on a dedicated audio thread.
pub struct AudioPlayer {
    ring: Arc<AudioRingBuffer>,
    volume_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
    sample_rate: u32,
    cmd_tx: Option<Sender<AudioThreadCmd>>,
    thread_handle: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    pub fn new(
        ring: Arc<AudioRingBuffer>,
        volume: f32,
        muted: bool,
        device_name: Option<String>,
    ) -> Result<Self, String> {
        let volume_bits = Arc::new(AtomicU32::new(volume.clamp(0.0, 1.0).to_bits()));
        let muted_flag = Arc::new(AtomicBool::new(muted));

        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioThreadCmd>();
        let (init_tx, init_rx) = mpsc::channel::<Result<u32, String>>();

        let ring_clone = Arc::clone(&ring);
        let vol_clone = Arc::clone(&volume_bits);
        let muted_clone = Arc::clone(&muted_flag);

        let handle = thread::Builder::new()
            .name("drust-wasapi-audio".to_string())
            .spawn(move || {
                let mut stream: Option<Stream> = match open_cpal_stream(
                    device_name.as_deref(),
                    Arc::clone(&ring_clone),
                    Arc::clone(&vol_clone),
                    Arc::clone(&muted_clone),
                ) {
                    Ok((s, rate)) => {
                        let _ = init_tx.send(Ok(rate));
                        Some(s)
                    }
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };

                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        AudioThreadCmd::SwitchDevice(next_dev) => {
                            stream.take();
                            match open_cpal_stream(
                                next_dev.as_deref(),
                                Arc::clone(&ring_clone),
                                Arc::clone(&vol_clone),
                                Arc::clone(&muted_clone),
                            ) {
                                Ok((s, _rate)) => stream = Some(s),
                                Err(e) => log::warn!("Audio device switch failed: {}", e),
                            }
                        }
                        AudioThreadCmd::Stop => {
                            stream.take();
                            break;
                        }
                    }
                }
                drop(stream);
            })
            .map_err(|e| format!("Failed to spawn audio thread: {}", e))?;

        match init_rx.recv() {
            Ok(Ok(sample_rate)) => Ok(Self {
                ring,
                volume_bits,
                muted: muted_flag,
                sample_rate,
                cmd_tx: Some(cmd_tx),
                thread_handle: Some(handle),
            }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                let _ = handle.join();
                Err("Audio thread exited during initialization".to_string())
            }
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn set_volume(&self, volume: f32) {
        self.volume_bits
            .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    pub fn switch_device(&mut self, device_name: Option<&str>) -> Result<(), String> {
        if let Some(ref tx) = self.cmd_tx {
            tx.send(AudioThreadCmd::SwitchDevice(
                device_name.map(|s| s.to_string()),
            ))
            .map_err(|_| "Audio thread is no longer running".to_string())?;
        }
        Ok(())
    }

    pub fn stop(&mut self) {
        self.ring.clear();
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(AudioThreadCmd::Stop);
        }
        if let Some(h) = self.thread_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn open_cpal_stream(
    preferred_name: Option<&str>,
    ring: Arc<AudioRingBuffer>,
    vol_bits: Arc<AtomicU32>,
    muted: Arc<AtomicBool>,
) -> Result<(Stream, u32), String> {
    let host = cpal::default_host();

    let device = if let Some(target_name) = preferred_name {
        host.output_devices()
            .ok()
            .and_then(|mut devs| {
                devs.find(|d| d.name().map(|n| n == target_name).unwrap_or(false))
            })
            .or_else(|| host.default_output_device())
    } else {
        host.default_output_device()
    }
    .ok_or_else(|| "No audio output device available".to_string())?;

    let default_config = device
        .default_output_config()
        .map_err(|e| format!("Failed to get default audio config: {}", e))?;

    let sample_format = default_config.sample_format();
    let out_rate = default_config.sample_rate().0;
    let out_channels = default_config.channels() as usize;
    let config: StreamConfig = default_config.into();

    ring.set_sample_rate(out_rate);

    let err_fn = |err| log::warn!("WASAPI audio stream error: {}", err);

    let stream = match sample_format {
        SampleFormat::F32 => {
            let mut batch: Vec<(f32, f32)> = Vec::with_capacity(2048);
            device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let gain = if muted.load(Ordering::Relaxed) {
                        0.0
                    } else {
                        f32::from_bits(vol_bits.load(Ordering::Relaxed))
                    };
                    let frame_count = data.len() / out_channels.max(1);
                    ring.pop_stereo_batch(&mut batch, frame_count);
                    let mut peak_l = 0.0_f32;
                    let mut peak_r = 0.0_f32;
                    for (frame, &(l, r)) in data.chunks_mut(out_channels).zip(batch.iter()) {
                        let ls = l * gain;
                        let rs = r * gain;
                        peak_l = peak_l.max(ls.abs());
                        peak_r = peak_r.max(rs.abs());
                        write_channels_f32(frame, ls, rs);
                    }
                    ring.update_levels(peak_l, peak_r);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I16 => {
            let mut batch: Vec<(f32, f32)> = Vec::with_capacity(2048);
            device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let gain = if muted.load(Ordering::Relaxed) {
                        0.0
                    } else {
                        f32::from_bits(vol_bits.load(Ordering::Relaxed))
                    };
                    let frame_count = data.len() / out_channels.max(1);
                    ring.pop_stereo_batch(&mut batch, frame_count);
                    let mut peak_l = 0.0_f32;
                    let mut peak_r = 0.0_f32;
                    for (frame, &(l, r)) in data.chunks_mut(out_channels).zip(batch.iter()) {
                        let ls = (l * gain).clamp(-1.0, 1.0);
                        let rs = (r * gain).clamp(-1.0, 1.0);
                        peak_l = peak_l.max(ls.abs());
                        peak_r = peak_r.max(rs.abs());
                        let li = (ls * i16::MAX as f32) as i16;
                        let ri = (rs * i16::MAX as f32) as i16;
                        if frame.len() == 1 {
                            frame[0] = ((li as i32 + ri as i32) / 2) as i16;
                        } else if frame.len() >= 2 {
                            frame[0] = li;
                            frame[1] = ri;
                            for ch in &mut frame[2..] {
                                *ch = 0;
                            }
                        }
                    }
                    ring.update_levels(peak_l, peak_r);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let mut batch: Vec<(f32, f32)> = Vec::with_capacity(2048);
            device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    let gain = if muted.load(Ordering::Relaxed) {
                        0.0
                    } else {
                        f32::from_bits(vol_bits.load(Ordering::Relaxed))
                    };
                    let frame_count = data.len() / out_channels.max(1);
                    ring.pop_stereo_batch(&mut batch, frame_count);
                    let mut peak_l = 0.0_f32;
                    let mut peak_r = 0.0_f32;
                    for (frame, &(l, r)) in data.chunks_mut(out_channels).zip(batch.iter()) {
                        let ls = (l * gain).clamp(-1.0, 1.0);
                        let rs = (r * gain).clamp(-1.0, 1.0);
                        peak_l = peak_l.max(ls.abs());
                        peak_r = peak_r.max(rs.abs());
                        let lu = ((ls * 0.5 + 0.5) * u16::MAX as f32) as u16;
                        let ru = ((rs * 0.5 + 0.5) * u16::MAX as f32) as u16;
                        if frame.len() == 1 {
                            frame[0] = ((lu as u32 + ru as u32) / 2) as u16;
                        } else if frame.len() >= 2 {
                            frame[0] = lu;
                            frame[1] = ru;
                            for ch in &mut frame[2..] {
                                *ch = u16::MAX / 2;
                            }
                        }
                    }
                    ring.update_levels(peak_l, peak_r);
                },
                err_fn,
                None,
            )
        }
        other => {
            return Err(format!("Unsupported WASAPI sample format: {:?}", other));
        }
    }
    .map_err(|e| format!("Failed to build audio output stream: {}", e))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start audio stream: {}", e))?;

    Ok((stream, out_rate))
}

fn write_channels_f32(frame: &mut [f32], l: f32, r: f32) {
    match frame.len() {
        0 => {}
        1 => frame[0] = (l + r) * 0.5,
        _ => {
            frame[0] = l;
            frame[1] = r;
            for ch in &mut frame[2..] {
                *ch = 0.0;
            }
        }
    }
}

pub struct CubicResampler {
    ratio: f64,
    phase: f64,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
}

impl CubicResampler {
    fn new(in_rate: u32, out_rate: u32) -> Self {
        let ratio = if out_rate == 0 {
            1.0
        } else {
            in_rate as f64 / out_rate as f64
        };
        Self {
            ratio,
            phase: 0.0,
            p0: (0.0, 0.0),
            p1: (0.0, 0.0),
            p2: (0.0, 0.0),
            p3: (0.0, 0.0),
        }
    }

    fn process(&mut self, input_interleaved: &[f32], out: &mut Vec<f32>) {
        out.clear();
        if (self.ratio - 1.0).abs() < 1e-6 {
            out.extend_from_slice(input_interleaved);
            return;
        }
        let mut idx = 0;
        let frames = input_interleaved.len() / 2;
        while idx < frames {
            while self.phase >= 1.0 && idx < frames {
                self.p0 = self.p1;
                self.p1 = self.p2;
                self.p2 = self.p3;
                self.p3 = (input_interleaved[idx * 2], input_interleaved[idx * 2 + 1]);
                self.phase -= 1.0;
                idx += 1;
            }
            if self.phase < 1.0 {
                let t = self.phase as f32;
                let l = catmull_rom(self.p0.0, self.p1.0, self.p2.0, self.p3.0, t);
                let r = catmull_rom(self.p0.1, self.p1.1, self.p2.1, self.p3.1, t);
                out.push(l);
                out.push(r);
                self.phase += self.ratio;
            }
        }
    }
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

/// Decodes scrcpy audio packets (RAW PCM directly in Rust, or Opus/AAC via high-precision ffmpeg).
pub enum AudioDecoder {
    Raw {
        ring: Arc<AudioRingBuffer>,
        resampler: CubicResampler,
        scratch: Vec<f32>,
    },
    Ffmpeg {
        codec: AudioCodec,
        child: Child,
        stdin: Option<ChildStdin>,
        reader_thread: Option<JoinHandle<()>>,
        stop_flag: Arc<AtomicBool>,
        ogg_muxer: OggOpusMuxer,
    },
}

impl AudioDecoder {
    pub fn start(
        codec: AudioCodec,
        ring: Arc<AudioRingBuffer>,
        output_sample_rate: u32,
    ) -> Result<Self, String> {
        let target_rate = if output_sample_rate > 0 {
            output_sample_rate
        } else {
            SCRCPY_AUDIO_SAMPLE_RATE
        };
        match codec {
            AudioCodec::Raw => Ok(Self::Raw {
                ring,
                resampler: CubicResampler::new(SCRCPY_AUDIO_SAMPLE_RATE, target_rate),
                scratch: Vec::with_capacity(4096),
            }),
            AudioCodec::Opus | AudioCodec::Aac => {
                let input_fmt = match codec {
                    AudioCodec::Opus => "ogg",
                    AudioCodec::Aac => "aac",
                    _ => unreachable!(),
                };
                let rate_str = target_rate.to_string();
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
                        "4096",
                        "-analyzeduration",
                        "0",
                        "-f",
                        input_fmt,
                        "-i",
                        "pipe:0",
                        "-flush_packets",
                        "1",
                        "-f",
                        "f32le",
                        "-ar",
                        &rate_str,
                        "-ac",
                        "2",
                        "pipe:1",
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| format!("Failed to start ffmpeg audio decoder: {}", e))?;

                if let Some(stderr) = child.stderr.take() {
                    crate::diagnostics::spawn_stderr_drain(stderr, "ffmpeg-audio");
                }

                let mut stdin = child
                    .stdin
                    .take()
                    .ok_or_else(|| "Failed to capture audio ffmpeg stdin".to_string())?;
                let mut stdout = child
                    .stdout
                    .take()
                    .ok_or_else(|| "Failed to capture audio ffmpeg stdout".to_string())?;

                let mut ogg_muxer = OggOpusMuxer::new(0x4452_5354);
                if codec == AudioCodec::Opus {
                    let headers = ogg_muxer.build_header_pages();
                    stdin
                        .write_all(&headers)
                        .map_err(|e| format!("Failed to write Ogg Opus headers: {}", e))?;
                    let _ = stdin.flush();
                }

                let stop_flag = Arc::new(AtomicBool::new(false));
                let stop_clone = Arc::clone(&stop_flag);

                let reader_thread = thread::Builder::new()
                    .name("drust-audio-decode-out".to_string())
                    .spawn(move || {
                        let mut raw_buf = [0u8; 3840]; // 480 stereo f32 frames (~10ms)
                        let mut accum = F32StereoFrameAccumulator::new();
                        let mut samples = Vec::with_capacity(960);
                        while !stop_clone.load(Ordering::Relaxed) {
                            match stdout.read(&mut raw_buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => {
                                    accum.push_bytes(&raw_buf[..n], &mut samples);
                                    if !samples.is_empty() {
                                        ring.push_interleaved(&samples);
                                    }
                                }
                            }
                        }
                    })
                    .map_err(|e| format!("Failed to spawn audio reader thread: {}", e))?;

                Ok(Self::Ffmpeg {
                    codec,
                    child,
                    stdin: Some(stdin),
                    reader_thread: Some(reader_thread),
                    stop_flag,
                    ogg_muxer,
                })
            }
            AudioCodec::Off => Err("Audio codec is Off".to_string()),
        }
    }

    pub fn feed_packet(&mut self, payload: &[u8], is_config: bool) -> std::io::Result<()> {
        match self {
            AudioDecoder::Raw {
                ring,
                resampler,
                scratch,
            } => {
                if is_config || payload.is_empty() {
                    return Ok(());
                }
                let valid = payload.len() - (payload.len() % 4);
                let mut f32_samples = Vec::with_capacity(valid / 2);
                for pair in payload[..valid].chunks_exact(2) {
                    let s = i16::from_le_bytes([pair[0], pair[1]]);
                    f32_samples.push(s as f32 / 32768.0);
                }
                resampler.process(&f32_samples, scratch);
                ring.push_interleaved(scratch);
                Ok(())
            }
            AudioDecoder::Ffmpeg {
                codec,
                stdin,
                ogg_muxer,
                ..
            } => {
                if is_config || payload.is_empty() {
                    return Ok(());
                }
                let Some(ref mut writer) = stdin else {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::BrokenPipe,
                        "Audio decoder stdin closed",
                    ));
                };
                match codec {
                    AudioCodec::Opus => {
                        let page = ogg_muxer.wrap_opus_packet(payload);
                        writer.write_all(&page)?;
                        writer.flush()
                    }
                    AudioCodec::Aac => {
                        let adts = build_adts_header(payload.len());
                        writer.write_all(&adts)?;
                        writer.write_all(payload)?;
                        writer.flush()
                    }
                    _ => Ok(()),
                }
            }
        }
    }

    pub fn stop(&mut self) {
        if let AudioDecoder::Ffmpeg {
            child,
            stdin,
            reader_thread,
            stop_flag,
            ..
        } = self
        {
            stop_flag.store(true, Ordering::Relaxed);
            stdin.take();
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = reader_thread.take() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for AudioDecoder {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Accumulates arbitrary pipe read chunks into aligned 8-byte stereo `f32le` frames
/// so partial reads never corrupt sample alignment or swap L/R channels.
pub struct F32StereoFrameAccumulator {
    carry: [u8; 8],
    carry_len: usize,
}

impl F32StereoFrameAccumulator {
    pub fn new() -> Self {
        Self {
            carry: [0u8; 8],
            carry_len: 0,
        }
    }

    pub fn push_bytes(&mut self, mut input: &[u8], out_samples: &mut Vec<f32>) {
        out_samples.clear();
        if input.is_empty() {
            return;
        }

        // Complete any partial 8-byte stereo frame carried over from the previous read.
        if self.carry_len > 0 {
            let need = 8 - self.carry_len;
            if input.len() < need {
                self.carry[self.carry_len..self.carry_len + input.len()].copy_from_slice(input);
                self.carry_len += input.len();
                return;
            }
            self.carry[self.carry_len..8].copy_from_slice(&input[..need]);
            out_samples.push(f32::from_le_bytes([
                self.carry[0],
                self.carry[1],
                self.carry[2],
                self.carry[3],
            ]));
            out_samples.push(f32::from_le_bytes([
                self.carry[4],
                self.carry[5],
                self.carry[6],
                self.carry[7],
            ]));
            self.carry_len = 0;
            input = &input[need..];
        }

        let complete_bytes = input.len() - (input.len() % 8);
        for frame in input[..complete_bytes].chunks_exact(8) {
            out_samples.push(f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]));
            out_samples.push(f32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]));
        }

        let rem = &input[complete_bytes..];
        if !rem.is_empty() {
            self.carry[..rem.len()].copy_from_slice(rem);
            self.carry_len = rem.len();
        }
    }
}

/// Minimal pure-Rust Ogg Opus page muxer so raw scrcpy Opus frames decode in FFmpeg with zero C deps.
pub struct OggOpusMuxer {
    serial: u32,
    page_seq: u32,
    granule_pos: u64,
}

impl OggOpusMuxer {
    pub fn new(serial: u32) -> Self {
        Self {
            serial,
            page_seq: 0,
            granule_pos: 0,
        }
    }

    pub fn build_header_pages(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        // OpusHead (19 bytes): 48kHz stereo, pre-skip 0
        let mut opus_head = Vec::with_capacity(19);
        opus_head.extend_from_slice(b"OpusHead");
        opus_head.push(1); // version
        opus_head.push(2); // channels
        opus_head.extend_from_slice(&0u16.to_le_bytes()); // pre-skip
        opus_head.extend_from_slice(&48_000u32.to_le_bytes()); // input sample rate
        opus_head.extend_from_slice(&0i16.to_le_bytes()); // output gain
        opus_head.push(0); // channel mapping family
        out.extend_from_slice(&self.make_page(&opus_head, 0x02, 0));

        // OpusTags
        let vendor = b"DrustCast";
        let mut opus_tags = Vec::with_capacity(16 + vendor.len());
        opus_tags.extend_from_slice(b"OpusTags");
        opus_tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        opus_tags.extend_from_slice(vendor);
        opus_tags.extend_from_slice(&0u32.to_le_bytes()); // user comment list length
        out.extend_from_slice(&self.make_page(&opus_tags, 0x00, 0));
        out
    }

    pub fn wrap_opus_packet(&mut self, packet: &[u8]) -> Vec<u8> {
        // scrcpy Opus packets are 20ms (960 samples at 48kHz).
        self.granule_pos = self.granule_pos.saturating_add(960);
        self.make_page(packet, 0x00, self.granule_pos)
    }

    fn make_page(&mut self, payload: &[u8], header_type: u8, granule: u64) -> Vec<u8> {
        let mut laces = Vec::new();
        let mut remaining = payload.len();
        while remaining >= 255 {
            laces.push(255u8);
            remaining -= 255;
        }
        laces.push(remaining as u8);

        let mut page = Vec::with_capacity(27 + laces.len() + payload.len());
        page.extend_from_slice(b"OggS");
        page.push(0); // version
        page.push(header_type);
        page.extend_from_slice(&granule.to_le_bytes());
        page.extend_from_slice(&self.serial.to_le_bytes());
        page.extend_from_slice(&self.page_seq.to_le_bytes());
        page.extend_from_slice(&0u32.to_le_bytes()); // CRC placeholder
        page.push(laces.len() as u8);
        page.extend_from_slice(&laces);
        page.extend_from_slice(payload);

        let crc = ogg_crc32(&page);
        page[22..26].copy_from_slice(&crc.to_le_bytes());
        self.page_seq = self.page_seq.wrapping_add(1);
        page
    }
}

fn ogg_crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0;
    for &byte in data {
        crc ^= (byte as u32) << 24;
        for _ in 0..8 {
            if (crc & 0x8000_0000) != 0 {
                crc = (crc << 1) ^ 0x04C1_1DB7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Builds a 7-byte ADTS header for 48kHz stereo AAC-LC raw frames.
fn build_adts_header(frame_len: usize) -> [u8; 7] {
    let full_len = frame_len + 7;
    let profile: u8 = 1; // AAC-LC (object type 2 - 1)
    let freq_idx: u8 = 3; // 48000 Hz
    let chan_cfg: u8 = 2; // Stereo
    [
        0xFF,
        0xF1,
        (profile << 6) | (freq_idx << 2) | (chan_cfg >> 2),
        ((chan_cfg & 3) << 6) | ((full_len >> 11) as u8 & 0x03),
        ((full_len >> 3) & 0xFF) as u8,
        (((full_len & 7) << 5) as u8) | 0x1F,
        0xFC,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_enforces_drift_guard_and_sync_offset() {
        let ring = AudioRingBuffer::new(40, 0);
        // 40ms at 48kHz stereo = 3840 samples; 2.5x drift threshold = 9600 samples.
        assert_eq!(ring.effective_target_samples(), 3840);

        // Before pre-fill target is reached, buffer stays in buffering state (outputs silence).
        ring.push_interleaved(&vec![0.5f32; 1000]);
        assert_eq!(ring.pop_stereo_frame(), (0.0, 0.0));

        // Pushing beyond drift ceiling triggers trim back down to ~target and exits buffering.
        let chunk = vec![0.25f32; 12_000];
        ring.push_interleaved(&chunk);
        let len = ring.len_samples();
        assert_eq!(len % 2, 0);
        assert!(len <= 3840);

        // Batch pop returns frames cleanly in a single lock.
        let mut batch = Vec::new();
        ring.pop_stereo_batch(&mut batch, 128);
        assert_eq!(batch.len(), 128);
        assert!(batch[127].0 > 0.2);

        ring.set_sync_offset_ms(60);
        assert_eq!(ring.effective_target_samples(), 9600);

        ring.clear();
        assert_eq!(ring.len_samples(), 0);
        assert_eq!(ring.pop_stereo_frame(), (0.0, 0.0));
    }

    #[test]
    fn ogg_opus_muxer_produces_valid_ogg_pages() {
        let mut mux = OggOpusMuxer::new(1);
        let headers = mux.build_header_pages();
        assert_eq!(&headers[0..4], b"OggS");
        assert!(headers.windows(8).any(|w| w == b"OpusHead"));
        assert!(headers.windows(8).any(|w| w == b"OpusTags"));

        let pkt_page = mux.wrap_opus_packet(&[0xF8, 0xFF, 0xFE]);
        assert_eq!(&pkt_page[0..4], b"OggS");
        assert_eq!(mux.page_seq, 3);
    }

    #[test]
    fn stereo_f32_accumulator_handles_unaligned_chunks() {
        let expected: Vec<f32> = vec![0.1, -0.2, 0.3, -0.4, 0.5, -0.6, 0.7, -0.8];
        let mut raw_bytes = Vec::new();
        for &s in &expected {
            raw_bytes.extend_from_slice(&s.to_le_bytes());
        }

        let mut accum = F32StereoFrameAccumulator::new();
        let mut collected = Vec::new();
        let mut scratch = Vec::new();

        // Feed intentionally unaligned chunk sizes: 3, 5, 4, 7, 1, 12 bytes
        let splits = [3usize, 5, 4, 7, 1, 12];
        let mut idx = 0;
        for sz in splits {
            accum.push_bytes(&raw_bytes[idx..idx + sz], &mut scratch);
            assert_eq!(scratch.len() % 2, 0, "must always emit complete stereo frames");
            collected.extend_from_slice(&scratch);
            idx += sz;
        }
        assert_eq!(idx, raw_bytes.len());
        assert_eq!(collected, expected);
    }

    #[test]
    fn audio_level_meter_tracks_peak_and_decays_smoothly() {
        let ring = AudioRingBuffer::new(40, 0);
        assert_eq!(ring.levels(), (0.0, 0.0));

        // Fast attack lifts perceptual level rapidly on normal game/voice peaks.
        ring.update_levels(0.5, 0.15);
        let (l1, r1) = ring.levels();
        assert!(l1 > 0.45 && l1 < 0.75, "expected fast attack on L, got {}", l1);
        assert!(r1 > 0.15 && r1 < l1, "expected lower R than L, got {}", r1);

        // Sustained peak approaches target (~0.68 for 0.5^0.55).
        ring.update_levels(0.5, 0.15);
        ring.update_levels(0.5, 0.15);
        let (l_sustained, _) = ring.levels();
        assert!(l_sustained > 0.65, "expected sustained L > 0.65, got {}", l_sustained);

        // Silence decays smoothly rather than dropping instantaneously.
        ring.update_levels(0.0, 0.0);
        let (l_decay1, _) = ring.levels();
        assert!(l_decay1 < l_sustained && l_decay1 > 0.45);

        for _ in 0..40 {
            ring.update_levels(0.0, 0.0);
        }
        assert_eq!(ring.levels(), (0.0, 0.0));

        // clear() immediately zeroes levels.
        ring.update_levels(0.9, 0.9);
        assert!(ring.levels().0 > 0.5);
        ring.clear();
        assert_eq!(ring.levels(), (0.0, 0.0));
    }
}
