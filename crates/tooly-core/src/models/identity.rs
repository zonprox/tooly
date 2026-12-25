use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalAccountItem {
    pub username: String,
    pub sid: String,
    pub is_enabled: bool,
    pub is_locked: bool,
    pub is_admin: bool,
    pub is_built_in_admin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainReachabilityResult {
    pub domain: String,
    pub dns_srv_resolved: bool,
    pub srv_targets: Vec<String>,
    pub icmp_reachable: bool,
    pub kerberos_port_open: bool,
    pub ldap_port_open: bool,
    pub smb_port_open: bool,
    pub is_reachable: bool,
    pub diagnostics_summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainUserInfo {
    pub sam_account_name: String,
    pub user_principal_name: String,
    pub email_address: String,
    pub is_enabled: bool,
    pub is_locked_out: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfileMap {
    pub username: String,
    pub profile_path: String,
    pub desktop_path: String,
    pub documents_path: String,
    pub downloads_path: String,
    pub favorites_path: String,
    pub pictures_path: String,
    pub is_onedrive_redirected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkExportResult {
    pub browser: String,
    pub profile_name: String,
    pub source_file: String,
    pub export_path: String,
    pub sha256_hash: String,
    pub entry_count: usize,
    pub success: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CertStoreLocation {
    CurrentUser,
    LocalMachine,
}

impl CertStoreLocation {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CurrentUser => "CurrentUser",
            Self::LocalMachine => "LocalMachine",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CertExportFormat {
    Pfx,
    Cer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CertificateBackupResult {
    pub store_name: String,
    pub location: CertStoreLocation,
    pub format: CertExportFormat,
    pub exported_count: usize,
    pub export_path: Option<String>,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RobocopySyncResult {
    pub source: String,
    pub destination: String,
    pub exit_code: i32,
    pub is_success: bool,
    pub output: String,
    pub error_output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifestItem {
    pub relative_path: String,
    pub sha256_hash: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifestData {
    pub created_at_utc: DateTime<Utc>,
    pub source_directory: String,
    pub total_size_bytes: u64,
    pub files: Vec<BackupManifestItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupValidationResult {
    pub matched_count: usize,
    pub corrupted_count: usize,
    pub missing_count: usize,
    pub is_intact: bool,
    pub missing_files: Vec<String>,
    pub corrupted_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileRestoreResult {
    pub validated: bool,
    pub files_restored: usize,
    pub success: bool,
    pub message: String,
}
