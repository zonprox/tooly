use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DismScanResult {
    pub success: bool,
    pub exit_code: i32,
    pub needs_reboot: bool,
    pub output: String,
    pub error_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfcScanResult {
    pub success: bool,
    pub exit_code: i32,
    pub integrity_violations_found: bool,
    pub successfully_repaired: bool,
    pub output: String,
    pub error_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComponentCleanupResult {
    pub success: bool,
    pub exit_code: i32,
    pub output: String,
    pub error_output: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StorageCleanupEstimate {
    pub wu_download_bytes: u64,
    pub delivery_opt_bytes: u64,
    pub crash_dump_and_archive_bytes: u64,
    pub temp_bytes: u64,
    pub file_count: usize,
}

impl StorageCleanupEstimate {
    pub fn total_bytes(&self) -> u64 {
        self.wu_download_bytes
            .saturating_add(self.delivery_opt_bytes)
            .saturating_add(self.crash_dump_and_archive_bytes)
            .saturating_add(self.temp_bytes)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageCleanupResult {
    pub success: bool,
    pub bytes_reclaimed: u64,
    pub files_deleted: usize,
    pub files_skipped: usize,
    pub cleaned_targets: Vec<String>,
    pub errors: Vec<String>,
    pub manifest_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsUpdateResetResult {
    pub success: bool,
    pub stopped_services: Vec<String>,
    pub renamed_directories: Vec<String>,
    pub reregistered_dll_count: usize,
    pub restarted_services: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WmiRepairResult {
    pub success: bool,
    pub is_consistent: bool,
    pub salvaged: bool,
    pub reset: bool,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeSyncResult {
    pub success: bool,
    pub ntp_servers: String,
    pub service_registered: bool,
    pub service_started: bool,
    pub resynced: bool,
    pub output: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowsUpdateBlockResult {
    pub success: bool,
    pub is_blocked: bool,
    pub configured_services: Vec<String>,
    pub policy_applied: bool,
    pub backup_paths: Vec<String>,
    pub message: String,
}
