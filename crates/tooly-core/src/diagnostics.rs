use crate::domains::{
    IdentityService, OfficeService, OutlookService, PackageService, PrinterService,
    SystemHealthService,
};
use crate::models::{
    DiagnosticFinding, FindingSeverity, LocalAccountItem, RecommendedAction, SpoolerServiceStatus,
    TelemetrySnapshot, WingetStatus, WingetUpdateItem, WorkspaceDomain,
};
use crate::utilities::formatters::format_bytes;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const TEN_GB: u64 = 10 * 1024 * 1024 * 1024;
const TWENTY_FIVE_GB: u64 = 25 * 1024 * 1024 * 1024;
const RECLAIMABLE_INFO_THRESHOLD: u64 = 512 * 1024 * 1024;

/// Diagnosis-first smart triage engine running parallel read-only endpoint probes
/// to produce prioritized, actionable findings for the Overview workspace.
pub struct DiagnosticsEngine {
    system: Arc<SystemHealthService>,
    printers: Arc<PrinterService>,
    office: Arc<OfficeService>,
    outlook: Arc<OutlookService>,
    packages: Arc<PackageService>,
    identity: Arc<IdentityService>,
}

impl DiagnosticsEngine {
    pub fn new(
        system: Arc<SystemHealthService>,
        printers: Arc<PrinterService>,
        office: Arc<OfficeService>,
        outlook: Arc<OutlookService>,
        packages: Arc<PackageService>,
        identity: Arc<IdentityService>,
    ) -> Self {
        Self {
            system,
            printers,
            office,
            outlook,
            packages,
            identity,
        }
    }

    pub async fn run_triage(
        &self,
        telemetry: &TelemetrySnapshot,
        ct: &CancellationToken,
    ) -> Vec<DiagnosticFinding> {
        let (spooler_status, winget_status, updates_res, local_accounts) = tokio::join!(
            self.printers.get_spooler_status(ct),
            self.packages.get_winget_status(ct),
            self.packages.get_available_updates(ct),
            self.identity.get_local_accounts(ct),
        );

        let updates = updates_res.unwrap_or_default();
        self.evaluate_from_probes(
            telemetry,
            &spooler_status,
            &winget_status,
            &updates,
            &local_accounts,
        )
    }

    /// Evaluates endpoint findings using pre-fetched probe results so startup triage
    /// never launches duplicate concurrent `winget.exe` / service queries.
    pub fn evaluate_from_probes(
        &self,
        telemetry: &TelemetrySnapshot,
        spooler_status: &SpoolerServiceStatus,
        winget_status: &WingetStatus,
        updates: &[WingetUpdateItem],
        local_accounts: &[LocalAccountItem],
    ) -> Vec<DiagnosticFinding> {
        let pnp_audit = self.printers.audit_point_and_print_policy();
        let mapi_stores = self.outlook.discover_data_files();
        let excel_gdi = self.office.audit_and_mitigate_gdi_leaks(5000, 8000, false);
        let cleanup_est = self.system.estimate_storage_cleanup(24);

        let mut findings = Vec::new();

        // 1. System drive free space
        if telemetry.system_drive_total_bytes > 0 {
            if telemetry.system_drive_free_bytes < TEN_GB {
                findings.push(DiagnosticFinding {
                    id: "disk_critical".into(),
                    severity: FindingSeverity::Critical,
                    domain: WorkspaceDomain::System,
                    title: format!(
                        "System drive critically low ({} free)",
                        format_bytes(telemetry.system_drive_free_bytes)
                    ),
                    detail: "Less than 10 GB remaining on C:. Windows servicing and Outlook caching may fail.".into(),
                    action_label: Some("Clean Storage".into()),
                    recommended_action: Some(RecommendedAction::RunUnifiedCleanup),
                });
            } else if telemetry.system_drive_free_bytes < TWENTY_FIVE_GB {
                findings.push(DiagnosticFinding {
                    id: "disk_warning".into(),
                    severity: FindingSeverity::Warning,
                    domain: WorkspaceDomain::System,
                    title: format!(
                        "System drive space running low ({} free)",
                        format_bytes(telemetry.system_drive_free_bytes)
                    ),
                    detail: "Less than 25 GB free on C:. Run Unified Storage Cleanup to reclaim cache space.".into(),
                    action_label: Some("Clean Storage".into()),
                    recommended_action: Some(RecommendedAction::RunUnifiedCleanup),
                });
            }
        }

        // 2. Domain Lockout Risk
        if telemetry.part_of_domain && !local_accounts.iter().any(|a| a.is_admin && a.is_enabled) {
            findings.push(DiagnosticFinding {
                id: "domain_lockout_risk".into(),
                severity: FindingSeverity::Critical,
                domain: WorkspaceDomain::Identity,
                title: "Domain workstation has no enabled local Administrator".into(),
                detail: "If domain trust breaks or you disjoin, local administrative access would be locked out.".into(),
                action_label: Some("Enable Built-in Admin".into()),
                recommended_action: Some(RecommendedAction::EnableBuiltInAdmin),
            });
        }

        // 3. Stalled Print Spooler Jobs
        if spooler_status.has_stalled_jobs {
            findings.push(DiagnosticFinding {
                id: "spooler_stalled".into(),
                severity: FindingSeverity::Warning,
                domain: WorkspaceDomain::System,
                title: format!(
                    "Print Spooler has {} pending job file(s) ({})",
                    spooler_status.pending_job_file_count,
                    format_bytes(spooler_status.total_queue_size_bytes)
                ),
                detail: "Stuck .spl/.shd files can block new print jobs across all printers."
                    .into(),
                action_label: Some("Purge Spooler".into()),
                recommended_action: Some(RecommendedAction::PurgeSpoolerQueue),
            });
        }

        // 4. PrintNightmare CVE-2021-1678 Posture
        if pnp_audit.is_vulnerable() {
            findings.push(DiagnosticFinding {
                id: "pnp_cve_2021_1678".into(),
                severity: FindingSeverity::Warning,
                domain: WorkspaceDomain::System,
                title: "Point & Print policy is relaxed (CVE-2021-1678 exposure)".into(),
                detail: pnp_audit.posture_description.clone(),
                action_label: Some("Harden Policy".into()),
                recommended_action: Some(RecommendedAction::HardenPointAndPrint),
            });
        }

        // 5. Outlook MAPI Store approaching legacy 50 GB limit
        for store in &mapi_stores {
            if store.is_approaching_50gb_limit() {
                findings.push(DiagnosticFinding {
                    id: format!("outlook_size_{}", store.display_name),
                    severity: FindingSeverity::Warning,
                    domain: WorkspaceDomain::Apps,
                    title: format!(
                        "Outlook {} '{}' is {} (near 50 GB cap)",
                        store.format_label(),
                        store.display_name,
                        store.formatted_size()
                    ),
                    detail: "Expand Outlook PST/OST limits to 100 GB to prevent mailbox freeze or corruption.".into(),
                    action_label: Some("Expand to 100 GB".into()),
                    recommended_action: Some(RecommendedAction::ExpandOutlook100Gb),
                });
            }
        }

        // 6. Excel GDI handle leak
        if let Some(leaking) = excel_gdi.iter().find(|g| g.flagged) {
            findings.push(DiagnosticFinding {
                id: format!("excel_gdi_{}", leaking.pid),
                severity: FindingSeverity::Warning,
                domain: WorkspaceDomain::Apps,
                title: format!(
                    "Excel PID {} using {} GDI handles",
                    leaking.pid, leaking.gdi_handle_count
                ),
                detail: "High GDI usage causes blank sheets and UI freezes in Microsoft Excel."
                    .into(),
                action_label: Some("Mitigate Excel".into()),
                recommended_action: Some(RecommendedAction::AuditExcelGdi),
            });
        }

        // 7. Winget health & updates
        if !winget_status.healthy {
            findings.push(DiagnosticFinding {
                id: "winget_unhealthy".into(),
                severity: FindingSeverity::Warning,
                domain: WorkspaceDomain::Apps,
                title: "Windows Package Manager (Winget) needs repair".into(),
                detail: winget_status.message.clone(),
                action_label: Some("Repair Winget".into()),
                recommended_action: Some(RecommendedAction::RepairWinget),
            });
        } else if !updates.is_empty() {
            findings.push(DiagnosticFinding {
                id: "winget_updates".into(),
                severity: FindingSeverity::Info,
                domain: WorkspaceDomain::Apps,
                title: format!("{} Winget application update(s) available", updates.len()),
                detail: "Keep installed applications patched with silent batch upgrade.".into(),
                action_label: Some("Upgrade All".into()),
                recommended_action: Some(RecommendedAction::UpgradeAllWinget),
            });
        }

        // 8. Reclaimable storage caches
        let reclaimable = cleanup_est.total_bytes();
        if reclaimable >= RECLAIMABLE_INFO_THRESHOLD {
            findings.push(DiagnosticFinding {
                id: "storage_reclaimable".into(),
                severity: FindingSeverity::Info,
                domain: WorkspaceDomain::System,
                title: format!(
                    "{} reclaimable across caches & temp ({} files)",
                    format_bytes(reclaimable),
                    cleanup_est.file_count
                ),
                detail: "Includes Windows Update downloads, Delivery Optimization, dumps, and >24h temp files.".into(),
                action_label: Some("Clean Now".into()),
                recommended_action: Some(RecommendedAction::RunUnifiedCleanup),
            });
        }

        findings.sort_by_key(|f| f.severity);
        findings
    }
}
