use std::collections::VecDeque;
use std::fmt::Write as FmtWrite;
use std::fs::{self, File};
use std::io::{BufWriter, Write as IoWrite};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use tracing::Level;
use tracing::Subscriber;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::Layer;

// ── Public types ─────────────────────────────────────────────────────────────

/// A single captured log line.
#[derive(Debug, Clone)]
pub struct LogEntry {
    /// Wall-clock time formatted as "HH:MM:SS" (UTC) — used by the TUI.
    pub timestamp: String,
    pub level: Level,
    pub message: String,
    /// Space-separated key=value pairs for all structured fields.
    pub fields: String,
}

/// Shared, growable ring-buffer of log entries.
pub type LogBuffer = Arc<Mutex<VecDeque<LogEntry>>>;

// ── File state ────────────────────────────────────────────────────────────────

struct LogFileState {
    /// "YYYY-MM-DD" — checked every event to detect day rollover.
    date: String,
    writer: BufWriter<File>,
}

impl LogFileState {
    /// Open (or create) the log file for the given UTC date components.
    /// Directory layout: `logs/{year:04}/{month:02}/{year}-{month}-{day}.log`
    fn open_for(year: u64, month: u64, day: u64) -> std::io::Result<Self> {
        let date = format!("{day:02}-{month:02}-{year:04}");
        let dir = PathBuf::from("logs")
            .join(format!("{year:04}"))
            .join(format!("{month:02}"));
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{date}.log"));
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Self {
            date,
            writer: BufWriter::new(file),
        })
    }
}

// ── Layer ────────────────────────────────────────────────────────────────────

/// A [`tracing_subscriber::Layer`] that:
/// - appends every event into the shared [`LogBuffer`] (read by the TUI), and
/// - writes every event to a daily rotating log file under `logs/`.
pub struct LogCaptureLayer {
    buffer:    LogBuffer,
    max_lines: usize,
    file:      Mutex<Option<LogFileState>>,
}

impl LogCaptureLayer {
    pub fn new(buffer: LogBuffer, max_lines: usize) -> Self {
        Self {
            buffer,
            max_lines,
            file: Mutex::new(None),
        }
    }
}

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for LogCaptureLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        // ── Timestamp ─────────────────────────────────────────
        let total_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let h = (total_secs / 3600) % 24;
        let m = (total_secs / 60) % 60;
        let s = total_secs % 60;
        let hms = format!("{h:02}:{m:02}:{s:02}");

        let (year, month, day) = epoch_days_to_ymd(total_secs / 86400);
        let date    = format!("{year:04}-{month:02}-{day:02}");
        let full_ts = format!("{date} {hms}");

        // ── Fields ────────────────────────────────────────────
        let meta = event.metadata();
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);

        let entry = LogEntry {
            timestamp: hms,
            level: *meta.level(),
            message: visitor.message.clone(),
            fields: visitor.fields.clone(),
        };

        // ── Ring buffer ───────────────────────────────────────
        {
            let mut buf = self.buffer.lock().unwrap();
            buf.push_back(entry.clone());
            if buf.len() > self.max_lines {
                buf.pop_front();
            }
        }

        // ── File (with daily rotation) ─────────────────────────
        let mut file_guard = self.file.lock().unwrap();
        let needs_open = file_guard
            .as_ref()
            .map(|s| s.date != date)
            .unwrap_or(true);
        if needs_open {
            *file_guard = LogFileState::open_for(year, month, day).ok();
        }
        if let Some(state) = file_guard.as_mut() {
            let level_str = match entry.level {
                Level::ERROR => "ERROR",
                Level::WARN  => "WARN ",
                Level::INFO  => "INFO ",
                Level::DEBUG => "DEBUG",
                Level::TRACE => "TRACE",
            };
            if entry.fields.is_empty() {
                let _ = writeln!(state.writer, "{full_ts} {level_str} {}", entry.message);
            } else {
                let _ = writeln!(
                    state.writer,
                    "{full_ts} {level_str} {}  {}",
                    entry.message, entry.fields,
                );
            }
            let _ = state.writer.flush();
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Convert a count of days since the Unix epoch (1970-01-01) to (year, month, day).
/// Uses the Gregorian calendar algorithm from http://howardhinnant.github.io/date_algorithms.html
fn epoch_days_to_ymd(days: u64) -> (u64, u64, u64) {
    let z    = days as i64 + 719_468;
    let era  = (if z >= 0 { z } else { z - 146_096 }) / 146_097;
    let doe  = z - era * 146_097;
    let yoe  = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y    = yoe + era * 400;
    let doy  = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp   = (5 * doy + 2) / 153;
    let d    = doy - (153 * mp + 2) / 5 + 1;
    let m    = if mp < 10 { mp + 3 } else { mp - 9 };
    let y    = if m <= 2 { y + 1 } else { y };
    (y as u64, m as u64, d as u64)
}

// ── Field visitor ─────────────────────────────────────────────────────────────

#[derive(Default)]
struct FieldVisitor {
    message: String,
    fields: String,
}

impl FieldVisitor {
    fn push_field(&mut self, name: &str, value: impl std::fmt::Display) {
        if !self.fields.is_empty() {
            self.fields.push(' ');
        }
        write!(&mut self.fields, "{name}={value}").ok();
    }
}

impl tracing::field::Visit for FieldVisitor {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.push_field(field.name(), value);
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.push_field(field.name(), format_args!("{value:?}"));
        }
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.push_field(field.name(), value);
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.push_field(field.name(), value);
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.push_field(field.name(), value);
    }
}
