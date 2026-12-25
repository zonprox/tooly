use crate::{BoxFuture, Result};
use chrono::{DateTime, Utc};
use tokio_util::sync::CancellationToken;

pub trait FileSystemService: Send + Sync {
    fn file_exists(&self, path: &str) -> bool;
    fn dir_exists(&self, path: &str) -> bool;
    fn create_dir_all(&self, path: &str) -> Result<()>;
    fn delete_file(&self, path: &str) -> Result<()>;
    fn delete_dir(&self, path: &str, recursive: bool) -> Result<()>;
    fn copy_file(&self, source: &str, destination: &str, overwrite: bool) -> Result<()>;
    fn move_file(&self, source: &str, destination: &str) -> Result<()>;
    fn move_dir(&self, source: &str, destination: &str) -> Result<()>;
    fn extract_zip(&self, zip_path: &str, destination_dir: &str, overwrite: bool) -> Result<()>;
    fn file_size(&self, path: &str) -> Result<u64>;
    fn available_free_space(&self, path: &str) -> Result<u64>;
    fn compute_sha256_async<'a>(
        &'a self,
        path: &'a str,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<String>>;
    fn is_file_locked(&self, path: &str) -> bool;
    fn create_symlink_or_fallback(&self, link_path: &str, target_path: &str) -> Result<()>;
    fn create_shortcut(
        &self,
        shortcut_path: &str,
        target_path: &str,
        arguments: Option<&str>,
    ) -> Result<()>;
    fn read_to_string(&self, path: &str) -> Result<String>;
    fn write_string(&self, path: &str, contents: &str) -> Result<()>;
    fn read_bytes(&self, path: &str) -> Result<Vec<u8>>;
    fn write_bytes(&self, path: &str, bytes: &[u8]) -> Result<()>;
    fn last_write_time_utc(&self, path: &str) -> Result<DateTime<Utc>>;
    fn enumerate_files(&self, path: &str, recursive: bool) -> Vec<String>;
    fn enumerate_dirs(&self, path: &str, recursive: bool) -> Vec<String>;
    fn temp_dir(&self) -> String;
    fn env_var(&self, name: &str) -> Option<String>;
}
