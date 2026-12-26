use crate::domains::apps::office::OFFICE_PROCESS_NAMES;
use crate::models::{
    OfficeArchitecture, OfficeC2rInventory, OfficeCleanUninstallOptions,
    OfficeCleanUninstallResult, OfficeDeployResult, OfficeInstallConfig, OfficeProductDef,
    OfficeProductFamily, OfficeUpdateChannel, OfficeValidationIssue, OfficeValidationSeverity,
};
use crate::safety::{
    AtomicRegistryService, DEFAULT_HEADROOM_MULTIPLIER, ProcessLockGuard, ResourceGuard,
};
use crate::traits::{
    ActivityLogger, FileSystemService, NetworkService, ProcessRunner, RegistryService, WmiService,
};
use crate::{Result, ToolyError};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const ODT_CDN_SETUP_URL: &str = "https://officecdn.microsoft.com/pr/wsus/setup.exe";
pub const ODT_DOWNLOAD_CENTER_URL: &str =
    "https://www.microsoft.com/en-us/download/details.aspx?id=49117";

/// Microsoft Office Licensing ApplicationId in SoftwareLicensingProduct (strictly isolated from Windows OS).
pub const OFFICE_SPP_APPLICATION_ID: &str = "0ff1ce15-a989-479d-af46-f275c6370663";

const STD_TIMEOUT: Duration = Duration::from_secs(60);
const ODT_EXTRACT_TIMEOUT: Duration = Duration::from_secs(120);
const ODT_DEPLOY_TIMEOUT: Duration = Duration::from_secs(3600);
const ODT_UNINSTALL_TIMEOUT: Duration = Duration::from_secs(1800);
const ESTIMATED_OFFICE_INSTALL_BYTES: u64 = 5 * 1024 * 1024 * 1024; // 5 GB -> 6 GB with 1.2x headroom

const OFFICE_SERVICES: &[&str] = &["ClickToRunSvc", "OfficeSvc", "ose", "ose64"];

const FORBIDDEN_ROOTS: &[&str] = &[
    "c:\\",
    "c:\\windows",
    "c:\\program files",
    "c:\\program files (x86)",
    "c:\\programdata",
    "c:\\users",
];

const START_MENU_OFFICE_SHORTCUTS: &[&str] = &[
    "Word.lnk",
    "Excel.lnk",
    "PowerPoint.lnk",
    "Outlook.lnk",
    "Outlook (classic).lnk",
    "OneNote.lnk",
    "Access.lnk",
    "Publisher.lnk",
    "Visio.lnk",
    "Project.lnk",
];

const C2R_PRODUCT_ID_PREFIXES: &[&str] = &[
    "o365",
    "proplus",
    "standard",
    "professional",
    "homebusiness",
    "homestudent",
    "home2024",
    "personal",
    "mondo",
    "visiopro",
    "visiostd",
    "projectpro",
    "projectstd",
    "access",
    "excel",
    "onenote",
    "outlook",
    "powerpoint",
    "publisher",
    "skypeforbusiness",
    "word",
];

const M365_PROPLUS_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "OneDrive",
    "Groove",
    "Lync",
    "Teams",
    "OutlookForWindows",
    "M365Companion",
];

const M365_HOME_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "OneDrive",
    "OutlookForWindows",
    "M365Companion",
];

const M365_BASIC_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "OneNote",
    "OneDrive",
    "M365Companion",
];

const OFFICE_2024_PROPLUS_VL_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "OneDrive",
    "Lync",
];

const OFFICE_2024_PROPLUS_RETAIL_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "OneDrive",
];

const OFFICE_2024_STANDARD_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "OneDrive",
];

const OFFICE_2024_HOME_APPS: &[&str] = &["Word", "Excel", "PowerPoint", "OneNote", "OneDrive"];

const OFFICE_2021_PROPLUS_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "OneDrive",
    "Lync",
    "Teams",
];

const OFFICE_2021_STANDARD_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Publisher",
    "OneDrive",
    "Teams",
];

const OFFICE_2021_HOME_BUSINESS_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "OneDrive",
    "Teams",
];

const OFFICE_2021_HOME_STUDENT_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "OneNote",
    "OneDrive",
    "Teams",
];

const OFFICE_2019_PROPLUS_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "OneDrive",
    "Groove",
    "Lync",
];

const OFFICE_2019_STANDARD_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Publisher",
    "OneDrive",
    "Groove",
];

const OFFICE_2019_PROF_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "OneDrive",
];

const OFFICE_2019_HOME_BUSINESS_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "OneDrive",
];

const OFFICE_2019_HOME_STUDENT_APPS: &[&str] =
    &["Word", "Excel", "PowerPoint", "OneNote", "OneDrive"];

const MONDO_APPS: &[&str] = &[
    "Word",
    "Excel",
    "PowerPoint",
    "Outlook",
    "OneNote",
    "Access",
    "Publisher",
    "Visio",
    "Project",
    "OneDrive",
    "Groove",
    "Lync",
];

const VISIO_MODERN_APPS: &[&str] = &["OneDrive"];
const VISIO_LEGACY_APPS: &[&str] = &["Groove", "OneDrive"];
const NO_EXCLUDABLE_APPS: &[&str] = &[];

/// Full Office C2R Product Catalog modeled on Microsoft ODT and YerongAI/Office-Tool docs.
pub const OFFICE_C2R_PRODUCTS: &[OfficeProductDef] = &[
    // ---- Microsoft 365 ----
    OfficeProductDef {
        product_id: "O365ProPlusRetail",
        display_name: "Microsoft 365 Apps for Enterprise",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "O365BusinessRetail",
        display_name: "Microsoft 365 Apps for Business",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "O365HomePremRetail",
        display_name: "Microsoft 365 (Family & Personal)",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_HOME_APPS,
    },
    OfficeProductDef {
        product_id: "O365SmallBusPremRetail",
        display_name: "Microsoft 365 Small Business Premium",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "O365AppsBasicRetail",
        display_name: "Microsoft 365 Apps Basic",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_BASIC_APPS,
    },
    OfficeProductDef {
        product_id: "O365EduCloudRetail",
        display_name: "Microsoft 365 Education",
        family: OfficeProductFamily::Microsoft365,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: M365_BASIC_APPS,
    },
    // ---- Office 2024 ----
    OfficeProductDef {
        product_id: "ProPlus2024Volume",
        display_name: "Office LTSC Professional Plus 2024 (VL)",
        family: OfficeProductFamily::Office2024,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: OFFICE_2024_PROPLUS_VL_APPS,
    },
    OfficeProductDef {
        product_id: "Standard2024Volume",
        display_name: "Office LTSC Standard 2024 (VL)",
        family: OfficeProductFamily::Office2024,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: OFFICE_2024_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "ProPlus2024Retail",
        display_name: "Office Professional Plus 2024 (Retail)",
        family: OfficeProductFamily::Office2024,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2024_PROPLUS_RETAIL_APPS,
    },
    OfficeProductDef {
        product_id: "HomeBusiness2024Retail",
        display_name: "Office Home & Business 2024 (Retail)",
        family: OfficeProductFamily::Office2024,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2024_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "Home2024Retail",
        display_name: "Office Home 2024 (Retail)",
        family: OfficeProductFamily::Office2024,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2024_HOME_APPS,
    },
    // ---- Office 2021 ----
    OfficeProductDef {
        product_id: "ProPlus2021Volume",
        display_name: "Office LTSC Professional Plus 2021 (VL)",
        family: OfficeProductFamily::Office2021,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: OFFICE_2021_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "Standard2021Volume",
        display_name: "Office LTSC Standard 2021 (VL)",
        family: OfficeProductFamily::Office2021,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: OFFICE_2021_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "ProPlusSPLA2021Volume",
        display_name: "Office LTSC Pro Plus 2021 SPLA (VL)",
        family: OfficeProductFamily::Office2021,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: OFFICE_2019_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "ProPlus2021Retail",
        display_name: "Office Professional Plus 2021 (Retail)",
        family: OfficeProductFamily::Office2021,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2021_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "Standard2021Retail",
        display_name: "Office Standard 2021 (Retail)",
        family: OfficeProductFamily::Office2021,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2021_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "Professional2021Retail",
        display_name: "Office Professional 2021 (Retail)",
        family: OfficeProductFamily::Office2021,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2021_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "HomeBusiness2021Retail",
        display_name: "Office Home & Business 2021 (Retail)",
        family: OfficeProductFamily::Office2021,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2021_HOME_BUSINESS_APPS,
    },
    OfficeProductDef {
        product_id: "HomeStudent2021Retail",
        display_name: "Office Home & Student 2021 (Retail)",
        family: OfficeProductFamily::Office2021,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2021_HOME_STUDENT_APPS,
    },
    // ---- Office 2019 ----
    OfficeProductDef {
        product_id: "ProPlus2019Volume",
        display_name: "Office Professional Plus 2019 (VL)",
        family: OfficeProductFamily::Office2019,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2019),
        included_apps: OFFICE_2019_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "Standard2019Volume",
        display_name: "Office Standard 2019 (VL)",
        family: OfficeProductFamily::Office2019,
        is_volume: true,
        is_addon: false,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2019),
        included_apps: OFFICE_2019_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "ProPlus2019Retail",
        display_name: "Office Professional Plus 2019 (Retail)",
        family: OfficeProductFamily::Office2019,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "Standard2019Retail",
        display_name: "Office Standard 2019 (Retail)",
        family: OfficeProductFamily::Office2019,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "Professional2019Retail",
        display_name: "Office Professional 2019 (Retail)",
        family: OfficeProductFamily::Office2019,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_PROF_APPS,
    },
    OfficeProductDef {
        product_id: "HomeBusiness2019Retail",
        display_name: "Office Home & Business 2019 (Retail)",
        family: OfficeProductFamily::Office2019,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_HOME_BUSINESS_APPS,
    },
    OfficeProductDef {
        product_id: "HomeStudent2019Retail",
        display_name: "Office Home & Student 2019 (Retail)",
        family: OfficeProductFamily::Office2019,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_HOME_STUDENT_APPS,
    },
    // ---- Office 2016 ----
    OfficeProductDef {
        product_id: "ProPlusVolume",
        display_name: "Office Professional Plus 2016 (VL)",
        family: OfficeProductFamily::Office2016,
        is_volume: true,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "StandardVolume",
        display_name: "Office Standard 2016 (VL)",
        family: OfficeProductFamily::Office2016,
        is_volume: true,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "ProPlusRetail",
        display_name: "Office Professional Plus 2016 (Retail)",
        family: OfficeProductFamily::Office2016,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_PROPLUS_APPS,
    },
    OfficeProductDef {
        product_id: "StandardRetail",
        display_name: "Office Standard 2016 (Retail)",
        family: OfficeProductFamily::Office2016,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_STANDARD_APPS,
    },
    OfficeProductDef {
        product_id: "HomeBusinessRetail",
        display_name: "Office Home & Business 2016 (Retail)",
        family: OfficeProductFamily::Office2016,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_HOME_BUSINESS_APPS,
    },
    OfficeProductDef {
        product_id: "HomeStudentRetail",
        display_name: "Office Home & Student 2016 (Retail)",
        family: OfficeProductFamily::Office2016,
        is_volume: false,
        is_addon: false,
        required_channel: None,
        included_apps: OFFICE_2019_HOME_STUDENT_APPS,
    },
    OfficeProductDef {
        product_id: "MondoVolume",
        display_name: "Office Mondo 2016 (VL)",
        family: OfficeProductFamily::Office2016,
        is_volume: true,
        is_addon: false,
        required_channel: None,
        included_apps: MONDO_APPS,
    },
    // ---- Visio (Coexisting Add-ons) ----
    OfficeProductDef {
        product_id: "VisioPro2024Volume",
        display_name: "Visio LTSC Professional 2024 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioStd2024Volume",
        display_name: "Visio LTSC Standard 2024 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioPro2024Retail",
        display_name: "Visio Professional 2024 (Retail)",
        family: OfficeProductFamily::Visio,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioPro2021Volume",
        display_name: "Visio LTSC Professional 2021 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioStd2021Volume",
        display_name: "Visio LTSC Standard 2021 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioPro2021Retail",
        display_name: "Visio Professional 2021 (Retail)",
        family: OfficeProductFamily::Visio,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: VISIO_MODERN_APPS,
    },
    OfficeProductDef {
        product_id: "VisioPro2019Volume",
        display_name: "Visio Professional 2019 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2019),
        included_apps: VISIO_LEGACY_APPS,
    },
    OfficeProductDef {
        product_id: "VisioPro2019Retail",
        display_name: "Visio Professional 2019 (Retail)",
        family: OfficeProductFamily::Visio,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: VISIO_LEGACY_APPS,
    },
    OfficeProductDef {
        product_id: "VisioProVolume",
        display_name: "Visio Professional 2016 (VL)",
        family: OfficeProductFamily::Visio,
        is_volume: true,
        is_addon: true,
        required_channel: None,
        included_apps: VISIO_LEGACY_APPS,
    },
    // ---- Project (Coexisting Add-ons) ----
    OfficeProductDef {
        product_id: "ProjectPro2024Volume",
        display_name: "Project Professional 2024 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectStd2024Volume",
        display_name: "Project Standard 2024 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2024),
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectPro2024Retail",
        display_name: "Project Professional 2024 (Retail)",
        family: OfficeProductFamily::Project,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectPro2021Volume",
        display_name: "Project Professional 2021 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectStd2021Volume",
        display_name: "Project Standard 2021 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2021),
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectPro2021Retail",
        display_name: "Project Professional 2021 (Retail)",
        family: OfficeProductFamily::Project,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectPro2019Volume",
        display_name: "Project Professional 2019 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: Some(OfficeUpdateChannel::PerpetualVL2019),
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectPro2019Retail",
        display_name: "Project Professional 2019 (Retail)",
        family: OfficeProductFamily::Project,
        is_volume: false,
        is_addon: true,
        required_channel: None,
        included_apps: NO_EXCLUDABLE_APPS,
    },
    OfficeProductDef {
        product_id: "ProjectProVolume",
        display_name: "Project Professional 2016 (VL)",
        family: OfficeProductFamily::Project,
        is_volume: true,
        is_addon: true,
        required_channel: None,
        included_apps: NO_EXCLUDABLE_APPS,
    },
];

pub fn find_office_product(product_id: &str) -> Option<&'static OfficeProductDef> {
    let trimmed = product_id.trim();
    OFFICE_C2R_PRODUCTS
        .iter()
        .find(|p| p.product_id.eq_ignore_ascii_case(trimmed))
}

pub fn office_app_display_name(app_id: &str) -> &'static str {
    match app_id {
        "Word" => "Word",
        "Excel" => "Excel",
        "PowerPoint" => "PowerPoint",
        "Outlook" => "Outlook (Classic)",
        "OneNote" => "OneNote",
        "Access" => "Access",
        "Publisher" => "Publisher",
        "OneDrive" => "OneDrive",
        "Groove" => "OneDrive for Business",
        "Lync" => "Skype for Business",
        "Teams" => "Microsoft Teams",
        "OutlookForWindows" => "Outlook (New)",
        "M365Companion" => "M365 Companion",
        "Visio" => "Visio",
        "Project" => "Project",
        _ => "Office App",
    }
}

struct TempDirGuard {
    fs: Arc<dyn FileSystemService>,
    path: String,
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.fs.dir_exists(&self.path) {
            let _ = self.fs.delete_dir(&self.path, true);
        }
    }
}

/// Official Microsoft Office Click-to-Run (ODT) Deployment and 2-Stage Clean Uninstall Engine.
pub struct OfficeC2rService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    resource_guard: Arc<ResourceGuard>,
    network: Arc<dyn NetworkService>,
    wmi: Option<Arc<dyn WmiService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl OfficeC2rService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        resource_guard: Arc<ResourceGuard>,
        network: Arc<dyn NetworkService>,
        wmi: Option<Arc<dyn WmiService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            lock_guard,
            resource_guard,
            network,
            wmi,
            logger,
        }
    }

    /// Detects currently installed Office Click-to-Run suites, legacy MSI suites, and Store AppX stubs.
    pub fn detect_installed_office(&self) -> OfficeC2rInventory {
        let mut inv = OfficeC2rInventory::default();

        let c2r_cfg = r"HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Configuration";
        let c2r_inv = r"HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Inventory\Office\16.0";

        let raw_products = self
            .registry
            .get_string(c2r_inv, "OfficeProductReleaseIds")
            .or_else(|| self.registry.get_string(c2r_cfg, "ProductReleaseIds"));

        if let Some(ids) = raw_products {
            for part in ids.split([',', ';']) {
                let id = part.trim();
                if !id.is_empty()
                    && !inv
                        .installed_products
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(id))
                {
                    inv.installed_products.push(id.to_string());
                }
            }
        }

        inv.version = self
            .registry
            .get_string(c2r_inv, "OfficePackageVersion")
            .or_else(|| self.registry.get_string(c2r_cfg, "VersionToReport"))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        inv.architecture = self
            .registry
            .get_string(c2r_cfg, "Platform")
            .and_then(|p| OfficeArchitecture::from_platform(&p));

        let raw_cdn = self
            .registry
            .get_string(c2r_cfg, "UpdateChannel")
            .or_else(|| self.registry.get_string(c2r_cfg, "CDNBaseUrl"));
        if let Some(cdn) = raw_cdn
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            inv.channel = OfficeUpdateChannel::from_cdn_url(&cdn)
                .or_else(|| OfficeUpdateChannel::from_channel_id(&cdn));
            inv.channel_raw = Some(cdn);
        }

        let mut langs = Vec::new();
        if let Some(primary_lang) = self
            .registry
            .get_string(c2r_cfg, "ClientCulture")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            langs.push(primary_lang);
        }
        // Check installed language culture keys (e.g., O365ProPlusRetail.MediaType / Culture values)
        for val_name in self.registry.value_names(c2r_cfg) {
            if val_name.to_ascii_lowercase().ends_with(".excludedapps") {
                continue;
            }
            if val_name.to_ascii_lowercase().ends_with(".emailaddress") {
                continue;
            }
            if val_name.to_ascii_lowercase().ends_with(".culture")
                && let Some(c) = self.registry.get_string(c2r_cfg, &val_name)
            {
                for part in c.split([',', ';']) {
                    let lc = part.trim();
                    if !lc.is_empty() && !langs.iter().any(|x| x.eq_ignore_ascii_case(lc)) {
                        langs.push(lc.to_string());
                    }
                }
            }
        }
        inv.languages = langs;

        let c2r_exe_64 = format!(
            "{}\\Common Files\\Microsoft Shared\\ClickToRun\\OfficeClickToRun.exe",
            self.program_files()
        );
        let c2r_exe_86 = format!(
            "{}\\Common Files\\Microsoft Shared\\ClickToRun\\OfficeClickToRun.exe",
            self.program_files_x86()
        );
        inv.click_to_run_present = !inv.installed_products.is_empty()
            || self.registry.key_exists(c2r_cfg)
            || self.fs.file_exists(&c2r_exe_64)
            || self.fs.file_exists(&c2r_exe_86);

        // Detect legacy MSI Office suites via Uninstall registry
        for root in [
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ] {
            for sub in self.registry.sub_key_names(root) {
                let key = format!("{root}\\{sub}");
                let Some(display) = self.registry.get_string(&key, "DisplayName") else {
                    continue;
                };
                let uninstall = self
                    .registry
                    .get_string(&key, "UninstallString")
                    .unwrap_or_default();
                let publisher = self
                    .registry
                    .get_string(&key, "Publisher")
                    .unwrap_or_default();
                let low_u = uninstall.to_ascii_lowercase();
                if low_u.contains("officeclicktorun.exe") {
                    continue;
                }
                let is_msi = low_u.contains("msiexec")
                    || self.registry.get_u32(&key, "WindowsInstaller") == Some(1);
                if is_msi
                    && is_microsoft_office_display_name(&display, &publisher)
                    && !inv
                        .msi_products
                        .iter()
                        .any(|m| m.eq_ignore_ascii_case(&display))
                {
                    inv.msi_products.push(display);
                }
            }
        }

        inv
    }

    /// Async inventory scan adding Microsoft Store AppX Office stub detection.
    pub async fn detect_installed_office_full(&self, ct: &CancellationToken) -> OfficeC2rInventory {
        let mut inv = self.detect_installed_office();
        if ct.is_cancelled() {
            return inv;
        }
        let ps_cmd = concat!(
            "-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ",
            "\"$pkgs = Get-AppxPackage -AllUsers -ErrorAction SilentlyContinue; ",
            "if (-not $pkgs) { $pkgs = Get-AppxPackage -ErrorAction SilentlyContinue }; ",
            "$pkgs | Where-Object { ",
            "$_.Name -like 'Microsoft.Office.Desktop*' -or $_.Name -like 'Microsoft.MicrosoftOfficeHub*' ",
            "} | Select-Object -ExpandProperty Name\""
        );
        if let Ok(res) = self
            .runner
            .run_async(
                "powershell.exe",
                ps_cmd,
                None,
                Duration::from_secs(12),
                ct.clone(),
            )
            .await
            && res.exit_code == 0
        {
            for line in res.stdout.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty()
                    && (trimmed.starts_with("Microsoft.Office.Desktop")
                        || trimmed.starts_with("Microsoft.MicrosoftOfficeHub"))
                    && !inv
                        .store_appx_packages
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(trimmed))
                {
                    inv.store_appx_packages.push(trimmed.to_string());
                }
            }
        }
        inv
    }

    /// Validates an `OfficeInstallConfig` against Office C2R coexistence, channel, bitness, and path rules.
    pub fn validate_config(
        &self,
        config: &OfficeInstallConfig,
        inventory: &OfficeC2rInventory,
    ) -> Vec<OfficeValidationIssue> {
        let mut issues = Vec::new();

        let primary = find_office_product(&config.primary_product_id);
        if primary.is_none() {
            issues.push(OfficeValidationIssue {
                severity: OfficeValidationSeverity::Error,
                message: format!(
                    "Unknown Office Product ID '{}'. Select a valid product.",
                    config.primary_product_id
                ),
            });
        }

        if config.languages.is_empty() {
            issues.push(OfficeValidationIssue {
                severity: OfficeValidationSeverity::Error,
                message: "Select at least one language (e.g., en-us, vi-vn, or MatchOS).".into(),
            });
        }

        // Required channel check for primary and addons
        if let Some(p) = primary {
            if let Some(req) = p.required_channel {
                if config.channel != req {
                    issues.push(OfficeValidationIssue {
                        severity: OfficeValidationSeverity::Error,
                        message: format!(
                            "{} requires update channel '{}' (selected: '{}').",
                            p.display_name,
                            req.channel_id(),
                            config.channel.channel_id()
                        ),
                    });
                }
            } else if config.channel.is_perpetual() && !p.is_volume {
                issues.push(OfficeValidationIssue {
                    severity: OfficeValidationSeverity::Error,
                    message: format!(
                        "{} is a Retail/M365 suite and cannot use perpetual volume channel '{}'.",
                        p.display_name,
                        config.channel.channel_id()
                    ),
                });
            }

            // Ensure at least one core app remains enabled if product exposes excludable apps
            if !p.included_apps.is_empty() {
                let remaining = p
                    .included_apps
                    .iter()
                    .filter(|app| {
                        !config
                            .excluded_apps
                            .iter()
                            .any(|ex| ex.eq_ignore_ascii_case(app))
                    })
                    .count();
                if remaining == 0 {
                    issues.push(OfficeValidationIssue {
                        severity: OfficeValidationSeverity::Error,
                        message: "Cannot exclude every application in the selected suite.".into(),
                    });
                }
            }
        }

        // Addon validation (Visio / Project channel compatibility)
        let mut seen_addons = HashSet::new();
        for addon_id in &config.addon_product_ids {
            let low = addon_id.to_ascii_lowercase();
            if !seen_addons.insert(low) {
                continue;
            }
            if let Some(addon) = find_office_product(addon_id) {
                if !addon.is_addon {
                    issues.push(OfficeValidationIssue {
                        severity: OfficeValidationSeverity::Error,
                        message: format!(
                            "{} is a full Office suite and cannot be combined as an add-on.",
                            addon.display_name
                        ),
                    });
                }
                if let Some(req) = addon.required_channel
                    && config.channel != req
                {
                    issues.push(OfficeValidationIssue {
                        severity: OfficeValidationSeverity::Warning,
                        message: format!(
                            "{} normally pairs with '{}' channel; cross-channel deployment may fail unless Retail/M365 compatible.",
                            addon.display_name,
                            req.channel_id()
                        ),
                    });
                }
            } else {
                issues.push(OfficeValidationIssue {
                    severity: OfficeValidationSeverity::Error,
                    message: format!("Unknown add-on Product ID '{addon_id}'."),
                });
            }
        }

        // Check coexistence against currently installed C2R products
        if let Some(inst_arch) = inventory.architecture
            && inst_arch != config.architecture
            && !config.migrate_arch
        {
            issues.push(OfficeValidationIssue {
                severity: OfficeValidationSeverity::Error,
                message: format!(
                    "Installed Office is {} while target is {}. Enable 'Migrate Arch' or run Clean Uninstall first.",
                    inst_arch.display_name(),
                    config.architecture.display_name()
                ),
            });
        }

        if let Some(p) = primary {
            for installed_id in &inventory.installed_products {
                if installed_id.eq_ignore_ascii_case(p.product_id) {
                    continue;
                }
                if let Some(inst_def) = find_office_product(installed_id)
                    && !inst_def.is_addon
                    && (inst_def.is_volume != p.is_volume
                        || inst_def.required_channel != p.required_channel
                        || inst_def.family != p.family)
                {
                    issues.push(OfficeValidationIssue {
                        severity: OfficeValidationSeverity::Warning,
                        message: format!(
                            "Existing '{}' may conflict with '{}'. Recommend running Clean Uninstall before deploying.",
                            inst_def.display_name, p.display_name
                        ),
                    });
                }
            }
        }

        if let Some(src) = config
            .local_source_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !self.fs.dir_exists(src)
        {
            issues.push(OfficeValidationIssue {
                severity: OfficeValidationSeverity::Error,
                message: format!("Local source directory '{src}' does not exist."),
            });
        }

        issues
    }

    /// Generates an escaped, deterministic Microsoft ODT `configuration.xml` for C2R deployment.
    pub fn generate_configuration_xml(&self, config: &OfficeInstallConfig) -> String {
        let mut xml = String::with_capacity(1024);
        xml.push_str("<Configuration>\n");

        xml.push_str(&format!(
            "  <Add OfficeClientEdition=\"{}\" Channel=\"{}\"",
            config.architecture.odt_edition(),
            xml_escape(config.channel.channel_id())
        ));
        if let Some(src) = config
            .local_source_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            xml.push_str(&format!(" SourcePath=\"{}\"", xml_escape(src)));
        }
        if config.allow_cdn_fallback {
            xml.push_str(" AllowCdnFallback=\"TRUE\"");
        }
        if config.migrate_arch {
            xml.push_str(" MigrateArch=\"TRUE\"");
        }
        xml.push_str(">\n");

        let mut products = vec![config.primary_product_id.as_str()];
        for addon in &config.addon_product_ids {
            if !products.iter().any(|p| p.eq_ignore_ascii_case(addon)) {
                products.push(addon.as_str());
            }
        }

        for prod_id in products {
            xml.push_str(&format!(
                "    <Product ID=\"{}\">\n",
                xml_escape(prod_id.trim())
            ));
            for lang in &config.languages {
                let l = lang.trim();
                if !l.is_empty() {
                    xml.push_str(&format!("      <Language ID=\"{}\" />\n", xml_escape(l)));
                }
            }
            if let Some(def) = find_office_product(prod_id) {
                for &app in def.included_apps {
                    if config
                        .excluded_apps
                        .iter()
                        .any(|ex| ex.eq_ignore_ascii_case(app))
                    {
                        xml.push_str(&format!(
                            "      <ExcludeApp ID=\"{}\" />\n",
                            xml_escape(app)
                        ));
                    }
                }
            }
            xml.push_str("    </Product>\n");
        }

        xml.push_str("  </Add>\n");

        if config.remove_msi {
            xml.push_str("  <RemoveMSI />\n");
        }

        xml.push_str(&format!(
            "  <Updates Enabled=\"{}\" />\n",
            if config.auto_updates { "TRUE" } else { "FALSE" }
        ));
        xml.push_str(&format!(
            "  <Display Level=\"{}\" AcceptEULA=\"TRUE\" />\n",
            if config.silent_display {
                "None"
            } else {
                "Full"
            }
        ));
        xml.push_str("  <Property Name=\"FORCEAPPSHUTDOWN\" Value=\"TRUE\" />\n");
        xml.push_str("</Configuration>\n");
        xml
    }

    /// Generates an ODT `uninstall.xml` removing all Click-to-Run products and optionally legacy MSI suites.
    pub fn generate_uninstall_xml(&self, remove_msi: bool) -> String {
        let mut xml = String::with_capacity(256);
        xml.push_str("<Configuration>\n");
        xml.push_str("  <Remove All=\"TRUE\" />\n");
        if remove_msi {
            xml.push_str("  <RemoveMSI />\n");
        }
        xml.push_str("  <Display Level=\"None\" AcceptEULA=\"TRUE\" />\n");
        xml.push_str("  <Property Name=\"FORCEAPPSHUTDOWN\" Value=\"TRUE\" />\n");
        xml.push_str("</Configuration>\n");
        xml
    }

    /// Deploys Office C2R using official Microsoft ODT `setup.exe` with RAII temp cleanup,
    /// `1.2x` disk headroom validation, and `JobObject`-backed execution.
    pub async fn deploy_office(
        &self,
        config: &OfficeInstallConfig,
        ct: &CancellationToken,
    ) -> Result<OfficeDeployResult> {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }

        let inventory = self.detect_installed_office();
        let issues = self.validate_config(config, &inventory);
        let errors: Vec<String> = issues
            .iter()
            .filter(|i| i.severity == OfficeValidationSeverity::Error)
            .map(|i| i.message.clone())
            .collect();
        if !errors.is_empty() {
            return Err(ToolyError::Validation(errors.join(" | ")));
        }

        // Enforce 1.2x free disk space headroom on system drive before streaming Office payload
        let system_drive = self.program_files().chars().take(3).collect::<String>();
        let drive_target = if system_drive.len() == 3 && system_drive.ends_with(":\\") {
            system_drive
        } else {
            r"C:\".to_string()
        };
        self.resource_guard.validate_disk_space(
            &drive_target,
            ESTIMATED_OFFICE_INSTALL_BYTES,
            DEFAULT_HEADROOM_MULTIPLIER,
        )?;

        let xml = self.generate_configuration_xml(config);

        if let Some(l) = &self.logger {
            l.info(
                "OfficeC2R",
                format!(
                    "Preparing Office C2R deployment: {} ({}, {}, langs={})",
                    config.primary_product_id,
                    config.architecture.platform_tag(),
                    config.channel.channel_id(),
                    config.languages.join(",")
                ),
            );
        }

        let work_dir = format!(
            "{}\\tooly_odt_{}",
            self.fs.temp_dir().trim_end_matches(['\\', '/']),
            Uuid::new_v4().simple()
        );
        self.fs.create_dir_all(&work_dir)?;
        let cleanup_guard = TempDirGuard {
            fs: Arc::clone(&self.fs),
            path: work_dir.clone(),
        };

        let setup_exe = self.acquire_odt_setup(&work_dir, ct).await?;
        let xml_path = format!("{work_dir}\\configuration.xml");
        self.fs.write_string(&xml_path, &xml)?;

        // Close running Office apps before deployment (do not auto-restart during install)
        let _ = self
            .lock_guard
            .ensure_processes_closed(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(5)), true, ct)
            .await;

        let mut method_used = "ODT /configure".to_string();

        // Optional Download-First mode: stream full payload into work_dir before installing
        if config.download_first
            && config
                .local_source_path
                .as_deref()
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            if let Some(l) = &self.logger {
                l.info(
                    "OfficeC2R",
                    "Downloading Office installation payload first (setup.exe /download)...",
                );
            }
            let dl_res = self
                .runner
                .run_async(
                    &setup_exe,
                    &format!("/download \"{xml_path}\""),
                    Some(&work_dir),
                    ODT_DEPLOY_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            if dl_res.timed_out {
                drop(cleanup_guard);
                return Ok(OfficeDeployResult {
                    success: false,
                    exit_code: dl_res.exit_code,
                    method_used: "ODT /download".into(),
                    xml_generated: xml,
                    temp_cleaned_up: !self.fs.dir_exists(&work_dir),
                    shortcuts_created: 0,
                    message: "Office download timed out before installation.".into(),
                });
            }
            if dl_res.exit_code != 0 {
                let diag = describe_odt_exit_code(dl_res.exit_code);
                drop(cleanup_guard);
                return Ok(OfficeDeployResult {
                    success: false,
                    exit_code: dl_res.exit_code,
                    method_used: "ODT /download".into(),
                    xml_generated: xml,
                    temp_cleaned_up: !self.fs.dir_exists(&work_dir),
                    shortcuts_created: 0,
                    message: format!("Office download failed (exit {}): {diag}", dl_res.exit_code),
                });
            }
            method_used = "ODT /download + /configure".to_string();
        }

        if let Some(l) = &self.logger {
            l.info(
                "OfficeC2R",
                "Executing Microsoft ODT setup.exe /configure...",
            );
        }

        let exec = self
            .runner
            .run_async(
                &setup_exe,
                &format!("/configure \"{xml_path}\""),
                Some(&work_dir),
                ODT_DEPLOY_TIMEOUT,
                ct.clone(),
            )
            .await?;

        drop(cleanup_guard);
        let temp_cleaned = !self.fs.dir_exists(&work_dir);

        if exec.timed_out {
            return Ok(OfficeDeployResult {
                success: false,
                exit_code: exec.exit_code,
                method_used,
                xml_generated: xml,
                temp_cleaned_up: temp_cleaned,
                shortcuts_created: 0,
                message: "Office C2R installation timed out.".into(),
            });
        }

        let ok = exec.exit_code == 0 || exec.exit_code == 3010;
        let shortcuts_created = if ok && config.create_shortcuts {
            self.create_office_desktop_shortcuts(config)
        } else {
            0
        };

        let msg = if exec.exit_code == 0 {
            format!(
                "Installed {} ({}, {}){}.",
                config.primary_product_id,
                config.architecture.platform_tag(),
                config.channel.channel_id(),
                if shortcuts_created > 0 {
                    format!(" + {shortcuts_created} desktop shortcut(s)")
                } else {
                    String::new()
                }
            )
        } else if exec.exit_code == 3010 {
            format!(
                "Installed {} (reboot required to complete setup).",
                config.primary_product_id
            )
        } else {
            format!(
                "Office C2R setup exited with code {}: {}",
                exec.exit_code,
                describe_odt_exit_code(exec.exit_code)
            )
        };

        if let Some(l) = &self.logger {
            if ok {
                l.success("OfficeC2R", &msg);
            } else {
                l.error("OfficeC2R", &msg);
            }
        }

        Ok(OfficeDeployResult {
            success: ok,
            exit_code: exec.exit_code,
            method_used,
            xml_generated: xml,
            temp_cleaned_up: temp_cleaned,
            shortcuts_created,
            message: msg,
        })
    }

    /// 2-Stage Clean Office Uninstaller:
    /// - Stage 1 (unless `force_scrub_only`): Graceful ODT `<Remove All="TRUE" />` (+ optional `<RemoveMSI />`)
    /// - Stage 2: Upgraded Deep Residual Scrubber (24 processes, services, child tasks, 64/32-bit registry +
    ///   ghost uninstall entries with atomic `.reg` backups, Store AppX stubs, Office-only SPP/vNext licenses,
    ///   and guarded Office program/cache folders while preserving Outlook `.pst`/`.ost` and documents).
    pub async fn clean_uninstall_office(
        &self,
        options: &OfficeCleanUninstallOptions,
        ct: &CancellationToken,
    ) -> Result<OfficeCleanUninstallResult> {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }

        if let Some(l) = &self.logger {
            l.warn(
                "OfficeC2R",
                format!(
                    "Starting Clean Office Uninstall (force_only={}, remove_msi={}, appx={}, clear_licenses={}, reset_settings={})...",
                    options.force_scrub_only,
                    options.remove_msi,
                    options.remove_store_appx,
                    options.clear_activation_licenses,
                    options.reset_identity_and_user_settings
                ),
            );
        }

        let mut odt_attempted = false;
        let mut odt_succeeded = false;
        let mut stage1_terminated = 0usize;

        // Stage 1: Graceful ODT Uninstall (unregisters AppV, COM, MSI, shell hooks cleanly)
        if !options.force_scrub_only {
            let work_dir = format!(
                "{}\\tooly_odt_rm_{}",
                self.fs.temp_dir().trim_end_matches(['\\', '/']),
                Uuid::new_v4().simple()
            );
            if self.fs.create_dir_all(&work_dir).is_ok() {
                let _cleanup_guard = TempDirGuard {
                    fs: Arc::clone(&self.fs),
                    path: work_dir.clone(),
                };
                match self.acquire_odt_setup(&work_dir, ct).await {
                    Ok(setup_exe) => {
                        odt_attempted = true;
                        let xml_path = format!("{work_dir}\\uninstall.xml");
                        let xml = self.generate_uninstall_xml(options.remove_msi);
                        if self.fs.write_string(&xml_path, &xml).is_ok() {
                            if let Some(l) = &self.logger {
                                l.info(
                                    "OfficeC2R",
                                    "Stage 1: Running graceful ODT uninstall (Remove All + RemoveMSI)...",
                                );
                            }
                            for &name in OFFICE_PROCESS_NAMES {
                                if self.runner.is_process_running(name) {
                                    let _ = self.runner.stop_process(
                                        name,
                                        Duration::from_secs(5),
                                        true,
                                    );
                                    stage1_terminated += 1;
                                }
                            }
                            let _ = self
                                .lock_guard
                                .ensure_processes_closed(
                                    OFFICE_PROCESS_NAMES,
                                    Some(Duration::from_secs(3)),
                                    true,
                                    ct,
                                )
                                .await;
                            match self
                                .runner
                                .run_async(
                                    &setup_exe,
                                    &format!("/configure \"{xml_path}\""),
                                    Some(&work_dir),
                                    ODT_UNINSTALL_TIMEOUT,
                                    ct.clone(),
                                )
                                .await
                            {
                                Ok(res) if res.exit_code == 0 || res.exit_code == 3010 => {
                                    odt_succeeded = true;
                                    if let Some(l) = &self.logger {
                                        l.success(
                                            "OfficeC2R",
                                            "Stage 1 graceful ODT uninstall succeeded; proceeding to residual sweep.",
                                        );
                                    }
                                }
                                Ok(res) => {
                                    if let Some(l) = &self.logger {
                                        l.warn(
                                            "OfficeC2R",
                                            format!(
                                                "Stage 1 ODT uninstall returned exit {} ({}); continuing with Stage 2 deep scrubber.",
                                                res.exit_code,
                                                describe_odt_exit_code(res.exit_code)
                                            ),
                                        );
                                    }
                                }
                                Err(ToolyError::Cancelled) => return Err(ToolyError::Cancelled),
                                Err(err) => {
                                    if let Some(l) = &self.logger {
                                        l.warn(
                                            "OfficeC2R",
                                            format!(
                                                "Stage 1 ODT uninstall errored ({err}); continuing with Stage 2 deep scrubber."
                                            ),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    Err(ToolyError::Cancelled) => return Err(ToolyError::Cancelled),
                    Err(err) => {
                        if let Some(l) = &self.logger {
                            l.warn(
                                "OfficeC2R",
                                format!(
                                    "Could not acquire ODT for Stage 1 ({err}); falling back to Stage 2 deep scrubber."
                                ),
                            );
                        }
                    }
                }
            }
        }

        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }

        // Stage 2: Upgraded Deep Residual Scrubber
        let mut result = run_deep_office_scrubber(
            &self.runner,
            &self.fs,
            &self.registry,
            &self.atomic_registry,
            &self.lock_guard,
            self.wmi.as_ref(),
            self.logger.as_ref(),
            options,
            ct,
        )
        .await;

        result.odt_uninstall_attempted = odt_attempted;
        result.odt_uninstall_succeeded = odt_succeeded;
        result.processes_terminated += stage1_terminated;
        result.message = format!(
            "Clean Office Uninstall complete (ODT={}, procs={}, svcs={}, tasks={}, reg={}, uninstall_keys={}, appx={}, licenses={}, artifacts={}).",
            if !odt_attempted {
                "skipped"
            } else if odt_succeeded {
                "ok"
            } else {
                "fallback"
            },
            result.processes_terminated,
            result.services_cleaned,
            result.tasks_removed,
            result.registry_cleaned,
            result.uninstall_entries_removed,
            result.store_appx_removed,
            result.licenses_cleared,
            result.files_deleted
        );

        if let Some(l) = &self.logger {
            if result.success {
                l.success("OfficeC2R", &result.message);
            } else {
                l.error("OfficeC2R", &result.message);
            }
        }

        Ok(result)
    }

    async fn acquire_odt_setup(&self, work_dir: &str, ct: &CancellationToken) -> Result<String> {
        let setup_path = format!("{work_dir}\\setup.exe");

        // Primary: Direct official Microsoft CDN ODT executable
        if let Some(l) = &self.logger {
            l.info(
                "OfficeC2R",
                "Downloading official Microsoft Office Deployment Tool (setup.exe)...",
            );
        }
        if self
            .network
            .download_file(ODT_CDN_SETUP_URL, &setup_path, ct.clone())
            .await
            .is_ok()
            && self.fs.file_exists(&setup_path)
            && self.fs.file_size(&setup_path).unwrap_or(0) > 0
        {
            return Ok(setup_path);
        }

        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }

        // Fallback: Microsoft Download Center (id=49117) -> self-extracting ODT archive
        if let Some(l) = &self.logger {
            l.warn(
                "OfficeC2R",
                "Direct ODT CDN failed; falling back to Microsoft Download Center (id=49117)...",
            );
        }
        let html = self
            .network
            .download_string(ODT_DOWNLOAD_CENTER_URL, ct.clone())
            .await?;
        let re = Regex::new(
            r#"(?i)https://download\.microsoft\.com/download/[^"'\s<>]*officedeploymenttool[^"'\s<>]*\.exe"#,
        )
        .map_err(|e| ToolyError::Network(e.to_string()))?;
        let Some(m) = re.find(&html) else {
            return Err(ToolyError::Network(
                "Could not locate official Office Deployment Tool link on Microsoft Download Center."
                    .into(),
            ));
        };

        let sfx_path = format!("{work_dir}\\odt_sfx.exe");
        self.network
            .download_file(m.as_str(), &sfx_path, ct.clone())
            .await?;

        let extract = self
            .runner
            .run_async(
                &sfx_path,
                &format!("/extract:\"{work_dir}\" /quiet"),
                Some(work_dir),
                ODT_EXTRACT_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let _ = self.fs.delete_file(&sfx_path);

        if extract.exit_code == 0 && self.fs.file_exists(&setup_path) {
            Ok(setup_path)
        } else {
            Err(ToolyError::Process(format!(
                "Failed to extract setup.exe from ODT package (exit {}).",
                extract.exit_code
            )))
        }
    }

    fn create_office_desktop_shortcuts(&self, config: &OfficeInstallConfig) -> usize {
        let desktop = self
            .fs
            .env_var("USERPROFILE")
            .map(|p| format!("{p}\\Desktop"))
            .unwrap_or_else(|| r"C:\Users\Default\Desktop".into());
        let roots = [
            format!("{}\\Microsoft Office\\root\\Office16", self.program_files()),
            format!(
                "{}\\Microsoft Office\\root\\Office16",
                self.program_files_x86()
            ),
        ];

        let primary_apps = find_office_product(&config.primary_product_id)
            .map(|p| p.included_apps)
            .unwrap_or(&[]);

        let candidates = [
            ("Word", "WINWORD.EXE", "Word.lnk"),
            ("Excel", "EXCEL.EXE", "Excel.lnk"),
            ("PowerPoint", "POWERPNT.EXE", "PowerPoint.lnk"),
            ("Outlook", "OUTLOOK.EXE", "Outlook.lnk"),
        ];

        let mut created = 0usize;
        for (app_id, exe_name, lnk_name) in candidates {
            let included = primary_apps.iter().any(|a| a.eq_ignore_ascii_case(app_id));
            let excluded = config
                .excluded_apps
                .iter()
                .any(|e| e.eq_ignore_ascii_case(app_id));
            if !included || excluded {
                continue;
            }
            if let Some(exe_path) = roots
                .iter()
                .map(|r| format!("{r}\\{exe_name}"))
                .find(|p| self.fs.file_exists(p))
            {
                let lnk_path = format!("{desktop}\\{lnk_name}");
                if self.fs.create_shortcut(&lnk_path, &exe_path, None).is_ok() {
                    created += 1;
                }
            }
        }
        created
    }

    fn program_files(&self) -> String {
        self.fs
            .env_var("PROGRAMFILES")
            .unwrap_or_else(|| r"C:\Program Files".into())
    }

    fn program_files_x86(&self) -> String {
        self.fs
            .env_var("PROGRAMFILES(X86)")
            .unwrap_or_else(|| r"C:\Program Files (x86)".into())
    }
}

/// Shared upgraded deep Office scrubber powering both `Apps -> Office C2R -> Clean Uninstall`
/// and `Fix -> Office & Mail -> Scrub`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_deep_office_scrubber(
    runner: &Arc<dyn ProcessRunner>,
    fs: &Arc<dyn FileSystemService>,
    registry: &Arc<dyn RegistryService>,
    atomic_registry: &Arc<AtomicRegistryService>,
    lock_guard: &Arc<ProcessLockGuard>,
    wmi: Option<&Arc<dyn WmiService>>,
    logger: Option<&Arc<dyn ActivityLogger>>,
    options: &OfficeCleanUninstallOptions,
    ct: &CancellationToken,
) -> OfficeCleanUninstallResult {
    let app_data = fs
        .env_var("APPDATA")
        .unwrap_or_else(|| r"C:\Users\Default\AppData\Roaming".into());
    let local_app_data = fs
        .env_var("LOCALAPPDATA")
        .unwrap_or_else(|| r"C:\Users\Default\AppData\Local".into());
    let program_data = fs
        .env_var("PROGRAMDATA")
        .unwrap_or_else(|| r"C:\ProgramData".into());
    let program_files = fs
        .env_var("PROGRAMFILES")
        .unwrap_or_else(|| r"C:\Program Files".into());
    let program_files_x86 = fs
        .env_var("PROGRAMFILES(X86)")
        .unwrap_or_else(|| r"C:\Program Files (x86)".into());

    // Phase 1: Terminate all 24 Office processes
    let mut terminated = 0usize;
    for &name in OFFICE_PROCESS_NAMES {
        if runner.is_process_running(name) {
            let _ = runner.stop_process(name, Duration::from_secs(5), true);
            terminated += 1;
        }
    }
    let _ = lock_guard
        .ensure_processes_closed(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
        .await;

    // Phase 2: Disable, stop, and delete orphaned Office services (never touches sppsvc)
    let mut services_cleaned = 0usize;
    for &svc in OFFICE_SERVICES {
        let _ = runner
            .run_async(
                "sc.exe",
                &format!("config {svc} start= disabled"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await;
        if let Ok(r) = runner
            .run_async(
                "net.exe",
                &format!("stop {svc} /y"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            && (r.exit_code == 0 || r.exit_code == 2)
        {
            services_cleaned += 1;
        }
        let _ = runner
            .run_async(
                "sc.exe",
                &format!("delete {svc}"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await;
    }

    // Phase 3: Enumerate and delete every child task under \Microsoft\Office before deleting folder
    let mut tasks_removed = 0usize;
    if let Ok(query) = runner
        .run_async(
            "schtasks.exe",
            "/query /fo csv /nh",
            None,
            STD_TIMEOUT,
            ct.clone(),
        )
        .await
        && query.exit_code == 0
    {
        for task_name in parse_office_scheduled_tasks(&query.stdout) {
            if let Ok(del) = runner
                .run_async(
                    "schtasks.exe",
                    &format!("/delete /tn \"{task_name}\" /f"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await
                && del.exit_code == 0
            {
                tasks_removed += 1;
            }
        }
    }
    if let Ok(folder_del) = runner
        .run_async(
            "schtasks.exe",
            r#"/delete /tn "\Microsoft\Office" /f"#,
            None,
            STD_TIMEOUT,
            ct.clone(),
        )
        .await
        && folder_del.exit_code == 0
        && tasks_removed == 0
    {
        tasks_removed = 1;
    }

    // Phase 4: Atomic-backed Registry Cleanup (64-bit + 32-bit WOW6432Node + Ghost Uninstall Entries)
    let mut backup_paths = Vec::new();
    let mut reg_ok = true;

    let mut reg_keys: Vec<&str> = vec![
        r"HKLM\SOFTWARE\Microsoft\Office",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Office",
        r"HKLM\SOFTWARE\Microsoft\AppVISV",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\AppVISV",
        r"HKLM\SOFTWARE\Microsoft\OfficeSoftwareProtectionPlatform",
    ];
    if options.reset_identity_and_user_settings {
        reg_keys.push(r"HKCU\Software\Microsoft\Office");
    }

    for key in reg_keys {
        if registry.key_exists(key) {
            let res = atomic_registry.execute_atomic_mutation(
                key,
                "Office Clean Uninstall Registry Cleanup",
                |reg| {
                    reg.delete_key(key, true)?;
                    Ok(true)
                },
            );
            if let Some(bp) = res.backup_path {
                backup_paths.push(bp);
            }
            reg_ok = reg_ok && res.success;
        }
    }

    // Remove orphaned Office entries from Uninstall registry (64-bit & WOW6432Node)
    let mut uninstall_entries_removed = 0usize;
    for root in [
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ] {
        for sub in registry.sub_key_names(root) {
            let full = format!("{root}\\{sub}");
            let display = registry
                .get_string(&full, "DisplayName")
                .unwrap_or_default();
            let publisher = registry.get_string(&full, "Publisher").unwrap_or_default();
            let uninstall_str = registry
                .get_string(&full, "UninstallString")
                .unwrap_or_default();
            if is_office_uninstall_entry(&sub, &display, &publisher, &uninstall_str) {
                let res = atomic_registry.execute_atomic_mutation(
                    &full,
                    "Remove Orphaned Office Uninstall Entry",
                    |reg| {
                        reg.delete_key(&full, true)?;
                        Ok(true)
                    },
                );
                if let Some(bp) = res.backup_path {
                    backup_paths.push(bp);
                }
                if res.success {
                    uninstall_entries_removed += 1;
                }
                reg_ok = reg_ok && res.success;
            }
        }
    }

    // Phase 5: Optional Microsoft Store / AppX Office Stub Removal
    let mut store_appx_removed = 0usize;
    if options.remove_store_appx {
        let ps_remove = concat!(
            "-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command ",
            "\"$c = 0; ",
            "Get-AppxProvisionedPackage -Online | Where-Object { ",
            "$_.DisplayName -like '*Microsoft.Office.Desktop*' -or $_.DisplayName -like '*Microsoft.MicrosoftOfficeHub*' ",
            "} | ForEach-Object { Remove-AppxProvisionedPackage -Online -PackageName $_.PackageName -ErrorAction SilentlyContinue | Out-Null; $c++ }; ",
            "Get-AppxPackage -AllUsers | Where-Object { ",
            "$_.Name -like 'Microsoft.Office.Desktop*' -or $_.Name -like 'Microsoft.MicrosoftOfficeHub*' ",
            "} | ForEach-Object { Remove-AppxPackage -Package $_.PackageFullName -AllUsers -ErrorAction SilentlyContinue | Out-Null; $c++ }; ",
            "Write-Output $c\""
        );
        if let Ok(res) = runner
            .run_async("powershell.exe", ps_remove, None, STD_TIMEOUT, ct.clone())
            .await
            && res.exit_code == 0
        {
            store_appx_removed = res
                .stdout
                .lines()
                .rev()
                .find_map(|l| l.trim().parse::<usize>().ok())
                .unwrap_or(0);
        }
    }

    // Phase 6: Optional Office License & Activation Cleanup (strictly Office AppID only)
    let mut licenses_cleared = 0usize;
    let mut files_deleted = 0usize;
    if options.clear_activation_licenses {
        // Remove SPP Office product keys via WMI filtered strictly by OFFICE_SPP_APPLICATION_ID
        if let Some(wmi_svc) = wmi {
            let wql = format!(
                "SELECT ID, PartialProductKey FROM SoftwareLicensingProduct WHERE ApplicationId='{OFFICE_SPP_APPLICATION_ID}' AND PartialProductKey IS NOT NULL"
            );
            if let Ok(rows) = wmi_svc.query(&wql, r"root\cimv2") {
                for row in rows {
                    if let Some(id) = row.get("ID").and_then(|v| v.as_str()) {
                        let obj_path = format!("SoftwareLicensingProduct.ID='{id}'");
                        if wmi_svc
                            .execute_method(
                                &obj_path,
                                "SoftwareLicensingProduct",
                                "UninstallProductKey",
                                &HashMap::new(),
                                r"root\cimv2",
                            )
                            .is_ok()
                        {
                            licenses_cleared += 1;
                        }
                    }
                }
            }
        }

        let tokens =
            format!("{program_data}\\Microsoft\\OfficeSoftwareProtectionPlatform\\tokens.dat");
        if fs.file_exists(&tokens) && fs.delete_file(&tokens).is_ok() {
            licenses_cleared += 1;
            files_deleted += 1;
        }

        for lic_dir in [
            format!("{local_app_data}\\Microsoft\\Office\\Licenses"),
            format!("{program_data}\\Microsoft\\Office\\Licenses"),
        ] {
            if is_safe_subpath(&lic_dir)
                && fs.dir_exists(&lic_dir)
                && fs.delete_dir(&lic_dir, true).is_ok()
            {
                licenses_cleared += 1;
                files_deleted += 1;
            }
        }
    }

    // Phase 7: Guarded Office Filesystem Cleanup + Start Menu Shortcuts (never touches PST/OST/Documents)
    let mut guarded_dirs = vec![
        format!("{program_data}\\Microsoft\\ClickToRun"),
        format!("{program_data}\\Microsoft\\Office"),
        format!("{program_files}\\Microsoft Office"),
        format!("{program_files_x86}\\Microsoft Office"),
        format!("{program_files}\\Common Files\\Microsoft Shared\\ClickToRun"),
        format!("{program_files_x86}\\Common Files\\Microsoft Shared\\ClickToRun"),
        format!("{program_files}\\Common Files\\Microsoft Shared\\OFFICE16"),
        format!("{program_files_x86}\\Common Files\\Microsoft Shared\\OFFICE16"),
        format!("{program_data}\\Microsoft\\Windows\\Start Menu\\Programs\\Microsoft Office"),
    ];
    if options.reset_identity_and_user_settings {
        guarded_dirs.push(format!("{local_app_data}\\Microsoft\\Office"));
        guarded_dirs.push(format!("{app_data}\\Microsoft\\Office"));
        guarded_dirs.push(format!("{local_app_data}\\Microsoft\\IdentityCache"));
        guarded_dirs.push(format!("{local_app_data}\\Microsoft\\OneAuth"));
    }

    for dir in &guarded_dirs {
        if is_safe_subpath(dir) && fs.dir_exists(dir) && fs.delete_dir(dir, true).is_ok() {
            files_deleted += 1;
        }
    }

    // Remove orphaned Office Start Menu .lnk files
    let start_menu_programs = format!("{program_data}\\Microsoft\\Windows\\Start Menu\\Programs");
    for &lnk in START_MENU_OFFICE_SHORTCUTS {
        let full = format!("{start_menu_programs}\\{lnk}");
        if fs.file_exists(&full) && fs.delete_file(&full).is_ok() {
            files_deleted += 1;
        }
    }

    let msg = format!(
        "Deep Office Scrubber finished (procs={terminated}, svcs={services_cleaned}, tasks={tasks_removed}, reg={reg_ok}, uninstall={uninstall_entries_removed}, appx={store_appx_removed}, lic={licenses_cleared}, artifacts={files_deleted})."
    );
    if let Some(l) = logger {
        l.info("OfficeScrubber", &msg);
    }

    OfficeCleanUninstallResult {
        odt_uninstall_attempted: false,
        odt_uninstall_succeeded: false,
        processes_terminated: terminated,
        services_cleaned,
        tasks_removed,
        registry_cleaned: reg_ok,
        uninstall_entries_removed,
        store_appx_removed,
        licenses_cleared,
        files_deleted,
        backup_paths,
        success: reg_ok,
        message: msg,
    }
}

pub fn describe_odt_exit_code(code: i32) -> &'static str {
    match code {
        0 => "Completed successfully",
        3010 => "Completed successfully (reboot required)",
        17002 => "Cancelled or another Office/Windows installer is currently running",
        17006 => "File conflict or running Office application blocked setup",
        30088 => "Configuration mismatch or no matching Click-to-Run product found",
        -2147418113 => "Invalid Click-to-Run state or no installed C2R product to remove",
        _ => "Office Deployment Tool reported an error; check Activity Log and network access",
    }
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn parse_office_scheduled_tasks(csv_output: &str) -> Vec<String> {
    let mut tasks = Vec::new();
    for line in csv_output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let first_col = if let Some(rest) = trimmed.strip_prefix('"') {
            rest.split('"').next().unwrap_or("")
        } else {
            trimmed.split(',').next().unwrap_or("")
        };
        let norm = first_col.trim();
        if norm.to_ascii_lowercase().starts_with(r"\microsoft\office\")
            && !tasks.iter().any(|t: &String| t.eq_ignore_ascii_case(norm))
        {
            tasks.push(norm.to_string());
        }
    }
    tasks
}

fn is_office_uninstall_entry(
    subkey: &str,
    display_name: &str,
    publisher: &str,
    uninstall_string: &str,
) -> bool {
    let sub_low = subkey.trim().to_ascii_lowercase();
    if uninstall_string
        .to_ascii_lowercase()
        .contains("officeclicktorun.exe")
    {
        return true;
    }
    if let Some((prod_part, _lang_part)) = sub_low.split_once(" - ")
        && C2R_PRODUCT_ID_PREFIXES
            .iter()
            .any(|p| prod_part.starts_with(p))
    {
        return true;
    }
    is_microsoft_office_display_name(display_name, publisher)
}

fn is_microsoft_office_display_name(display_name: &str, publisher: &str) -> bool {
    let d_low = display_name.trim().to_ascii_lowercase();
    let p_low = publisher.trim().to_ascii_lowercase();
    if d_low.is_empty() || (!p_low.is_empty() && !p_low.contains("microsoft")) {
        return false;
    }
    // Never match unrelated tools like LibreOffice or WPS Office
    if d_low.contains("libreoffice") || d_low.contains("wps") || d_low.contains("openoffice") {
        return false;
    }
    let prefixes = [
        "microsoft 365",
        "microsoft office ",
        "microsoft visio ",
        "microsoft project ",
        "office 16 click-to-run",
    ];
    d_low == "microsoft office" || prefixes.iter().any(|pref| d_low.starts_with(pref))
}

fn is_safe_subpath(path: &str) -> bool {
    let norm = path
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if norm.len() < 12 {
        return false;
    }
    if FORBIDDEN_ROOTS.contains(&norm.as_str()) {
        return false;
    }
    // Extra safety: never touch Documents or Outlook PST/OST directories
    if norm.contains("\\documents") || norm.contains("outlook files") {
        return false;
    }
    Path::new(path).components().count() >= 3
}
