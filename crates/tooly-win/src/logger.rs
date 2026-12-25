use chrono::Local;
use parking_lot::Mutex;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::broadcast;
use tooly_core::models::{ActivityLogEntry, LogLevel};
use tooly_core::traits::ActivityLogger;
use tooly_core::utilities::formatters::sanitize_ascii;

/// Thread-safe daily rolling UTF-8 (no BOM) log writer (`<base>/Logs/tooly_yyyyMMdd.log`)
/// paired with a live broadcast stream for the GPUI Activity Drawer.
pub struct FileActivityLogger {
    logs_dir: PathBuf,
    write_lock: Mutex<()>,
    tx: broadcast::Sender<ActivityLogEntry>,
}

impl FileActivityLogger {
    pub fn new(custom_base_dir: Option<&Path>) -> Self {
        let base = custom_base_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(resolve_executable_base_dir);
        let logs_dir = base.join("Logs");
        let _ = fs::create_dir_all(&logs_dir);
        let (tx, _) = broadcast::channel(2048);
        Self {
            logs_dir,
            write_lock: Mutex::new(()),
            tx,
        }
    }

    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    pub fn current_log_file_path(&self) -> PathBuf {
        let date_str = Local::now().format("%Y%m%d");
        self.logs_dir.join(format!("tooly_{date_str}.log"))
    }
}

fn resolve_executable_base_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        return parent.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

impl ActivityLogger for FileActivityLogger {
    fn log(&self, level: LogLevel, component: &str, message: &str) {
        let now = Local::now();
        let clean_comp = sanitize_ascii(component);
        let clean_msg = sanitize_ascii(message);

        let line = format!(
            "[{}] [{:<7}] [{}] {}\r\n",
            now.format("%Y-%m-%d %H:%M:%S%.3f"),
            level.as_tag(),
            clean_comp,
            clean_msg
        );

        {
            let _guard = self.write_lock.lock();
            let path = self
                .logs_dir
                .join(format!("tooly_{}.log", now.format("%Y%m%d")));
            if !self.logs_dir.exists() {
                let _ = fs::create_dir_all(&self.logs_dir);
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
                let _ = file.write_all(line.as_bytes());
            }
        }

        let _ = self.tx.send(ActivityLogEntry {
            timestamp: now,
            level,
            component: clean_comp,
            message: clean_msg,
        });
    }

    fn subscribe(&self) -> broadcast::Receiver<ActivityLogEntry> {
        self.tx.subscribe()
    }
}
