use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TweakCategory {
    PrivacyAds,
    AiSearch,
    ExplorerTaskbar,
    Performance,
}

impl TweakCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrivacyAds => "Privacy",
            Self::AiSearch => "AI",
            Self::ExplorerTaskbar => "Explorer",
            Self::Performance => "Perf",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TweakApplyState {
    Applied,
    Partial,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemTweakStatus {
    pub id: String,
    pub title: String,
    pub tag: String,
    pub category: TweakCategory,
    pub default_recommended: bool,
    pub requires_explorer_restart: bool,
    pub state: TweakApplyState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BloatServiceState {
    DisabledOrManual,
    Active,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloatServiceStatus {
    pub id: String,
    pub title: String,
    pub service_names: Vec<String>,
    pub target_label: String,
    pub default_recommended: bool,
    pub state: BloatServiceState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BloatAppCategory {
    Microsoft,
    Ai,
    ThirdParty,
    Xbox,
    Oem,
}

impl BloatAppCategory {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Microsoft => "Microsoft",
            Self::Ai => "AI",
            Self::ThirdParty => "3rd-Party",
            Self::Xbox => "Xbox",
            Self::Oem => "OEM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BloatRemovalKind {
    Appx,
    Copilot,
    OneDrive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BloatAppStatus {
    pub id: String,
    pub display_name: String,
    pub category: BloatAppCategory,
    pub removal_kind: BloatRemovalKind,
    pub safe_recommended: bool,
    pub installed_for_user: bool,
    pub provisioned_online: bool,
    pub installed_desktop: bool,
}

impl BloatAppStatus {
    pub const fn is_detected(&self) -> bool {
        self.installed_for_user || self.provisioned_online || self.installed_desktop
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsDebloatPlan {
    pub tweak_ids: Vec<String>,
    pub service_ids: Vec<String>,
    pub bloat_app_ids: Vec<String>,
    pub bloat_all_users: bool,
    pub restart_explorer: bool,
    pub create_restore_point: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowsDebloatReceipt {
    pub applied_tweak_ids: Vec<String>,
    pub disabled_service_ids: Vec<String>,
    pub removed_app_ids: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub backup_path: Option<String>,
    pub explorer_restarted: bool,
    pub restore_point_created: bool,
    pub success: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SupportedBrowser {
    Chrome,
    Edge,
}

impl SupportedBrowser {
    pub const ALL: &'static [Self] = &[Self::Chrome, Self::Edge];

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
        }
    }

    pub const fn policy_root(self) -> &'static str {
        match self {
            Self::Chrome => r"HKLM\SOFTWARE\Policies\Google\Chrome",
            Self::Edge => r"HKLM\SOFTWARE\Policies\Microsoft\Edge",
        }
    }

    pub const fn reload_url(self) -> &'static str {
        match self {
            Self::Chrome => "chrome://policy",
            Self::Edge => "edge://policy",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrowserOptionId {
    Telemetry,
    AiCopilot,
    AdsAndBloat,
    BackgroundMode,
    UblockOriginLite,
}

impl BrowserOptionId {
    pub const ALL: &'static [Self] = &[
        Self::Telemetry,
        Self::AiCopilot,
        Self::AdsAndBloat,
        Self::BackgroundMode,
        Self::UblockOriginLite,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::Telemetry => "Telemetry & Reporting",
            Self::AiCopilot => "AI & Copilot",
            Self::AdsAndBloat => "Ads, Sidebar & NTP Bloat",
            Self::BackgroundMode => "Background Mode / Startup Boost",
            Self::UblockOriginLite => "uBlock Origin Lite",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserOptionStatus {
    pub id: BrowserOptionId,
    pub title: String,
    pub total_policies: usize,
    pub applied_policies: usize,
}

impl BrowserOptionStatus {
    pub const fn is_fully_applied(&self) -> bool {
        self.total_policies > 0 && self.applied_policies == self.total_policies
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserDebloatInventory {
    pub browser: SupportedBrowser,
    pub display_name: String,
    pub policy_root: String,
    pub reload_url: String,
    pub installed: bool,
    pub executable_path: Option<String>,
    pub managed_policy_count: usize,
    pub options: Vec<BrowserOptionStatus>,
    pub obsolete_policy_names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserSelection {
    pub browser: SupportedBrowser,
    pub option_ids: Vec<BrowserOptionId>,
    pub remove_obsolete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserDebloatPlan {
    pub browsers: Vec<BrowserSelection>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserPolicyApplyResult {
    pub browser: SupportedBrowser,
    pub display_name: String,
    pub policy_root: String,
    pub reload_url: String,
    pub applied_count: usize,
    pub removed_count: usize,
    pub backup_path: Option<String>,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserDebloatReceipt {
    pub results: Vec<BrowserPolicyApplyResult>,
    pub success: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TweakEnvironmentScan {
    pub os_build: Option<u32>,
    pub is_windows_11: bool,
    pub tweaks: Vec<SystemTweakStatus>,
    pub services: Vec<BloatServiceStatus>,
    pub bloat_apps: Vec<BloatAppStatus>,
    pub bloat_scanned: bool,
    pub browsers: Vec<BrowserDebloatInventory>,
}
