use crate::models::TweakCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegMutation {
    SetDWord {
        key: &'static str,
        name: &'static str,
        value: u32,
    },
    SetString {
        key: &'static str,
        name: &'static str,
        value: &'static str,
    },
    DeleteValue {
        key: &'static str,
        name: &'static str,
    },
    DeleteKey {
        key: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakSideEffect {
    TelemetryScheduledTasks,
}

#[derive(Debug, Clone, Copy)]
pub struct SystemTweakSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub tag: &'static str,
    pub category: TweakCategory,
    pub min_build: Option<u32>,
    pub max_build: Option<u32>,
    pub default_recommended: bool,
    pub requires_explorer_restart: bool,
    pub apply_ops: &'static [RegMutation],
    pub revert_ops: &'static [RegMutation],
    /// Keys exclusively created/owned by this tweak (backed up with `FullKey` sentinel).
    pub owned_full_keys: &'static [&'static str],
    pub side_effect: Option<TweakSideEffect>,
}

#[derive(Debug, Clone, Copy)]
pub struct ServiceEntry {
    pub name: &'static str,
    pub disable_start: u32,
    pub revert_start: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct BloatServiceSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub target_label: &'static str,
    pub services: &'static [ServiceEntry],
    pub min_build: Option<u32>,
    pub default_recommended: bool,
}

pub const TELEMETRY_SCHEDULED_TASKS: &[&str] = &[
    r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser",
    r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser Exp",
    r"\Microsoft\Windows\Application Experience\ProgramDataUpdater",
    r"\Microsoft\Windows\Application Experience\StartupAppTask",
    r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator",
    r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip",
    r"\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector",
    r"\Microsoft\Windows\Autochk\Proxy",
];

/// Extracts the Windows OS build number from strings like `"26100"` or `"10.0.22631.4460"`.
pub fn parse_os_build(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(direct) = trimmed.parse::<u32>()
        && direct >= 10_000
    {
        return Some(direct);
    }
    for token in trimmed.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(val) = token.parse::<u32>()
            && val >= 10_000
        {
            return Some(val);
        }
    }
    None
}

pub fn build_matches(
    os_build: Option<u32>,
    min_build: Option<u32>,
    max_build: Option<u32>,
) -> bool {
    let Some(build) = os_build else {
        // When OS build is unavailable (e.g., synthetic tests without telemetry),
        // default to showing non-Win10-legacy entries.
        return max_build.is_none();
    };
    if let Some(min_b) = min_build
        && build < min_b
    {
        return false;
    }
    if let Some(max_b) = max_build
        && build > max_b
    {
        return false;
    }
    true
}

// ---------- Registry Key Constants ----------

const KEY_ADV_INFO: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";
const KEY_PRIVACY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy";
const KEY_DATA_COLLECTION_POLICY: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection";
const KEY_DATA_COLLECTION_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection";
const KEY_WIN_SYSTEM_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System";
const KEY_APPCOMPAT_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\AppCompat";
const KEY_SIUF: &str = r"HKCU\Software\Microsoft\Siuf\Rules";
const KEY_CDM: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const KEY_EXPLORER_ADV: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const KEY_USER_PROFILE_ENG: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement";
const KEY_CLOUD_CONTENT_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent";
const KEY_COPILOT_HKCU: &str = r"HKCU\Software\Policies\Microsoft\Windows\WindowsCopilot";
const KEY_COPILOT_HKLM: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot";
const KEY_SHELL_BLOCKED: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
const KEY_WINDOWS_AI_HKCU: &str = r"HKCU\Software\Policies\Microsoft\Windows\WindowsAI";
const KEY_WINDOWS_AI_HKLM: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI";
const KEY_EXPLORER_GPO_HKCU: &str = r"HKCU\Software\Policies\Microsoft\Windows\Explorer";
const KEY_WIN_SEARCH_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search";
const KEY_NOTEPAD_GPO: &str = r"HKLM\SOFTWARE\Policies\WindowsNotepad";
const KEY_PAINT_GPO: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint";
const KEY_CLASSIC_CTX_ROOT: &str =
    r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}";
const KEY_CLASSIC_CTX_INPROC: &str =
    r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32";
const KEY_TASKBAR_DEV: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings";
const KEY_3D_OBJECTS_64: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}";
const KEY_GAME_CONFIG: &str = r"HKCU\System\GameConfigStore";
const KEY_GAME_DVR_HKCU: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR";
const KEY_GAME_DVR_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR";
const KEY_DO_GPO: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization";

/// Curated, safe, 100% reversible Windows 10/11 system tweaks.
pub const SYSTEM_TWEAK_CATALOG: &[SystemTweakSpec] = &[
    // ---- Privacy & Ads ----
    SystemTweakSpec {
        id: "telemetry_ceip",
        title: "Disable Telemetry & CEIP Tasks",
        tag: "AllowTelemetry=0, 8 tasks",
        category: TweakCategory::PrivacyAds,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_DATA_COLLECTION_POLICY,
                name: "AllowTelemetry",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_DATA_COLLECTION_GPO,
                name: "DoNotShowFeedbackNotifications",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_ADV_INFO,
                name: "Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_PRIVACY,
                name: "TailoredExperiencesWithDiagnosticDataEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_WIN_SYSTEM_GPO,
                name: "PublishUserActivities",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_WIN_SYSTEM_GPO,
                name: "UploadUserActivities",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_APPCOMPAT_GPO,
                name: "AITEnable",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_SIUF,
                name: "NumberOfSIUFInPeriod",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "Start_TrackProgs",
                value: 0,
            },
        ],
        revert_ops: &[
            RegMutation::DeleteValue {
                key: KEY_DATA_COLLECTION_POLICY,
                name: "AllowTelemetry",
            },
            RegMutation::DeleteValue {
                key: KEY_DATA_COLLECTION_GPO,
                name: "DoNotShowFeedbackNotifications",
            },
            RegMutation::SetDWord {
                key: KEY_ADV_INFO,
                name: "Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_PRIVACY,
                name: "TailoredExperiencesWithDiagnosticDataEnabled",
                value: 1,
            },
            RegMutation::DeleteValue {
                key: KEY_WIN_SYSTEM_GPO,
                name: "PublishUserActivities",
            },
            RegMutation::DeleteValue {
                key: KEY_WIN_SYSTEM_GPO,
                name: "UploadUserActivities",
            },
            RegMutation::DeleteValue {
                key: KEY_APPCOMPAT_GPO,
                name: "AITEnable",
            },
            RegMutation::DeleteValue {
                key: KEY_SIUF,
                name: "NumberOfSIUFInPeriod",
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "Start_TrackProgs",
                value: 1,
            },
        ],
        owned_full_keys: &[],
        side_effect: Some(TweakSideEffect::TelemetryScheduledTasks),
    },
    SystemTweakSpec {
        id: "tips_suggestions",
        title: "Disable Tips & Silent App Installs",
        tag: "ContentDeliveryManager",
        category: TweakCategory::PrivacyAds,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-310093Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338388Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338389Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338393Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-353694Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-353696Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SystemPaneSuggestionsEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SoftLandingEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SilentInstalledAppsEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "PreInstalledAppsEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "OemPreInstalledAppsEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_USER_PROFILE_ENG,
                name: "ScoobeSystemSettingEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "ShowSyncProviderNotifications",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "Start_IrisRecommendations",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CLOUD_CONTENT_GPO,
                name: "DisableGetStarted",
                value: 1,
            },
        ],
        revert_ops: &[
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-310093Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338388Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338389Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338393Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-353694Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-353696Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SystemPaneSuggestionsEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SoftLandingEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SilentInstalledAppsEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "PreInstalledAppsEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "OemPreInstalledAppsEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_USER_PROFILE_ENG,
                name: "ScoobeSystemSettingEnabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "ShowSyncProviderNotifications",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "Start_IrisRecommendations",
                value: 1,
            },
            RegMutation::DeleteValue {
                key: KEY_CLOUD_CONTENT_GPO,
                name: "DisableGetStarted",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "lockscreen_ads",
        title: "Disable Lockscreen Ads",
        tag: "Spotlight overlay",
        category: TweakCategory::PrivacyAds,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338387Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "RotatingLockScreenOverlayEnabled",
                value: 0,
            },
        ],
        revert_ops: &[
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "SubscribedContent-338387Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_CDM,
                name: "RotatingLockScreenOverlayEnabled",
                value: 1,
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "settings_365_ads",
        title: "Disable Settings M365 Ads",
        tag: "CloudContent",
        category: TweakCategory::PrivacyAds,
        min_build: Some(22000),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_CLOUD_CONTENT_GPO,
            name: "DisableConsumerAccountStateContent",
            value: 1,
        }],
        revert_ops: &[RegMutation::DeleteValue {
            key: KEY_CLOUD_CONTENT_GPO,
            name: "DisableConsumerAccountStateContent",
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    // ---- AI & Search ----
    SystemTweakSpec {
        id: "disable_copilot",
        title: "Disable Windows Copilot",
        tag: "WindowsCopilot policy",
        category: TweakCategory::AiSearch,
        min_build: Some(22621),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "ShowCopilotButton",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "ShowCopilotNudges",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_COPILOT_HKCU,
                name: "TurnOffWindowsCopilot",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_COPILOT_HKLM,
                name: "TurnOffWindowsCopilot",
                value: 1,
            },
            RegMutation::SetString {
                key: KEY_SHELL_BLOCKED,
                name: "{CB3B0003-8088-4EDE-8769-8B354AB2FF8C}",
                value: "",
            },
        ],
        revert_ops: &[
            RegMutation::SetDWord {
                key: KEY_EXPLORER_ADV,
                name: "ShowCopilotButton",
                value: 1,
            },
            RegMutation::DeleteValue {
                key: KEY_EXPLORER_ADV,
                name: "ShowCopilotNudges",
            },
            RegMutation::DeleteValue {
                key: KEY_COPILOT_HKCU,
                name: "TurnOffWindowsCopilot",
            },
            RegMutation::DeleteValue {
                key: KEY_COPILOT_HKLM,
                name: "TurnOffWindowsCopilot",
            },
            RegMutation::DeleteValue {
                key: KEY_SHELL_BLOCKED,
                name: "{CB3B0003-8088-4EDE-8769-8B354AB2FF8C}",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "disable_recall",
        title: "Disable Recall & Click to Do",
        tag: "WindowsAI policy",
        category: TweakCategory::AiSearch,
        min_build: Some(22621),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKCU,
                name: "DisableAIDataAnalysis",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKLM,
                name: "DisableAIDataAnalysis",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKLM,
                name: "AllowRecallEnablement",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKLM,
                name: "TurnOffSavingSnapshots",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKCU,
                name: "DisableClickToDo",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_WINDOWS_AI_HKLM,
                name: "DisableClickToDo",
                value: 1,
            },
        ],
        revert_ops: &[
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKCU,
                name: "DisableAIDataAnalysis",
            },
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKLM,
                name: "DisableAIDataAnalysis",
            },
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKLM,
                name: "AllowRecallEnablement",
            },
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKLM,
                name: "TurnOffSavingSnapshots",
            },
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKCU,
                name: "DisableClickToDo",
            },
            RegMutation::DeleteValue {
                key: KEY_WINDOWS_AI_HKLM,
                name: "DisableClickToDo",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "disable_bing_search",
        title: "Disable Bing in Start Search",
        tag: "Local search only",
        category: TweakCategory::AiSearch,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_EXPLORER_GPO_HKCU,
                name: "DisableSearchBoxSuggestions",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_WIN_SEARCH_GPO,
                name: "AllowCortana",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_WIN_SEARCH_GPO,
                name: "CortanaConsent",
                value: 0,
            },
        ],
        revert_ops: &[
            RegMutation::DeleteValue {
                key: KEY_EXPLORER_GPO_HKCU,
                name: "DisableSearchBoxSuggestions",
            },
            RegMutation::DeleteValue {
                key: KEY_WIN_SEARCH_GPO,
                name: "AllowCortana",
            },
            RegMutation::DeleteValue {
                key: KEY_WIN_SEARCH_GPO,
                name: "CortanaConsent",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "disable_notepad_paint_ai",
        title: "Disable Notepad & Paint AI",
        tag: "Notepad/Paint GPO",
        category: TweakCategory::AiSearch,
        min_build: Some(22621),
        max_build: None,
        default_recommended: false,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_NOTEPAD_GPO,
                name: "DisableAIFeatures",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_PAINT_GPO,
                name: "DisableCocreator",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_PAINT_GPO,
                name: "DisableGenerativeFill",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_PAINT_GPO,
                name: "DisableImageCreator",
                value: 1,
            },
        ],
        revert_ops: &[
            RegMutation::DeleteValue {
                key: KEY_NOTEPAD_GPO,
                name: "DisableAIFeatures",
            },
            RegMutation::DeleteValue {
                key: KEY_PAINT_GPO,
                name: "DisableCocreator",
            },
            RegMutation::DeleteValue {
                key: KEY_PAINT_GPO,
                name: "DisableGenerativeFill",
            },
            RegMutation::DeleteValue {
                key: KEY_PAINT_GPO,
                name: "DisableImageCreator",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "hide_start_recommended",
        title: "Hide Start Recommended",
        tag: "HideRecommendedSection",
        category: TweakCategory::AiSearch,
        min_build: Some(22621),
        max_build: None,
        default_recommended: false,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_GPO_HKCU,
            name: "HideRecommendedSection",
            value: 1,
        }],
        revert_ops: &[RegMutation::DeleteValue {
            key: KEY_EXPLORER_GPO_HKCU,
            name: "HideRecommendedSection",
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    // ---- Explorer & Taskbar ----
    SystemTweakSpec {
        id: "classic_context_menu",
        title: "Classic Context Menu",
        tag: "Explorer CLSID",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(22000),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::SetString {
            key: KEY_CLASSIC_CTX_INPROC,
            name: "",
            value: "",
        }],
        revert_ops: &[RegMutation::DeleteKey {
            key: KEY_CLASSIC_CTX_ROOT,
        }],
        owned_full_keys: &[KEY_CLASSIC_CTX_ROOT],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "show_file_extensions",
        title: "Show File Extensions",
        tag: "HideFileExt=0",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "HideFileExt",
            value: 0,
        }],
        revert_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "HideFileExt",
            value: 1,
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "explorer_to_this_pc",
        title: "Open Explorer to This PC",
        tag: "LaunchTo=1",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "LaunchTo",
            value: 1,
        }],
        revert_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "LaunchTo",
            value: 2,
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "taskbar_end_task",
        title: "Taskbar End Task",
        tag: "Right-click menu",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(22631),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_TASKBAR_DEV,
            name: "TaskbarEndTask",
            value: 1,
        }],
        revert_ops: &[RegMutation::SetDWord {
            key: KEY_TASKBAR_DEV,
            name: "TaskbarEndTask",
            value: 0,
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "taskbar_align_left",
        title: "Align Taskbar Left",
        tag: "TaskbarAl=0",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(22000),
        max_build: None,
        default_recommended: false,
        requires_explorer_restart: false,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "TaskbarAl",
            value: 0,
        }],
        revert_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "TaskbarAl",
            value: 1,
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "show_hidden_files",
        title: "Show Hidden Files",
        tag: "Hidden=1",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(19041),
        max_build: None,
        default_recommended: false,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "Hidden",
            value: 1,
        }],
        revert_ops: &[RegMutation::SetDWord {
            key: KEY_EXPLORER_ADV,
            name: "Hidden",
            value: 2,
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "hide_3d_objects",
        title: "Hide 3D Objects Folder",
        tag: "Win10 This PC",
        category: TweakCategory::ExplorerTaskbar,
        min_build: Some(19041),
        max_build: Some(21999),
        default_recommended: true,
        requires_explorer_restart: true,
        apply_ops: &[RegMutation::DeleteKey {
            key: KEY_3D_OBJECTS_64,
        }],
        revert_ops: &[RegMutation::SetString {
            key: KEY_3D_OBJECTS_64,
            name: "",
            value: "3D Objects",
        }],
        owned_full_keys: &[KEY_3D_OBJECTS_64],
        side_effect: None,
    },
    // ---- Performance ----
    SystemTweakSpec {
        id: "disable_game_dvr",
        title: "Disable Game DVR",
        tag: "Background capture",
        category: TweakCategory::Performance,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[
            RegMutation::SetDWord {
                key: KEY_GAME_CONFIG,
                name: "GameDVR_Enabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_GAME_DVR_HKCU,
                name: "AppCaptureEnabled",
                value: 0,
            },
            RegMutation::SetDWord {
                key: KEY_GAME_DVR_GPO,
                name: "AllowGameDVR",
                value: 0,
            },
        ],
        revert_ops: &[
            RegMutation::SetDWord {
                key: KEY_GAME_CONFIG,
                name: "GameDVR_Enabled",
                value: 1,
            },
            RegMutation::SetDWord {
                key: KEY_GAME_DVR_HKCU,
                name: "AppCaptureEnabled",
                value: 1,
            },
            RegMutation::DeleteValue {
                key: KEY_GAME_DVR_GPO,
                name: "AllowGameDVR",
            },
        ],
        owned_full_keys: &[],
        side_effect: None,
    },
    SystemTweakSpec {
        id: "disable_delivery_opt_p2p",
        title: "Disable Update P2P",
        tag: "DODownloadMode=0",
        category: TweakCategory::Performance,
        min_build: Some(19041),
        max_build: None,
        default_recommended: true,
        requires_explorer_restart: false,
        apply_ops: &[RegMutation::SetDWord {
            key: KEY_DO_GPO,
            name: "DODownloadMode",
            value: 0,
        }],
        revert_ops: &[RegMutation::DeleteValue {
            key: KEY_DO_GPO,
            name: "DODownloadMode",
        }],
        owned_full_keys: &[],
        side_effect: None,
    },
];

/// Curated safe non-critical bloat services.
/// Never touches Defender, Security Center, Windows Update, Spooler, Network, RPC, or Audio.
pub const BLOAT_SERVICE_CATALOG: &[BloatServiceSpec] = &[
    BloatServiceSpec {
        id: "diagtrack",
        title: "Telemetry Service",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "DiagTrack",
            disable_start: 4,
            revert_start: 2,
        }],
        min_build: Some(19041),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "dmwappushservice",
        title: "WAP Push Routing",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "dmwappushservice",
            disable_start: 4,
            revert_start: 3,
        }],
        min_build: Some(19041),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "wersvc",
        title: "Error Reporting",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "WerSvc",
            disable_start: 4,
            revert_start: 3,
        }],
        min_build: Some(19041),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "mapsbroker",
        title: "Maps Manager",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "MapsBroker",
            disable_start: 4,
            revert_start: 2,
        }],
        min_build: Some(19041),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "retaildemo",
        title: "Retail Demo",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "RetailDemo",
            disable_start: 4,
            revert_start: 3,
        }],
        min_build: Some(19041),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "wsaifabric",
        title: "AI Fabric Service",
        target_label: "Manual",
        services: &[ServiceEntry {
            name: "WSAIFabricSvc",
            disable_start: 3,
            revert_start: 2,
        }],
        min_build: Some(22621),
        default_recommended: true,
    },
    BloatServiceSpec {
        id: "fax",
        title: "Windows Fax",
        target_label: "Disabled",
        services: &[ServiceEntry {
            name: "Fax",
            disable_start: 4,
            revert_start: 3,
        }],
        min_build: Some(19041),
        default_recommended: false,
    },
    BloatServiceSpec {
        id: "xbox_services",
        title: "Xbox Live Services",
        target_label: "Disabled",
        services: &[
            ServiceEntry {
                name: "XblAuthManager",
                disable_start: 4,
                revert_start: 3,
            },
            ServiceEntry {
                name: "XblGameSave",
                disable_start: 4,
                revert_start: 3,
            },
            ServiceEntry {
                name: "XboxGipSvc",
                disable_start: 4,
                revert_start: 3,
            },
            ServiceEntry {
                name: "XboxNetApiSvc",
                disable_start: 4,
                revert_start: 3,
            },
        ],
        min_build: Some(19041),
        default_recommended: false,
    },
];

pub fn find_tweak_spec(id: &str) -> Option<&'static SystemTweakSpec> {
    SYSTEM_TWEAK_CATALOG
        .iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(id))
}

pub fn find_service_spec(id: &str) -> Option<&'static BloatServiceSpec> {
    BLOAT_SERVICE_CATALOG
        .iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(id))
}

pub fn service_registry_key(service_name: &str) -> String {
    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{service_name}")
}
