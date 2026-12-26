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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AppVersionState {
    UpdateAvailable,
    NotInstalled,
    UpToDate,
}

impl AppVersionState {
    pub const fn sort_rank(self) -> u8 {
        match self {
            Self::UpdateAvailable => 0,
            Self::NotInstalled => 1,
            Self::UpToDate => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogAppStatus {
    pub app_id: String,
    pub installed_version: Option<String>,
    pub latest_version: Option<String>,
    pub state: AppVersionState,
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

// ---- Office Click-to-Run (C2R) Deployment & Clean Uninstall ----

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfficeArchitecture {
    X64,
    X86,
}

impl OfficeArchitecture {
    pub const fn odt_edition(self) -> &'static str {
        match self {
            Self::X64 => "64",
            Self::X86 => "32",
        }
    }

    pub const fn platform_tag(self) -> &'static str {
        match self {
            Self::X64 => "x64",
            Self::X86 => "x86",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::X64 => "64-bit (x64)",
            Self::X86 => "32-bit (x86)",
        }
    }

    pub fn from_platform(val: &str) -> Option<Self> {
        let low = val.trim().to_ascii_lowercase();
        if low.contains("64") {
            Some(Self::X64)
        } else if low.contains("86") || low.contains("32") {
            Some(Self::X86)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfficeUpdateChannel {
    Current,
    MonthlyEnterprise,
    SemiAnnual,
    CurrentPreview,
    BetaChannel,
    PerpetualVL2024,
    PerpetualVL2021,
    PerpetualVL2019,
}

impl OfficeUpdateChannel {
    pub const ALL: &'static [Self] = &[
        Self::Current,
        Self::MonthlyEnterprise,
        Self::SemiAnnual,
        Self::PerpetualVL2024,
        Self::PerpetualVL2021,
        Self::PerpetualVL2019,
        Self::CurrentPreview,
        Self::BetaChannel,
    ];

    pub const fn channel_id(self) -> &'static str {
        match self {
            Self::Current => "Current",
            Self::MonthlyEnterprise => "MonthlyEnterprise",
            Self::SemiAnnual => "SemiAnnual",
            Self::CurrentPreview => "CurrentPreview",
            Self::BetaChannel => "BetaChannel",
            Self::PerpetualVL2024 => "PerpetualVL2024",
            Self::PerpetualVL2021 => "PerpetualVL2021",
            Self::PerpetualVL2019 => "PerpetualVL2019",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Current => "Current Channel",
            Self::MonthlyEnterprise => "Monthly Enterprise",
            Self::SemiAnnual => "Semi-Annual Enterprise",
            Self::CurrentPreview => "Current (Preview)",
            Self::BetaChannel => "Beta Channel",
            Self::PerpetualVL2024 => "2024 Perpetual VL",
            Self::PerpetualVL2021 => "2021 Perpetual VL",
            Self::PerpetualVL2019 => "2019 Perpetual VL",
        }
    }

    pub const fn ffn_guid(self) -> &'static str {
        match self {
            Self::Current => "492350f6-3a01-4f97-b9c0-c7c6ddf67d60",
            Self::MonthlyEnterprise => "55336b82-a18d-4dd6-b5f6-9e5095c314a6",
            Self::SemiAnnual => "7ffbc6bf-bc32-4f92-8982-f9dd17fd3114",
            Self::CurrentPreview => "64256afe-f5d9-4f86-8936-8840a6a4f5be",
            Self::BetaChannel => "5440fd1f-7ecb-4221-8110-145efaa6372f",
            Self::PerpetualVL2024 => "7983bac0-e531-40cf-be00-fd24fe66619c",
            Self::PerpetualVL2021 => "5030841d-c919-4594-8d2d-84ae4f96e58e",
            Self::PerpetualVL2019 => "f2e724c1-748f-4b47-8fb8-8e0d210e9208",
        }
    }

    pub const fn is_perpetual(self) -> bool {
        matches!(
            self,
            Self::PerpetualVL2024 | Self::PerpetualVL2021 | Self::PerpetualVL2019
        )
    }

    pub fn from_cdn_url(url: &str) -> Option<Self> {
        let low = url.to_ascii_lowercase();
        Self::ALL
            .iter()
            .copied()
            .find(|c| low.contains(c.ffn_guid()))
    }

    pub fn from_channel_id(id: &str) -> Option<Self> {
        let trimmed = id.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|c| c.channel_id().eq_ignore_ascii_case(trimmed))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OfficeProductFamily {
    Microsoft365,
    Office2024,
    Office2021,
    Office2019,
    Office2016,
    Visio,
    Project,
}

impl OfficeProductFamily {
    pub const SUITE_FAMILIES: &'static [Self] = &[
        Self::Microsoft365,
        Self::Office2024,
        Self::Office2021,
        Self::Office2019,
        Self::Office2016,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Microsoft365 => "M365",
            Self::Office2024 => "2024",
            Self::Office2021 => "2021",
            Self::Office2019 => "2019",
            Self::Office2016 => "2016",
            Self::Visio => "Visio",
            Self::Project => "Project",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfficeProductDef {
    pub product_id: &'static str,
    pub display_name: &'static str,
    pub family: OfficeProductFamily,
    pub is_volume: bool,
    pub is_addon: bool,
    pub required_channel: Option<OfficeUpdateChannel>,
    pub included_apps: &'static [&'static str],
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeC2rInventory {
    pub installed_products: Vec<String>,
    pub version: Option<String>,
    pub architecture: Option<OfficeArchitecture>,
    pub channel: Option<OfficeUpdateChannel>,
    pub channel_raw: Option<String>,
    pub languages: Vec<String>,
    pub msi_products: Vec<String>,
    pub store_appx_packages: Vec<String>,
    pub click_to_run_present: bool,
}

impl OfficeC2rInventory {
    pub fn is_any_office_installed(&self) -> bool {
        self.click_to_run_present
            || !self.installed_products.is_empty()
            || !self.msi_products.is_empty()
            || !self.store_appx_packages.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeInstallConfig {
    pub primary_product_id: String,
    pub addon_product_ids: Vec<String>,
    pub architecture: OfficeArchitecture,
    pub migrate_arch: bool,
    pub channel: OfficeUpdateChannel,
    pub languages: Vec<String>,
    pub excluded_apps: Vec<String>,
    pub remove_msi: bool,
    pub auto_updates: bool,
    pub silent_display: bool,
    pub allow_cdn_fallback: bool,
    pub download_first: bool,
    pub local_source_path: Option<String>,
    pub create_shortcuts: bool,
}

impl Default for OfficeInstallConfig {
    fn default() -> Self {
        Self {
            primary_product_id: "O365ProPlusRetail".into(),
            addon_product_ids: Vec::new(),
            architecture: OfficeArchitecture::X64,
            migrate_arch: false,
            channel: OfficeUpdateChannel::Current,
            languages: vec!["en-us".into()],
            excluded_apps: vec![
                "Access".into(),
                "Groove".into(),
                "Lync".into(),
                "M365Companion".into(),
                "OneDrive".into(),
                "OutlookForWindows".into(),
                "Publisher".into(),
                "Teams".into(),
            ],
            remove_msi: true,
            auto_updates: true,
            silent_display: false,
            allow_cdn_fallback: true,
            download_first: false,
            local_source_path: None,
            create_shortcuts: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfficeValidationSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeValidationIssue {
    pub severity: OfficeValidationSeverity,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeDeployResult {
    pub success: bool,
    pub exit_code: i32,
    pub method_used: String,
    pub xml_generated: String,
    pub temp_cleaned_up: bool,
    pub shortcuts_created: usize,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeCleanUninstallOptions {
    pub force_scrub_only: bool,
    pub remove_msi: bool,
    pub remove_store_appx: bool,
    pub clear_activation_licenses: bool,
    pub reset_identity_and_user_settings: bool,
}

impl Default for OfficeCleanUninstallOptions {
    fn default() -> Self {
        Self {
            force_scrub_only: false,
            remove_msi: true,
            remove_store_appx: true,
            clear_activation_licenses: false,
            reset_identity_and_user_settings: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfficeCleanUninstallResult {
    pub odt_uninstall_attempted: bool,
    pub odt_uninstall_succeeded: bool,
    pub processes_terminated: usize,
    pub services_cleaned: usize,
    pub tasks_removed: usize,
    pub registry_cleaned: bool,
    pub uninstall_entries_removed: usize,
    pub store_appx_removed: usize,
    pub licenses_cleared: usize,
    pub files_deleted: usize,
    pub backup_paths: Vec<String>,
    pub success: bool,
    pub message: String,
}
