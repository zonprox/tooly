use crate::services::AppServices;
use crate::state::{
    ActiveOperation, AdminDetail, AdminSection, CarePhase, CareReceiptItem, FixDetail, GuidedTab,
    PreFlightSpec, SheetKind, ToolyAction, UpdateUiState,
};
use crate::theme::{color_danger, color_success, color_warning, pill, subtle_chip, tint_bg};
use crate::ui::shell::ToolyWorkbench;
use chrono::Utc;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::{App, Context, Entity, ParentElement, Styled, Window, div, px};
use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;
use tokio_util::sync::CancellationToken;
use tooly_core::domains::{BACKUP_MANIFEST_FILE_NAME, WingetCliParser};
use tooly_core::models::{
    AdapterDnsConfig, AdapterIpConfig, BackupValidationResult, BrowserDebloatReceipt,
    CatalogAppStatus, DomainReachabilityResult, GdiAuditResult, LocalAccountItem, MapiDataFileInfo,
    NetworkAdapterInfo, OfficeC2rInventory, PointAndPrintPolicyAuditResult, PointAndPrintPreset,
    PrinterInfo, PrinterPortDiagnosticResult, SpoolerServiceStatus, StorageCleanupEstimate,
    TweakEnvironmentScan, UpdateCheckResult, UpdateReleaseInfo, UserProfileMap,
    WindowsDebloatReceipt, WingetInstalledApp, WingetPackage, WingetStatus, WingetUpdateItem,
};
use tooly_core::utilities::formatters::format_bytes;
use zeroize::Zeroizing;

/// Builds a Pre-Flight Confirmation specification for impactful or destructive actions.
/// Returns `None` for read-only refreshes, navigation, and lightweight non-destructive actions.
pub fn preflight_spec_for(action: &ToolyAction) -> Option<PreFlightSpec> {
    match action {
        ToolyAction::RunGuidedCareBatch(items) => {
            let mut processes = Vec::new();
            let mut backups = Vec::new();
            let mut seen_proc = HashSet::new();
            let mut seen_bk = HashSet::new();
            let mut any_preflight = false;
            let mut any_danger = false;
            let mut all_reversible = true;

            for (_, inner) in items {
                if let Some(sub) = preflight_spec_for(inner) {
                    any_preflight = true;
                    any_danger |= sub.danger;
                    all_reversible &= sub.reversible;
                    for p in sub.processes_to_close {
                        if seen_proc.insert(p.clone()) {
                            processes.push(p);
                        }
                    }
                    for b in sub.registry_backups {
                        if seen_bk.insert(b.clone()) {
                            backups.push(b);
                        }
                    }
                }
            }
            any_preflight.then(|| PreFlightSpec {
                title: format!("Confirm Guided Care Batch ({} fixes)", items.len()),
                summary: "Runs selected remediations sequentially with automatic pre-mutation registry backups and live progress.".into(),
                processes_to_close: processes,
                registry_backups: backups,
                reversible: all_reversible,
                danger: any_danger,
                action: action.clone(),
            })
        }
        ToolyAction::DeployOfficeC2r(cfg) => {
            let addons_note = if cfg.addon_product_ids.is_empty() {
                String::new()
            } else {
                format!(" + {}", cfg.addon_product_ids.join(", "))
            };
            let mode_note = if cfg.download_first {
                "download first, then install"
            } else {
                "stream & install"
            };
            Some(PreFlightSpec {
                title: format!("Confirm Office C2R Install ({})", cfg.primary_product_id),
                summary: format!(
                    "Downloads official Microsoft ODT setup.exe into %TEMP% (RAII cleanup) and runs {mode_note} for {}{addons_note} ({}, {}, langs: {}). Verifies 1.2x disk headroom.",
                    cfg.primary_product_id,
                    cfg.architecture.display_name(),
                    cfg.channel.channel_id(),
                    cfg.languages.join(", ")
                ),
                processes_to_close: vec![
                    "WINWORD".into(),
                    "EXCEL".into(),
                    "POWERPNT".into(),
                    "OUTLOOK".into(),
                    "OFFICECLICKTORUN (+19)".into(),
                ],
                registry_backups: Vec::new(),
                reversible: false,
                danger: false,
                action: action.clone(),
            })
        }
        ToolyAction::CleanUninstallOffice(opts) => {
            let mut reg_backups = vec![
                r"HKLM\SOFTWARE\Microsoft\Office".into(),
                r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Office".into(),
                r"HKLM\SOFTWARE\Microsoft\AppVISV".into(),
                r"HKLM\SOFTWARE\WOW6432Node\Microsoft\AppVISV".into(),
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\* (Office)".into(),
            ];
            if opts.reset_identity_and_user_settings {
                reg_backups.push(r"HKCU\Software\Microsoft\Office".into());
            }
            let title = if opts.force_scrub_only {
                "Confirm Force Office Scrubber".into()
            } else {
                "Confirm Clean Office Uninstall (2-Stage)".into()
            };
            let mut extras = Vec::new();
            if opts.remove_msi {
                extras.push("legacy MSI");
            }
            if opts.remove_store_appx {
                extras.push("Store AppX stubs");
            }
            if opts.clear_activation_licenses {
                extras.push("Office licenses/keys");
            }
            if opts.reset_identity_and_user_settings {
                extras.push("WAM identity & user settings");
            }
            let extra_str = if extras.is_empty() {
                String::new()
            } else {
                format!(" Includes: {}.", extras.join(", "))
            };
            let stage_desc = if opts.force_scrub_only {
                "Skips ODT and force-scrubs processes, services, tasks, 64/32-bit registry keys, and Office folders."
            } else {
                "Stage 1 runs official ODT <Remove All=\"TRUE\" />; Stage 2 deep-cleans residual services, tasks, 64/32-bit registry keys, and folders."
            };
            Some(PreFlightSpec {
                title,
                summary: format!(
                    "{stage_desc}{extra_str} Outlook .pst/.ost data files and personal documents are preserved."
                ),
                processes_to_close: vec![
                    "WINWORD".into(),
                    "EXCEL".into(),
                    "POWERPNT".into(),
                    "OUTLOOK".into(),
                    "TEAMS".into(),
                    "ONEDRIVE".into(),
                    "OFFICECLICKTORUN (+17)".into(),
                ],
                registry_backups: reg_backups,
                reversible: false,
                danger: true,
                action: action.clone(),
            })
        }
        ToolyAction::ScrubOfficeSuite => Some(PreFlightSpec {
            title: "Confirm 6-Phase Clean Office Scrubber".into(),
            summary: "Stops 24 Office processes, disables ClickToRun services, deletes Office tasks, registry hives, and residual folders.".into(),
            processes_to_close: vec![
                "WINWORD".into(),
                "EXCEL".into(),
                "POWERPNT".into(),
                "OUTLOOK".into(),
                "TEAMS".into(),
                "ONEDRIVE".into(),
                "OFFICECLICKTORUN (+17)".into(),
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
            title: "Confirm Domain Disjoin".into(),
            summary: format!(
                "Disjoins workstation into workgroup '{workgroup}'. Reboot required. Lockout Defense verifies an enabled local Administrator."
            ),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemoveLocalAccount { username, .. } => Some(PreFlightSpec {
            title: format!("Confirm Remove Account '{username}'"),
            summary: "Deletes local SAM account, removes C:\\Users profile folder, and backs up & removes ProfileList key.".into(),
            processes_to_close: Vec::new(),
            registry_backups: vec![r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList".into()],
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RestoreProfileData { backup_dir, .. } => Some(PreFlightSpec {
            title: "Confirm Verified Profile Restore".into(),
            summary: format!(
                "Re-validates SHA-256 manifest in '{backup_dir}' and overwrites matching profile files. Aborts on mismatch."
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
            title: "Confirm Windows Update Reset".into(),
            summary: "Stops servicing daemons, archives SoftwareDistribution & catroot2, re-registers 35 DLLs, resets Winsock/WinHTTP.".into(),
            processes_to_close: vec!["wuauserv".into(), "cryptsvc".into(), "bits".into(), "msiserver".into()],
            registry_backups: Vec::new(),
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::BlockWindowsUpdates => Some(PreFlightSpec {
            title: "Confirm Block Windows Updates".into(),
            summary: "Disables WU services and sets NoAutoUpdate / WaaSMedicSvc policies with atomic rollback.".into(),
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
            title: "Confirm Storage Cleanup".into(),
            summary: if *reset_base {
                format!(
                    "Cleans WinSxS (/ResetBase), WU, Delivery Opt, dumps, and Temp >{temp_age_hours}h."
                )
            } else {
                format!(
                    "Cleans WinSxS, WU Downloads, Delivery Opt, dumps, and Temp >{temp_age_hours}h."
                )
            },
            processes_to_close: vec!["wuauserv".into()],
            registry_backups: Vec::new(),
            reversible: false,
            danger: *reset_base,
            action: action.clone(),
        }),
        ToolyAction::CleanWinSxSOnly { reset_base: true } => Some(PreFlightSpec {
            title: "Confirm Deep WinSxS (/ResetBase)".into(),
            summary: "DISM /StartComponentCleanup /ResetBase permanently removes superseded component versions.".into(),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemediateNetworkStack => Some(PreFlightSpec {
            title: "Confirm Network Stack Reset".into(),
            summary: "Flushes DNS, renews DHCP, clears ARP, resets Winsock, TCP/IP, NLA, and IE/WinHTTP proxy.".into(),
            processes_to_close: vec!["nlasvc".into(), "netprofm".into(), "dhcp".into()],
            registry_backups: vec![
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::ConfigureSmbSharing => Some(PreFlightSpec {
            title: "Confirm SMB Sharing Remediation".into(),
            summary: "Enables Discovery/SMB firewall rules, SMB services, AllowInsecureGuestAuth, and NetBIOS.".into(),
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
            title: "Confirm Point & Print Compatibility".into(),
            summary: "Relaxes RpcAuthnLevelPrivacyEnabled and RestrictDriverInstallationToAdministrators to 0 (relaxes CVE-2021-1678).".into(),
            processes_to_close: vec!["Spooler".into()],
            registry_backups: vec![
                r"HKLM\SYSTEM\CurrentControlSet\Control\Print".into(),
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint".into(),
            ],
            reversible: true,
            danger: true,
            action: action.clone(),
        }),
        ToolyAction::RemediatePrinterRole(role) => Some(PreFlightSpec {
            title: format!("Confirm Printer Batch ({role:?})"),
            summary: "Applies grouped printer policy, ACL, DLL, and port fixes with atomic backups, then restarts Spooler.".into(),
            processes_to_close: vec!["spoolsv".into()],
            registry_backups: vec![
                r"HKLM\SYSTEM\CurrentControlSet\Control\Print".into(),
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers".into(),
            ],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RemediateSelectedPrinters(codes) if !codes.is_empty() => Some(PreFlightSpec {
            title: format!("Confirm Printer Fixes ({})", codes.len()),
            summary: format!(
                "Applies {} selected printer remediation(s) with deduplicated atomic registry backups and restarts Spooler.",
                codes.len()
            ),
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
            title: "Confirm New Default PST".into(),
            summary: format!(
                "Closes Outlook, expands cap to 100 GB, creates '{target_path}', clones folders/rules, and sets DefaultStorePath."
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
            title: "Confirm Store Relocation".into(),
            summary: format!(
                "Closes Outlook, checks 1.2x headroom, copies with SHA-256 verification to '{dest_dir}', and updates MAPI/symlink."
            ),
            processes_to_close: vec!["OUTLOOK".into()],
            registry_backups: vec![r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles".into()],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RunWindowsDebloatPlan(plan) => Some(PreFlightSpec {
            title: "Confirm Windows Debloat".into(),
            summary: format!(
                "{} tweak(s), {} service(s), {} AppX package(s). Writes UTF-16LE .reg snapshot before mutation.",
                plan.tweak_ids.len(),
                plan.service_ids.len(),
                plan.bloat_app_ids.len()
            ),
            processes_to_close: if plan.restart_explorer {
                vec!["explorer".into()]
            } else {
                Vec::new()
            },
            registry_backups: vec!["Targeted UTF-16LE .reg batch snapshot".into()],
            reversible: plan.bloat_app_ids.is_empty(),
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RevertWindowsDebloat {
            tweak_ids,
            service_ids,
            restart_explorer,
        } => Some(PreFlightSpec {
            title: "Confirm Revert Windows Tweaks".into(),
            summary: format!(
                "Restores default registry values for {} tweak(s) and {} service(s).",
                tweak_ids.len(),
                service_ids.len()
            ),
            processes_to_close: if *restart_explorer {
                vec!["explorer".into()]
            } else {
                Vec::new()
            },
            registry_backups: vec!["Targeted UTF-16LE .reg batch snapshot".into()],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RunBrowserDebloatPlan(plan) => Some(PreFlightSpec {
            title: format!("Confirm Browser Debloat ({})", plan.browsers.len()),
            summary: "Writes HKLM managed policies for selected browsers. Preserves Sign-In, Sync, Cookies, Passwords, SmartScreen.".into(),
            processes_to_close: Vec::new(),
            registry_backups: plan
                .browsers
                .iter()
                .map(|b| b.browser.policy_root().to_string())
                .collect(),
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::ClearBrowserPolicies(browser) => Some(PreFlightSpec {
            title: format!("Clear {} Policies", browser.short_name()),
            summary: format!(
                "Backs up and deletes {}. Reload {} afterwards.",
                browser.policy_root(),
                browser.reload_url()
            ),
            processes_to_close: Vec::new(),
            registry_backups: vec![browser.policy_root().to_string()],
            reversible: true,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::JoinDomain { domain, .. } => Some(PreFlightSpec {
            title: format!("Confirm Join '{domain}'"),
            summary: "Invokes Win32_ComputerSystem.JoinDomainOrWorkgroup via WMI. Reboot required.".into(),
            processes_to_close: Vec::new(),
            registry_backups: Vec::new(),
            reversible: false,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::PlaybookEndpointTuneUp => Some(PreFlightSpec {
            title: "Confirm Endpoint Tune-Up".into(),
            summary: "Runs 3 stages: DISM + SFC, Unified Storage Cleanup, and Winget Upgrade All.".into(),
            processes_to_close: vec!["wuauserv".into()],
            registry_backups: Vec::new(),
            reversible: false,
            danger: false,
            action: action.clone(),
        }),
        ToolyAction::RollbackRegistryRecord(_) => Some(PreFlightSpec {
            title: "Confirm Registry Rollback".into(),
            summary: "Replays saved UTF-16LE .reg backup into Windows Registry.".into(),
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

        let badge_fg = if is_danger {
            color_danger(cx)
        } else {
            color_warning(cx)
        };
        let rev_fg = if spec_body.reversible {
            color_success(cx)
        } else {
            t.muted_foreground
        };

        let confirm_btn = if is_danger {
            Button::new("pf-confirm").small().danger().label("Proceed")
        } else {
            Button::new("pf-confirm").small().primary().label("Run")
        };

        dialog
            .centered()
            .w(px(480.0))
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
                                    "PRE-FLIGHT"
                                },
                                tint_bg(badge_fg, cx),
                                badge_fg,
                            ))
                            .child(pill(
                                if spec_body.reversible {
                                    "Atomic Snapshot"
                                } else {
                                    "Irreversible"
                                },
                                tint_bg(rev_fg, cx),
                                rev_fg,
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
                                    .text_color(color_warning(cx))
                                    .child("ProcessLockGuard"),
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
                                    .text_color(color_success(cx))
                                    .child("Registry Backups"),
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
                            .text_color(color_danger(cx))
                            .child("Save open user work before proceeding.")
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
    catalog_statuses: Option<Vec<CatalogAppStatus>>,
    office_inventory: Option<OfficeC2rInventory>,
    mapi_stores: Option<Vec<MapiDataFileInfo>>,
    gdi_audits: Option<Vec<GdiAuditResult>>,
    local_accounts: Option<Vec<LocalAccountItem>>,
    domain_reachability: Option<DomainReachabilityResult>,
    profile_map: Option<UserProfileMap>,
    backup_validation: Option<BackupValidationResult>,
    tweak_env: Option<TweakEnvironmentScan>,
    win_debloat_receipt: Option<WindowsDebloatReceipt>,
    browser_debloat_receipt: Option<BrowserDebloatReceipt>,
    applied_printer_codes: Vec<String>,
    close_pst_wizard: bool,
    close_admin_detail: bool,
    update_check: Option<UpdateCheckResult>,
    update_state: Option<UpdateUiState>,
    exit_for_relaunch: bool,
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

enum CareBatchEvent {
    StepStarted {
        step: usize,
        total: usize,
        label: String,
    },
    Finished {
        items: Vec<CareReceiptItem>,
        ok: bool,
        summary: String,
    },
}

/// Dispatches an approved `ToolyAction` either synchronously (navigation) or onto the Tokio pool.
pub fn execute_confirmed_action(
    view: &mut ToolyWorkbench,
    action: ToolyAction,
    window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) {
    // Immediate UI-thread navigation & sheet state transitions
    match action {
        ToolyAction::SwitchTab(tab) => {
            view.data.active_tab = tab;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenFixTopic(topic) => {
            view.data.active_tab = GuidedTab::Fix;
            view.data.fix_topic = Some(topic);
            view.data.fix_detail = FixDetail::None;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenFixDetail(topic, detail) => {
            view.data.sheet = SheetKind::None;
            match detail {
                FixDetail::Adapter(name) => {
                    view.open_adapter_detail(&name, window, cx);
                }
                FixDetail::PstWizard {
                    source_path,
                    registry_path,
                    display_name,
                } => {
                    view.open_pst_wizard(source_path, registry_path, &display_name, window, cx);
                }
                other => {
                    view.data.active_tab = GuidedTab::Fix;
                    view.data.fix_topic = Some(topic);
                    view.data.fix_detail = other;
                    cx.notify();
                }
            }
            return;
        }
        ToolyAction::OpenAppsMode(mode) => {
            view.data.active_tab = GuidedTab::Apps;
            view.data.apps_mode = mode;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenTweakTopic(topic) => {
            view.data.active_tab = GuidedTab::Tweak;
            view.data.tweak_topic = topic;
            view.data.win_debloat_step = 0;
            view.data.browser_debloat_step = 0;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenBackupMode(mode) => {
            view.data.active_tab = GuidedTab::Backup;
            view.data.backup_mode = mode;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenAdminSection(sec) => {
            view.data.active_tab = GuidedTab::Admin;
            view.data.admin_section = sec;
            view.data.admin_detail = AdminDetail::None;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenAdminDetail(det) => {
            view.data.active_tab = GuidedTab::Admin;
            view.data.admin_section = AdminSection::Accounts;
            view.data.admin_detail = det;
            view.data.sheet = SheetKind::None;
            cx.notify();
            return;
        }
        ToolyAction::OpenSheet(kind) => {
            view.data.sheet = kind;
            cx.notify();
            return;
        }
        ToolyAction::RefreshAllTriage => {
            view.run_startup_triage(cx);
            return;
        }
        ToolyAction::CheckForAppUpdate { manual } => {
            view.trigger_update_check(manual, window, cx);
            return;
        }
        ToolyAction::OpenUpdateReleasePage => {
            if let Some(url) = view
                .data
                .last_update_check
                .as_ref()
                .and_then(|c| c.release.as_ref())
                .map(|r| r.html_url.clone())
                .filter(|u| !u.is_empty())
                && let Err(err) = view.services.updater.open_release_page(&url)
            {
                view.services.logger.error("Updater", err.to_string());
                window.push_notification(Notification::error(err.to_string()), cx);
            }
            return;
        }
        _ => {}
    }

    if view.data.is_busy() {
        view.services.logger.warn(
            "Workbench",
            "Another operation is running. Wait for completion or click Cancel.",
        );
        return;
    }

    // Streaming multi-step Guided Care Batch execution
    if let ToolyAction::RunGuidedCareBatch(items) = action {
        if items.is_empty() {
            return;
        }
        execute_care_batch(view, items, window, cx);
        return;
    }

    let op_name = action_display_name(&action);
    if matches!(action, ToolyAction::InstallAppUpdate) {
        view.data.update_state = UpdateUiState::Updating;
        view.data.pending_auto_update = false;
    }
    view.services
        .logger
        .info("Action", format!("Starting: {op_name}"));
    let cancel_token = CancellationToken::new();
    view.data.active_op = Some(ActiveOperation {
        name: op_name.clone(),
        started_at: Instant::now(),
        cancel_token: cancel_token.clone(),
    });
    cx.notify();

    let services = Arc::clone(&view.services);
    let backup_default_dir = view.inputs.backup_dest_dir.read(cx).value().to_string();
    let temp_age = view.data.temp_age_hours;
    let cached_release = view
        .data
        .last_update_check
        .as_ref()
        .filter(|c| c.update_available)
        .and_then(|c| c.release.clone());

    let (tx, rx) = tokio::sync::oneshot::channel::<ActionOutcome>();
    let rt = services.rt.clone();
    let ct_worker = cancel_token;

    rt.spawn(async move {
        let outcome = run_action_on_tokio(
            services,
            action,
            backup_default_dir,
            temp_age,
            cached_release,
            ct_worker,
        )
        .await;
        let _ = tx.send(outcome);
    });

    cx.spawn_in(window, async move |this, cx| {
        let outcome = match rx.await {
            Ok(out) => out,
            Err(_) => ActionOutcome::done(false, format!("{op_name} aborted unexpectedly.")),
        };
        let _ = this.update_in(cx, |view, window, cx| {
            view.data.active_op = None;
            apply_outcome_to_view(view, &outcome);
            if outcome.ok {
                view.services
                    .logger
                    .success("Action", format!("{op_name}: {}", outcome.message));
            } else {
                view.services
                    .logger
                    .error("Action", format!("{op_name} failed: {}", outcome.message));
            }
            let notif = if outcome.ok {
                Notification::success(outcome.message.clone())
            } else {
                Notification::error(outcome.message.clone())
            };
            window.push_notification(notif, cx);
            if outcome.exit_for_relaunch {
                view.services
                    .logger
                    .info("Updater", "Exiting current process for relaunched update.");
                cx.quit();
                return;
            }
            if view.data.pending_auto_update
                && view.data.update_settings.auto_update
                && !view.data.auto_update_attempted
            {
                view.data.pending_auto_update = false;
                view.data.auto_update_attempted = true;
                view.execute_confirmed(ToolyAction::InstallAppUpdate, window, cx);
                return;
            }
            if outcome.refresh_triage {
                view.run_startup_triage(cx);
            }
            cx.notify();
        });
    })
    .detach();
}

fn execute_care_batch(
    view: &mut ToolyWorkbench,
    items: Vec<(String, ToolyAction)>,
    window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) {
    let total = items.len();
    let first_label = items[0].0.clone();
    let cancel_token = CancellationToken::new();

    view.data.active_tab = GuidedTab::Care;
    view.data.care_phase = CarePhase::Running {
        step: 1,
        total,
        label: first_label,
    };
    view.data.active_op = Some(ActiveOperation {
        name: format!("Care Batch ({total})"),
        started_at: Instant::now(),
        cancel_token: cancel_token.clone(),
    });
    cx.notify();

    let services = Arc::clone(&view.services);
    let backup_default_dir = view.inputs.backup_dest_dir.read(cx).value().to_string();
    let temp_age = view.data.temp_age_hours;
    let rt = services.rt.clone();

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<CareBatchEvent>();
    let ct_worker = cancel_token;

    rt.spawn(async move {
        services.logger.info(
            "Care",
            format!("Starting Guided Care batch ({total} step(s))."),
        );
        let mut receipt = Vec::with_capacity(total);
        for (idx, (label, act)) in items.into_iter().enumerate() {
            if ct_worker.is_cancelled() {
                services
                    .logger
                    .warn("Care", format!("Skipped '{label}': cancelled."));
                receipt.push(CareReceiptItem {
                    title: label,
                    ok: false,
                    message: "Cancelled".into(),
                });
                continue;
            }
            services
                .logger
                .info("Care", format!("Step {}/{total}: {label}", idx + 1));
            let _ = tx.send(CareBatchEvent::StepStarted {
                step: idx + 1,
                total,
                label: label.clone(),
            });
            let out = run_action_on_tokio(
                Arc::clone(&services),
                act,
                backup_default_dir.clone(),
                temp_age,
                None,
                ct_worker.clone(),
            )
            .await;
            if out.ok {
                services
                    .logger
                    .success("Care", format!("{label}: {}", out.message));
            } else {
                services
                    .logger
                    .error("Care", format!("{label} failed: {}", out.message));
            }
            receipt.push(CareReceiptItem {
                title: label,
                ok: out.ok,
                message: out.message,
            });
        }
        let ok_count = receipt.iter().filter(|r| r.ok).count();
        let all_ok = ok_count == receipt.len();
        let summary = format!("Guided Care finished: {ok_count}/{} OK.", receipt.len());
        if all_ok {
            services.logger.success("Care", &summary);
        } else {
            services.logger.warn("Care", &summary);
        }
        let _ = tx.send(CareBatchEvent::Finished {
            items: receipt,
            ok: all_ok,
            summary,
        });
    });

    cx.spawn_in(window, async move |this, cx| {
        while let Some(ev) = rx.recv().await {
            let keep = this
                .update_in(cx, |view, window, cx| match ev {
                    CareBatchEvent::StepStarted { step, total, label } => {
                        view.data.care_phase = CarePhase::Running { step, total, label };
                        cx.notify();
                    }
                    CareBatchEvent::Finished { items, ok, summary } => {
                        view.data.active_op = None;
                        view.data.care_phase = CarePhase::Receipt(items);
                        let notif = if ok {
                            Notification::success(summary)
                        } else {
                            Notification::warning(summary)
                        };
                        window.push_notification(notif, cx);
                        if view.data.pending_auto_update
                            && view.data.update_settings.auto_update
                            && !view.data.auto_update_attempted
                        {
                            view.data.pending_auto_update = false;
                            view.data.auto_update_attempted = true;
                            view.execute_confirmed(ToolyAction::InstallAppUpdate, window, cx);
                            return;
                        }
                        view.run_startup_triage(cx);
                        cx.notify();
                    }
                })
                .is_ok();
            if !keep {
                break;
            }
        }
    })
    .detach();
}

fn apply_outcome_to_view(view: &mut ToolyWorkbench, outcome: &ActionOutcome) {
    if let Some(v) = outcome.wu_blocked {
        view.data.wu_blocked = v;
    }
    if let Some(ref v) = outcome.storage_estimate {
        view.data.storage_estimate = v.clone();
    }
    if let Some(ref v) = outcome.adapters {
        view.data.adapters = v.clone();
    }
    if let Some(ref v) = outcome.printers {
        view.data.printers = v.clone();
    }
    if let Some(ref v) = outcome.spooler_status {
        view.data.spooler_status = Some(v.clone());
    }
    if let Some(ref v) = outcome.pnp_audit {
        view.data.pnp_audit = Some(v.clone());
    }
    if let Some(ref v) = outcome.port_diag {
        view.data.last_port_diag = Some(v.clone());
    }
    if let Some(ref v) = outcome.winget_status {
        view.data.winget_status = Some(v.clone());
    }
    if let Some(ref v) = outcome.winget_installed {
        view.data.winget_installed = v.clone();
    }
    if let Some(ref v) = outcome.winget_updates {
        view.data.winget_updates = v.clone();
    }
    if let Some(ref v) = outcome.winget_search {
        view.data.winget_search_results = v.clone();
    }
    if let Some(ref v) = outcome.catalog_statuses {
        view.data.catalog_statuses = v.clone();
        view.data.prune_up_to_date_bundle_selections();
    }
    if let Some(ref v) = outcome.office_inventory {
        view.data.office_inventory = Some(v.clone());
    }
    if let Some(ref v) = outcome.mapi_stores {
        view.data.mapi_stores = v.clone();
    }
    if let Some(ref v) = outcome.gdi_audits {
        view.data.gdi_audits = v.clone();
    }
    if let Some(ref v) = outcome.local_accounts {
        view.data.local_accounts = v.clone();
    }
    if let Some(ref v) = outcome.domain_reachability {
        view.data.domain_reachability = Some(v.clone());
    }
    if let Some(ref v) = outcome.profile_map {
        view.data.profile_map = Some(v.clone());
    }
    if let Some(ref v) = outcome.backup_validation {
        view.data.last_backup_validation = Some(v.clone());
    }
    if let Some(ref v) = outcome.tweak_env {
        view.data.sync_tweak_env(v.clone());
    }
    if let Some(ref v) = outcome.win_debloat_receipt {
        view.data.last_win_debloat_receipt = Some(v.clone());
    }
    if let Some(ref v) = outcome.browser_debloat_receipt {
        view.data.last_browser_debloat_receipt = Some(v.clone());
    }
    for code in &outcome.applied_printer_codes {
        view.data.printer_applied_codes.insert(code.clone());
        view.data.printer_selected_codes.remove(code);
    }
    if outcome.close_pst_wizard && outcome.ok {
        view.data.fix_detail = FixDetail::None;
        view.data.pst_wizard_step = 0;
    }
    if outcome.close_admin_detail && outcome.ok {
        view.data.admin_detail = AdminDetail::None;
    }
    if let Some(ref check) = outcome.update_check {
        view.data.last_update_check = Some(check.clone());
    }
    if let Some(ref st) = outcome.update_state {
        view.data.update_state = st.clone();
    }
}

async fn refresh_catalog_bundle(
    svc: &AppServices,
    query_remote: bool,
    ct: &CancellationToken,
) -> (
    Vec<WingetInstalledApp>,
    Vec<WingetUpdateItem>,
    Vec<CatalogAppStatus>,
) {
    let (inst_res, upd_res) = tokio::join!(
        svc.packages.get_installed_applications(ct),
        svc.packages.get_available_updates(ct),
    );
    let installed = inst_res.unwrap_or_default();
    let updates = upd_res.unwrap_or_default();
    let statuses = svc
        .packages
        .resolve_catalog_statuses(&installed, &updates, query_remote, ct)
        .await;
    (installed, updates, statuses)
}

fn run_action_on_tokio(
    svc: Arc<AppServices>,
    action: ToolyAction,
    default_backup_dir: String,
    temp_age_hours: i64,
    cached_release: Option<UpdateReleaseInfo>,
    ct: CancellationToken,
) -> Pin<Box<dyn Future<Output = ActionOutcome> + Send>> {
    Box::pin(async move {
        match action {
            // ---- Care Playbooks ----
            ToolyAction::PlaybookEndpointTuneUp => {
                svc.logger
                    .info("Playbook", "Starting Endpoint Tune-Up (3 stages)...");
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
                        return ActionOutcome::done(
                            false,
                            format!("Tune-Up halted at Stage 1: {e}"),
                        );
                    }
                }
                if ct.is_cancelled() {
                    return ActionOutcome::done(false, "Endpoint Tune-Up cancelled.");
                }

                match svc
                    .system_health
                    .run_unified_disk_cleanup(temp_age_hours, false, None, &ct)
                    .await
                {
                    Ok(clean) => summary_parts
                        .push(format!("Cleaned {}", format_bytes(clean.bytes_reclaimed))),
                    Err(e) => {
                        return ActionOutcome::done(
                            false,
                            format!("Tune-Up halted at Stage 2: {e}"),
                        );
                    }
                }
                if ct.is_cancelled() {
                    return ActionOutcome::done(false, "Endpoint Tune-Up cancelled.");
                }

                let wg_ok = svc
                    .packages
                    .update_all_packages(&ct)
                    .await
                    .map(|r| {
                        let detail =
                            WingetCliParser::extract_diagnostic_detail(&r.stderr, &r.stdout);
                        WingetCliParser::parse_exit_code(
                            r.exit_code,
                            "Upgrade All",
                            "all packages",
                            detail.as_deref(),
                        )
                        .success
                    })
                    .unwrap_or(false);
                summary_parts.push(format!("Winget={}", if wg_ok { "OK" } else { "Partial" }));

                let mut out = ActionOutcome::done(
                    true,
                    format!("Tune-Up complete: {}", summary_parts.join(" | ")),
                );
                out.storage_estimate =
                    Some(svc.system_health.estimate_storage_cleanup(temp_age_hours));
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

            // ---- Fix -> Windows ----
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
                            "DISM (exit {}) + SFC (exit {}, repaired={}) done.",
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
                        "SFC finished (exit {}, violations={}, repaired={}).",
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
                        "DISM finished (exit {}, reboot={}).",
                        dism.exit_code, dism.needs_reboot
                    ),
                ),
                Err(e) => ActionOutcome::done(false, format!("DISM error: {e}")),
            },
            ToolyAction::ResetWindowsUpdate => {
                match svc.system_health.reset_windows_update_components(&ct).await {
                    Ok(r) => ActionOutcome::done(r.success, r.message),
                    Err(e) => ActionOutcome::done(false, format!("WU reset error: {e}")),
                }
            }
            ToolyAction::BlockWindowsUpdates => {
                match svc.system_health.block_windows_updates(&ct).await {
                    Ok(r) => {
                        let mut out = ActionOutcome::done(r.success, r.message);
                        out.wu_blocked = Some(r.is_blocked);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, format!("Block WU error: {e}")),
                }
            }
            ToolyAction::UnblockWindowsUpdates => {
                match svc.system_health.unblock_windows_updates(&ct).await {
                    Ok(r) => {
                        let mut out = ActionOutcome::done(r.success, r.message);
                        out.wu_blocked = Some(r.is_blocked);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, format!("Unblock WU error: {e}")),
                }
            }
            ToolyAction::RepairWmi => match svc.system_health.repair_wmi_repository(&ct).await {
                Ok(r) => ActionOutcome::done(
                    r.success,
                    format!(
                        "WMI repair done (consistent={}, salvaged={}, reset={}).",
                        r.is_consistent, r.salvaged, r.reset
                    ),
                ),
                Err(e) => ActionOutcome::done(false, format!("WMI repair error: {e}")),
            },
            ToolyAction::SyncSystemTime => {
                match svc.system_health.sync_system_time(None, &ct).await {
                    Ok(r) => ActionOutcome::done(r.success, r.message),
                    Err(e) => ActionOutcome::done(false, format!("Time sync error: {e}")),
                }
            }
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
                                "Reclaimed {} ({} deleted, {} skipped).",
                                format_bytes(r.bytes_reclaimed),
                                r.files_deleted,
                                r.files_skipped
                            ),
                        );
                        out.storage_estimate =
                            Some(svc.system_health.estimate_storage_cleanup(hours));
                        out.refresh_triage = true;
                        out
                    }
                    Err(e) => ActionOutcome::done(false, format!("Cleanup error: {e}")),
                }
            }
            ToolyAction::CleanWinSxSOnly { reset_base } => {
                match svc.system_health.clean_win_sxs(reset_base, &ct).await {
                    Ok(r) => ActionOutcome::done(
                        r.success,
                        format!("WinSxS cleanup done (exit {}).", r.exit_code),
                    ),
                    Err(e) => ActionOutcome::done(false, format!("WinSxS error: {e}")),
                }
            }

            // ---- Fix -> Network ----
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
                        "DNS flushed."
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
                        "DHCP renewed."
                    } else {
                        "DHCP renew failed."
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
                        "ARP cleared."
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
                        "Winsock reset (reboot recommended)."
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
                        "TCP/IP reset (reboot recommended)."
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
                let mut out = ActionOutcome::done(true, format!("Loaded {count} adapter(s)."));
                out.adapters = Some(adapters);
                out
            }
            ToolyAction::AdapterRestart(name) => {
                match svc.net_orch.restart_adapter(&name, &ct).await {
                    Ok(ok) => {
                        let mut out = ActionOutcome::done(
                            ok,
                            if ok {
                                format!("Restarted '{name}'.")
                            } else {
                                format!("Failed restarting '{name}'.")
                            },
                        );
                        out.adapters = Some(svc.net_orch.get_adapters());
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::AdapterToggle { name, enable } => {
                let res = if enable {
                    svc.net_orch.enable_adapter(&name, &ct).await
                } else {
                    svc.net_orch.disable_adapter(&name, &ct).await
                };
                match res {
                    Ok(ok) => {
                        let verb = if enable { "Enabled" } else { "Disabled" };
                        let mut out = ActionOutcome::done(ok, format!("{verb} '{name}'."));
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
                                format!("Applied IPv4 on '{name}'.")
                            } else {
                                format!("IPv4 apply failed on '{name}'.")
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
                                format!("Applied DNS on '{name}'.")
                            } else {
                                format!("DNS apply failed on '{name}'.")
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
                            format!("MTU apply failed on '{name}'.")
                        },
                    ),
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }

            // ---- Fix -> Printers ----
            ToolyAction::RefreshPrinters => {
                let printers = svc.printers.get_printers();
                let spooler = svc.printers.get_spooler_status(&ct).await;
                let pnp = svc.printers.audit_point_and_print_policy();
                let mut out =
                    ActionOutcome::done(true, format!("Loaded {} printer(s).", printers.len()));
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
                        "Spooler DLLs & RPCSS dependency registered."
                    } else {
                        "Spooler component registration failed."
                    },
                )
            }
            ToolyAction::ResetNePorts => {
                let (removed, _) = svc.printers.reset_ne_port_bindings();
                ActionOutcome::done(true, format!("Removed {removed} orphaned NeXX port(s)."))
            }
            ToolyAction::ApplyPointAndPrint(preset) => {
                let (ok, _) = svc.printers.apply_point_and_print_preset(preset, &ct).await;
                let mut out =
                    ActionOutcome::done(ok, format!("Applied Point & Print ({preset:?})."));
                out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
                out.refresh_triage = true;
                out
            }
            ToolyAction::RemediatePrinterCode(code) => {
                let r = svc.printers.remediate_printer_error(&code, &ct).await;
                let mut out = ActionOutcome::done(r.success, r.message);
                if r.success {
                    out.applied_printer_codes.push(code);
                }
                out.spooler_status = Some(svc.printers.get_spooler_status(&ct).await);
                out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
                out.printers = Some(svc.printers.get_printers());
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
            ToolyAction::RemediateSelectedPrinters(codes) => {
                let r = svc.printers.remediate_selected_tokens(&codes, &ct).await;
                let mut out = ActionOutcome::done(r.success, r.message);
                if r.success {
                    out.applied_printer_codes = codes;
                }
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
                        format!("Test page failed on '{name}'.")
                    },
                )
            }
            ToolyAction::PrinterPurgeQueue(name) => {
                let ok = svc.printers.purge_printer_queue(&name);
                let mut out = ActionOutcome::done(
                    ok,
                    if ok {
                        format!("Purged queue for '{name}'.")
                    } else {
                        format!("Queue purge failed for '{name}'.")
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
                        format!("Default printer set to '{name}'.")
                    } else {
                        format!("Failed setting '{name}' as default.")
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

            // ---- Apps -> Bundle & Winget ----
            ToolyAction::InstallCatalogApp {
                app_id,
                create_shortcuts,
            } => {
                let r = svc
                    .packages
                    .install_application(&app_id, create_shortcuts, &ct)
                    .await;
                let (inst, upd, statuses) = refresh_catalog_bundle(&svc, true, &ct).await;
                let mut out = ActionOutcome::done(
                    r.success,
                    format!("{} ({}): {}", r.display_name, r.method_used, r.message),
                );
                out.winget_installed = Some(inst);
                out.winget_updates = Some(upd);
                out.catalog_statuses = Some(statuses);
                out.refresh_triage = true;
                out
            }
            ToolyAction::UpgradeCatalogApp {
                app_id,
                create_shortcuts,
            } => {
                let r = svc
                    .packages
                    .upgrade_catalog_app(&app_id, create_shortcuts, &ct)
                    .await;
                let (inst, upd, statuses) = refresh_catalog_bundle(&svc, true, &ct).await;
                let mut out = ActionOutcome::done(
                    r.success,
                    format!("{} ({}): {}", r.display_name, r.method_used, r.message),
                );
                out.winget_installed = Some(inst);
                out.winget_updates = Some(upd);
                out.catalog_statuses = Some(statuses);
                out.refresh_triage = true;
                out
            }
            ToolyAction::DeployNewPcBundle {
                app_ids,
                upgrade_ids,
                create_shortcuts,
                set_chrome_default,
                set_foxit_default,
                enforce_ublock,
            } => {
                let mut parts = Vec::new();
                let mut all_ok = true;

                if !app_ids.is_empty() {
                    let results = svc
                        .packages
                        .deploy_batch(&app_ids, &upgrade_ids, create_shortcuts, &ct)
                        .await;
                    let ok_count = results.iter().filter(|r| r.success).count();
                    let total = results.len();
                    if ok_count < total {
                        all_ok = false;
                        let failed: Vec<String> = results
                            .iter()
                            .filter(|r| !r.success)
                            .map(|r| format!("{} ({})", r.display_name, r.message))
                            .collect();
                        parts.push(format!(
                            "Apps {ok_count}/{total} [Failed: {}]",
                            failed.join("; ")
                        ));
                    } else {
                        parts.push(format!("Apps {ok_count}/{total}"));
                    }
                }

                if set_chrome_default && !ct.is_cancelled() {
                    let r = svc
                        .tuning
                        .set_default_browser("chrome.exe", true, &ct)
                        .await;
                    all_ok &= r.success;
                    parts.push(format!("Chrome={}", if r.success { "OK" } else { "ERR" }));
                }
                if set_foxit_default && !ct.is_cancelled() {
                    let r = svc
                        .tuning
                        .set_default_pdf_viewer("FoxitPDFReader.exe", true, &ct)
                        .await;
                    all_ok &= r.success;
                    parts.push(format!("Foxit={}", if r.success { "OK" } else { "ERR" }));
                }
                if enforce_ublock && !ct.is_cancelled() {
                    let r = svc.tuning.configure_ublock_origin_lite_policy(&ct).await;
                    all_ok &= r.success;
                    parts.push(format!("uBlock={}", if r.success { "OK" } else { "ERR" }));
                }

                let (inst, upd, statuses) = refresh_catalog_bundle(&svc, true, &ct).await;
                let mut out =
                    ActionOutcome::done(all_ok, format!("Deploy complete: {}", parts.join(" | ")));
                out.winget_installed = Some(inst);
                out.winget_updates = Some(upd);
                out.catalog_statuses = Some(statuses);
                out.refresh_triage = true;
                out
            }
            ToolyAction::RefreshCatalogVersions => {
                let st = svc.packages.get_winget_status(&ct).await;
                let (inst, upd, statuses) = refresh_catalog_bundle(&svc, true, &ct).await;
                let mut out = ActionOutcome::done(
                    true,
                    format!("Refreshed {} app versions.", statuses.len()),
                );
                out.winget_status = Some(st);
                out.winget_installed = Some(inst);
                out.winget_updates = Some(upd);
                out.catalog_statuses = Some(statuses);
                out
            }
            ToolyAction::WingetRepairSources => match svc.packages.repair_winget(&ct).await {
                Ok(ok) => {
                    let mut out = ActionOutcome::done(
                        ok,
                        if ok {
                            "Winget sources reset."
                        } else {
                            "Winget source reset failed."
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
                    let detail = WingetCliParser::extract_diagnostic_detail(&r.stderr, &r.stdout);
                    let parsed = WingetCliParser::parse_exit_code(
                        r.exit_code,
                        "Upgrade All",
                        "all packages",
                        detail.as_deref(),
                    );
                    let (inst, upd, statuses) = refresh_catalog_bundle(&svc, true, &ct).await;
                    let mut out = ActionOutcome::done(parsed.success, parsed.message);
                    out.winget_installed = Some(inst);
                    out.winget_updates = Some(upd);
                    out.catalog_statuses = Some(statuses);
                    out.refresh_triage = true;
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            },
            ToolyAction::WingetSearch(query) => {
                match svc.packages.search_packages(&query, &ct).await {
                    Ok(list) => {
                        let n = list.len();
                        let mut out = ActionOutcome::done(
                            true,
                            format!("Found {n} package(s) for '{query}'."),
                        );
                        out.winget_search = Some(list);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::WingetLoadInstalled => {
                let (inst, upd, statuses) = refresh_catalog_bundle(&svc, false, &ct).await;
                let mut out =
                    ActionOutcome::done(true, format!("Loaded {} installed app(s).", inst.len()));
                out.winget_installed = Some(inst);
                out.winget_updates = Some(upd);
                out.catalog_statuses = Some(statuses);
                out
            }
            ToolyAction::WingetInstallPackage(id) => {
                match svc.packages.install_winget_package(&id, &ct).await {
                    Ok(r) => {
                        let (inst, upd, statuses) = refresh_catalog_bundle(&svc, false, &ct).await;
                        let mut out = ActionOutcome::done(r.success, r.message);
                        out.winget_installed = Some(inst);
                        out.winget_updates = Some(upd);
                        out.catalog_statuses = Some(statuses);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::WingetUpgradePackage(id) => {
                match svc.packages.upgrade_winget_package(&id, &ct).await {
                    Ok(r) => {
                        let (inst, upd, statuses) = refresh_catalog_bundle(&svc, false, &ct).await;
                        let mut out = ActionOutcome::done(r.success, r.message);
                        out.winget_installed = Some(inst);
                        out.winget_updates = Some(upd);
                        out.catalog_statuses = Some(statuses);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::WingetUninstallPackage(id) => {
                match svc.packages.uninstall_winget_package(&id, &ct).await {
                    Ok(r) => {
                        let (inst, upd, statuses) = refresh_catalog_bundle(&svc, false, &ct).await;
                        let mut out = ActionOutcome::done(r.success, r.message);
                        out.winget_installed = Some(inst);
                        out.winget_updates = Some(upd);
                        out.catalog_statuses = Some(statuses);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }

            // ---- Apps -> Office C2R Deploy & Clean Uninstall ----
            ToolyAction::RefreshOfficeInventory => {
                let inv = svc.office_c2r.detect_installed_office_full(&ct).await;
                let summary = if inv.installed_products.is_empty() && inv.msi_products.is_empty() {
                    "No Microsoft Office suite detected.".to_string()
                } else {
                    format!(
                        "Detected Office: {} ({}).",
                        if !inv.installed_products.is_empty() {
                            inv.installed_products.join(", ")
                        } else {
                            inv.msi_products.join(", ")
                        },
                        inv.version.as_deref().unwrap_or("version unknown")
                    )
                };
                let mut out = ActionOutcome::done(true, summary);
                out.office_inventory = Some(inv);
                out
            }
            ToolyAction::DeployOfficeC2r(cfg) => {
                match svc.office_c2r.deploy_office(&cfg, &ct).await {
                    Ok(res) => {
                        let inv = svc.office_c2r.detect_installed_office_full(&ct).await;
                        let mut out = ActionOutcome::done(res.success, res.message);
                        out.office_inventory = Some(inv);
                        out.refresh_triage = true;
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::CleanUninstallOffice(opts) => {
                match svc.office_c2r.clean_uninstall_office(&opts, &ct).await {
                    Ok(res) => {
                        let inv = svc.office_c2r.detect_installed_office_full(&ct).await;
                        let mut out = ActionOutcome::done(res.success, res.message);
                        out.office_inventory = Some(inv);
                        out.refresh_triage = true;
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }

            // ---- Fix -> Office & Mail ----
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
                        "Audited {} Excel process(es); {flagged} flagged.",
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
                            "Office {} repair exited with {}.",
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
                            "ClickToRunSvc started."
                        } else {
                            "ClickToRunSvc failed."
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
                        "Office processes closed."
                    } else {
                        "Some Office processes remained."
                    },
                )
            }
            ToolyAction::ScrubOfficeSuite => {
                let r = svc.office.scrub_office_suite_cleanly(&ct).await;
                let inv = svc.office_c2r.detect_installed_office_full(&ct).await;
                let mut out = ActionOutcome::done(r.success, r.message);
                out.office_inventory = Some(inv);
                out.refresh_triage = true;
                out
            }
            ToolyAction::RefreshMapiStores => {
                let stores = svc.outlook.discover_data_files();
                let mut out =
                    ActionOutcome::done(true, format!("Found {} Outlook store(s).", stores.len()));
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
                    out.close_pst_wizard = r.success;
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
                    out.close_pst_wizard = r.success;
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
                Ok(r) => {
                    let mut out = ActionOutcome::done(r.success, r.message);
                    out.close_pst_wizard = r.success;
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            },

            // ---- Tweak -> Clean-Room Windows & Browser Debloat ----
            ToolyAction::ScanTweakEnvironment => match svc.tuning.scan_full("", &ct).await {
                Ok(env) => {
                    let detected_apps = env.bloat_apps.iter().filter(|a| a.is_detected()).count();
                    let msg = format!(
                        "Scanned: {} tweaks, {} svcs, {detected_apps} bloat apps.",
                        env.tweaks.len(),
                        env.services.len(),
                    );
                    let mut out = ActionOutcome::done(true, msg);
                    out.tweak_env = Some(env);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            },
            ToolyAction::RunWindowsDebloatPlan(plan) => {
                let removed_apps = !plan.bloat_app_ids.is_empty();
                match svc.tuning.run_windows_debloat(&plan, "", &ct).await {
                    Ok(receipt) => {
                        let env = if removed_apps {
                            svc.tuning
                                .scan_full("", &ct)
                                .await
                                .unwrap_or_else(|_| svc.tuning.scan_fast(""))
                        } else {
                            svc.tuning.scan_fast("")
                        };
                        let mut out = ActionOutcome::done(receipt.success, receipt.summary.clone());
                        out.tweak_env = Some(env);
                        out.win_debloat_receipt = Some(receipt);
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::RevertWindowsDebloat {
                tweak_ids,
                service_ids,
                restart_explorer,
            } => match svc
                .tuning
                .revert_windows_debloat(&tweak_ids, &service_ids, restart_explorer, &ct)
                .await
            {
                Ok(receipt) => {
                    let mut out = ActionOutcome::done(receipt.success, receipt.summary.clone());
                    out.tweak_env = Some(svc.tuning.scan_fast(""));
                    out.win_debloat_receipt = Some(receipt);
                    out
                }
                Err(e) => ActionOutcome::done(false, e.to_string()),
            },
            ToolyAction::RunBrowserDebloatPlan(plan) => {
                let receipt = svc.tuning.run_browser_debloat(&plan);
                let mut out = ActionOutcome::done(receipt.success, receipt.summary.clone());
                out.tweak_env = Some(svc.tuning.scan_fast(""));
                out.browser_debloat_receipt = Some(receipt);
                out
            }
            ToolyAction::ClearBrowserPolicies(browser) => {
                let res = svc.tuning.clear_browser_policies(browser);
                let mut out = ActionOutcome::done(res.success, res.message);
                out.tweak_env = Some(svc.tuning.scan_fast(""));
                out
            }
            ToolyAction::ExportBrowserPoliciesReg {
                selection,
                dest_path,
            } => match svc
                .tuning
                .export_browser_policies_reg(&selection, &dest_path)
            {
                Ok(count) => ActionOutcome::done(
                    true,
                    format!("Exported {count} policies to '{dest_path}'."),
                ),
                Err(e) => ActionOutcome::done(false, e.to_string()),
            },
            ToolyAction::RestartExplorer => {
                let ok = svc.tuning.restart_explorer(&ct).await;
                ActionOutcome::done(
                    ok,
                    if ok {
                        "Explorer restarted."
                    } else {
                        "Failed restarting Explorer."
                    },
                )
            }

            // ---- Admin -> Defaults ----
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
                let mut out = ActionOutcome::done(r.success, r.message);
                out.tweak_env = Some(svc.tuning.scan_fast(""));
                out
            }

            // ---- Admin -> Accounts & Domain ----
            ToolyAction::RefreshLocalAccounts => {
                let accs = svc.identity.get_local_accounts(&ct).await;
                let mut out =
                    ActionOutcome::done(true, format!("Loaded {} account(s).", accs.len()));
                out.local_accounts = Some(accs);
                out
            }
            ToolyAction::EnableBuiltInAdmin => {
                match svc.identity.enable_built_in_administrator(&ct).await {
                    Ok(ok) => {
                        let mut out = ActionOutcome::done(
                            ok,
                            if ok {
                                "Built-in Administrator (-500) enabled."
                            } else {
                                "Failed enabling built-in Administrator."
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
                                format!("Created '{username}'.")
                            } else {
                                format!("Failed creating '{username}'.")
                            },
                        );
                        out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                        out.close_admin_detail = ok;
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }
            ToolyAction::UnlockLocalAccount(username) => {
                match svc.identity.unlock_local_account(&username, &ct).await {
                    Ok(ok) => {
                        let mut out = ActionOutcome::done(ok, format!("Unlocked '{username}'."));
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
                        let mut out = ActionOutcome::done(ok, format!("{verb} '{username}'."));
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
                            format!("Password reset failed for '{username}'.")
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
                                format!("Removed '{username}'.")
                            } else {
                                format!("Failed removing '{username}'.")
                            },
                        );
                        out.local_accounts = Some(svc.identity.get_local_accounts(&ct).await);
                        out.close_admin_detail = ok;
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
                            format!("Unlocked '{username}'.")
                        } else {
                            format!("Unlock failed for '{username}'.")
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
                            format!("Joined '{domain}'. Reboot required.")
                        } else {
                            format!("Join failed for '{domain}'.")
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
                            format!("Disjoined into '{workgroup}'. Reboot required.")
                        } else {
                            "Domain disjoin failed.".into()
                        },
                    ),
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }

            // ---- Backup -> Profile Backup & Restore ----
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
                            "SHA-256 {}: {} OK, {} missing, {} corrupt.",
                            if val.is_intact { "PASS" } else { "FAIL" },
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
                                "Registry snapshot restored."
                            } else {
                                "Registry rollback failed."
                            },
                        );
                        out.wu_blocked = Some(svc.system_health.is_windows_updates_blocked());
                        out.pnp_audit = Some(svc.printers.audit_point_and_print_policy());
                        out.tweak_env = Some(svc.tuning.scan_fast(""));
                        out.refresh_triage = true;
                        out
                    }
                    Err(e) => ActionOutcome::done(false, e.to_string()),
                }
            }

            // ---- Self-Updater ----
            ToolyAction::InstallAppUpdate => {
                let mut check_for_outcome = None;
                let release = match cached_release {
                    Some(rel) => rel,
                    None => match svc.updater.check_for_updates(&ct).await {
                        Ok(check) => {
                            let avail = check.update_available;
                            let summary = check.summary.clone();
                            let rel_opt = check.release.clone();
                            check_for_outcome = Some(check);
                            if !avail {
                                let mut out = ActionOutcome::done(true, summary);
                                out.update_check = check_for_outcome;
                                out.update_state = Some(UpdateUiState::UpToDate);
                                return out;
                            }
                            match rel_opt {
                                Some(rel) => rel,
                                None => {
                                    let msg =
                                        "Latest release has no downloadable binary.".to_string();
                                    let mut out = ActionOutcome::done(false, msg.clone());
                                    out.update_check = check_for_outcome;
                                    out.update_state = Some(UpdateUiState::Error(msg));
                                    return out;
                                }
                            }
                        }
                        Err(tooly_core::ToolyError::Cancelled) => {
                            let mut out = ActionOutcome::done(false, "Update cancelled.");
                            out.update_state = Some(UpdateUiState::Idle);
                            return out;
                        }
                        Err(e) => {
                            let msg = e.to_string();
                            let mut out = ActionOutcome::done(false, msg.clone());
                            out.update_state = Some(UpdateUiState::Error(msg));
                            return out;
                        }
                    },
                };

                match svc.updater.apply_update(&release, true, &ct).await {
                    Ok(res) => {
                        let mut out = ActionOutcome::done(true, res.message);
                        out.update_check = check_for_outcome;
                        out.update_state = Some(UpdateUiState::UpToDate);
                        out.exit_for_relaunch = res.relaunched;
                        out
                    }
                    Err(tooly_core::ToolyError::Cancelled) => {
                        let mut out = ActionOutcome::done(false, "Update cancelled.");
                        out.update_check = check_for_outcome;
                        out.update_state = Some(UpdateUiState::Available);
                        out
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        let mut out = ActionOutcome::done(false, msg.clone());
                        out.update_check = check_for_outcome;
                        out.update_state = Some(UpdateUiState::Error(msg));
                        out
                    }
                }
            }

            _ => ActionOutcome::done(true, "Done"),
        }
    })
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
        return ActionOutcome::done(false, "Destination folder cannot be empty.");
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
            return ActionOutcome::done(false, "Backup cancelled.");
        }
        if !svc.fs.dir_exists(src) {
            continue;
        }
        let target = format!("{dest}\\{label}");
        match svc.backup.run_robocopy_sync(src, &target, mirror, ct).await {
            Ok(r) if r.is_success => synced_folders += 1,
            Ok(r) => notes.push(format!("{label}: exit {}", r.exit_code)),
            Err(e) => return ActionOutcome::done(false, format!("Backup error ({label}): {e}")),
        }
    }

    if include_bookmarks {
        let bm_dir = format!("{dest}\\Bookmarks");
        if let Ok(bms) = svc.backup.export_browser_bookmarks(&bm_dir, ct).await {
            notes.push(format!("{} bookmarks", bms.len()));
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
            Ok(c) => notes.push(format!("{} certs", c.exported_count)),
            Err(e) => notes.push(format!("Cert warning: {e}")),
        }
    }

    if create_manifest {
        let mpath = format!("{dest}\\{BACKUP_MANIFEST_FILE_NAME}");
        match svc.backup.create_backup_manifest(&dest, &mpath, ct).await {
            Ok(m) => notes.push(format!("{} hashed", m.files.len())),
            Err(e) => return ActionOutcome::done(false, format!("Manifest error: {e}")),
        }
    }

    let detail = if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    };
    let mut out = ActionOutcome::done(
        true,
        format!("Backup done: {synced_folders} folder(s){detail}."),
    );
    out.profile_map = Some(profile);
    out
}

fn action_display_name(action: &ToolyAction) -> String {
    match action {
        ToolyAction::PlaybookEndpointTuneUp => "Endpoint Tune-Up".into(),
        ToolyAction::PlaybookQuickSupportBackup => "Quick Backup".into(),
        ToolyAction::RunDismSfcCombo { .. } => "DISM + SFC".into(),
        ToolyAction::RunSfcOnly => "SFC /scannow".into(),
        ToolyAction::RunDismOnly { .. } => "DISM RestoreHealth".into(),
        ToolyAction::ResetWindowsUpdate => "Reset WU".into(),
        ToolyAction::BlockWindowsUpdates => "Block WU".into(),
        ToolyAction::UnblockWindowsUpdates => "Unblock WU".into(),
        ToolyAction::RepairWmi => "Repair WMI".into(),
        ToolyAction::SyncSystemTime => "Sync NTP".into(),
        ToolyAction::RunUnifiedCleanup { .. } => "Storage Cleanup".into(),
        ToolyAction::CleanWinSxSOnly { .. } => "WinSxS Cleanup".into(),
        ToolyAction::RemediateNetworkStack => "Network Stack Reset".into(),
        ToolyAction::FlushDns => "Flush DNS".into(),
        ToolyAction::RenewDhcp => "Renew DHCP".into(),
        ToolyAction::ClearArp => "Clear ARP".into(),
        ToolyAction::ResetWinsock => "Reset Winsock".into(),
        ToolyAction::ResetTcpIp => "Reset TCP/IP".into(),
        ToolyAction::ConfigureSmbSharing => "SMB Sharing".into(),
        ToolyAction::RefreshAdapters => "Refresh Adapters".into(),
        ToolyAction::AdapterRestart(n) => format!("Restart '{n}'"),
        ToolyAction::AdapterToggle { name, enable } => {
            format!("{} '{name}'", if *enable { "Enable" } else { "Disable" })
        }
        ToolyAction::AdapterRenewDhcp(n) => format!("Renew DHCP '{n}'"),
        ToolyAction::AdapterApplyIp { name, .. } => format!("Apply IPv4 '{name}'"),
        ToolyAction::AdapterApplyDns { name, .. } => format!("Apply DNS '{name}'"),
        ToolyAction::AdapterApplyMtu { name, .. } => format!("Apply MTU '{name}'"),
        ToolyAction::RefreshPrinters => "Refresh Printers".into(),
        ToolyAction::PurgeSpoolerQueue => "Purge Spooler".into(),
        ToolyAction::RegisterSpoolerComponents => "Register Print DLLs".into(),
        ToolyAction::ResetNePorts => "Reset NeXX Ports".into(),
        ToolyAction::ApplyPointAndPrint(p) => format!("Point & Print ({p:?})"),
        ToolyAction::RemediatePrinterCode(c) => format!("Printer Fix ({c})"),
        ToolyAction::RemediatePrinterRole(r) => format!("Printer Batch ({r:?})"),
        ToolyAction::RemediateSelectedPrinters(c) => format!("Printer Fixes ({})", c.len()),
        ToolyAction::DiagnosePrinterPorts(h) => format!("Probe '{h}'"),
        ToolyAction::PrinterTestPage(n) => format!("Test Page '{n}'"),
        ToolyAction::PrinterPurgeQueue(n) => format!("Purge Queue '{n}'"),
        ToolyAction::PrinterSetDefault(n) => format!("Default Printer '{n}'"),
        ToolyAction::PrinterResetConnection(n) => format!("Reset '{n}'"),
        ToolyAction::InstallCatalogApp { app_id, .. } => format!("Install {app_id}"),
        ToolyAction::UpgradeCatalogApp { app_id, .. } => format!("Upgrade {app_id}"),
        ToolyAction::DeployNewPcBundle { app_ids, .. } => {
            format!("Deploy ({} apps)", app_ids.len())
        }
        ToolyAction::RefreshCatalogVersions => "Check App Versions".into(),
        ToolyAction::WingetRepairSources => "Repair Winget".into(),
        ToolyAction::WingetUpgradeAll => "Winget Upgrade All".into(),
        ToolyAction::WingetSearch(q) => format!("Search '{q}'"),
        ToolyAction::WingetLoadInstalled => "Load Installed".into(),
        ToolyAction::WingetInstallPackage(id) => format!("Install {id}"),
        ToolyAction::WingetUpgradePackage(id) => format!("Upgrade {id}"),
        ToolyAction::WingetUninstallPackage(id) => format!("Uninstall {id}"),
        ToolyAction::RefreshOfficeInventory => "Scan Office C2R".into(),
        ToolyAction::DeployOfficeC2r(cfg) => format!("Install {}", cfg.primary_product_id),
        ToolyAction::CleanUninstallOffice(opts) => {
            if opts.force_scrub_only {
                "Force Scrub Office".into()
            } else {
                "Clean Uninstall Office".into()
            }
        }
        ToolyAction::WordQuickRepair => "Word Repair".into(),
        ToolyAction::ExcelQuickRepair => "Excel Repair".into(),
        ToolyAction::PowerPointQuickRepair => "PowerPoint Repair".into(),
        ToolyAction::AuditExcelGdi => "Excel GDI Audit".into(),
        ToolyAction::RunClickToRunRepair { online } => {
            if *online {
                "Office Online Repair".into()
            } else {
                "Office Quick Repair".into()
            }
        }
        ToolyAction::RepairClickToRunService => "Repair ClickToRun".into(),
        ToolyAction::ResetOfficeIdentity => "Reset M365 WAM".into(),
        ToolyAction::SetOfficeHardwareAccel { .. } => "Office HW Accel".into(),
        ToolyAction::CloseOfficeProcesses => "Close Office".into(),
        ToolyAction::ScrubOfficeSuite => "Office Scrubber".into(),
        ToolyAction::RefreshMapiStores => "Scan Outlook Stores".into(),
        ToolyAction::ExpandOutlook100Gb => "Expand Outlook 100 GB".into(),
        ToolyAction::QuickMailRepair { .. } => "Mail Repair".into(),
        ToolyAction::InspectStoreCompaction { .. } => "SCANPST Inspect".into(),
        ToolyAction::RunNewDefaultPstPipeline { .. } => "New Default PST".into(),
        ToolyAction::RelocateMapiStore { .. } => "Relocate Store".into(),
        ToolyAction::BackupMapiStore { .. } => "Backup Store".into(),
        ToolyAction::ScanTweakEnvironment => "Scan Tweak Environment".into(),
        ToolyAction::RunWindowsDebloatPlan(_) => "Windows Debloat".into(),
        ToolyAction::RevertWindowsDebloat { .. } => "Revert Windows Tweaks".into(),
        ToolyAction::RunBrowserDebloatPlan(_) => "Browser Debloat".into(),
        ToolyAction::ClearBrowserPolicies(b) => format!("Clear {} Policies", b.short_name()),
        ToolyAction::ExportBrowserPoliciesReg { selection, .. } => {
            format!("Export {} .reg", selection.browser.short_name())
        }
        ToolyAction::RestartExplorer => "Restart Explorer".into(),
        ToolyAction::SetDefaultBrowserChrome => "Chrome Default".into(),
        ToolyAction::SetDefaultPdfFoxit => "Foxit Default".into(),
        ToolyAction::ConfigureUblockPolicy => "uBlock Policy".into(),
        ToolyAction::RefreshLocalAccounts => "Refresh Accounts".into(),
        ToolyAction::EnableBuiltInAdmin => "Enable Admin (-500)".into(),
        ToolyAction::CreateLocalAccount { username, .. } => format!("Create '{username}'"),
        ToolyAction::UnlockLocalAccount(u) => format!("Unlock '{u}'"),
        ToolyAction::ToggleLocalAccount { username, .. } => format!("Update '{username}'"),
        ToolyAction::ResetLocalAccountPassword { username, .. } => {
            format!("Reset Password '{username}'")
        }
        ToolyAction::RemoveLocalAccount { username, .. } => format!("Remove '{username}'"),
        ToolyAction::TestDomainReachability(d) => format!("Probe '{d}'"),
        ToolyAction::UnlockDomainUser { username, .. } => format!("Unlock '{username}'"),
        ToolyAction::JoinDomain { domain, .. } => format!("Join '{domain}'"),
        ToolyAction::DisjoinDomain { .. } => "Disjoin Domain".into(),
        ToolyAction::ExecuteProfileBackup { .. } => "Profile Backup".into(),
        ToolyAction::ValidateBackupManifest { .. } => "Validate Manifest".into(),
        ToolyAction::RestoreProfileData { .. } => "Restore Profile".into(),
        ToolyAction::RollbackRegistryRecord(_) => "Registry Rollback".into(),
        ToolyAction::CheckForAppUpdate { .. } => "Check for Updates".into(),
        ToolyAction::InstallAppUpdate => "Update Tooly".into(),
        ToolyAction::OpenUpdateReleasePage => "Open Release Page".into(),
        _ => "Operation".into(),
    }
}
