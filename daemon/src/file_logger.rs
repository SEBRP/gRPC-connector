use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use chrono::Local;
use tracing::Level;

/// A thread-safe file logger that organizes logs by date in YYYY/MM/DD.log structure.
#[derive(Clone)]
pub struct FileLogger {
    inner: Arc<Mutex<FileLoggerInner>>,
}

struct FileLoggerInner {
    base_dir: PathBuf,
    current_date: String,
    file: Option<File>,
}

impl FileLogger {
    pub fn new(base_dir: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(FileLoggerInner {
                base_dir,
                current_date: String::new(),
                file: None,
            })),
        }
    }

    pub fn write(&self, level: Level, timestamp: &str, msg: &str, fields: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.write_log(level, timestamp, msg, fields);
    }
}

impl FileLoggerInner {
    fn write_log(&mut self, level: Level, timestamp: &str, msg: &str, fields: &str) {
        let now = Local::now();
        let date_str = now.format("%Y-%m-%d").to_string();

        // Rotate file handle when the date changes
        if date_str != self.current_date {
            self.file = None;
            self.current_date = date_str;
        }

        if self.file.is_none() {
            self.file = self.open_log_file(&now);
        }

        if let Some(ref mut f) = self.file {
            let level_tag = match level {
                Level::ERROR => "ERROR",
                Level::WARN  => "WARN ",
                Level::INFO  => "INFO ",
                Level::DEBUG => "DEBUG",
                Level::TRACE => "TRACE",
            };

            if fields.is_empty() {
                let _ = writeln!(f, "[{timestamp}] [{level_tag}] {msg}");
            } else {
                let _ = writeln!(f, "[{timestamp}] [{level_tag}] {msg}  {fields}");
            }
        }
    }

    fn open_log_file(&self, now: &chrono::DateTime<Local>) -> Option<File> {
        let dir = self.base_dir
            .join(now.format("%Y").to_string())
            .join(now.format("%m").to_string());

        if let Err(e) = fs::create_dir_all(&dir) {
            eprintln!("Failed to create log directory {}: {}", dir.display(), e);
            return None;
        }

        let path = dir.join(format!("{}.log", now.format("%d")));
        match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(f) => Some(f),
            Err(e) => {
                eprintln!("Failed to open log file {}: {}", path.display(), e);
                None
            }
        }
    }
}
