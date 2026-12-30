use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{
    ActivityLogEntry, AppVersionState, BackupValidationResult, BloatAppCategory, BloatServiceState,
    BrowserDebloatPlan, BrowserDebloatReceipt, BrowserOptionId, BrowserSelection, CatalogAppStatus,
    CertExportFormat, CertStoreLocation, DiagnosticFinding, DomainReachabilityResult,
    FindingSeverity, GdiAuditResult, LocalAccountItem, LogLevel, MapiDataFileInfo,
    NetworkAdapterInfo, OfficeC2rInventory, OfficeCleanUninstallOptions, OfficeInstallConfig,
    OfficeProductFamily, PointAndPrintPolicyAuditResult, PointAndPrintPreset, PrinterInfo,
    PrinterPortDiagnosticResult, PrinterRemediationRole, SpoolerServiceStatus,
    StorageCleanupEstimate, SupportedBrowser, TelemetrySnapshot, TweakApplyState,
    TweakEnvironmentScan, UpdateCheckResult, UpdateSettings, UserProfileMap, WindowsDebloatPlan,
    WindowsDebloatReceipt, WingetInstalledApp, WingetPackage, WingetStatus, WingetUpdateItem,
};

pub const MAX_LOG_ENTRIES: usize = 5000;
pub const DEFAULT_OUTLOOK_FOLDER: &str = r"D:\Outlook Files";
pub const DEFAULT_PST_FILENAME: &str = "NewDefault.pst";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuidedTab {
    Care,
    Fix,
    Apps,
    Tweak,
    Backup,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakTopic {
    Windows,
    Browsers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TweakCategoryFilter {
    All,
    PrivacyAds,
    AiSearch,
    ExplorerTaskbar,
    Performance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BloatAppCategoryFilter {
    All,
    Microsoft,
    Ai,
    ThirdParty,
    Xbox,
    Oem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CareReceiptItem {
    pub title: String,
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CarePhase {
    Scanning {
        completed: usize,
        total: usize,
        detail: String,
    },
    Ready,
    Running {
        step: usize,
        total: usize,
        label: String,
    },
    Receipt(Vec<CareReceiptItem>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixTopic {
    Windows,
    Network,
    Printers,
    Office,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PstWizardAction {
    Relocate,
    NewDefaultPst,
    Backup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixDetail {
    None,
    Adapter(String),
    Printer(String),
    PstWizard {
        source_path: Option<String>,
        registry_path: Option<String>,
        display_name: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterViewMode {
    Fixes,
    Devices,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterRoleFilter {
    All,
    Server,
    Client,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsMode {
    BundleWizard,
    WingetCatalog,
    OfficeC2r,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfficeC2rActionTab {
    Install,
    CleanUninstall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsStatusFilter {
    All,
    Pending,
    Upgrade,
    Install,
    Installed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupMode {
    Backup,
    Restore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdminSection {
    Accounts,
    Domain,
    Defaults,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdminDetail {
    None,
    LocalAccount(String),
    NewLocalAccount,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainActionChoice {
    UnlockUser,
    Join,
    Disjoin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetKind {
    None,
    Activity,
    Rollbacks,
    Specs,
    Updates,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateUiState {
    Idle,
    Checking,
    UpToDate,
    Available,
    Updating,
    Error(String),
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

/// Unified typed action bus powering Guided Care, Fix Ladders, Tweak & App Wizards,
/// Keyboard Command Palette (`Ctrl+K`), Slide-Over Sheets, and 1-Click Registry Rollbacks.
#[derive(Debug, Clone)]
pub enum ToolyAction {
    // Navigation & Refresh
    SwitchTab(GuidedTab),
    OpenFixTopic(FixTopic),
    OpenFixDetail(FixTopic, FixDetail),
    OpenAppsMode(AppsMode),
    OpenTweakTopic(Option<TweakTopic>),
    OpenBackupMode(BackupMode),
    OpenAdminSection(AdminSection),
    OpenAdminDetail(AdminDetail),
    OpenSheet(SheetKind),
    RefreshAllTriage,

    // Care Playbooks & Batch
    RunGuidedCareBatch(Vec<(String, ToolyAction)>),
    PlaybookEndpointTuneUp,
    PlaybookQuickSupportBackup,

    // Fix -> Windows & Storage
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

    // Fix -> Network & LAN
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

    // Fix -> Printers
    RefreshPrinters,
    PurgeSpoolerQueue,
    RegisterSpoolerComponents,
    ResetNePorts,
    ApplyPointAndPrint(PointAndPrintPreset),
    RemediatePrinterCode(String),
    RemediatePrinterRole(PrinterRemediationRole),
    RemediateSelectedPrinters(Vec<String>),
    DiagnosePrinterPorts(String),
    PrinterTestPage(String),
    PrinterPurgeQueue(String),
    PrinterSetDefault(String),
    PrinterResetConnection(String),

    // Apps -> Bundle & Winget
    InstallCatalogApp {
        app_id: String,
        create_shortcuts: bool,
    },
    UpgradeCatalogApp {
        app_id: String,
        create_shortcuts: bool,
    },
    DeployNewPcBundle {
        app_ids: Vec<String>,
        upgrade_ids: Vec<String>,
        create_shortcuts: bool,
        set_chrome_default: bool,
        set_foxit_default: bool,
        enforce_ublock: bool,
    },
    RefreshCatalogVersions,
    WingetRepairSources,
    WingetUpgradeAll,
    WingetSearch(String),
    WingetLoadInstalled,
    WingetInstallPackage(String),
    WingetUpgradePackage(String),
    WingetUninstallPackage(String),

    // Apps -> Office C2R Deploy & Clean Uninstall
    RefreshOfficeInventory,
    DeployOfficeC2r(OfficeInstallConfig),
    CleanUninstallOffice(OfficeCleanUninstallOptions),

    // Fix -> Office & Outlook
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

    // Tweak -> Clean-Room Windows & Browser Debloat
    ScanTweakEnvironment,
    RunWindowsDebloatPlan(WindowsDebloatPlan),
    RevertWindowsDebloat {
        tweak_ids: Vec<String>,
        service_ids: Vec<String>,
        restart_explorer: bool,
    },
    RunBrowserDebloatPlan(BrowserDebloatPlan),
    ClearBrowserPolicies(SupportedBrowser),
    ExportBrowserPoliciesReg {
        selection: BrowserSelection,
        dest_path: String,
    },
    RestartExplorer,

    // Admin -> Defaults
    SetDefaultBrowserChrome,
    SetDefaultPdfFoxit,
    ConfigureUblockPolicy,

    // Admin -> Accounts & Domain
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

    // Backup -> Profile Backup & Restore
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

    // Self-Updater
    CheckForAppUpdate {
        manual: bool,
    },
    InstallAppUpdate,
    OpenUpdateReleasePage,
}

/// Pure data snapshot backing the Visual-First Guided Care GPUI workbench.
pub struct AppData {
    // Primary Guided Navigation
    pub active_tab: GuidedTab,
    pub care_phase: CarePhase,
    pub care_selected_ids: HashSet<String>,

    // Fix State
    pub fix_topic: Option<FixTopic>,
    pub fix_detail: FixDetail,
    pub pst_wizard_step: usize,
    pub pst_wizard_action: PstWizardAction,
    pub printer_view_mode: PrinterViewMode,
    pub printer_role_filter: PrinterRoleFilter,
    pub printer_selected_codes: HashSet<String>,
    pub printer_applied_codes: HashSet<String>,

    // Apps State
    pub apps_mode: AppsMode,
    pub apps_wizard_step: usize,
    pub apps_status_filter: AppsStatusFilter,
    pub selected_bundle_ids: HashSet<String>,
    pub create_shortcuts: bool,
    pub wizard_set_chrome: bool,
    pub wizard_set_foxit: bool,
    pub wizard_enforce_ublock: bool,
    pub catalog_statuses: Vec<CatalogAppStatus>,

    // Apps -> Office C2R Guided Wizard State
    pub office_c2r_tab: OfficeC2rActionTab,
    pub office_c2r_step: usize,
    pub office_c2r_family: OfficeProductFamily,
    pub office_c2r_config: OfficeInstallConfig,
    pub office_c2r_uninstall: OfficeCleanUninstallOptions,
    pub office_inventory: Option<OfficeC2rInventory>,

    // Backup State
    pub backup_mode: BackupMode,
    pub backup_wizard_step: usize,
    pub restore_wizard_step: usize,

    // Admin State
    pub admin_section: AdminSection,
    pub admin_detail: AdminDetail,
    pub domain_wizard_step: usize,
    pub domain_action_choice: DomainActionChoice,

    // Overlays, Sheets & Logs
    pub sheet: SheetKind,
    pub command_palette_open: bool,
    pub palette_selected_idx: usize,
    pub log_level_filter: Option<LogLevel>,
    pub logs: VecDeque<ActivityLogEntry>,
    pub error_count: usize,
    pub warning_count: usize,
    pub latest_log_line: String,

    // Active Operation & Telemetry
    pub active_op: Option<ActiveOperation>,
    pub scan_in_progress: bool,
    pub telemetry: TelemetrySnapshot,
    pub findings: Vec<DiagnosticFinding>,

    // Windows Health State
    pub temp_age_hours: i64,
    pub win_sxs_reset_base: bool,
    pub save_cleanup_manifest: bool,
    pub dism_limit_access: bool,
    pub wu_blocked: bool,
    pub storage_estimate: StorageCleanupEstimate,
    pub advanced_os_open: bool,

    // Network & Printers State
    pub adapters: Vec<NetworkAdapterInfo>,
    pub adapters_advanced_open: bool,
    pub printers: Vec<PrinterInfo>,
    pub spooler_status: Option<SpoolerServiceStatus>,
    pub pnp_audit: Option<PointAndPrintPolicyAuditResult>,
    pub last_port_diag: Option<PrinterPortDiagnosticResult>,
    pub adapter_use_dhcp_ip: bool,
    pub adapter_use_dhcp_dns: bool,

    // Winget State
    pub winget_status: Option<WingetStatus>,
    pub winget_installed: Vec<WingetInstalledApp>,
    pub winget_updates: Vec<WingetUpdateItem>,
    pub winget_search_results: Vec<WingetPackage>,

    // Office & Mail State
    pub office_online_repair: bool,
    pub office_disable_hw_accel: bool,
    pub office_advanced_open: bool,
    pub mapi_stores: Vec<MapiDataFileInfo>,
    pub gdi_audits: Vec<GdiAuditResult>,

    // Tweak & Debloat State
    pub tweak_topic: Option<TweakTopic>,
    pub win_debloat_step: usize,
    pub browser_debloat_step: usize,
    pub tweak_cat_filter: TweakCategoryFilter,
    pub bloat_cat_filter: BloatAppCategoryFilter,
    pub bloat_installed_only: bool,
    pub tweak_env: TweakEnvironmentScan,
    pub tweak_defaults_seeded: bool,
    pub tweak_bloat_seeded: bool,
    pub selected_tweak_ids: HashSet<String>,
    pub selected_service_ids: HashSet<String>,
    pub selected_bloat_ids: HashSet<String>,
    pub bloat_all_users: bool,
    pub tweak_restart_explorer: bool,
    pub tweak_create_restore_point: bool,
    pub enabled_browsers: HashSet<SupportedBrowser>,
    pub selected_browser_options: HashMap<SupportedBrowser, HashSet<BrowserOptionId>>,
    pub show_uninstalled_browsers: bool,
    pub last_win_debloat_receipt: Option<WindowsDebloatReceipt>,
    pub last_browser_debloat_receipt: Option<BrowserDebloatReceipt>,

    // Identity & Backup State
    pub local_accounts: Vec<LocalAccountItem>,
    pub new_account_is_admin: bool,
    pub domain_reachability: Option<DomainReachabilityResult>,
    pub profile_map: Option<UserProfileMap>,
    pub backup_bookmarks: bool,
    pub backup_certs: bool,
    pub backup_cert_location: CertStoreLocation,
    pub backup_cert_format: CertExportFormat,
    pub backup_mirror: bool,
    pub backup_manifest: bool,
    pub last_backup_validation: Option<BackupValidationResult>,

    // Self-Updater State
    pub update_settings: UpdateSettings,
    pub update_state: UpdateUiState,
    pub last_update_check: Option<UpdateCheckResult>,
    pub update_check_in_progress: bool,
    pub pending_auto_update: bool,
    pub auto_update_attempted: bool,
    pub notified_update_version: Option<String>,
}

impl Default for AppData {
    fn default() -> Self {
        let mut default_bundle = HashSet::new();
        for id in ["VCRedistAIO", "Chrome", "FoxitReader", "UniKey", "WinRAR"] {
            default_bundle.insert(id.to_string());
        }
        Self {
            active_tab: GuidedTab::Care,
            care_phase: CarePhase::Scanning {
                completed: 0,
                total: 10,
                detail: "Initializing endpoint diagnostics...".into(),
            },
            care_selected_ids: HashSet::new(),
            fix_topic: None,
            fix_detail: FixDetail::None,
            pst_wizard_step: 0,
            pst_wizard_action: PstWizardAction::Relocate,
            printer_view_mode: PrinterViewMode::Fixes,
            printer_role_filter: PrinterRoleFilter::All,
            printer_selected_codes: HashSet::new(),
            printer_applied_codes: HashSet::new(),
            apps_mode: AppsMode::BundleWizard,
            apps_wizard_step: 0,
            apps_status_filter: AppsStatusFilter::All,
            selected_bundle_ids: default_bundle,
            create_shortcuts: true,
            wizard_set_chrome: true,
            wizard_set_foxit: true,
            wizard_enforce_ublock: true,
            catalog_statuses: Vec::new(),
            office_c2r_tab: OfficeC2rActionTab::Install,
            office_c2r_step: 0,
            office_c2r_family: OfficeProductFamily::Microsoft365,
            office_c2r_config: OfficeInstallConfig::default(),
            office_c2r_uninstall: OfficeCleanUninstallOptions::default(),
            office_inventory: None,
            backup_mode: BackupMode::Backup,
            backup_wizard_step: 0,
            restore_wizard_step: 0,
            admin_section: AdminSection::Accounts,
            admin_detail: AdminDetail::None,
            domain_wizard_step: 0,
            domain_action_choice: DomainActionChoice::UnlockUser,
            sheet: SheetKind::None,
            command_palette_open: false,
            palette_selected_idx: 0,
            log_level_filter: None,
            logs: VecDeque::with_capacity(512),
            error_count: 0,
            warning_count: 0,
            latest_log_line: "Ready".into(),
            active_op: None,
            scan_in_progress: true,
            telemetry: TelemetrySnapshot::default(),
            findings: Vec::new(),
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
            adapter_use_dhcp_ip: true,
            adapter_use_dhcp_dns: true,
            winget_status: None,
            winget_installed: Vec::new(),
            winget_updates: Vec::new(),
            winget_search_results: Vec::new(),
            office_online_repair: false,
            office_disable_hw_accel: true,
            office_advanced_open: false,
            mapi_stores: Vec::new(),
            gdi_audits: Vec::new(),
            tweak_topic: None,
            win_debloat_step: 0,
            browser_debloat_step: 0,
            tweak_cat_filter: TweakCategoryFilter::All,
            bloat_cat_filter: BloatAppCategoryFilter::All,
            bloat_installed_only: true,
            tweak_env: TweakEnvironmentScan::default(),
            tweak_defaults_seeded: false,
            tweak_bloat_seeded: false,
            selected_tweak_ids: HashSet::new(),
            selected_service_ids: HashSet::new(),
            selected_bloat_ids: HashSet::new(),
            bloat_all_users: true,
            tweak_restart_explorer: true,
            tweak_create_restore_point: false,
            enabled_browsers: HashSet::new(),
            selected_browser_options: HashMap::new(),
            show_uninstalled_browsers: false,
            last_win_debloat_receipt: None,
            last_browser_debloat_receipt: None,
            local_accounts: Vec::new(),
            new_account_is_admin: false,
            domain_reachability: None,
            profile_map: None,
            backup_bookmarks: true,
            backup_certs: true,
            backup_cert_location: CertStoreLocation::CurrentUser,
            backup_cert_format: CertExportFormat::Pfx,
            backup_mirror: false,
            backup_manifest: true,
            last_backup_validation: None,
            update_settings: UpdateSettings::default(),
            update_state: UpdateUiState::Idle,
            last_update_check: None,
            update_check_in_progress: false,
            pending_auto_update: false,
            auto_update_attempted: false,
            notified_update_version: None,
        }
    }
}

impl AppData {
    pub fn is_busy(&self) -> bool {
        self.active_op.is_some()
    }

    /// Deterministic 0-100 endpoint health score derived directly from DiagnosticsEngine findings.
    pub fn health_score(&self) -> u8 {
        let mut penalty: u32 = 0;
        for f in &self.findings {
            penalty += match f.severity {
                FindingSeverity::Critical => 25,
                FindingSeverity::Warning => 12,
                FindingSeverity::Info => 4,
            };
        }
        100u32.saturating_sub(penalty).max(15) as u8
    }

    pub fn catalog_status_for(&self, app_id: &str) -> Option<&CatalogAppStatus> {
        self.catalog_statuses
            .iter()
            .find(|s| s.app_id.eq_ignore_ascii_case(app_id))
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

    pub fn sync_care_selections(&mut self) {
        let valid: HashSet<String> = self.findings.iter().map(|f| f.id.clone()).collect();
        self.care_selected_ids.retain(|id| valid.contains(id));
        if self.care_selected_ids.is_empty() {
            for f in &self.findings {
                if f.recommended_action.is_some() {
                    self.care_selected_ids.insert(f.id.clone());
                }
            }
        }
    }

    pub fn prune_up_to_date_bundle_selections(&mut self) {
        for status in &self.catalog_statuses {
            if status.state == AppVersionState::UpToDate {
                self.selected_bundle_ids.remove(&status.app_id);
            }
        }
    }

    pub fn sync_tweak_env(&mut self, mut env: TweakEnvironmentScan) {
        if !env.bloat_scanned && self.tweak_env.bloat_scanned {
            env.bloat_apps = self.tweak_env.bloat_apps.clone();
            env.bloat_scanned = true;
        }
        self.tweak_env = env;

        let valid_tweaks: HashSet<&str> = self
            .tweak_env
            .tweaks
            .iter()
            .map(|t| t.id.as_str())
            .collect();
        self.selected_tweak_ids
            .retain(|id| valid_tweaks.contains(id.as_str()));

        let valid_services: HashSet<&str> = self
            .tweak_env
            .services
            .iter()
            .map(|s| s.id.as_str())
            .collect();
        self.selected_service_ids
            .retain(|id| valid_services.contains(id.as_str()));

        let valid_bloat: HashSet<&str> = self
            .tweak_env
            .bloat_apps
            .iter()
            .map(|b| b.id.as_str())
            .collect();
        self.selected_bloat_ids
            .retain(|id| valid_bloat.contains(id.as_str()));

        if !self.tweak_defaults_seeded && !self.tweak_env.tweaks.is_empty() {
            for tw in &self.tweak_env.tweaks {
                if tw.default_recommended && tw.state != TweakApplyState::Applied {
                    self.selected_tweak_ids.insert(tw.id.clone());
                }
            }
            for sv in &self.tweak_env.services {
                if sv.default_recommended && sv.state == BloatServiceState::Active {
                    self.selected_service_ids.insert(sv.id.clone());
                }
            }
            for b in &self.tweak_env.browsers {
                if b.installed {
                    self.enabled_browsers.insert(b.browser);
                }
                let entry = self.selected_browser_options.entry(b.browser).or_default();
                if entry.is_empty() {
                    for &opt in BrowserOptionId::ALL {
                        entry.insert(opt);
                    }
                }
            }
            self.tweak_defaults_seeded = true;
        }

        if self.tweak_env.bloat_scanned && !self.tweak_bloat_seeded {
            let mut detected_any = false;
            for app in &self.tweak_env.bloat_apps {
                if app.is_detected() {
                    detected_any = true;
                    if app.safe_recommended {
                        self.selected_bloat_ids.insert(app.id.clone());
                    }
                }
            }
            self.bloat_installed_only = detected_any;
            self.tweak_bloat_seeded = true;
        }
    }

    pub fn select_recommended_tweaks(&mut self) {
        self.selected_tweak_ids.clear();
        for tw in &self.tweak_env.tweaks {
            if tw.default_recommended {
                self.selected_tweak_ids.insert(tw.id.clone());
            }
        }
    }

    pub fn select_recommended_services(&mut self) {
        self.selected_service_ids.clear();
        for sv in &self.tweak_env.services {
            if sv.default_recommended {
                self.selected_service_ids.insert(sv.id.clone());
            }
        }
    }

    pub fn select_recommended_bloat_apps(&mut self) {
        self.selected_bloat_ids.clear();
        let installed_only = self.bloat_installed_only;
        for app in &self.tweak_env.bloat_apps {
            if app.safe_recommended && (!installed_only || app.is_detected()) {
                self.selected_bloat_ids.insert(app.id.clone());
            }
        }
    }

    pub fn select_bloat_preset(&mut self, category: BloatAppCategory) {
        let installed_only = self.bloat_installed_only;
        for app in &self.tweak_env.bloat_apps {
            if app.category == category && (!installed_only || app.is_detected()) {
                self.selected_bloat_ids.insert(app.id.clone());
            }
        }
    }

    pub fn build_windows_debloat_plan(&self) -> WindowsDebloatPlan {
        let tweak_ids = self
            .tweak_env
            .tweaks
            .iter()
            .filter(|t| self.selected_tweak_ids.contains(&t.id))
            .map(|t| t.id.clone())
            .collect();
        let service_ids = self
            .tweak_env
            .services
            .iter()
            .filter(|s| self.selected_service_ids.contains(&s.id))
            .map(|s| s.id.clone())
            .collect();
        let bloat_app_ids = self
            .tweak_env
            .bloat_apps
            .iter()
            .filter(|b| self.selected_bloat_ids.contains(&b.id))
            .map(|b| b.id.clone())
            .collect();
        WindowsDebloatPlan {
            tweak_ids,
            service_ids,
            bloat_app_ids,
            bloat_all_users: self.bloat_all_users,
            restart_explorer: self.tweak_restart_explorer,
            create_restore_point: self.tweak_create_restore_point,
        }
    }

    pub fn build_browser_selection(&self, browser: SupportedBrowser) -> BrowserSelection {
        let selected_set = self.selected_browser_options.get(&browser);
        let option_ids = BrowserOptionId::ALL
            .iter()
            .copied()
            .filter(|opt| selected_set.is_some_and(|s| s.contains(opt)))
            .collect();
        BrowserSelection {
            browser,
            option_ids,
            remove_obsolete: true,
        }
    }

    pub fn build_browser_debloat_plan(&self) -> BrowserDebloatPlan {
        let browsers = SupportedBrowser::ALL
            .iter()
            .copied()
            .filter(|b| self.enabled_browsers.contains(b))
            .map(|b| self.build_browser_selection(b))
            .collect();
        BrowserDebloatPlan { browsers }
    }
}
