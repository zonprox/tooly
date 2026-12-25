use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfficeAppType {
    Common,
    Word,
    Excel,
    PowerPoint,
    Outlook,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeAppRepairResult {
    pub app_name: String,
    pub normal_dotm_reset: bool,
    pub addins_disabled_count: usize,
    pub registry_reset: bool,
    pub locks_removed_count: usize,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GdiAuditResult {
    pub pid: u32,
    pub process_name: String,
    pub gdi_handle_count: u32,
    pub flagged: bool,
    pub terminated: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapiDataFileInfo {
    pub file_path: String,
    pub display_name: String,
    pub provider_name: String,
    pub is_ost: bool,
    pub is_pst: bool,
    pub file_size_bytes: u64,
    pub registry_path: String,
    pub exists_on_disk: bool,
}

impl MapiDataFileInfo {
    pub fn format_label(&self) -> &'static str {
        if self.is_ost {
            "OST"
        } else if self.is_pst {
            "PST"
        } else {
            "MAPI"
        }
    }

    pub fn profile_name(&self) -> String {
        let marker = "\\Profiles\\";
        if let Some(pos) = self
            .registry_path
            .to_ascii_lowercase()
            .find(&marker.to_ascii_lowercase())
        {
            let rest = &self.registry_path[pos + marker.len()..];
            if let Some(seg) = rest.split('\\').next()
                && !seg.is_empty()
            {
                return seg.to_string();
            }
        }
        "Default".to_string()
    }

    pub fn formatted_size(&self) -> String {
        crate::utilities::formatters::format_bytes(self.file_size_bytes)
    }

    /// Returns true if store is approaching the legacy 50 GB Outlook cap (>= 40 GB).
    pub fn is_approaching_50gb_limit(&self) -> bool {
        const FORTY_GB: u64 = 40 * 1024 * 1024 * 1024;
        self.file_size_bytes >= FORTY_GB
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuickMailRepairResult {
    pub stuck_outbox_cleared: bool,
    pub srs_reset: bool,
    pub roam_cache_cleaned: bool,
    pub autocomplete_preserved: bool,
    pub nav_pane_reset: bool,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PstPipelineResult {
    pub target_pst_path: String,
    pub size_limit_expanded: bool,
    pub folders_cloned_count: usize,
    pub rules_migrated_count: usize,
    pub is_default_set: bool,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataFileRelocationResult {
    pub source_path: String,
    pub destination_path: String,
    pub file_size_bytes: u64,
    pub sha256_matched: bool,
    pub symlink_created: bool,
    pub registry_updated: bool,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreCompactionInspection {
    pub file_path: String,
    pub is_valid_pst_header: bool,
    pub file_size_bytes: u64,
    pub is_locked: bool,
    pub scanpst_path: Option<String>,
    pub scanpst_launched: bool,
    pub guidance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeScrubResult {
    pub processes_terminated: usize,
    pub services_stopped: usize,
    pub tasks_removed: bool,
    pub registry_cleaned: bool,
    pub files_deleted: usize,
    pub backup_paths: Vec<String>,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppInstallMode {
    WingetWithFallback,
    DirectOnly,
    ArchiveExtract,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppCatalogItem {
    pub app_id: String,
    pub display_name: String,
    pub winget_id: Option<String>,
    pub install_mode: AppInstallMode,
    pub direct_download_url: String,
    pub silent_arguments: String,
    pub shortcut_name: Option<String>,
    pub default_app_type: Option<String>,
    pub conflicting_processes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInstallResult {
    pub app_id: String,
    pub display_name: String,
    pub method_used: String,
    pub success: bool,
    pub message: String,
    pub temp_cleaned_up: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WingetStatus {
    pub is_installed: bool,
    pub version: String,
    pub source_list_valid: bool,
    pub healthy: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DebloatExecutionResult {
    pub tool_name: String,
    pub script_url: String,
    pub syntax_valid: bool,
    pub execution_success: bool,
    pub exit_code: i32,
    pub temp_cleaned_up: bool,
    pub output: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingetPackage {
    pub name: String,
    pub id: String,
    pub version: String,
    pub match_info: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingetInstalledApp {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available_version: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingetUpdateItem {
    pub name: String,
    pub id: String,
    pub installed_version: String,
    pub available_version: String,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WingetExitCodeResult {
    pub success: bool,
    pub message: String,
    pub reboot_required: bool,
    pub already_up_to_date: bool,
    pub requires_admin: bool,
    pub cancelled_by_user: bool,
}
