use std::collections::{HashSet, VecDeque};
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{
    ActivityLogEntry, BackupValidationResult, CertExportFormat, CertStoreLocation,
    DiagnosticFinding, DomainReachabilityResult, GdiAuditResult, LocalAccountItem, LogLevel,
    MapiDataFileInfo, NetworkAdapterInfo, PointAndPrintPolicyAuditResult, PointAndPrintPreset,
    PrinterInfo, PrinterPortDiagnosticResult, PrinterRemediationRole, SpoolerServiceStatus,
    StorageCleanupEstimate, TelemetrySnapshot, UserProfileMap, WingetInstalledApp, WingetPackage,
    WingetStatus, WingetUpdateItem, WorkspaceDomain,
};

pub const MAX_LOG_ENTRIES: usize = 5000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemSegment {
    OsHealth,
    Network,
    Printers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackagesFilter {
    EnterpriseBundle,
    Installed,
    Updates,
    Discover,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsSegment {
    Packages,
    OfficeMail,
    Tuning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentitySegment {
    AccountsDomain,
    ProfileBackup,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawerTab {
    Console,
    Rollbacks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectorTarget {
    None,
    Adapter(String),
    Printer(String),
    MapiStore(String),
    LocalAccount(String),
    NewLocalAccount,
    Package {
        id: String,
        name: String,
        version: String,
        available: Option<String>,
        installed: bool,
    },
}

pub struct ActiveOperation {
    pub name: String,
    pub started_at: Instant,
    pub cancel_token: CancellationToken,
}

#[derive(Debug, Clone)]
pub struct PreFlightSpec {
    pub title: String,
    pub summary: String,
    pub processes_to_close: Vec<String>,
    pub registry_backups: Vec<String>,
    pub reversible: bool,
    pub danger: bool,
    pub action: ToolyAction,
}

#[derive(Debug, Clone)]
pub struct CommandEntry {
    pub title: String,
    pub subtitle: String,
    pub category: &'static str,
    pub keywords: String,
    pub action: ToolyAction,
}

/// Unified typed action bus powering Overview findings, 4 Workspaces, 5 Inspectors,
/// 3 One-Click Playbooks, Command Palette (`Ctrl+K`), and 1-Click Registry Rollbacks.
#[derive(Debug, Clone)]
pub enum ToolyAction {
    // Navigation & Refresh
    SwitchWorkspace(WorkspaceDomain),
    SwitchSystemSegment(SystemSegment),
    SwitchAppsSegment(AppsSegment),
    SwitchIdentitySegment(IdentitySegment),
    OpenInspector(InspectorTarget),
    RefreshAllTriage,

    // Overview Playbooks
    PlaybookEndpointTuneUp,
    PlaybookQuickSupportBackup,

    // System -> OS Health
    RunDismSfcCombo {
        wim_source: Option<String>,
        limit_access: bool,
    },
    RunSfcOnly,
    RunDismOnly {
        wim_source: Option<String>,
        limit_access: bool,
    },
    ResetWindowsUpdate,
    BlockWindowsUpdates,
    UnblockWindowsUpdates,
    RepairWmi,
    SyncSystemTime,
    RunUnifiedCleanup {
        temp_age_hours: i64,
        reset_base: bool,
        save_manifest: bool,
    },
    CleanWinSxSOnly {
        reset_base: bool,
    },

    // System -> Network
    RemediateNetworkStack,
    FlushDns,
    RenewDhcp,
    ClearArp,
    ResetWinsock,
    ResetTcpIp,
    ConfigureSmbSharing,
    RefreshAdapters,
    AdapterRestart(String),
    AdapterToggle {
        name: String,
        enable: bool,
    },
    AdapterRenewDhcp(String),
    AdapterApplyIp {
        name: String,
        use_dhcp: bool,
        ip: String,
        mask: String,
        gateway: String,
    },
    AdapterApplyDns {
        name: String,
        use_dhcp: bool,
        primary: String,
        alternate: String,
    },
    AdapterApplyMtu {
        name: String,
        mtu: u32,
    },

    // System -> Printers
    RefreshPrinters,
    PurgeSpoolerQueue,
    RegisterSpoolerComponents,
    ResetNePorts,
    RefreshUncPrinters,
    ApplyPointAndPrint(PointAndPrintPreset),
    RemediatePrinterCode(String),
    RemediatePrinterRole(PrinterRemediationRole),
    DiagnosePrinterPorts(String),
    PrinterTestPage(String),
    PrinterPurgeQueue(String),
    PrinterSetDefault(String),
    PrinterResetConnection(String),

    // Apps -> Packages & Winget
    InstallCatalogApp {
        app_id: String,
        create_shortcuts: bool,
    },
    InstallSelectedBundle {
        app_ids: Vec<String>,
        create_shortcuts: bool,
    },
    WingetRefreshStatus,
    WingetRepairSources,
    WingetUpgradeAll,
    WingetSearch(String),
    WingetLoadInstalled,
    WingetCheckUpdates,
    WingetInstallPackage(String),
    WingetUpgradePackage(String),
    WingetUninstallPackage(String),

    // Apps -> Office & Mail
    WordQuickRepair,
    ExcelQuickRepair,
    PowerPointQuickRepair,
    AuditExcelGdi,
    RunClickToRunRepair {
        online: bool,
    },
    RepairClickToRunService,
    ResetOfficeIdentity,
    SetOfficeHardwareAccel {
        disable: bool,
    },
    CloseOfficeProcesses,
    ScrubOfficeSuite,
    RefreshMapiStores,
    ExpandOutlook100Gb,
    QuickMailRepair {
        profile_name: Option<String>,
    },
    InspectStoreCompaction {
        file_path: String,
        launch_scanpst: bool,
    },
    RunNewDefaultPstPipeline {
        source_path: Option<String>,
        target_path: String,
    },
    RelocateMapiStore {
        source_path: String,
        dest_dir: String,
        registry_path: Option<String>,
    },
    BackupMapiStore {
        source_path: String,
        backup_dir: String,
    },

    // Apps -> Tuning
    SetDefaultBrowserChrome,
    SetDefaultPdfFoxit,
    ConfigureUblockPolicy,
    RunDebloatSuite {
        tool_name: String,
        url: String,
    },

    // Identity -> Accounts & Domain
    RefreshLocalAccounts,
    EnableBuiltInAdmin,
    CreateLocalAccount {
        username: String,
        password: String,
        description: String,
        is_admin: bool,
    },
    UnlockLocalAccount(String),
    ToggleLocalAccount {
        username: String,
        enable: bool,
    },
    ResetLocalAccountPassword {
        username: String,
        password: String,
    },
    RemoveLocalAccount {
        username: String,
        sid: Option<String>,
    },
    TestDomainReachability(String),
    UnlockDomainUser {
        domain: String,
        username: String,
    },
    JoinDomain {
        domain: String,
        username: String,
        password: String,
    },
    DisjoinDomain {
        workgroup: String,
    },

    // Identity -> Profile Backup
    ExecuteProfileBackup {
        username: Option<String>,
        dest_dir: String,
        include_bookmarks: bool,
        include_certs: bool,
        cert_location: CertStoreLocation,
        cert_format: CertExportFormat,
        cert_password: String,
        mirror: bool,
        create_manifest: bool,
    },
    ValidateBackupManifest {
        backup_dir: String,
    },
    RestoreProfileData {
        backup_dir: String,
        target_user: Option<String>,
    },

    // Safety -> Registry Rollback
    RollbackRegistryRecord(String),
}

/// Pure data snapshot backing the reactive GPUI workbench.
pub struct AppData {
    // Shell & Navigation
    pub active_workspace: WorkspaceDomain,
    pub system_segment: SystemSegment,
    pub apps_segment: AppsSegment,
    pub packages_filter: PackagesFilter,
    pub identity_segment: IdentitySegment,
    pub nav_expanded: bool,
    pub inspector: InspectorTarget,

    // Overlays & Console Drawer
    pub command_palette_open: bool,
    pub drawer_open: bool,
    pub drawer_tab: DrawerTab,
    pub log_level_filter: Option<LogLevel>,
    pub logs: VecDeque<ActivityLogEntry>,
    pub error_count: usize,
    pub warning_count: usize,
    pub latest_log_line: String,

    // Active Operation & Feedback
    pub active_op: Option<ActiveOperation>,
    pub completion_banner: Option<(bool, String)>,
    pub scan_in_progress: bool,
    pub scan_status: String,

    // Overview & Telemetry
    pub telemetry: TelemetrySnapshot,
    pub findings: Vec<DiagnosticFinding>,
    pub specs_expanded: bool,

    // System Health State
    pub temp_age_hours: i64,
    pub win_sxs_reset_base: bool,
    pub save_cleanup_manifest: bool,
    pub dism_limit_access: bool,
    pub wu_blocked: bool,
    pub storage_estimate: StorageCleanupEstimate,
    pub advanced_os_open: bool,

    // Connectivity & Printers State
    pub adapters: Vec<NetworkAdapterInfo>,
    pub adapters_advanced_open: bool,
    pub printers: Vec<PrinterInfo>,
    pub spooler_status: Option<SpoolerServiceStatus>,
    pub pnp_audit: Option<PointAndPrintPolicyAuditResult>,
    pub last_port_diag: Option<PrinterPortDiagnosticResult>,
    pub printers_advanced_open: bool,
    pub adapter_use_dhcp_ip: bool,
    pub adapter_use_dhcp_dns: bool,

    // Apps -> Packages & Winget State
    pub selected_bundle_ids: HashSet<String>,
    pub create_shortcuts: bool,
    pub winget_status: Option<WingetStatus>,
    pub winget_installed: Vec<WingetInstalledApp>,
    pub winget_updates: Vec<WingetUpdateItem>,
    pub winget_search_results: Vec<WingetPackage>,

    // Apps -> Office & Mail State
    pub office_online_repair: bool,
    pub office_disable_hw_accel: bool,
    pub office_advanced_open: bool,
    pub office_danger_open: bool,
    pub mapi_stores: Vec<MapiDataFileInfo>,
    pub gdi_audits: Vec<GdiAuditResult>,

    // Apps -> Tuning State
    pub tuning_custom_open: bool,

    // Identity & Backup State
    pub local_accounts: Vec<LocalAccountItem>,
    pub new_account_is_admin: bool,
    pub domain_reachability: Option<DomainReachabilityResult>,
    pub domain_join_open: bool,
    pub profile_map: Option<UserProfileMap>,
    pub backup_bookmarks: bool,
    pub backup_certs: bool,
    pub backup_cert_location: CertStoreLocation,
    pub backup_cert_format: CertExportFormat,
    pub backup_mirror: bool,
    pub backup_manifest: bool,
    pub last_backup_validation: Option<BackupValidationResult>,
}

impl Default for AppData {
    fn default() -> Self {
        let mut default_bundle = HashSet::new();
        for id in ["VCRedistAIO", "Chrome", "FoxitReader", "UniKey", "WinRAR"] {
            default_bundle.insert(id.to_string());
        }
        Self {
            active_workspace: WorkspaceDomain::Overview,
            system_segment: SystemSegment::OsHealth,
            apps_segment: AppsSegment::Packages,
            packages_filter: PackagesFilter::EnterpriseBundle,
            identity_segment: IdentitySegment::AccountsDomain,
            nav_expanded: true,
            inspector: InspectorTarget::None,
            command_palette_open: false,
            drawer_open: false,
            drawer_tab: DrawerTab::Console,
            log_level_filter: None,
            logs: VecDeque::with_capacity(512),
            error_count: 0,
            warning_count: 0,
            latest_log_line: "Ready".into(),
            active_op: None,
            completion_banner: None,
            scan_in_progress: true,
            scan_status: "Running startup endpoint triage...".into(),
            telemetry: TelemetrySnapshot::default(),
            findings: Vec::new(),
            specs_expanded: false,
            temp_age_hours: 24,
            win_sxs_reset_base: false,
            save_cleanup_manifest: true,
            dism_limit_access: false,
            wu_blocked: false,
            storage_estimate: StorageCleanupEstimate::default(),
            advanced_os_open: false,
            adapters: Vec::new(),
            adapters_advanced_open: false,
            printers: Vec::new(),
            spooler_status: None,
            pnp_audit: None,
            last_port_diag: None,
            printers_advanced_open: false,
            adapter_use_dhcp_ip: true,
            adapter_use_dhcp_dns: true,
            selected_bundle_ids: default_bundle,
            create_shortcuts: true,
            winget_status: None,
            winget_installed: Vec::new(),
            winget_updates: Vec::new(),
            winget_search_results: Vec::new(),
            office_online_repair: false,
            office_disable_hw_accel: true,
            office_advanced_open: false,
            office_danger_open: false,
            mapi_stores: Vec::new(),
            gdi_audits: Vec::new(),
            tuning_custom_open: false,
            local_accounts: Vec::new(),
            new_account_is_admin: false,
            domain_reachability: None,
            domain_join_open: false,
            profile_map: None,
            backup_bookmarks: true,
            backup_certs: true,
            backup_cert_location: CertStoreLocation::CurrentUser,
            backup_cert_format: CertExportFormat::Pfx,
            backup_mirror: false,
            backup_manifest: true,
            last_backup_validation: None,
        }
    }
}

impl AppData {
    pub fn is_busy(&self) -> bool {
        self.active_op.is_some()
    }

    pub fn push_log(&mut self, entry: ActivityLogEntry) {
        match entry.level {
            LogLevel::Error => self.error_count += 1,
            LogLevel::Warning => self.warning_count += 1,
            _ => {}
        }
        self.latest_log_line = format!("[{}] {}", entry.component, entry.message);
        if self.logs.len() >= MAX_LOG_ENTRIES {
            self.logs.pop_front();
        }
        self.logs.push_back(entry);
    }

    pub fn clear_logs(&mut self) {
        self.logs.clear();
        self.error_count = 0;
        self.warning_count = 0;
        self.latest_log_line = "Logs cleared".into();
    }

    pub fn is_domain_disjoin_safe(&self) -> bool {
        self.local_accounts
            .iter()
            .any(|a| a.is_admin && a.is_enabled)
    }
}
