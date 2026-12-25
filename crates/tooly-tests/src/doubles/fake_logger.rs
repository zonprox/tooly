use chrono::Local;
use parking_lot::Mutex;
use tokio::sync::broadcast;
use tooly_core::models::{ActivityLogEntry, LogLevel};
use tooly_core::traits::ActivityLogger;

pub struct CapturingLogger {
    entries: Mutex<Vec<ActivityLogEntry>>,
    tx: broadcast::Sender<ActivityLogEntry>,
}

impl Default for CapturingLogger {
    fn default() -> Self {
        Self::new()
    }
}

impl CapturingLogger {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            entries: Mutex::new(Vec::new()),
            tx,
        }
    }

    pub fn entries(&self) -> Vec<ActivityLogEntry> {
        self.entries.lock().clone()
    }

    pub fn clear(&self) {
        self.entries.lock().clear();
    }
}

impl ActivityLogger for CapturingLogger {
    fn log(&self, level: LogLevel, component: &str, message: &str) {
        let entry = ActivityLogEntry {
            timestamp: Local::now(),
            level,
            component: component.to_string(),
            message: message.to_string(),
        };
        self.entries.lock().push(entry.clone());
        let _ = self.tx.send(entry);
    }

    fn subscribe(&self) -> broadcast::Receiver<ActivityLogEntry> {
        self.tx.subscribe()
    }
}
