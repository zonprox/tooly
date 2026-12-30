use crate::models::{ActivityLogEntry, LogLevel};
use tokio::sync::broadcast;

pub trait ActivityLogger: Send + Sync {
    fn log(&self, level: LogLevel, component: &str, message: &str);
    fn subscribe(&self) -> broadcast::Receiver<ActivityLogEntry>;
}

impl dyn ActivityLogger + '_ {
    pub fn debug(&self, component: &str, message: impl AsRef<str>) {
        self.log(LogLevel::Debug, component, message.as_ref());
    }

    pub fn info(&self, component: &str, message: impl AsRef<str>) {
        self.log(LogLevel::Info, component, message.as_ref());
    }

    pub fn success(&self, component: &str, message: impl AsRef<str>) {
        self.log(LogLevel::Success, component, message.as_ref());
    }

    pub fn warn(&self, component: &str, message: impl AsRef<str>) {
        self.log(LogLevel::Warning, component, message.as_ref());
    }

    pub fn error(&self, component: &str, message: impl AsRef<str>) {
        self.log(LogLevel::Error, component, message.as_ref());
    }
}
