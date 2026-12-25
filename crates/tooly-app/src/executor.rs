use crate::services::AppServices;
use crate::state::{
    ActiveOperation, AppsSegment, IdentitySegment, InspectorTarget, PreFlightSpec, SystemSegment,
    ToolyAction,
};
use crate::theme::{color_amber, color_green, color_red, pill, subtle_chip};
use crate::ui::shell::ToolyWorkbench;
use chrono::Utc;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::{App, Context, Entity, ParentElement, Styled, Window, div, px, rgb};
use std::sync::Arc;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tooly_core::domains::BACKUP_MANIFEST_FILE_NAME;
use tooly_core::models::{
    AdapterDnsConfig, AdapterIpConfig, BackupValidationResult, DomainReachabilityResult,
    GdiAuditResult, LocalAccountItem, MapiDataFileInfo, NetworkAdapterInfo,
    PointAndPrintPolicyAuditResult, PointAndPrintPreset, PrinterInfo, PrinterPortDiagnosticResult,
    SpoolerServiceStatus, StorageCleanupEstimate, UserProfileMap, WingetInstalledApp,
    WingetPackage, WingetStatus, WingetUpdateItem, WorkspaceDomain,
};
use tooly_core::utilities::formatters::format_bytes;
use zeroize::Zeroizing;

/// Builds a Pre-Flight Confirmation specification for impactful or destructive actions.
/// Returns `None` for read-only refreshes, navigation, and lightweight non-destructive actions.
pub fn preflight_spec_for(action: &ToolyAction) -> Option<PreFlightSpec> {
    match action {
        ToolyAction::ScrubOfficeSuite => Some(PreFlightSpec {
            title: "Confirm 6-Phase Clean Office Suite Scrubber".into(),
            summary: "Terminates all 24 Office processes, disables ClickToRun/Office services, deletes scheduled tasks, removes Office registry hives, and cleans residual directories.".into(),
            processes_to_close: vec![
                "WINWORD".into(),
                "EXCEL".into(),
                "POWERPNT".into(),
                "OUTLOOK".into(),
                "TEAMS".into(),
                "ONEDRIVE".into(),
                "OFFICECLICKTORUN (+17 more)".into(),
            ],
            registry_backups: vec![
                r"HKLM\SOFTWARE\Microsoft\Office".into(),
                r"HKCU\Software\Microsoft\Office".into(),
                r"HKLM\SOFTWARE\Microsoft\AppVISV".into(),
            ],
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::DisjoinDomain { workgroup } => Some(PreFlightSpec {
            title: "Confirm Active Directory Domain Disjoin".into(),
            summary: format!(
                "Disjoins this workstation from its Active Directory domain into workgroup '{workgroup}'. Requires a system reboot. Lockout Defense verifies an enabled local Administrator first."
            ),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemoveLocalAccount { username, .. } => Some(PreFlightSpec {
            title: format!("Confirm Removal of Local Account '{username}'"),
            summary: "Deletes the local SAM account, removes its profile folder under C:\\Users, and backs up & removes its ProfileList registry key.".into(),
            processes_to_close: Vec::new(),
            registry_backups: vec![r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList".into()],
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RestoreProfileData { backup_dir, .. } => Some(PreFlightSpec {
            title: "Confirm Verified Profile Restore".into(),
            summary: format!(
                "Validates the SHA-256 manifest in '{backup_dir}' and overwrites matching user profile files. Aborts automatically if any file is missing or corrupted."
            ),
            processes_to_close: vec![
                "OUTLOOK".into(),
                "WINWORD".into(),
                "EXCEL".into(),
                "POWERPNT".into(),
                "chrome".into(),
                "msedge".into(),
            ],
            registry_backups: Vec::new(),
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::ResetWindowsUpdate => Some(PreFlightSpec {
            title: "Confirm Windows Update Component Reset".into(),
            summary: "Stops servicing daemons, archives SoftwareDistribution and catroot2, re-registers 35 Windows Update DLLs, resets Winsock/WinHTTP, and restarts services.".into(),
            processes_to_close: vec!["wuauserv".into(), "cryptsvc".into(), "bits".into(), "msiserver".into()],
            registry_backups: Vec::new(),
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::BlockWindowsUpdates => Some(PreFlightSpec {
            title: "Confirm Blocking Windows Updates".into(),
            summary: "Disables Windows Update services and applies NoAutoUpdate / WaaSMedicSvc registry policies with automatic rollback snapshots.".into(),
            processes_to_close: vec!["wuauserv".into(), "dosvc".into(), "UsoSvc".into(), "bits".into()],
            registry_backups: vec![
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate".into(),
                r"HKLM\SYSTEM\CurrentControlSet\Services\WaaSMedicSvc".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RunUnifiedCleanup {
            temp_age_hours,
            reset_base,
            ..
        } => Some(PreFlightSpec {
            title: "Confirm Unified Storage Cleanup".into(),
            summary: if *reset_base {
                format!(
                    "Cleans WinSxS with /ResetBase (prevents uninstalling superseded Windows updates), WU Downloads, Delivery Optimization, crash dumps, and Temp files older than {temp_age_hours}h."
                )
            } else {
                format!(
                    "Cleans WinSxS Component Store, WU Downloads, Delivery Optimization, crash dumps/archived logs, and Temp files older than {temp_age_hours}h."
                )
            },
            processes_to_close: vec!["wuauserv (brief pause)".into()],
            registry_backups: Vec::new(),
            reversible: false,
            danger: *reset_base,
            action: action.clone(),
        }),
        ToolyAction::CleanWinSxSOnly { reset_base: true } => Some(PreFlightSpec {
            title: "Confirm Deep WinSxS Cleanup (/ResetBase)".into(),
            summary: "Running DISM /StartComponentCleanup /ResetBase permanently removes superseded component versions. Installed updates cannot be uninstalled afterward.".into(),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemediateNetworkStack => Some(PreFlightSpec {
            title: "Confirm Smart Network Stack Reset".into(),
            summary: "Flushes DNS, renews DHCP, clears ARP, resets Winsock, TCP/IP, NLA, and clears Internet Explorer/WinHTTP proxy settings. Active network connections may briefly drop.".into(),
            processes_to_close: vec!["nlasvc".into(), "netprofm".into(), "dhcp".into()],
            registry_backups: vec![
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::ConfigureSmbSharing => Some(PreFlightSpec {
            title: "Confirm SMB File Sharing Remediation".into(),
            summary: "Enables Network Discovery & File/Printer Sharing firewall groups, starts SMB services, enables AllowInsecureGuestAuth and NetBIOS over TCP/IP.".into(),
            processes_to_close: Vec::new(),
            registry_backups: vec![
                r"HKLM\SYSTEM\CurrentControlSet\Services\LanmanWorkstation\Parameters".into(),
                r"HKLM\SYSTEM\CurrentControlSet\Services\NetBT\Parameters".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::ApplyPointAndPrint(PointAndPrintPreset::Compatibility) => Some(PreFlightSpec {
            title: "Confirm Point & Print Compatibility Mode".into(),
            summary: "Relaxes RpcAuthnLevelPrivacyEnabled and RestrictDriverInstallationToAdministrators to 0. Warning: weakens CVE-2021-1678 PrintNightmare mitigation on untrusted networks.".into(),
            processes_to_close: vec!["Spooler (restart)".into()],
            registry_backups: vec![
                r"HKLM\SYSTEM\CurrentControlSet\Control\Print".into(),
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint".into(),
            ],
            reversible: true,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemediatePrinterRole(role) => Some(PreFlightSpec {
            title: format!("Confirm Printer Batch Remediation ({role:?})"),
            summary: "Applies grouped printer policy, ACL, DLL, driver store, and port remediations with automatic pre-mutation registry backups, then restarts Print Spooler.".into(),
            processes_to_close: vec!["spoolsv".into()],
            registry_backups: vec![
                r"HKLM\SYSTEM\CurrentControlSet\Control\Print".into(),
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RunNewDefaultPstPipeline { target_path, .. } => Some(PreFlightSpec {
            title: "Confirm New Default PST Pipeline".into(),
            summary: format!(
                "Closes Outlook, expands PST/OST limits to 100 GB, clones folder hierarchy & migrates inbox rules into '{target_path}', and updates DefaultStorePath."
            ),
            processes_to_close: vec!["OUTLOOK".into()],
            registry_backups: vec![
                r"HKCU\Software\Microsoft\Office\16.0\Outlook\PST".into(),
                r"HKCU\Software\Microsoft\Office\16.0\Outlook\Search".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RelocateMapiStore { dest_dir, .. } => Some(PreFlightSpec {
            title: "Confirm SHA-256 Verified Outlook Store Relocation".into(),
            summary: format!(
                "Closes Outlook, verifies 1.2x free space, copies store to '{dest_dir}' with SHA-256 verification, and swaps symlink (.ost) or updates MAPI registry (.pst)."
            ),
            processes_to_close: vec!["OUTLOOK".into()],
            registry_backups: vec![r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles".into()],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RunDebloatSuite { tool_name, url } => Some(PreFlightSpec {
            title: format!("Confirm Community Script Execution ({tool_name})"),
            summary: format!(
                "Validates HTTPS host/repo whitelist, downloads '{url}' to a temporary file, executes in isolated PowerShell, and deletes the temp script immediately on exit."
            ),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::JoinDomain { domain, .. } => Some(PreFlightSpec {
            title: format!("Confirm Joining Domain '{domain}'"),
            summary: "Invokes Win32_ComputerSystem.JoinDomainOrWorkgroup via WMI. A workstation reboot is required to complete domain enrollment.".into(),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::PlaybookEndpointTuneUp => Some(PreFlightSpec {
            title: "Confirm Playbook: Endpoint Health Tune-Up".into(),
            summary: "Runs a 3-stage maintenance pipeline: (1) DISM RestoreHealth + SFC /scannow, (2) Unified Storage Cleanup, and (3) Winget silent batch upgrades. Cancelable at any stage.".into(),
            processes_to_close: vec!["wuauserv (brief pause)".into()],
            registry_backups: Vec::new(),
            reversible: false,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RollbackRegistryRecord(_) => Some(PreFlightSpec {
            title: "Confirm 1-Click Registry Rollback".into(),
            summary: "Replays the saved UTF-16LE .reg snapshot into Windows Registry, restoring keys and values to their exact pre-mutation state.".into(),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        _ => None,
    }
}

/// Opens the native GPUI Pre-Flight Safety Confirmation Dialog before executing an impactful action.
pub fn open_preflight_dialog(
    spec: PreFlightSpec,
    workbench: Entity<ToolyWorkbench>,
    window: &mut Window,
    cx: &mut App,
) {
    window.open_dialog(cx, move |dialog, _window, cx| {
        let t = cx.theme().clone();
        let spec_body = spec.clone();
        let action_ok = spec.action.clone();
        let wb_ok = workbench.clone();
        let is_danger = spec.danger;

        let confirm_btn = if is_danger {
            Button::new("pf-confirm").small().danger().label("Proceed")
        } else {
            Button::new("pf-confirm")
                .small()
                .primary()
                .label("Run Action")
        };

        dialog
            .centered()
            .w(px(500.0))
            .title(spec.title.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(pill(
                                if is_danger {
                                    "HIGH IMPACT"
                                } else {
                                    "PRE-FLIGHT CHECK"
                                },
                                if is_danger {
                                    rgb(0x7F1D1D).into()
                                } else {
                                    rgb(0x78350F).into()
                                },
                                if is_danger {
                                    rgb(0xFCA5A5).into()
                                } else {
                                    rgb(0xFDE047).into()
                                },
                            ))
                            .child(pill(
                                if spec_body.reversible {
                                    "Reversible (Atomic Snapshot)"
                                } else {
                                    "Not Automatically Reversible"
                                },
                                if spec_body.reversible {
                                    rgb(0x064E3B).into()
                                } else {
                                    rgb(0x1E293B).into()
                                },
                                if spec_body.reversible {
                                    rgb(0x4ADE80).into()
                                } else {
                                    rgb(0xCBD5E1).into()
                                },
                            )),
                    )
                    .child(div().text_sm().child(spec_body.summary))
                    .children((!spec_body.processes_to_close.is_empty()).then(|| {
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(t.secondary.opacity(0.6))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(color_amber())
                                    .child("Processes / Services Managed by ProcessLockGuard:"),
                            )
                            .child(
                                div().flex().flex_wrap().gap(px(4.0)).children(
                                    spec_body
                                        .processes_to_close
                                        .iter()
                                        .map(|p| subtle_chip(p.clone(), cx)),
                                ),
                            )
                    }))
                    .children((!spec_body.registry_backups.is_empty()).then(|| {
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(t.secondary.opacity(0.6))
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .text_color(color_green())
                                    .child("Registry Keys Backed Up Before Mutation:"),
                            )
                            .children(spec_body.registry_backups.iter().map(|k| {
                                div()
                                    .font_family(t.mono_font_family.clone())
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .child(k.clone())
                            }))
                    }))
                    .children(is_danger.then(|| {
                        div()
                            .text_xs()
                            .text_color(color_red())
                            .child("Verify active user work is saved before continuing.")
                    })),
            )
            .footer(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .child(
                        Button::new("pf-cancel")
                            .small()
                            .secondary()
                            .label("Cancel")
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(confirm_btn.on_click(move |_, window, cx| {
                        let act = action_ok.clone();
                        window.close_dialog(cx);
                        wb_ok.update(cx, |this, cx| {
                            this.execute_confirmed(act, window, cx);
                        });
                    })),
            )
    });
}

#[derive(Default)]
struct ActionOutcome {
    ok: bool,
    message: String,
    refresh_triage: bool,
    wu_blocked: Option<bool>,
    storage_estimate: Option<StorageCleanupEstimate>,
    adapters: Option<Vec<NetworkAdapterInfo>>,
    printers: Option<Vec<PrinterInfo>>,
    spooler_status: Option<SpoolerServiceStatus>,
    pnp_audit: Option<PointAndPrintPolicyAuditResult>,
    port_diag: Option<PrinterPortDiagnosticResult>,
    winget_status: Option<WingetStatus>,
    winget_installed: Option<Vec<WingetInstalledApp>>,
    winget_updates: Option<Vec<WingetUpdateItem>>,
    winget_search: Option<Vec<WingetPackage>>,
    mapi_stores: Option<Vec<MapiDataFileInfo>>,
    gdi_audits: Option<Vec<GdiAuditResult>>,
    local_accounts: Option<Vec<LocalAccountItem>>,
    domain_reachability: Option<DomainReachabilityResult>,
    profile_map: Option<UserProfileMap>,
    backup_validation: Option<BackupValidationResult>,
}

impl ActionOutcome {
    fn done(ok: bool, message: impl Into<String>) -> Self {
        Self {
            ok,
            message: message.into(),
            ..Default::default()
        }
    }
}

/// Dispatches an approved `ToolyAction` either synchronously (navigation) or onto the Tokio pool.
pub fn execute_confirmed_action(
    view: &mut ToolyWorkbench,
    action: ToolyAction,
    window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) {
    // Immediate UI-thread navigation & inspector state transitions
    match action {
        ToolyAction::SwitchWorkspace(ws) => {
            view.data.active_workspace = ws;
            view.data.inspector = InspectorTarget::None;
            cx.notify();
            return;
        }
        ToolyAction::SwitchSystemSegment(seg) => {
            view.data.active_workspace = WorkspaceDomain::System;
            view.data.system_segment = seg;
            view.data.inspector = InspectorTarget::None;
            cx.notify();
            return;
        }
        ToolyAction::SwitchAppsSegment(seg) => {
            view.data.active_workspace = WorkspaceDomain::Apps;
            view.data.apps_segment = seg;
            view.data.inspector = InspectorTarget::None;
            cx.notify();
            return;
        }
        ToolyAction::SwitchIdentitySegment(seg) => {
            view.data.active_workspace = WorkspaceDomain::Identity;
            view.data.identity_segment = seg;
            view.data.inspector = InspectorTarget::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenInspector(target) => {
            match &target {
                InspectorTarget::Adapter(name) => {
                    view.data.active_workspace = WorkspaceDomain::System;
                    view.data.system_segment = SystemSegment::Network;
                    view.open_adapter_inspector(name, window, cx);
                }
                InspectorTarget::Printer(_) => {
                    view.data.active_workspace = WorkspaceDomain::System;
                    view.data.system_segment = SystemSegment::Printers;
                    view.data.inspector = target;
                    cx.notify();
                }
                InspectorTarget::MapiStore(fp) => {
                    view.data.active_workspace = WorkspaceDomain::Apps;
                    view.data.apps_segment = AppsSegment::OfficeMail;
                    view.open_mapi_inspector(fp, window, cx);
                }
                InspectorTarget::LocalAccount(_) | InspectorTarget::NewLocalAccount => {
                    view.data.active_workspace = WorkspaceDomain::Identity;
                    view.data.identity_segment = IdentitySegment::AccountsDomain;
                    view.data.inspector = target;
                    cx.notify();
                }
                InspectorTarget::Package { .. } => {
                    view.data.active_workspace = WorkspaceDomain::Apps;
                    view.data.apps_segment = AppsSegment::Packages;
                    view.data.inspector = target;
                    cx.notify();
                }
                InspectorTarget::None => {
                    view.data.inspector = InspectorTarget::None;
                    cx.notify();
                }
            }
            return;
        }
        ToolyAction::RefreshAllTriage => {
            view.run_startup_triage(cx);
            return;
        }
        _ => {}
    }

    if view.data.is_busy() {
        view.services.logger.warn(
            "Workbench",
            "Another operation is currently in progress. Wait for completion or click Cancel.",
        );
        return;
    }

    let op_name = action_display_name(&action);
    let cancel_token = CancellationToken::new();
    view.data.active_op = Some(ActiveOperation {
        name: op_name.clone(),
        started_at: Instant::now(),
        cancel_token: cancel_token.clone(),
    });
    view.data.completion_banner = None;
    cx.notify();

    let services = Arc::clone(&view.services);
    let backup_default_dir = view.inputs.backup_dest_dir.read(cx).value().to_string();
    let temp_age = view.data.temp_age_hours;

    let (tx, rx) = tokio::sync::oneshot::channel::<ActionOutcome>();
    let rt = services.rt.clone();
    let ct_worker = cancel_token;

    rt.spawn(async move {
        let outcome =
            run_action_on_tokio(services, action, backup_default_dir, temp_age, ct_worker).await;
        let _ = tx.send(outcome);
    });

    cx.spawn(async move |this, cx| {
        let outcome = match rx.await {
            Ok(out) => out,
            Err(_) => ActionOutcome::done(false, format!("{op_name} aborted unexpectedly.")),
        };
        let _ = this.update(cx, |view, cx| {
            view.data.active_op = None;
            if let Some(v) = outcome.wu_blocked {
                view.data.wu_blocked = v;
            }
            if let Some(v) = outcome.storage_estimate {
                view.data.storage_estimate = v;
            }
            if let Some(v) = outcome.adapters {
                view.data.adapters = v;
            }
            if let Some(v) = outcome.printers {
                view.data.printers = v;
            }
            if let Some(v) = outcome.spooler_status {
                view.data.spooler_status = Some(v);
            }
            if let Some(v) = outcome.pnp_audit {
                view.data.pnp_audit = Some(v);
            }
            if let Some(v) = outcome.port_diag {
                view.data.last_port_diag = Some(v);
            }
            if let Some(v) = outcome.winget_status {
                view.data.winget_status = Some(v);
            }
            if let Some(v) = outcome.winget_installed {
                view.data.winget_installed = v;
            }
            if let Some(v) = outcome.winget_updates {
                view.data.winget_updates = v;
            }
            if let Some(v) = outcome.winget_search {
                view.data.winget_search_results = v;
            }
            if let Some(v) = outcome.mapi_stores {
                view.data.mapi_stores = v;
            }
            if let Some(v) = outcome.gdi_audits {
                view.data.gdi_audits = v;
            }
            if let Some(v) = outcome.local_accounts {
                view.data.local_accounts = v;
            }
            if let Some(v) = outcome.domain_reachability {
                view.data.domain_reachability = Some(v);
            }
            if let Some(v) = outcome.profile_map {
                view.data.profile_map = Some(v);
            }
            if let Some(v) = outcome.backup_validation {
                view.data.last_backup_validation = Some(v);
            }
            view.data.completion_banner = Some((outcome.ok, outcome.message));
            if outcome.refresh_triage {
                view.run_startup_triage(cx);
            }
            cx.notify();
        });
    })
    .detach();
}

async fn run_action_on_tokio(
    svc: Arc<AppServices>,
    action: ToolyAction,
    default_backup_dir: String,
    temp_age_hours: i64,
    ct: CancellationToken,
) -> ActionOutcome {
    match action {
        // ---- Overview Playbooks ----
        ToolyAction::PlaybookEndpointTuneUp => {
            svc.logger
                .info("Playbook", "Starting Endpoint Health Tune-Up (3 stages)...");
            let mut summary_parts = Vec::new();

            match svc
                .system_health
                .run_dism_sfc_pipeline(None, false, &ct)
                .await
            {
                Ok((dism, sfc)) => summary_parts.push(format!(
                    "DISM={}, SFC={}",
                    if dism.success { "OK" } else { "WARN" },
                    if sfc.success { "OK" } else { "WARN" }
                )),
                Err(e) => {
                    return ActionOutcome::done(false, format!("Tune-Up halted at Stage 1: {e}"));
                }
            }
            if ct.is_cancelled() {
                return ActionOutcome::done(false, "Endpoint Health Tune-Up cancelled.");
            }

            match svc
                .system_health
                .run_unified_disk_cleanup(temp_age_hours, false, None, &ct)
                .await
            {
                Ok(clean) => {
                    summary_parts.push(format!("Cleaned {}", format_bytes(clean.bytes_reclaimed)))
                }
                Err(e) => {
                    return ActionOutcome::done(false, format!("Tune-Up halted at Stage 2: {e}"));
                }
            }
            if ct.is_cancelled() {
                return ActionOutcome::done(false, "Endpoint Health Tune-Up cancelled.");
            }

            let wg_ok = svc
                .packages
                .update_all_packages(&ct)
                .await
                .map(|r| r.exit_code == 0 || r.exit_code == -1_978_335_135)
                .unwrap_or(false);
            summary_parts.push(format!("Winget={}", if wg_ok { "OK" } else { "Partial" }));

            let mut out = ActionOutcome::done(
                true,
                format!(
                    "Endpoint Health Tune-Up finished: {}",
                    summary_parts.join(" | ")
                ),
            );
            out.storage_estimate = Some(svc.system_health.estimate_storage_cleanup(temp_age_hours));
            out.refresh_triage = true;
            out
        }
        ToolyAction::PlaybookQuickSupportBackup => {
            let stamp = Utc::now().format("%Y%m%d_%H%M%S");
            let base = if default_backup_dir.trim().is_empty() {
                r"C:\ToolyBackups".to_string()
            } else {
                default_backup_dir.trim_end_matches(['\\', '/']).to_string()
            };
            let dest = format!("{base}\\QuickSupport_{stamp}");
            run_profile_backup_flow(
                svc,
                None,
                dest,
                true,
                false,
                tooly_core::models::CertStoreLocation::CurrentUser,
                tooly_core::models::CertExportFormat::Cer,
                String::new(),
                false,
                true,
                &ct,
            )
            .await
        }

        // ---- System -> OS Health ----
        ToolyAction::RunDismSfcCombo {
            wim_source,
            limit_access,
        } => match svc
            .system_health
            .run_dism_sfc_pipeline(wim_source.as_deref(), limit_access, &ct)
            .await
        {
            Ok((dism, sfc)) => {
                let ok = dism.success && sfc.success;
                ActionOutcome::done(
                    ok,
                    format!(
                        "DISM (exit {}) + SFC (exit {}, repaired={}) completed.",
                        dism.exit_code, sfc.exit_code, sfc.successfully_repaired
                    ),
                )
            }
            Err(e) => ActionOutcome::done(false, format!("DISM+SFC error: {e}")),
        },
        ToolyAction::RunSfcOnly => match svc.system_health.run_sfc_scan(&ct).await {
            Ok(sfc) => ActionOutcome::done(
                sfc.success,
                format!(
                    "SFC /scannow finished (exit {}, violations={}, repaired={}).",
                    sfc.exit_code, sfc.integrity_violations_found, sfc.successfully_repaired
                ),
            ),
            Err(e) => ActionOutcome::done(false, format!("SFC error: {e}")),
        },
        ToolyAction::RunDismOnly {
            wim_source,
            limit_access,
        } => match svc
            .system_health
            .run_dism_restore_health(wim_source.as_deref(), limit_access, &ct)
            .await
        {
            Ok(dism) => ActionOutcome::done(
                dism.success,
                format!(
                    "DISM RestoreHealth finished (exit {}, reboot_required={}).",
                    dism.exit_code, dism.needs_reboot
                ),
            ),
            Err(e) => ActionOutcome::done(false, format!("DISM error: {e}")),
        },
        ToolyAction::ResetWindowsUpdate => {
            match svc.system_health.reset_windows_update_components(&ct).await {
                Ok(r) => ActionOutcome::done(r.success, r.message),
                Err(e) => ActionOutcome::done(false, format!("Windows Update reset error: {e}")),
            }
        }
        ToolyAction::BlockWindowsUpdates => {
            match svc.system_health.block_windows_updates(&ct).await {
                Ok(r) => {
                    let mut out = ActionOutcome::done(r.success, r.message);
                    out.wu_blocked = Some(r.is_blocked);
                    out
                }
                Err(e) => ActionOutcome::done(false, format!("Block Windows Updates error: {e}")),
            }
        }
        ToolyAction::UnblockWindowsUpdates => {
            match svc.system_health.unblock_windows_updates(&ct).await {
                Ok(r) => {
                    let mut out = ActionOutcome::done(r.success, r.message);
                    out.wu_blocked = Some(r.is_blocked);
                    out
                }
                Err(e) => ActionOutcome::done(false, format!("Unblock Windows Updates error: {e}")),
            }
        }
        ToolyAction::RepairWmi => match svc.system_health.repair_wmi_repository(&ct).await {
            Ok(r) => ActionOutcome::done(
                r.success,
                format!(
                    "WMI repair finished (consistent={}, salvaged={}, reset={}).",
                    r.is_consistent, r.salvaged, r.reset
                ),
            ),
            Err(e) => ActionOutcome::done(false, format!("WMI repair error: {e}")),
        },
        ToolyAction::SyncSystemTime => match svc.system_health.sync_system_time(None, &ct).await {
            Ok(r) => ActionOutcome::done(r.success, r.message),
            Err(e) => ActionOutcome::done(false, format!("Time sync error: {e}")),
        },
        ToolyAction::RunUnifiedCleanup {
            temp_age_hours: hours,
            reset_base,
            save_manifest,
        } => {
            let manifest_path = save_manifest.then(|| {
                let ts = Utc::now().format("%Y%m%d_%H%M%S");
                svc.file_logger
                    .logs_dir()
                    .join(format!("CleanupManifest_{ts}.json"))
                    .to_string_lossy()
                    .into_owned()
            });
            match svc
                .system_health
                .run_unified_disk_cleanup(hours, reset_base, manifest_path.as_deref(), &ct)
                .await
            {
                Ok(r) => {
                    let mut out = ActionOutcome::done(
                        r.success || r.files_deleted > 0,
                        format!(
                            "Unified Cleanup reclaimed {} ({} deleted, {} skipped).",
                            format_bytes(r.bytes_reclaimed),
                            r.files_deleted,
                            r.files_skipped
                        ),
                    );
                    out.storage_estimate = Some(svc.system_health.estimate_storage_cleanup(hours));
                    out.refresh_triage = true;
                    out
                }
                Err(e) => ActionOutcome::done(false, format!("Storage cleanup error: {e}")),
            }
        }
        ToolyAction::CleanWinSxSOnly { reset_base } => {
            match svc.system_health.clean_win_sxs(reset_base, &ct).await {
                Ok(r) => ActionOutcome::done(
                    r.success,
                    format!("WinSxS cleanup completed (exit {}).", r.exit_code),
                ),
                Err(e) => ActionOutcome::done(false, format!("WinSxS cleanup error: {e}")),
            }
        }

        // ---- System -> Network ----
        ToolyAction::RemediateNetworkStack => {
            let r = svc.net_orch.remediate_network_stack(&ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.adapters = Some(svc.net_orch.get_adapters());
            out
        }
        ToolyAction::FlushDns => {
            let ok = svc.net_orch.flush_dns(&ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    "DNS cache flushed & re-registered."
                } else {
                    "DNS flush failed."
                },
            )
        }
        ToolyAction::RenewDhcp => {
            let ok = svc.net_orch.release_renew_dhcp(&ct).await;
            let mut out = ActionOutcome::done(
                ok,
                if ok {
                    "DHCP leases renewed."
                } else {
                    "DHCP renewal failed."
                },
            );
            out.adapters = Some(svc.net_orch.get_adapters());
            out
        }
        ToolyAction::ClearArp => {
            let ok = svc.net_orch.clear_arp_and_route_cache(&ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    "ARP & route cache cleared."
                } else {
                    "ARP clear failed."
                },
            )
        }
        ToolyAction::ResetWinsock => {
            let ok = svc.net_orch.reset_winsock(&ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    "Winsock catalog reset (reboot recommended)."
                } else {
                    "Winsock reset failed."
                },
            )
        }
        ToolyAction::ResetTcpIp => {
            let ok = svc.net_orch.reset_tcp_ip_stack(&ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    "TCP/IP stack reset (reboot recommended)."
                } else {
                    "TCP/IP reset failed."
                },
            )
        }
        ToolyAction::ConfigureSmbSharing => {
            let r = svc.net_orch.configure_smb_sharing(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::RefreshAdapters => {
            let adapters = svc.net_orch.get_adapters();
            let count = adapters.len();
            let mut out = ActionOutcome::done(true, format!("Loaded {count} network adapter(s)."));
            out.adapters = Some(adapters);
            out
        }
        ToolyAction::AdapterRestart(name) => match svc.net_orch.restart_adapter(&name, &ct).await {
            Ok(ok) => {
                let mut out = ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Restarted adapter '{name}'.")
                    } else {
                        format!("Failed to restart adapter '{name}'.")
                    },
                );
                out.adapters = Some(svc.net_orch.get_adapters());
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::AdapterToggle { name, enable } => {
            let res = if enable {
                svc.net_orch.enable_adapter(&name, &ct).await
            } else {
                svc.net_orch.disable_adapter(&name, &ct).await
            };
            match res {
                Ok(ok) => {
                    let verb = if enable { "Enabled" } else { "Disabled" };
                    let mut out = ActionOutcome::done(ok, format!("{verb} adapter '{name}'."));
                    out.adapters = Some(svc.net_orch.get_adapters());
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::AdapterRenewDhcp(name) => {
            match svc.net_orch.release_renew_adapter_dhcp(&name, &ct).await {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(ok, format!("DHCP renewed on '{name}'."));
                    out.adapters = Some(svc.net_orch.get_adapters());
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::AdapterApplyIp {
            name,
            use_dhcp,
            ip,
            mask,
            gateway,
        } => {
            let cfg = AdapterIpConfig {
                use_dhcp,
                ip_address: (!ip.trim().is_empty()).then_some(ip),
                subnet_mask: (!mask.trim().is_empty()).then_some(mask),
                default_gateway: (!gateway.trim().is_empty()).then_some(gateway),
            };
            match svc.net_orch.set_adapter_ip(&name, &cfg, &ct).await {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            format!("Applied IPv4 configuration on '{name}'.")
                        } else {
                            format!("Failed to apply IPv4 on '{name}'.")
                        },
                    );
                    out.adapters = Some(svc.net_orch.get_adapters());
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::AdapterApplyDns {
            name,
            use_dhcp,
            primary,
            alternate,
        } => {
            let cfg = AdapterDnsConfig {
                use_dhcp,
                preferred_dns: (!primary.trim().is_empty()).then_some(primary),
                alternate_dns: (!alternate.trim().is_empty()).then_some(alternate),
            };
            match svc.net_orch.set_adapter_dns(&name, &cfg, &ct).await {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            format!("Applied DNS settings on '{name}'.")
                        } else {
                            format!("Failed to apply DNS on '{name}'.")
                        },
                    );
                    out.adapters = Some(svc.net_orch.get_adapters());
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::AdapterApplyMtu { name, mtu } => {
            match svc.net_orch.set_adapter_mtu(&name, mtu, &ct).await {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Applied MTU {mtu} on '{name}'.")
                    } else {
                        format!("Failed to apply MTU {mtu} on '{name}'.")
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }

        // ---- System -> Printers ----
        ToolyAction::RefreshPrinters => {
            let printers = svc.printers.get_printers();
            let spooler = svc.printers.get_spooler_status(&ct).await;
            let pnp = svc.printers.audit_point_and_print_policy();
            let mut out = ActionOutcome::done(
                true,
                format!("Loaded {} installed printer(s).", printers.len()),
            );
            out.printers = Some(printers);
            out.spooler_status = Some(spooler);
            out.pnp_audit = Some(pnp);
            out
        }
        ToolyAction::PurgeSpoolerQueue => {
            let r = svc.printers.purge_spooler_queue(&ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.spooler_status = Some(svc.printers.get_spooler_status(&ct).await);
            out.refresh_triage = true;
            out
        }
        ToolyAction::RegisterSpoolerComponents => {
            let ok = svc.printers.register_spooler_components(&ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    "Re-registered printui.dll, prntvpt.dll, prnprov.mof & RPCSS dependency."
                } else {
                    "One or more spooler components failed to register."
                },
            )
        }
        ToolyAction::ResetNePorts => {
            let (removed, _) = svc.printers.reset_ne_port_bindings();
            ActionOutcome::done(
                true,
                format!("Removed {removed} orphaned NeXX port binding(s)."),
            )
        }
        ToolyAction::RefreshUncPrinters => {
            let r = svc
                .printers
                .reset_printer_connections(true, None, &ct)
                .await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.printers = Some(svc.printers.get_printers());
            out
        }
        ToolyAction::ApplyPointAndPrint(preset) => {
            let (ok, _) = svc.printers.apply_point_and_print_preset(preset, &ct).await;
            let mut out =
                ActionOutcome::done(ok, format!("Applied Point & Print preset ({preset:?})."));
            out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
            out.refresh_triage = true;
            out
        }
        ToolyAction::RemediatePrinterCode(code) => {
            let r = svc.printers.remediate_printer_error(&code, &ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.spooler_status = Some(svc.printers.get_spooler_status(&ct).await);
            out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
            out.refresh_triage = true;
            out
        }
        ToolyAction::RemediatePrinterRole(role) => {
            let r = svc.printers.remediate_role(role, &ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.spooler_status = Some(svc.printers.get_spooler_status(&ct).await);
            out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
            out.printers = Some(svc.printers.get_printers());
            out.refresh_triage = true;
            out
        }
        ToolyAction::DiagnosePrinterPorts(host) => {
            match svc.net_orch.diagnose_printer_ports(&host).await {
                Ok(d) => {
                    let mut out = ActionOutcome::done(true, d.summary.clone());
                    out.port_diag = Some(d);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::PrinterTestPage(name) => {
            let ok = svc.printers.print_test_page(&name, &ct).await;
            ActionOutcome::done(
                ok,
                if ok {
                    format!("Sent test page to '{name}'.")
                } else {
                    format!("Failed to print test page on '{name}'.")
                },
            )
        }
        ToolyAction::PrinterPurgeQueue(name) => {
            let ok = svc.printers.purge_printer_queue(&name);
            let mut out = ActionOutcome::done(
                ok,
                if ok {
                    format!("Purged print queue for '{name}'.")
                } else {
                    format!("Failed to purge queue for '{name}'.")
                },
            );
            out.printers = Some(svc.printers.get_printers());
            out
        }
        ToolyAction::PrinterSetDefault(name) => {
            let ok = svc.printers.set_default_printer(&name, &ct).await;
            let mut out = ActionOutcome::done(
                ok,
                if ok {
                    format!("Set '{name}' as default printer.")
                } else {
                    format!("Failed to set '{name}' as default printer.")
                },
            );
            out.printers = Some(svc.printers.get_printers());
            out
        }
        ToolyAction::PrinterResetConnection(name) => {
            let r = svc
                .printers
                .reset_printer_connections(false, Some(&name), &ct)
                .await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.printers = Some(svc.printers.get_printers());
            out
        }

        // ---- Apps -> Packages & Winget ----
        ToolyAction::InstallCatalogApp {
            app_id,
            create_shortcuts,
        } => {
            let r = svc
                .packages
                .install_application(&app_id, create_shortcuts, &ct)
                .await;
            ActionOutcome::done(
                r.success,
                format!("{} ({}): {}", r.display_name, r.method_used, r.message),
            )
        }
        ToolyAction::InstallSelectedBundle {
            app_ids,
            create_shortcuts,
        } => {
            let results = svc
                .packages
                .install_batch(&app_ids, create_shortcuts, &ct)
                .await;
            let ok_count = results.iter().filter(|r| r.success).count();
            let total = results.len();
            ActionOutcome::done(
                ok_count == total && total > 0,
                format!("Enterprise batch install finished: {ok_count}/{total} succeeded."),
            )
        }
        ToolyAction::WingetRefreshStatus => {
            let st = svc.packages.get_winget_status(&ct).await;
            let msg = st.message.clone();
            let ok = st.healthy;
            let mut out = ActionOutcome::done(ok, msg);
            out.winget_status = Some(st);
            out
        }
        ToolyAction::WingetRepairSources => match svc.packages.repair_winget(&ct).await {
            Ok(ok) => {
                let mut out = ActionOutcome::done(
                    ok,
                    if ok {
                        "Winget sources reset successfully."
                    } else {
                        "Winget source reset returned an error."
                    },
                );
                out.winget_status = Some(svc.packages.get_winget_status(&ct).await);
                out.refresh_triage = true;
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::WingetUpgradeAll => match svc.packages.update_all_packages(&ct).await {
            Ok(r) => {
                let ok = r.exit_code == 0 || r.exit_code == -1_978_335_135;
                let mut out = ActionOutcome::done(
                    ok,
                    if ok {
                        "Winget upgrade --all completed."
                    } else {
                        "Winget upgrade --all finished with errors."
                    },
                );
                if let Ok(upd) = svc.packages.get_available_updates(&ct).await {
                    out.winget_updates = Some(upd);
                }
                out.refresh_triage = true;
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::WingetSearch(query) => match svc.packages.search_packages(&query, &ct).await {
            Ok(list) => {
                let n = list.len();
                let mut out =
                    ActionOutcome::done(true, format!("Winget search returned {n} package(s)."));
                out.winget_search = Some(list);
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::WingetLoadInstalled => {
            match svc.packages.get_installed_applications(&ct).await {
                Ok(list) => {
                    let n = list.len();
                    let mut out = ActionOutcome::done(
                        true,
                        format!("Loaded {n} Winget installed application(s)."),
                    );
                    out.winget_installed = Some(list);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::WingetCheckUpdates => match svc.packages.get_available_updates(&ct).await {
            Ok(list) => {
                let n = list.len();
                let mut out =
                    ActionOutcome::done(true, format!("Found {n} Winget application update(s)."));
                out.winget_updates = Some(list);
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::WingetInstallPackage(id) => {
            match svc.packages.install_winget_package(&id, &ct).await {
                Ok(r) => ActionOutcome::done(r.success, r.message),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::WingetUpgradePackage(id) => {
            match svc.packages.upgrade_winget_package(&id, &ct).await {
                Ok(r) => {
                    let mut out = ActionOutcome::done(r.success, r.message);
                    if let Ok(upd) = svc.packages.get_available_updates(&ct).await {
                        out.winget_updates = Some(upd);
                    }
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::WingetUninstallPackage(id) => {
            match svc.packages.uninstall_winget_package(&id, &ct).await {
                Ok(r) => {
                    let mut out = ActionOutcome::done(r.success, r.message);
                    if let Ok(inst) = svc.packages.get_installed_applications(&ct).await {
                        out.winget_installed = Some(inst);
                    }
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }

        // ---- Apps -> Office & Mail ----
        ToolyAction::WordQuickRepair => {
            let r = svc.office.word_quick_repair(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::ExcelQuickRepair => {
            let r = svc.office.excel_quick_repair(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::PowerPointQuickRepair => {
            let r = svc.office.powerpoint_quick_repair(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::AuditExcelGdi => {
            let audits = svc.office.audit_and_mitigate_gdi_leaks(5000, 8000, true);
            let flagged = audits.iter().filter(|a| a.flagged).count();
            let mut out = ActionOutcome::done(
                true,
                format!(
                    "Audited {} Excel process(es); {flagged} flagged for GDI leak mitigation.",
                    audits.len()
                ),
            );
            out.gdi_audits = Some(audits);
            out.refresh_triage = true;
            out
        }
        ToolyAction::RunClickToRunRepair { online } => {
            match svc.office.run_click_to_run_repair(online, &ct).await {
                Ok(r) => ActionOutcome::done(
                    r.exit_code == 0,
                    format!(
                        "Office Click-to-Run {} repair exited with code {}.",
                        if online { "Online" } else { "Quick" },
                        r.exit_code
                    ),
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::RepairClickToRunService => {
            match svc.office.repair_click_to_run_service(&ct).await {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        "ClickToRunSvc configured & started; 0-byte release XMLs cleaned."
                    } else {
                        "ClickToRunSvc failed to start."
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::ResetOfficeIdentity => {
            let r = svc.office.reset_office_identity_cache(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::SetOfficeHardwareAccel { disable } => {
            let r = svc.office.set_hardware_acceleration(disable, &ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::CloseOfficeProcesses => {
            let ok = svc
                .office
                .terminate_office_processes(Some(std::time::Duration::from_secs(3)), &ct)
                .await;
            ActionOutcome::done(
                ok,
                if ok {
                    "All Microsoft Office processes closed cleanly."
                } else {
                    "Some Office processes could not be closed."
                },
            )
        }
        ToolyAction::ScrubOfficeSuite => {
            let r = svc.office.scrub_office_suite_cleanly(&ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.refresh_triage = true;
            out
        }
        ToolyAction::RefreshMapiStores => {
            let stores = svc.outlook.discover_data_files();
            let mut out = ActionOutcome::done(
                true,
                format!("Discovered {} Outlook MAPI store(s).", stores.len()),
            );
            out.mapi_stores = Some(stores);
            out
        }
        ToolyAction::ExpandOutlook100Gb => {
            let r = svc.outlook.expand_data_file_limits_to_100gb(&ct).await;
            let mut out = ActionOutcome::done(r.success, r.message);
            out.refresh_triage = true;
            out
        }
        ToolyAction::QuickMailRepair { profile_name } => {
            let r = svc
                .outlook
                .quick_mail_and_cache_repair(profile_name.as_deref(), &ct)
                .await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::InspectStoreCompaction {
            file_path,
            launch_scanpst,
        } => match svc
            .outlook
            .inspect_store_for_compaction(&file_path, launch_scanpst, &ct)
            .await
        {
            Ok(insp) => ActionOutcome::done(insp.is_valid_pst_header, insp.guidance),
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::RunNewDefaultPstPipeline {
            source_path,
            target_path,
        } => match svc
            .outlook
            .run_new_default_pst_pipeline(&target_path, source_path.as_deref(), &ct)
            .await
        {
            Ok(r) => {
                let mut out = ActionOutcome::done(r.success, r.message);
                out.mapi_stores = Some(svc.outlook.discover_data_files());
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::RelocateMapiStore {
            source_path,
            dest_dir,
            registry_path,
        } => match svc
            .outlook
            .relocate_data_file(&source_path, &dest_dir, registry_path.as_deref(), &ct)
            .await
        {
            Ok(r) => {
                let mut out = ActionOutcome::done(r.success, r.message);
                out.mapi_stores = Some(svc.outlook.discover_data_files());
                out
            }
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },
        ToolyAction::BackupMapiStore {
            source_path,
            backup_dir,
        } => match svc
            .outlook
            .backup_data_file(&source_path, &backup_dir, &ct)
            .await
        {
            Ok(r) => ActionOutcome::done(r.success, r.message),
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },

        // ---- Apps -> Tuning ----
        ToolyAction::SetDefaultBrowserChrome => {
            let r = svc
                .tuning
                .set_default_browser("chrome.exe", true, &ct)
                .await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::SetDefaultPdfFoxit => {
            let r = svc
                .tuning
                .set_default_pdf_viewer("FoxitPDFReader.exe", true, &ct)
                .await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::ConfigureUblockPolicy => {
            let r = svc.tuning.configure_ublock_origin_lite_policy(&ct).await;
            ActionOutcome::done(r.success, r.message)
        }
        ToolyAction::RunDebloatSuite { tool_name, url } => match svc
            .tuning
            .execute_debloat_script(&tool_name, &url, &ct)
            .await
        {
            Ok(r) => ActionOutcome::done(r.execution_success, r.message),
            Err(e) => ActionOutcome::done(false, e.to_string()),
        },

        // ---- Identity -> Accounts & Domain ----
        ToolyAction::RefreshLocalAccounts => {
            let accs = svc.identity.get_local_accounts(&ct).await;
            let mut out =
                ActionOutcome::done(true, format!("Loaded {} local account(s).", accs.len()));
            out.local_accounts = Some(accs);
            out
        }
        ToolyAction::EnableBuiltInAdmin => {
            match svc.identity.enable_built_in_administrator(&ct).await {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            "Built-in Administrator (SID -500) enabled."
                        } else {
                            "Failed to enable built-in Administrator."
                        },
                    );
                    out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                    out.refresh_triage = true;
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::CreateLocalAccount {
            username,
            password,
            description,
            is_admin,
        } => {
            let sec = Zeroizing::new(password);
            let desc = (!description.trim().is_empty()).then_some(description.as_str());
            match svc
                .identity
                .create_local_account(&username, &sec, desc, is_admin, &ct)
                .await
            {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            format!("Created local account '{username}'.")
                        } else {
                            format!("Failed to create local account '{username}'.")
                        },
                    );
                    out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::UnlockLocalAccount(username) => {
            match svc.identity.unlock_local_account(&username, &ct).await {
                Ok(ok) => {
                    let mut out =
                        ActionOutcome::done(ok, format!("Unlocked account '{username}'."));
                    out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::ToggleLocalAccount { username, enable } => {
            match svc
                .identity
                .set_account_enabled(&username, enable, &ct)
                .await
            {
                Ok(ok) => {
                    let verb = if enable { "Enabled" } else { "Disabled" };
                    let mut out = ActionOutcome::done(ok, format!("{verb} account '{username}'."));
                    out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::ResetLocalAccountPassword { username, password } => {
            let sec = Zeroizing::new(password);
            match svc.identity.reset_user_password(&username, &sec, &ct).await {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Password updated for '{username}'.")
                    } else {
                        format!("Failed to reset password for '{username}'.")
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::RemoveLocalAccount { username, sid } => {
            match svc
                .identity
                .remove_local_account(&username, sid.as_deref(), &ct)
                .await
            {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            format!("Removed local account '{username}'.")
                        } else {
                            format!("Failed to remove local account '{username}'.")
                        },
                    );
                    out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::TestDomainReachability(domain) => {
            match svc.identity.test_domain_reachability(&domain).await {
                Ok(r) => {
                    let mut out =
                        ActionOutcome::done(r.is_reachable, r.diagnostics_summary.clone());
                    out.domain_reachability = Some(r);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::UnlockDomainUser { domain, username } => {
            match svc
                .identity
                .unlock_domain_user(&domain, &username, &ct)
                .await
            {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Unlocked domain user '{username}'.")
                    } else {
                        format!("Failed to unlock domain user '{username}'.")
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::JoinDomain {
            domain,
            username,
            password,
        } => {
            let sec = (!password.is_empty()).then(|| Zeroizing::new(password));
            let u = (!username.trim().is_empty()).then_some(username.as_str());
            match svc.identity.join_domain(&domain, u, sec.as_ref()) {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Joined domain '{domain}'. Reboot required.")
                    } else {
                        format!("Failed to join domain '{domain}'.")
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::DisjoinDomain { workgroup } => {
            match svc.identity.disjoin_domain(&workgroup, &ct).await {
                Ok(ok) => ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Disjoined into workgroup '{workgroup}'. Reboot required.")
                    } else {
                        "Domain disjoin failed.".into()
                    },
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }

        // ---- Identity -> Profile Backup & Restore ----
        ToolyAction::ExecuteProfileBackup {
            username,
            dest_dir,
            include_bookmarks,
            include_certs,
            cert_location,
            cert_format,
            cert_password,
            mirror,
            create_manifest,
        } => {
            run_profile_backup_flow(
                svc,
                username,
                dest_dir,
                include_bookmarks,
                include_certs,
                cert_location,
                cert_format,
                cert_password,
                mirror,
                create_manifest,
                &ct,
            )
            .await
        }
        ToolyAction::ValidateBackupManifest { backup_dir } => {
            let manifest_path = format!(
                "{}\\{BACKUP_MANIFEST_FILE_NAME}",
                backup_dir.trim_end_matches(['\\', '/'])
            );
            match svc
                .backup
                .validate_backup_manifest(&backup_dir, &manifest_path, &ct)
                .await
            {
                Ok(val) => {
                    let msg = format!(
                        "Backup validation {}: {} matched, {} missing, {} corrupted.",
                        if val.is_intact { "PASSED" } else { "FAILED" },
                        val.matched_count,
                        val.missing_count,
                        val.corrupted_count
                    );
                    let mut out = ActionOutcome::done(val.is_intact, msg);
                    out.backup_validation = Some(val);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }
        ToolyAction::RestoreProfileData {
            backup_dir,
            target_user,
        } => {
            let manifest_path = format!(
                "{}\\{BACKUP_MANIFEST_FILE_NAME}",
                backup_dir.trim_end_matches(['\\', '/'])
            );
            match svc
                .backup
                .restore_profile_data(&backup_dir, &manifest_path, target_user.as_deref(), &ct)
                .await
            {
                Ok(r) => ActionOutcome::done(r.success, r.message),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }

        // ---- Safety -> 1-Click Registry Rollback ----
        ToolyAction::RollbackRegistryRecord(record_id) => {
            match svc.atomic_registry.rollback_by_id(&record_id) {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            "Registry snapshot rolled back successfully."
                        } else {
                            "Registry rollback failed."
                        },
                    );
                    out.wu_blocked = Some(svc.system_health.is_windows_updates_blocked());
                    out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
                    out.refresh_triage = true;
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            }
        }

        // Navigation variants already handled synchronously
        _ => ActionOutcome::done(true, "Done"),
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_profile_backup_flow(
    svc: Arc<AppServices>,
    username: Option<String>,
    dest_dir: String,
    include_bookmarks: bool,
    include_certs: bool,
    cert_location: tooly_core::models::CertStoreLocation,
    cert_format: tooly_core::models::CertExportFormat,
    cert_password: String,
    mirror: bool,
    create_manifest: bool,
    ct: &CancellationToken,
) -> ActionOutcome {
    let dest = dest_dir.trim().trim_end_matches(['\\', '/']).to_string();
    if dest.is_empty() {
        return ActionOutcome::done(false, "Backup destination folder cannot be empty.");
    }

    let profile = svc.backup.get_user_profile_map(username.as_deref());
    let mut synced_folders = 0usize;
    let mut notes = Vec::new();

    for (label, src) in [
        ("Desktop", &profile.desktop_path),
        ("Documents", &profile.documents_path),
        ("Downloads", &profile.downloads_path),
        ("Favorites", &profile.favorites_path),
        ("Pictures", &profile.pictures_path),
    ] {
        if ct.is_cancelled() {
            return ActionOutcome::done(false, "Profile backup cancelled.");
        }
        if !svc.fs.dir_exists(src) {
            continue;
        }
        let target = format!("{dest}\\{label}");
        match svc.backup.run_robocopy_sync(src, &target, mirror, ct).await {
            Ok(r) if r.is_success => synced_folders += 1,
            Ok(r) => notes.push(format!("{label}: Robocopy exit {}", r.exit_code)),
            Err(e) => return ActionOutcome::done(false, format!("Backup error on {label}: {e}")),
        }
    }

    if include_bookmarks {
        let bm_dir = format!("{dest}\\Bookmarks");
        if let Ok(bms) = svc.backup.export_browser_bookmarks(&bm_dir, ct).await {
            notes.push(format!("{} bookmark file(s)", bms.len()));
        }
    }

    if include_certs {
        let cert_dir = format!("{dest}\\Certificates");
        let sec_pw = (!cert_password.is_empty()).then(|| Zeroizing::new(cert_password));
        match svc.backup.export_certificates(
            "MY",
            cert_location,
            cert_format,
            &cert_dir,
            sec_pw.as_ref(),
        ) {
            Ok(c) => notes.push(format!("{} cert(s)", c.exported_count)),
            Err(e) => notes.push(format!("Cert export warning: {e}")),
        }
    }

    if create_manifest {
        let mpath = format!("{dest}\\{BACKUP_MANIFEST_FILE_NAME}");
        match svc.backup.create_backup_manifest(&dest, &mpath, ct).await {
            Ok(m) => notes.push(format!("Manifest: {} file(s)", m.files.len())),
            Err(e) => return ActionOutcome::done(false, format!("Manifest creation failed: {e}")),
        }
    }

    let detail = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let mut out = ActionOutcome::done(
        true,
        format!("Profile backup completed to '{dest}': {synced_folders} folder(s) synced{detail}."),
    );
    out.profile_map = Some(profile);
    out
}

fn action_display_name(action: &ToolyAction) -> String {
    match action {
        ToolyAction::PlaybookEndpointTuneUp => "Playbook: Endpoint Health Tune-Up".into(),
        ToolyAction::PlaybookQuickSupportBackup => "Playbook: Quick Support Backup".into(),
        ToolyAction::RunDismSfcCombo { .. } => "DISM + SFC System Repair".into(),
        ToolyAction::RunSfcOnly => "SFC /scannow".into(),
        ToolyAction::RunDismOnly { .. } => "DISM RestoreHealth".into(),
        ToolyAction::ResetWindowsUpdate => "Windows Update Reset".into(),
        ToolyAction::BlockWindowsUpdates => "Block Windows Updates".into(),
        ToolyAction::UnblockWindowsUpdates => "Unblock Windows Updates".into(),
        ToolyAction::RepairWmi => "Repair WMI Repository".into(),
        ToolyAction::SyncSystemTime => "Sync NTP Clock".into(),
        ToolyAction::RunUnifiedCleanup { .. } => "Unified Storage Cleanup".into(),
        ToolyAction::CleanWinSxSOnly { .. } => "WinSxS Cleanup".into(),
        ToolyAction::RemediateNetworkStack => "Network Stack Reset".into(),
        ToolyAction::FlushDns => "Flush DNS".into(),
        ToolyAction::RenewDhcp => "Renew DHCP".into(),
        ToolyAction::ClearArp => "Clear ARP Cache".into(),
        ToolyAction::ResetWinsock => "Reset Winsock".into(),
        ToolyAction::ResetTcpIp => "Reset TCP/IP".into(),
        ToolyAction::ConfigureSmbSharing => "Configure SMB Sharing".into(),
        ToolyAction::RefreshAdapters => "Refresh Network Adapters".into(),
        ToolyAction::AdapterRestart(n) => format!("Restart Adapter '{n}'"),
        ToolyAction::AdapterToggle { name, enable } => {
            format!(
                "{} Adapter '{name}'",
                if *enable { "Enable" } else { "Disable" }
            )
        }
        ToolyAction::AdapterRenewDhcp(n) => format!("Renew DHCP on '{n}'"),
        ToolyAction::AdapterApplyIp { name, .. } => format!("Apply IPv4 on '{name}'"),
        ToolyAction::AdapterApplyDns { name, .. } => format!("Apply DNS on '{name}'"),
        ToolyAction::AdapterApplyMtu { name, .. } => format!("Apply MTU on '{name}'"),
        ToolyAction::RefreshPrinters => "Refresh Printers".into(),
        ToolyAction::PurgeSpoolerQueue => "Purge Spooler Queue".into(),
        ToolyAction::RegisterSpoolerComponents => "Register Print DLLs".into(),
        ToolyAction::ResetNePorts => "Reset NeXX Ports".into(),
        ToolyAction::RefreshUncPrinters => "Refresh UNC Printers".into(),
        ToolyAction::ApplyPointAndPrint(p) => format!("Point & Print ({p:?})"),
        ToolyAction::RemediatePrinterCode(c) => format!("Printer Fix ({c})"),
        ToolyAction::RemediatePrinterRole(r) => format!("Printer Batch ({r:?})"),
        ToolyAction::DiagnosePrinterPorts(h) => format!("Probe Ports ({h})"),
        ToolyAction::PrinterTestPage(n) => format!("Test Page ({n})"),
        ToolyAction::PrinterPurgeQueue(n) => format!("Purge Queue ({n})"),
        ToolyAction::PrinterSetDefault(n) => format!("Set Default Printer ({n})"),
        ToolyAction::PrinterResetConnection(n) => format!("Reset Connection ({n})"),
        ToolyAction::InstallCatalogApp { app_id, .. } => format!("Install {app_id}"),
        ToolyAction::InstallSelectedBundle { app_ids, .. } => {
            format!("Batch Install ({} apps)", app_ids.len())
        }
        ToolyAction::WingetRefreshStatus => "Check Winget Health".into(),
        ToolyAction::WingetRepairSources => "Repair Winget Sources".into(),
        ToolyAction::WingetUpgradeAll => "Winget Upgrade All".into(),
        ToolyAction::WingetSearch(q) => format!("Search Winget '{q}'"),
        ToolyAction::WingetLoadInstalled => "Load Installed Packages".into(),
        ToolyAction::WingetCheckUpdates => "Check Winget Updates".into(),
        ToolyAction::WingetInstallPackage(id) => format!("Install {id}"),
        ToolyAction::WingetUpgradePackage(id) => format!("Upgrade {id}"),
        ToolyAction::WingetUninstallPackage(id) => format!("Uninstall {id}"),
        ToolyAction::WordQuickRepair => "Word Quick Repair".into(),
        ToolyAction::ExcelQuickRepair => "Excel Quick Repair".into(),
        ToolyAction::PowerPointQuickRepair => "PowerPoint Quick Repair".into(),
        ToolyAction::AuditExcelGdi => "Excel GDI Audit".into(),
        ToolyAction::RunClickToRunRepair { online } => {
            if *online {
                "Office Online Repair".into()
            } else {
                "Office Quick Repair".into()
            }
        }
        ToolyAction::RepairClickToRunService => "Repair ClickToRunSvc".into(),
        ToolyAction::ResetOfficeIdentity => "Reset Office Identity".into(),
        ToolyAction::SetOfficeHardwareAccel { .. } => "Configure Office HW Acceleration".into(),
        ToolyAction::CloseOfficeProcesses => "Close Office Processes".into(),
        ToolyAction::ScrubOfficeSuite => "6-Phase Office Scrubber".into(),
        ToolyAction::RefreshMapiStores => "Discover Outlook Stores".into(),
        ToolyAction::ExpandOutlook100Gb => "Expand Outlook 100 GB Limit".into(),
        ToolyAction::QuickMailRepair { .. } => "Outlook Quick Mail Repair".into(),
        ToolyAction::InspectStoreCompaction { .. } => "Inspect Store & SCANPST".into(),
        ToolyAction::RunNewDefaultPstPipeline { .. } => "New Default PST Pipeline".into(),
        ToolyAction::RelocateMapiStore { .. } => "Relocate Outlook Store".into(),
        ToolyAction::BackupMapiStore { .. } => "Backup Outlook Store".into(),
        ToolyAction::SetDefaultBrowserChrome => "Set Chrome Default Browser".into(),
        ToolyAction::SetDefaultPdfFoxit => "Set Foxit Default PDF".into(),
        ToolyAction::ConfigureUblockPolicy => "Enforce uBlock Origin Lite".into(),
        ToolyAction::RunDebloatSuite { tool_name, .. } => format!("Debloat Suite ({tool_name})"),
        ToolyAction::RefreshLocalAccounts => "Refresh Local Accounts".into(),
        ToolyAction::EnableBuiltInAdmin => "Enable Built-in Admin".into(),
        ToolyAction::CreateLocalAccount { username, .. } => format!("Create Account '{username}'"),
        ToolyAction::UnlockLocalAccount(u) => format!("Unlock Account '{u}'"),
        ToolyAction::ToggleLocalAccount { username, .. } => format!("Update Account '{username}'"),
        ToolyAction::ResetLocalAccountPassword { username, .. } => {
            format!("Reset Password '{username}'")
        }
        ToolyAction::RemoveLocalAccount { username, .. } => format!("Remove Account '{username}'"),
        ToolyAction::TestDomainReachability(d) => format!("Test Domain '{d}'"),
        ToolyAction::UnlockDomainUser { username, .. } => {
            format!("Unlock Domain User '{username}'")
        }
        ToolyAction::JoinDomain { domain, .. } => format!("Join Domain '{domain}'"),
        ToolyAction::DisjoinDomain { .. } => "Disjoin Domain".into(),
        ToolyAction::ExecuteProfileBackup { .. } => "Verified Profile Backup".into(),
        ToolyAction::ValidateBackupManifest { .. } => "Validate Backup Manifest".into(),
        ToolyAction::RestoreProfileData { .. } => "Restore Verified Profile".into(),
        ToolyAction::RollbackRegistryRecord(_) => "Registry Snapshot Rollback".into(),
        _ => "Tooly Operation".into(),
    }
}
