use std::backtrace::Backtrace;
use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use directories::ProjectDirs;
use log::{Level, LevelFilter, Metadata, Record};

use crate::adb::create_hidden_command;

pub const MAX_RING_ENTRIES: usize = 200;
pub const MAX_LOG_FILE_BYTES: u64 = 1_048_576; // 1 MB
pub const MAX_MAILTO_URL_LEN: usize = 1800;
const REPORT_LOG_TAIL_COUNT: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn tag(self) -> &'static str {
        match self {
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: LogLevel,
    pub source: String,
    pub message: String,
}

impl LogEntry {
    pub fn format_line(&self) -> String {
        format!(
            "[{}] [{:<5}] [{}] {}",
            self.timestamp,
            self.level.tag(),
            self.source,
            self.message
        )
    }
}

#[derive(Debug, Clone)]
pub struct ReportContext {
    pub app_version: String,
    pub adb_status: String,
    pub server_version: String,
    pub device_summary: String,
    pub preset_name: String,
    pub viewport_mode: String,
}

struct LogStore {
    entries: VecDeque<LogEntry>,
    warn_count: usize,
    error_count: usize,
    file: Option<File>,
}

impl LogStore {
    fn new(file: Option<File>) -> Self {
        Self {
            entries: VecDeque::with_capacity(MAX_RING_ENTRIES),
            warn_count: 0,
            error_count: 0,
            file,
        }
    }

    fn push(&mut self, entry: LogEntry) {
        match entry.level {
            LogLevel::Warn => self.warn_count = self.warn_count.saturating_add(1),
            LogLevel::Error => self.error_count = self.error_count.saturating_add(1),
            LogLevel::Info => {}
        }

        if let Some(ref mut f) = self.file {
            let _ = writeln!(f, "{}", entry.format_line());
            let _ = f.flush();
        }

        if self.entries.len() >= MAX_RING_ENTRIES {
            self.entries.pop_front();
        }
        self.entries.push_back(entry);
    }

    fn recent(&self, limit: usize) -> Vec<LogEntry> {
        let len = self.entries.len();
        let skip = len.saturating_sub(limit);
        self.entries.iter().skip(skip).cloned().collect()
    }
}

struct DrustLogger {
    store: Mutex<LogStore>,
}

impl DrustLogger {
    fn new(log_path: &Path) -> Self {
        rotate_log_if_oversized(log_path);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .ok();
        Self {
            store: Mutex::new(LogStore::new(file)),
        }
    }

    fn record_entry(&self, level: LogLevel, source: String, message: String) {
        let entry = LogEntry {
            timestamp: format_hms_utc(SystemTime::now()),
            level,
            source,
            message,
        };
        #[cfg(debug_assertions)]
        {
            eprintln!("{}", entry.format_line());
        }
        if let Ok(mut store) = self.store.lock() {
            store.push(entry);
        }
    }
}

impl log::Log for DrustLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        if metadata.level() <= Level::Warn {
            return true;
        }
        metadata.level() <= Level::Info && metadata.target().starts_with("drust_cast")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let level = match record.level() {
            Level::Error => LogLevel::Error,
            Level::Warn => LogLevel::Warn,
            _ => LogLevel::Info,
        };
        let target = record.target();
        let source = target
            .strip_prefix("drust_cast::")
            .unwrap_or(target)
            .to_string();
        let message = record.args().to_string();
        self.record_entry(level, source, message);
    }

    fn flush(&self) {
        if let Ok(mut store) = self.store.lock() {
            if let Some(ref mut f) = store.file {
                let _ = f.flush();
            }
        }
    }
}

static LOGGER: OnceLock<DrustLogger> = OnceLock::new();

/// Resolves `%APPDATA%\DrustCast\logs` (or platform equivalent), falling back to temp dir.
pub fn logs_dir() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("com", "DrustCast", "DrustCast") {
        let base = dirs
            .config_dir()
            .parent()
            .map(|p| p.join("logs"))
            .unwrap_or_else(|| dirs.data_dir().join("logs"));
        return base;
    }
    std::env::temp_dir().join("DrustCastLogs")
}

pub fn log_file_path() -> PathBuf {
    logs_dir().join("drust-cast.log")
}

fn rotate_log_if_oversized(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() > MAX_LOG_FILE_BYTES {
            let old_path = path.with_extension("log.old");
            let _ = fs::remove_file(&old_path);
            let _ = fs::rename(path, &old_path);
        }
    }
}

/// Initializes the persistent file + in-memory ring-buffer logger and global panic crash handler.
pub fn init() {
    let path = log_file_path();
    let logger = LOGGER.get_or_init(|| DrustLogger::new(&path));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(LevelFilter::Info);
    }
    install_panic_hook();
}

pub fn warn_count() -> usize {
    LOGGER
        .get()
        .and_then(|l| l.store.lock().ok().map(|s| s.warn_count))
        .unwrap_or(0)
}

pub fn error_count() -> usize {
    LOGGER
        .get()
        .and_then(|l| l.store.lock().ok().map(|s| s.error_count))
        .unwrap_or(0)
}

pub fn recent_entries(limit: usize) -> Vec<LogEntry> {
    LOGGER
        .get()
        .and_then(|l| l.store.lock().ok().map(|s| s.recent(limit)))
        .unwrap_or_default()
}

/// Installs a global panic hook that writes a full crash report (`crash-<unix_secs>.log`)
/// with backtrace + recent log tail and displays a native Windows error dialog.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "Unknown panic payload".to_string()
        };

        let location = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown location".to_string());

        let backtrace = Backtrace::force_capture();
        let unix_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        if let Some(logger) = LOGGER.get() {
            logger.record_entry(
                LogLevel::Error,
                "panic".to_string(),
                format!("{} (at {})", payload, location),
            );
        }

        let dir = logs_dir();
        let _ = fs::create_dir_all(&dir);
        let crash_path = dir.join(format!("crash-{}.log", unix_secs));

        let mut report = String::new();
        report.push_str("=== Drust Cast Crash Report ===\n");
        report.push_str(&format!("App Version: {}\n", env!("CARGO_PKG_VERSION")));
        report.push_str(&format!(
            "OS / Arch:   {} / {}\n",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        report.push_str(&format!("Timestamp:   {} (unix {})\n", format_hms_utc(SystemTime::now()), unix_secs));
        report.push_str(&format!("Location:    {}\n", location));
        report.push_str(&format!("Panic:       {}\n\n", payload));
        report.push_str("=== Backtrace ===\n");
        report.push_str(&format!("{}\n\n", backtrace));
        report.push_str("=== Recent Logs (Last 40) ===\n");
        for entry in recent_entries(REPORT_LOG_TAIL_COUNT) {
            report.push_str(&entry.format_line());
            report.push('\n');
        }

        let _ = fs::write(&crash_path, &report);

        let dialog_body = format!(
            "Drust Cast encountered an unexpected error and needs to close.\n\nError: {}\nLocation: {}\n\nA crash log has been saved to:\n{}\n\nPlease share this file when reporting the issue.",
            payload,
            location,
            crash_path.display()
        );
        let _ = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Drust Cast — Unexpected Crash")
            .set_description(&dialog_body)
            .show();
    }));
}

/// Continuously drains a subprocess stderr pipe on a lightweight background thread until EOF.
/// Prevents Windows' 4 KB anonymous pipe buffer from ever filling up or stalling the child process.
pub fn spawn_stderr_drain<R: Read + Send + 'static>(reader: R, tag: &'static str) {
    let _ = thread::Builder::new()
        .name(format!("drust-stderr-{}", tag))
        .spawn(move || {
            let buf_reader = BufReader::new(reader);
            for line_res in buf_reader.lines() {
                match line_res {
                    Ok(line) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let lower = trimmed.to_ascii_lowercase();
                        let is_error = lower.contains("error")
                            || lower.contains("fatal")
                            || lower.contains("abort")
                            || lower.contains("exception");
                        if is_error {
                            log::error!(target: "drust_cast::subprocess", "[{}] {}", tag, trimmed);
                        } else {
                            log::warn!(target: "drust_cast::subprocess", "[{}] {}", tag, trimmed);
                        }
                    }
                    Err(_) => break,
                }
            }
        });
}

/// Builds a clean Markdown diagnostic report including system context, counts, and last 40 log entries.
pub fn build_error_report(ctx: &ReportContext) -> String {
    let entries = recent_entries(REPORT_LOG_TAIL_COUNT);
    build_error_report_with_entries(ctx, &entries, warn_count(), error_count())
}

pub fn build_error_report_with_entries(
    ctx: &ReportContext,
    entries: &[LogEntry],
    warnings: usize,
    errors: usize,
) -> String {
    let mut out = String::with_capacity(2048);
    out.push_str("# Drust Cast Diagnostic Report\n\n");
    out.push_str("## Environment\n");
    out.push_str(&format!("- **App Version:** v{}\n", ctx.app_version));
    out.push_str(&format!(
        "- **OS / Arch:** {} ({})\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    out.push_str(&format!("- **ADB Status:** {}\n", ctx.adb_status));
    out.push_str(&format!("- **scrcpy-server:** {}\n", ctx.server_version));
    out.push_str(&format!("- **Device:** {}\n", ctx.device_summary));
    out.push_str(&format!("- **Active Preset:** {}\n", ctx.preset_name));
    out.push_str(&format!("- **Viewport Mode:** {}\n", ctx.viewport_mode));
    out.push_str(&format!(
        "- **Session Counts:** {} warning(s), {} error(s)\n",
        warnings, errors
    ));
    out.push_str(&format!("- **Log File:** `{}`\n\n", log_file_path().display()));

    out.push_str("## Recent Logs\n");
    out.push_str("```text\n");
    if entries.is_empty() {
        out.push_str("(no log entries recorded)\n");
    } else {
        for entry in entries {
            out.push_str(&entry.format_line());
            out.push('\n');
        }
    }
    out.push_str("```\n");
    out
}

/// Builds a properly percent-encoded `mailto:` URL safely capped to `<= MAX_MAILTO_URL_LEN` (1800) chars.
pub fn build_mailto_url(email: &str, report: &str) -> String {
    let clean_email: String = email
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '?' && *c != '&')
        .collect();
    let recipient = if clean_email.is_empty() {
        "support@drustcast.example"
    } else {
        clean_email.as_str()
    };

    let subject = format!("Drust Cast Error Report (v{})", env!("CARGO_PKG_VERSION"));
    let prefix = format!(
        "mailto:{}?subject={}&body=",
        recipient,
        percent_encode(&subject)
    );

    let full_body = format!(
        "Note: The complete report was also copied to your clipboard — paste below if truncated.\n\n{}",
        report
    );
    let encoded_body = percent_encode(&full_body);

    let mut url = String::with_capacity((prefix.len() + encoded_body.len()).min(MAX_MAILTO_URL_LEN));
    url.push_str(&prefix);

    let budget = MAX_MAILTO_URL_LEN.saturating_sub(url.len());
    if encoded_body.len() <= budget {
        url.push_str(&encoded_body);
    } else {
        let trunc_note = percent_encode("\n\n[Truncated - full report copied to clipboard]");
        let body_budget = budget.saturating_sub(trunc_note.len());
        let safe_cut = safe_percent_encoded_cut(&encoded_body, body_budget);
        url.push_str(&encoded_body[..safe_cut]);
        if url.len() + trunc_note.len() <= MAX_MAILTO_URL_LEN {
            url.push_str(&trunc_note);
        }
    }

    url
}

fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() * 2);
    for byte in input.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            _ => {
                use std::fmt::Write as _;
                let _ = write!(encoded, "%{:02X}", byte);
            }
        }
    }
    encoded
}

/// Ensures we never slice in the middle of a `%XX` escape sequence.
fn safe_percent_encoded_cut(encoded: &str, max_len: usize) -> usize {
    let mut cut = max_len.min(encoded.len());
    let bytes = encoded.as_bytes();
    if cut >= 1 && bytes[cut - 1] == b'%' {
        cut -= 1;
    } else if cut >= 2 && bytes[cut - 2] == b'%' {
        cut -= 2;
    }
    cut
}

/// Safely launches a `mailto:` URL using Windows `rundll32 url.dll,FileProtocolHandler`
/// (zero `cmd /C` shell injection risk).
pub fn open_mailto(url: &str) {
    if !url.starts_with("mailto:") {
        log::warn!("Rejected non-mailto URL in open_mailto");
        return;
    }
    #[cfg(windows)]
    {
        if let Err(err) = create_hidden_command("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
        {
            log::warn!("Failed to launch mail client: {}", err);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = create_hidden_command("xdg-open").arg(url).spawn();
    }
}

/// Opens the local logs folder (`%APPDATA%\DrustCast\logs`) in Windows File Explorer.
pub fn open_logs_folder() {
    let dir = logs_dir();
    let _ = fs::create_dir_all(&dir);
    #[cfg(windows)]
    {
        if let Err(err) = std::process::Command::new("explorer.exe").arg(&dir).spawn() {
            log::warn!("Failed to open logs folder {}: {}", dir.display(), err);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
    }
}

fn format_hms_utc(now: SystemTime) -> String {
    let secs = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let day_secs = secs % 86_400;
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    let s = day_secs % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_caps_at_200_and_tracks_warn_error_counts() {
        let mut store = LogStore::new(None);
        for i in 0..250 {
            let level = match i % 5 {
                0 => LogLevel::Error,
                1 => LogLevel::Warn,
                _ => LogLevel::Info,
            };
            store.push(LogEntry {
                timestamp: format!("12:00:{:02}", i % 60),
                level,
                source: "test".to_string(),
                message: format!("entry {}", i),
            });
        }

        assert_eq!(store.entries.len(), MAX_RING_ENTRIES);
        assert_eq!(store.error_count, 50);
        assert_eq!(store.warn_count, 50);

        let recent = store.recent(3);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].message, "entry 247");
        assert_eq!(recent[2].message, "entry 249");
    }

    #[test]
    fn build_error_report_formats_markdown_cleanly() {
        let ctx = ReportContext {
            app_version: "0.1.0".to_string(),
            adb_status: "Ready (C:\\platform-tools\\adb.exe)".to_string(),
            server_version: "v3.3.4".to_string(),
            device_summary: "Xiaomi 25069PTEBG (Wi-Fi)".to_string(),
            preset_name: "Live Stream Pro".to_string(),
            viewport_mode: "Combined".to_string(),
        };
        let entries = vec![
            LogEntry {
                timestamp: "10:11:12".to_string(),
                level: LogLevel::Info,
                source: "main".to_string(),
                message: "Drust Cast started".to_string(),
            },
            LogEntry {
                timestamp: "10:11:15".to_string(),
                level: LogLevel::Error,
                source: "subprocess".to_string(),
                message: "[ffmpeg-video] decode failed".to_string(),
            },
        ];

        let report = build_error_report_with_entries(&ctx, &entries, 1, 2);
        assert!(report.contains("# Drust Cast Diagnostic Report"));
        assert!(report.contains("**App Version:** v0.1.0"));
        assert!(report.contains("**Device:** Xiaomi 25069PTEBG (Wi-Fi)"));
        assert!(report.contains("1 warning(s), 2 error(s)"));
        assert!(report.contains("[10:11:12] [INFO ] [main] Drust Cast started"));
        assert!(report.contains("[10:11:15] [ERROR] [subprocess] [ffmpeg-video] decode failed"));
    }

    #[test]
    fn build_mailto_url_percent_encodes_and_caps_at_1800_chars() {
        let short = build_mailto_url(
            "dev@drustcast.example",
            "Hello world & special=chars? #1\nLine 2",
        );
        assert!(short.starts_with("mailto:dev@drustcast.example?subject="));
        assert!(short.contains("&body="));
        assert!(!short.contains(' '));
        assert!(!short.contains('\n'));
        assert!(short.len() <= MAX_MAILTO_URL_LEN);

        // Oversized report must be safely capped <= 1800 without breaking %XX escapes.
        let huge_report = "ERROR: something went wrong & failed!\n".repeat(200);
        let capped = build_mailto_url("support@drustcast.example", &huge_report);
        assert!(capped.len() <= MAX_MAILTO_URL_LEN);
        assert!(capped.starts_with("mailto:support@drustcast.example?subject="));
        // Ensure no trailing broken % escape
        let tail = &capped[capped.len().saturating_sub(2)..];
        assert!(!tail.ends_with('%'));
        assert!(!capped.ends_with("%2") && !capped.ends_with("%0"));
    }
}
