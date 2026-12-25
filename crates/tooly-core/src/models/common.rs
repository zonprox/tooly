use chrono::{DateTime, Local, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LogLevel {
    Debug,
    Info,
    Success,
    Warning,
    Error,
}

impl LogLevel {
    pub const fn as_tag(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Success => "SUCCESS",
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityLogEntry {
    pub timestamp: DateTime<Local>,
    pub level: LogLevel,
    pub component: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationResult {
    pub success: bool,
    pub message: String,
    pub backup_path: Option<String>,
    pub detail: Option<String>,
}

impl OperationResult {
    pub fn ok(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            backup_path: None,
            detail: None,
        }
    }

    pub fn ok_with_backup(message: impl Into<String>, backup_path: Option<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            backup_path,
            detail: None,
        }
    }

    pub fn fail(message: impl Into<String>) -> Self {
        Self {
            success: false,
            message: message.into(),
            backup_path: None,
            detail: None,
        }
    }

    pub fn fail_with_detail(
        message: impl Into<String>,
        backup_path: Option<String>,
        detail: Option<String>,
    ) -> Self {
        Self {
            success: false,
            message: message.into(),
            backup_path,
            detail,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    pub main_window_title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessExecutionResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub cancelled: bool,
}

impl ProcessExecutionResult {
    pub fn ok(stdout: impl Into<String>) -> Self {
        Self {
            exit_code: 0,
            stdout: stdout.into(),
            stderr: String::new(),
            timed_out: false,
            cancelled: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFileEntry {
    pub relative_path: String,
    pub size_bytes: u64,
    pub sha256_hash: String,
    pub last_modified_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanupManifest {
    pub manifest_id: String,
    pub created_utc: DateTime<Utc>,
    pub source_root: String,
    pub total_size_bytes: u64,
    pub files: Vec<ManifestFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestValidationResult {
    pub is_valid: bool,
    pub total_files: usize,
    pub matched_files: usize,
    pub missing_files: Vec<String>,
    pub mismatched_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollbackRecord {
    pub id: String,
    pub created_at: DateTime<Local>,
    pub key_path: String,
    pub description: String,
    pub backup_path: String,
    pub rolled_back: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WorkspaceDomain {
    Overview,
    System,
    Apps,
    Identity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FindingSeverity {
    Critical,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RecommendedAction {
    PurgeSpoolerQueue,
    HardenPointAndPrint,
    CleanStalePrinters,
    ExpandOutlook100Gb,
    AuditExcelGdi,
    UpgradeAllWinget,
    RepairWinget,
    RunUnifiedCleanup,
    EnableBuiltInAdmin,
    OpenWorkspace(WorkspaceDomain),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticFinding {
    pub id: String,
    pub severity: FindingSeverity,
    pub domain: WorkspaceDomain,
    pub title: String,
    pub detail: String,
    pub action_label: Option<String>,
    pub recommended_action: Option<RecommendedAction>,
}
