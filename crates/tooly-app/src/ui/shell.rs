use crate::assets::Lucide;
use crate::executor::{execute_confirmed_action, open_preflight_dialog, preflight_spec_for};
use crate::services::AppServices;
use crate::state::{
    AppData, CarePhase, DEFAULT_OUTLOOK_FOLDER, DEFAULT_PST_FILENAME, FixDetail, FixTopic,
    GuidedTab, PstWizardAction, SheetKind, ToolyAction, UpdateUiState,
};
use crate::theme::{
    color_danger, color_primary, color_success, color_warning, log_level_colors, pill, status_dot,
    subtle_chip, surface, tint_bg, tint_border,
};
use crate::ui::command_palette::{build_command_index, filter_commands};
use crate::ui::components::{MedallionSize, icon_sized, medallion};
use crate::ui::pages::{
    admin::render_admin, apps::render_apps, backup::render_backup, care::render_care,
    fix::render_fix, tweak::render_tweak,
};
use crate::ui::popout_log::PopoutLogWindow;
use crate::{
    CloseOverlay, OpenCommandPalette, PaletteConfirm, PaletteDown, PaletteUp, ToggleActivityDrawer,
};
use gpui_kit::component::TitleBar;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{
    ActiveTheme, Disableable as _, Sizable as _, StyledExt as _, WindowExt as _,
};
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TaskExt as _, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, div, px, rgb, size,
};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{DEFAULT_AUTO_CHECK_INTERVAL_SECS, LogLevel};
use tooly_core::traits::ElevationService as _;
use tooly_core::utilities::formatters::format_bytes;

/// Off-thread native Windows file/folder dialog mode.
pub enum PathPickerKind {
    Folder,
    OpenFile {
        filter_name: &'static str,
        extensions: &'static [&'static str],
    },
}

/// All reactive input field entities shared across Guided Care pages, wizards, palette, and sheets.
pub struct WorkbenchInputs {
    pub palette_search: Entity<InputState>,
    pub log_search: Entity<InputState>,

    // Fix
    pub fix_search: Entity<InputState>,
    pub wim_source: Entity<InputState>,
    pub printer_error_search: Entity<InputState>,
    pub printer_host_probe: Entity<InputState>,
    pub adapter_ip: Entity<InputState>,
    pub adapter_mask: Entity<InputState>,
    pub adapter_gateway: Entity<InputState>,
    pub adapter_dns1: Entity<InputState>,
    pub adapter_dns2: Entity<InputState>,
    pub adapter_mtu: Entity<InputState>,

    // Apps, Tweak & Outlook
    pub pkg_search: Entity<InputState>,
    pub bloat_app_search: Entity<InputState>,
    pub pst_dest_dir: Entity<InputState>,
    pub pst_filename: Entity<InputState>,

    // Admin & Backup
    pub account_reset_password: Entity<InputState>,
    pub new_acc_user: Entity<InputState>,
    pub new_acc_pass: Entity<InputState>,
    pub new_acc_desc: Entity<InputState>,
    pub domain_name: Entity<InputState>,
    pub domain_unlock_user: Entity<InputState>,
    pub domain_join_user: Entity<InputState>,
    pub domain_join_pass: Entity<InputState>,
    pub backup_dest_dir: Entity<InputState>,
    pub backup_cert_pass: Entity<InputState>,
    pub restore_src_dir: Entity<InputState>,
}

impl WorkbenchInputs {
    fn new(window: &mut Window, cx: &mut Context<ToolyWorkbench>) -> Self {
        Self {
            palette_search: cx
                .new(|cx| InputState::new(window, cx).placeholder("Action, 0x code, or device...")),
            log_search: cx.new(|cx| InputState::new(window, cx).placeholder("Filter log...")),
            fix_search: cx.new(|cx| {
                InputState::new(window, cx).placeholder("0x0000011b | 0x80070035 | 0x80090016...")
            }),
            wim_source: cx
                .new(|cx| InputState::new(window, cx).placeholder(r"D:\sources\install.wim")),
            printer_error_search: cx
                .new(|cx| InputState::new(window, cx).placeholder("Filter code...")),
            printer_host_probe: cx
                .new(|cx| InputState::new(window, cx).placeholder("Print server IP / host")),
            adapter_ip: cx.new(|cx| InputState::new(window, cx).placeholder("192.168.1.50")),
            adapter_mask: cx.new(|cx| InputState::new(window, cx).placeholder("255.255.255.0")),
            adapter_gateway: cx.new(|cx| InputState::new(window, cx).placeholder("192.168.1.1")),
            adapter_dns1: cx.new(|cx| InputState::new(window, cx).placeholder("1.1.1.1")),
            adapter_dns2: cx.new(|cx| InputState::new(window, cx).placeholder("8.8.8.8")),
            adapter_mtu: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("1500")
                    .default_value("1500")
            }),
            pkg_search: cx.new(|cx| InputState::new(window, cx).placeholder("Filter apps...")),
            bloat_app_search: cx
                .new(|cx| InputState::new(window, cx).placeholder("Filter bloat apps...")),
            pst_dest_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(DEFAULT_OUTLOOK_FOLDER)
                    .default_value(DEFAULT_OUTLOOK_FOLDER)
            }),
            pst_filename: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(DEFAULT_PST_FILENAME)
                    .default_value(DEFAULT_PST_FILENAME)
            }),
            account_reset_password: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("New password")
                    .masked(true)
            }),
            new_acc_user: cx.new(|cx| InputState::new(window, cx).placeholder("Username")),
            new_acc_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Password")
                    .masked(true)
            }),
            new_acc_desc: cx.new(|cx| InputState::new(window, cx).placeholder("Optional")),
            domain_name: cx.new(|cx| InputState::new(window, cx).placeholder("corp.local")),
            domain_unlock_user: cx
                .new(|cx| InputState::new(window, cx).placeholder("sAMAccountName")),
            domain_join_user: cx.new(|cx| InputState::new(window, cx).placeholder("Admin User")),
            domain_join_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Password")
                    .masked(true)
            }),
            backup_dest_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"D:\ToolyBackups")
                    .default_value(r"C:\ToolyBackups")
            }),
            backup_cert_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("PFX Password")
                    .masked(true)
            }),
            restore_src_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"D:\ToolyBackups")
                    .default_value(r"C:\ToolyBackups")
            }),
        }
    }
}

/// Root GPUI view implementing the frameless Visual-First Guided Care workbench.
pub struct ToolyWorkbench {
    pub services: Arc<AppServices>,
    pub data: AppData,
    pub inputs: WorkbenchInputs,
    focus_handle: FocusHandle,
}

impl ToolyWorkbench {
    pub fn new(
        services: Arc<AppServices>,
        updated_relaunch: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let inputs = WorkbenchInputs::new(window, cx);
        let focus_handle = cx.focus_handle();

        let mut data = AppData {
            wu_blocked: services.system_health.is_windows_updates_blocked(),
            pnp_audit: Some(services.printers.audit_point_and_print_policy()),
            profile_map: Some(services.backup.get_user_profile_map(None)),
            office_inventory: Some(services.office_c2r.detect_installed_office()),
            update_settings: services.updater.load_settings(),
            ..Default::default()
        };
        data.sync_tweak_env(services.tuning.scan_fast(""));

        let mut view = Self {
            services: Arc::clone(&services),
            data,
            inputs,
            focus_handle,
        };

        if updated_relaunch {
            let ver = services.updater.current_version().to_string();
            let msg = format!("Updated Tooly to v{ver}.");
            services.logger.success("Updater", &msg);
            window.push_notification(Notification::success(msg), cx);
        }

        view.start_log_subscription(cx);
        view.start_telemetry_loop(cx);
        view.run_startup_triage(cx);
        view.start_auto_update_loop(window, cx);

        view
    }

    /// Central action dispatcher with automatic Pre-Flight Safety Confirmation gating.
    pub fn dispatch_action(
        &mut self,
        action: ToolyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.data.command_palette_open = false;

        if let Some(spec) = preflight_spec_for(&action) {
            let entity = cx.entity().clone();
            open_preflight_dialog(spec, entity, window, cx);
            return;
        }

        self.execute_confirmed(action, window, cx);
    }

    pub fn execute_confirmed(
        &mut self,
        action: ToolyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        execute_confirmed_action(self, action, window, cx);
    }

    pub fn open_adapter_detail(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ad) = self.data.adapters.iter().find(|a| a.name == name).cloned() {
            self.data.adapter_use_dhcp_ip = ad.dhcp_enabled;
            self.data.adapter_use_dhcp_dns = ad.dns_servers.is_empty();

            let ip = ad.ip_addresses.first().cloned().unwrap_or_default();
            let mask = ad.subnet_mask.unwrap_or_else(|| "255.255.255.0".into());
            let gw = ad.default_gateway.unwrap_or_default();
            let dns1 = ad.dns_servers.first().cloned().unwrap_or_default();
            let dns2 = ad.dns_servers.get(1).cloned().unwrap_or_default();

            self.inputs
                .adapter_ip
                .update(cx, |st, cx| st.set_value(ip, window, cx));
            self.inputs
                .adapter_mask
                .update(cx, |st, cx| st.set_value(mask, window, cx));
            self.inputs
                .adapter_gateway
                .update(cx, |st, cx| st.set_value(gw, window, cx));
            self.inputs
                .adapter_dns1
                .update(cx, |st, cx| st.set_value(dns1, window, cx));
            self.inputs
                .adapter_dns2
                .update(cx, |st, cx| st.set_value(dns2, window, cx));
        }
        self.data.active_tab = GuidedTab::Fix;
        self.data.fix_topic = Some(FixTopic::Network);
        self.data.fix_detail = FixDetail::Adapter(name.to_string());
        cx.notify();
    }

    pub fn open_pst_wizard(
        &mut self,
        source_path: Option<String>,
        registry_path: Option<String>,
        display_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inputs.pst_dest_dir.read(cx).value().trim().is_empty() {
            self.inputs.pst_dest_dir.update(cx, |st, cx| {
                st.set_value(DEFAULT_OUTLOOK_FOLDER, window, cx)
            });
        }
        if self.inputs.pst_filename.read(cx).value().trim().is_empty() {
            self.inputs
                .pst_filename
                .update(cx, |st, cx| st.set_value(DEFAULT_PST_FILENAME, window, cx));
        }
        self.data.active_tab = GuidedTab::Fix;
        self.data.fix_topic = Some(FixTopic::Office);
        self.data.pst_wizard_step = 0;
        self.data.pst_wizard_action = if source_path.is_some() {
            PstWizardAction::Relocate
        } else {
            PstWizardAction::NewDefaultPst
        };
        self.data.fix_detail = FixDetail::PstWizard {
            source_path,
            registry_path,
            display_name: display_name.to_string(),
        };
        cx.notify();
    }

    /// Runs parallel read-only endpoint inventory, smart diagnostic triage, and catalog version detection
    /// while streaming live step progress and active probe descriptions to the Care scanning view.
    pub fn run_startup_triage(&mut self, cx: &mut Context<Self>) {
        const TOTAL_SCAN_STEPS: usize = 10;
        self.data.scan_in_progress = true;
        if !matches!(self.data.care_phase, CarePhase::Running { .. }) {
            self.data.care_phase = CarePhase::Scanning {
                completed: 0,
                total: TOTAL_SCAN_STEPS,
                detail: "Collecting system telemetry (CPU, RAM, disk)...".into(),
            };
        }
        cx.notify();

        struct TriageFinishedPayload {
            telemetry: tooly_core::models::TelemetrySnapshot,
            findings: Vec<tooly_core::models::DiagnosticFinding>,
            spooler_status: tooly_core::models::SpoolerServiceStatus,
            winget_status: tooly_core::models::WingetStatus,
            installed: Vec<tooly_core::models::WingetInstalledApp>,
            updates: Vec<tooly_core::models::WingetUpdateItem>,
            catalog_statuses: Vec<tooly_core::models::CatalogAppStatus>,
            local_accounts: Vec<tooly_core::models::LocalAccountItem>,
            adapters: Vec<tooly_core::models::NetworkAdapterInfo>,
            printers: Vec<tooly_core::models::PrinterInfo>,
            mapi_stores: Vec<tooly_core::models::MapiDataFileInfo>,
            storage_est: tooly_core::models::StorageCleanupEstimate,
            wu_blocked: bool,
            pnp_audit: Option<tooly_core::models::PointAndPrintPolicyAuditResult>,
            profile_map: Option<tooly_core::models::UserProfileMap>,
            office_inventory: tooly_core::models::OfficeC2rInventory,
            tweak_env: tooly_core::models::TweakEnvironmentScan,
        }

        enum TriageStreamEvent {
            Progress {
                completed: usize,
                total: usize,
                detail: String,
            },
            Finished(Box<TriageFinishedPayload>),
        }

        fn format_active_probes(active: &[&'static str]) -> String {
            if active.len() <= 3 {
                active.join(", ")
            } else {
                format!(
                    "{}, {} (+{} more)",
                    active[0],
                    active[1],
                    active.len().saturating_sub(2)
                )
            }
        }

        async fn track_probe<T, F>(
            label: &'static str,
            fut: F,
            active: Arc<parking_lot::Mutex<Vec<&'static str>>>,
            completed_ctr: Arc<std::sync::atomic::AtomicUsize>,
            tx: tokio::sync::mpsc::UnboundedSender<TriageStreamEvent>,
        ) -> T
        where
            F: std::future::Future<Output = T>,
        {
            let out = fut.await;
            let done = completed_ctr.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            let detail = {
                let mut guard = active.lock();
                guard.retain(|&item| item != label);
                if guard.is_empty() {
                    "Evaluating diagnostics & app catalog versions...".to_string()
                } else {
                    format!("Scanning {}...", format_active_probes(&guard))
                }
            };
            let _ = tx.send(TriageStreamEvent::Progress {
                completed: done,
                total: TOTAL_SCAN_STEPS,
                detail,
            });
            out
        }

        let svc = Arc::clone(&self.services);
        let temp_age = self.data.temp_age_hours;
        let rt = svc.rt.clone();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<TriageStreamEvent>();

        rt.spawn(async move {
            let ct = CancellationToken::new();
            let telemetry = svc.telemetry.get_snapshot_async(ct.clone()).await;

            let active_probes = Arc::new(parking_lot::Mutex::new(vec![
                "Print Spooler",
                "Winget",
                "Installed Apps",
                "App Updates",
                "Local Accounts",
                "Office C2R",
                "Tweak & AppX",
            ]));
            let completed_ctr = Arc::new(std::sync::atomic::AtomicUsize::new(1));

            let _ = tx.send(TriageStreamEvent::Progress {
                completed: 1,
                total: TOTAL_SCAN_STEPS,
                detail: "Scanning Print Spooler, Winget, Installed Apps (+4 more)...".into(),
            });

            let os_build_ref = telemetry.os_build.clone();
            let (
                spooler_status,
                winget_status,
                installed_res,
                updates_res,
                local_accounts,
                office_inventory,
                tweak_env_res,
            ) = tokio::join!(
                track_probe(
                    "Print Spooler",
                    svc.printers.get_spooler_status(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "Winget",
                    svc.packages.get_winget_status(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "Installed Apps",
                    svc.packages.get_installed_applications(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "App Updates",
                    svc.packages.get_available_updates(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "Local Accounts",
                    svc.identity.get_local_accounts(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "Office C2R",
                    svc.office_c2r.detect_installed_office_full(&ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
                track_probe(
                    "Tweak & AppX",
                    svc.tuning.scan_full(&os_build_ref, &ct),
                    Arc::clone(&active_probes),
                    Arc::clone(&completed_ctr),
                    tx.clone(),
                ),
            );
            let tweak_env = tweak_env_res.unwrap_or_else(|_| svc.tuning.scan_fast(&os_build_ref));

            let installed = installed_res.unwrap_or_default();
            let updates = updates_res.unwrap_or_default();
            let findings = svc.diagnostics.evaluate_from_probes(
                &telemetry,
                &spooler_status,
                &winget_status,
                &updates,
                &local_accounts,
            );
            let catalog_statuses = svc
                .packages
                .resolve_catalog_statuses(&installed, &updates, true, &ct)
                .await;

            let _ = tx.send(TriageStreamEvent::Progress {
                completed: 9,
                total: TOTAL_SCAN_STEPS,
                detail: "Inspecting network adapters, printers, Outlook & storage caches...".into(),
            });

            let svc_blk = Arc::clone(&svc);
            let (adapters, printers, mapi_stores, storage_est, wu_blocked, pnp_audit, profile_map) =
                tokio::task::spawn_blocking(move || {
                    (
                        svc_blk.net_orch.get_adapters(),
                        svc_blk.printers.get_printers(),
                        svc_blk.outlook.discover_data_files(),
                        svc_blk.system_health.estimate_storage_cleanup(temp_age),
                        svc_blk.system_health.is_windows_updates_blocked(),
                        Some(svc_blk.printers.audit_point_and_print_policy()),
                        Some(svc_blk.backup.get_user_profile_map(None)),
                    )
                })
                .await
                .unwrap_or_else(|_| {
                    (
                        Vec::new(),
                        Vec::new(),
                        Vec::new(),
                        Default::default(),
                        false,
                        None,
                        None,
                    )
                });

            let _ = tx.send(TriageStreamEvent::Progress {
                completed: TOTAL_SCAN_STEPS,
                total: TOTAL_SCAN_STEPS,
                detail: "Finalizing endpoint health report...".into(),
            });

            let _ = tx.send(TriageStreamEvent::Finished(Box::new(
                TriageFinishedPayload {
                    telemetry,
                    findings,
                    spooler_status,
                    winget_status,
                    installed,
                    updates,
                    catalog_statuses,
                    local_accounts,
                    adapters,
                    printers,
                    mapi_stores,
                    storage_est,
                    wu_blocked,
                    pnp_audit,
                    profile_map,
                    office_inventory,
                    tweak_env,
                },
            )));
        });

        cx.spawn(async move |this, cx| {
            while let Some(ev) = rx.recv().await {
                match ev {
                    TriageStreamEvent::Progress {
                        completed,
                        total,
                        detail,
                    } => {
                        let keep = this
                            .update(cx, |view, cx| {
                                if matches!(view.data.care_phase, CarePhase::Scanning { .. }) {
                                    view.data.care_phase = CarePhase::Scanning {
                                        completed,
                                        total,
                                        detail,
                                    };
                                    cx.notify();
                                }
                            })
                            .is_ok();
                        if !keep {
                            break;
                        }
                    }
                    TriageStreamEvent::Finished(payload) => {
                        let _ = this.update(cx, |view, cx| {
                            view.data.telemetry = payload.telemetry;
                            view.data.findings = payload.findings;
                            view.data.spooler_status = Some(payload.spooler_status);
                            view.data.winget_status = Some(payload.winget_status);
                            view.data.winget_installed = payload.installed;
                            view.data.winget_updates = payload.updates;
                            view.data.catalog_statuses = payload.catalog_statuses;
                            view.data.local_accounts = payload.local_accounts;
                            view.data.adapters = payload.adapters;
                            view.data.printers = payload.printers;
                            view.data.mapi_stores = payload.mapi_stores;
                            view.data.storage_estimate = payload.storage_est;
                            view.data.wu_blocked = payload.wu_blocked;
                            view.data.pnp_audit = payload.pnp_audit;
                            view.data.profile_map = payload.profile_map;
                            view.data.office_inventory = Some(payload.office_inventory);
                            view.data.sync_tweak_env(payload.tweak_env);
                            view.data.scan_in_progress = false;
                            view.data.sync_care_selections();
                            view.data.prune_up_to_date_bundle_selections();
                            if matches!(view.data.care_phase, CarePhase::Scanning { .. }) {
                                view.data.care_phase = CarePhase::Ready;
                            }
                            cx.notify();
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn start_log_subscription(&self, cx: &mut Context<Self>) {
        let mut broadcast_rx = self.services.logger.subscribe();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        self.services.rt.spawn(async move {
            loop {
                match broadcast_rx.recv().await {
                    Ok(entry) => {
                        if tx.send(entry).is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        cx.spawn(async move |this, cx| {
            while let Some(entry) = rx.recv().await {
                let keep = this
                    .update(cx, |view, cx| {
                        view.data.push_log(entry);
                        cx.notify();
                    })
                    .is_ok();
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// Runs a non-blocking GitHub Release check and optionally triggers automatic self-update.
    pub fn trigger_update_check(
        &mut self,
        manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.data.update_check_in_progress
            || matches!(self.data.update_state, UpdateUiState::Updating)
        {
            return;
        }
        self.data.update_check_in_progress = true;
        self.data.update_state = UpdateUiState::Checking;
        if manual {
            self.data.auto_update_attempted = false;
        }
        cx.notify();

        let services = Arc::clone(&self.services);
        let rt = services.rt.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        rt.spawn(async move {
            let ct = CancellationToken::new();
            let res = services.updater.check_for_updates(&ct).await;
            let _ = tx.send(res);
        });

        cx.spawn_in(window, async move |this, cx| {
            let result = rx.await;
            let _ = this.update_in(cx, |view, window, cx| {
                view.data.update_check_in_progress = false;
                match result {
                    Ok(Ok(check)) => {
                        let available = check.update_available;
                        let summary = check.summary.clone();
                        let new_ver = check.release.as_ref().map(|r| r.version.clone());
                        view.data.last_update_check = Some(check);
                        view.data.update_state = if available {
                            UpdateUiState::Available
                        } else {
                            UpdateUiState::UpToDate
                        };

                        if available {
                            let auto_enabled = view.data.update_settings.auto_update
                                && !view.services.updater.is_env_auto_update_disabled();
                            if auto_enabled && !view.data.auto_update_attempted {
                                if !view.data.is_busy() {
                                    view.data.auto_update_attempted = true;
                                    view.data.pending_auto_update = false;
                                    view.services.logger.info(
                                        "Updater",
                                        format!("Auto-update starting: {summary}"),
                                    );
                                    view.execute_confirmed(
                                        ToolyAction::InstallAppUpdate,
                                        window,
                                        cx,
                                    );
                                    return;
                                }
                                view.data.pending_auto_update = true;
                                view.services.logger.info(
                                    "Updater",
                                    format!(
                                        "Auto-update queued until active operation completes: {summary}"
                                    ),
                                );
                            } else if manual {
                                window.push_notification(Notification::info(summary), cx);
                            } else if new_ver.as_deref()
                                != view.data.notified_update_version.as_deref()
                            {
                                view.data.notified_update_version = new_ver;
                                window.push_notification(
                                    Notification::info(format!(
                                        "{summary}. Open Updates to install."
                                    )),
                                    cx,
                                );
                            }
                        } else if manual {
                            window.push_notification(Notification::success(summary), cx);
                        }
                    }
                    Ok(Err(err)) => {
                        let msg = err.to_string();
                        view.data.update_state = UpdateUiState::Error(msg.clone());
                        if manual {
                            view.services
                                .logger
                                .warn("Updater", format!("Update check failed: {msg}"));
                            window.push_notification(
                                Notification::warning(format!("Update check failed: {msg}")),
                                cx,
                            );
                        } else {
                            view.services.logger.info(
                                "Updater",
                                format!("Background update check unavailable: {msg}"),
                            );
                        }
                    }
                    Err(_) => {
                        view.data.update_state =
                            UpdateUiState::Error("Update check interrupted.".into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start_auto_update_loop(&self, window: &mut Window, cx: &mut Context<Self>) {
        let rt = self.services.rt.clone();
        cx.spawn_in(window, async move |this, cx| {
            let mut delay = Duration::from_secs(2);
            loop {
                let (tx_wait, rx_wait) = tokio::sync::oneshot::channel();
                rt.spawn(async move {
                    tokio::time::sleep(delay).await;
                    let _ = tx_wait.send(());
                });
                if rx_wait.await.is_err() {
                    break;
                }
                delay = Duration::from_secs(DEFAULT_AUTO_CHECK_INTERVAL_SECS);

                let keep = this
                    .update_in(cx, |view, window, cx| {
                        if view.data.update_settings.auto_check_updates
                            && !view.services.updater.is_env_auto_update_disabled()
                        {
                            view.trigger_update_check(false, window, cx);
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

    fn start_telemetry_loop(&self, cx: &mut Context<Self>) {
        let services = Arc::clone(&self.services);
        let rt = services.rt.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let (tx_tick, rx_tick) = tokio::sync::oneshot::channel();
                let tel = Arc::clone(&services.telemetry);
                rt.spawn(async move {
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                    let snap = tel.get_snapshot_async(CancellationToken::new()).await;
                    let _ = tx_tick.send(Some(snap));
                });
                match rx_tick.await {
                    Ok(Some(snap)) => {
                        let keep = this
                            .update(cx, |view, cx| {
                                view.data.telemetry = snap;
                                cx.notify();
                            })
                            .is_ok();
                        if !keep {
                            break;
                        }
                    }
                    Ok(None) => continue,
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    /// Runs a native Windows file/folder dialog on a dedicated STA thread so it never
    /// spins a nested Win32 modal message loop while GPUI holds a `RefCell<App>` borrow.
    pub fn pick_path_async(
        &self,
        kind: PathPickerKind,
        target_input: Entity<InputState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = std::thread::Builder::new()
            .name("tooly-file-dialog".into())
            .spawn(move || {
                let picked = match kind {
                    PathPickerKind::Folder => rfd::FileDialog::new().pick_folder(),
                    PathPickerKind::OpenFile {
                        filter_name,
                        extensions,
                    } => rfd::FileDialog::new()
                        .add_filter(filter_name, extensions)
                        .pick_file(),
                };
                let _ = tx.send(picked);
            });

        cx.spawn_in(window, async move |_this, cx| {
            if let Ok(Some(path)) = rx.await {
                let s = path.to_string_lossy().into_owned();
                let _ = cx.update(|window, cx| {
                    target_input.update(cx, |st, cx| st.set_value(s, window, cx));
                });
            }
        })
        .detach();
    }

    /// Runs a native Windows Save File dialog on a dedicated STA thread and invokes `on_picked`
    /// back on the GPUI foreground thread when the user confirms a destination path.
    pub fn pick_save_file_async(
        &self,
        filter_name: &'static str,
        extensions: &'static [&'static str],
        default_name: &'static str,
        on_picked: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = std::thread::Builder::new()
            .name("tooly-save-dialog".into())
            .spawn(move || {
                let picked = rfd::FileDialog::new()
                    .set_file_name(default_name)
                    .add_filter(filter_name, extensions)
                    .save_file();
                let _ = tx.send(picked);
            });

        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Some(path)) = rx.await {
                let s = path.to_string_lossy().into_owned();
                let _ = this.update_in(cx, |view, window, cx| {
                    on_picked(view, s, window, cx);
                });
            }
        })
        .detach();
    }

    fn open_popout_log_window(&mut self, cx: &mut Context<Self>) {
        let svc = Arc::clone(&self.services);
        let snapshot = self.data.logs.clone();
        cx.defer(move |cx| {
            let bounds = Bounds::centered(None, size(px(760.0), px(440.0)), cx);
            let opts = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(540.0), px(320.0))),
                window_background: WindowBackgroundAppearance::MicaBackdrop,
                titlebar: Some(gpui_kit::TitlebarOptions {
                    title: Some("Tooly Activity Log".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(opts, cx, move |window, cx| {
                tooly_win::sync_thread_windows_dark_mode(cx.theme().is_dark());
                cx.new(|cx| PopoutLogWindow::new(svc, snapshot, window, cx))
            })
            .detach_and_log_err(cx);
        });
    }

    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data.command_palette_open = !self.data.command_palette_open;
        self.data.palette_selected_idx = 0;
        if self.data.command_palette_open {
            self.inputs
                .palette_search
                .update(cx, |st, cx| st.set_value("", window, cx));
            self.inputs
                .palette_search
                .focus_handle(cx)
                .focus(window, cx);
        }
        cx.notify();
    }

    fn move_palette_selection(&mut self, delta: isize, cx: &mut Context<Self>) {
        if !self.data.command_palette_open {
            return;
        }
        let query = self.inputs.palette_search.read(cx).value().to_string();
        let all = build_command_index(&self.data, &self.services);
        let len = filter_commands(&all, &query).len();
        if len == 0 {
            self.data.palette_selected_idx = 0;
            return;
        }
        let cur = self.data.palette_selected_idx.min(len - 1) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.data.palette_selected_idx = next;
        cx.notify();
    }

    fn confirm_palette_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.data.command_palette_open {
            return;
        }
        let query = self.inputs.palette_search.read(cx).value().to_string();
        let all = build_command_index(&self.data, &self.services);
        let matches = filter_commands(&all, &query);
        if matches.is_empty() {
            return;
        }
        let idx = self.data.palette_selected_idx.min(matches.len() - 1);
        let action = matches[idx].action.clone();
        self.dispatch_action(action, window, cx);
    }
}

impl Focusable for ToolyWorkbench {
    fn focus_handle(&self, _cx: &gpui_kit::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ToolyWorkbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let is_dark = t.is_dark();
        let is_admin = self.services.elevation.is_elevated();
        let is_online = self.data.telemetry.network_connected;
        let active_tab = self.data.active_tab;
        let has_findings = !self.data.findings.is_empty();
        let has_updates = !self.data.winget_updates.is_empty();
        let rollbacks = self.services.atomic_registry.session_rollbacks();
        let active_rb_count = rollbacks.iter().filter(|r| !r.rolled_back).count();
        let sheet_open = self.data.sheet != SheetKind::None;
        let palette_open = self.data.command_palette_open;
        let bounded_canvas = active_tab == GuidedTab::Apps
            || (active_tab == GuidedTab::Tweak && self.data.tweak_topic.is_some())
            || (active_tab == GuidedTab::Fix
                && self.data.fix_topic == Some(FixTopic::Printers)
                && self.data.fix_detail == FixDetail::None);
        let host_name = self
            .data
            .telemetry
            .computer_name
            .clone()
            .unwrap_or_else(|| "Workstation".into());
        let running_banner = self.data.active_op.as_ref().and_then(|op| {
            // Care tab already renders its own live ProgressCircle ring when CarePhase::Running
            if active_tab == GuidedTab::Care
                && matches!(self.data.care_phase, CarePhase::Running { .. })
            {
                None
            } else {
                Some(format!(
                    "{} ({}s)",
                    op.name,
                    op.started_at.elapsed().as_secs()
                ))
            }
        });

        let page_content = match active_tab {
            GuidedTab::Care => render_care(self, window, cx).into_any_element(),
            GuidedTab::Fix => render_fix(self, window, cx).into_any_element(),
            GuidedTab::Apps => render_apps(self, window, cx).into_any_element(),
            GuidedTab::Tweak => render_tweak(self, window, cx).into_any_element(),
            GuidedTab::Backup => render_backup(self, window, cx).into_any_element(),
            GuidedTab::Admin => render_admin(self, window, cx).into_any_element(),
        };

        let rail_items: [(GuidedTab, &'static str, Lucide, bool); 6] = [
            (GuidedTab::Care, "Care", Lucide::HeartPulse, has_findings),
            (GuidedTab::Fix, "Fix", Lucide::Stethoscope, false),
            (GuidedTab::Apps, "Apps", Lucide::Package, has_updates),
            (GuidedTab::Tweak, "Tweak", Lucide::WandSparkles, false),
            (GuidedTab::Backup, "Backup", Lucide::HardDriveUpload, false),
            (GuidedTab::Admin, "Admin", Lucide::UserShield, false),
        ];

        let mut root = div()
            .id("tooly-guided-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.toggle_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleActivityDrawer, _, cx| {
                this.data.sheet = if this.data.sheet == SheetKind::None {
                    SheetKind::Activity
                } else {
                    SheetKind::None
                };
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                if this.data.command_palette_open {
                    this.data.command_palette_open = false;
                } else if this.data.sheet != SheetKind::None {
                    this.data.sheet = SheetKind::None;
                } else if this.data.active_tab == GuidedTab::Fix {
                    if this.data.fix_detail != FixDetail::None {
                        this.data.fix_detail = FixDetail::None;
                    } else if this.data.fix_topic.is_some() {
                        this.data.fix_topic = None;
                    }
                } else if this.data.active_tab == GuidedTab::Tweak
                    && this.data.tweak_topic.is_some()
                {
                    this.data.tweak_topic = None;
                } else if this.data.active_tab == GuidedTab::Admin
                    && this.data.admin_detail != crate::state::AdminDetail::None
                {
                    this.data.admin_detail = crate::state::AdminDetail::None;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| {
                this.move_palette_selection(-1, cx);
            }))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| {
                this.move_palette_selection(1, cx);
            }))
            .on_action(cx.listener(|this, _: &PaletteConfirm, w, cx| {
                this.confirm_palette_selection(w, cx);
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background.opacity(if is_dark { 0.80 } else { 0.86 }))
            .text_color(t.foreground);

        if palette_open {
            root = root.key_context("CommandPalette");
        }

        root
            // 1. Frameless Integrated 34px Windows 11 Mica TitleBar
            .child(
                TitleBar::new().child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .pr(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(7.0))
                                .child(icon_sized(Lucide::ShieldCheck, 15.0, color_primary(cx)))
                                .child(div().text_xs().font_bold().child("Tooly"))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(t.mono_font_family.clone())
                                        .text_color(t.muted_foreground)
                                        .child(host_name),
                                ),
                        )
                        .child(
                            // Stop MouseDown propagation before it bubbles into TitleBar's
                            // HTCAPTION drag region so Windows does not hijack clicks into
                            // DefWindowProcW(WM_NCLBUTTONDOWN, HTCAPTION) and swallow MouseUp.
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .on_any_mouse_down(|_, _, cx| {
                                    cx.stop_propagation();
                                })
                                .child({
                                    let cur_ver = self.services.updater.current_version();
                                    let avail_ver = self
                                        .data
                                        .last_update_check
                                        .as_ref()
                                        .filter(|c| c.update_available)
                                        .and_then(|c| c.release.as_ref())
                                        .map(|r| r.version.clone());
                                    let (upd_bg, upd_border, upd_fg, upd_icon, upd_label) =
                                        match &self.data.update_state {
                                            UpdateUiState::Available => {
                                                let c = color_primary(cx);
                                                (
                                                    tint_bg(c, cx),
                                                    tint_border(c, cx),
                                                    c,
                                                    Some(Lucide::Download),
                                                    format!(
                                                        "v{}",
                                                        avail_ver.as_deref().unwrap_or("New")
                                                    ),
                                                )
                                            }
                                            UpdateUiState::Updating => {
                                                let c = color_warning(cx);
                                                (
                                                    tint_bg(c, cx),
                                                    tint_border(c, cx),
                                                    c,
                                                    Some(Lucide::Download),
                                                    "Updating".to_string(),
                                                )
                                            }
                                            UpdateUiState::Checking => (
                                                t.secondary.opacity(0.72),
                                                t.border,
                                                t.muted_foreground,
                                                Some(Lucide::RefreshCw),
                                                "Checking".to_string(),
                                            ),
                                            _ => (
                                                t.secondary.opacity(0.72),
                                                t.border,
                                                t.muted_foreground,
                                                None,
                                                format!("v{cur_ver}"),
                                            ),
                                        };
                                    div()
                                        .id("tb-updates")
                                        .px(px(8.0))
                                        .py(px(3.0))
                                        .rounded(px(6.0))
                                        .bg(upd_bg)
                                        .border_1()
                                        .border_color(upd_border)
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(5.0))
                                        .text_xs()
                                        .text_color(upd_fg)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.data.sheet =
                                                if this.data.sheet == SheetKind::Updates {
                                                    SheetKind::None
                                                } else {
                                                    SheetKind::Updates
                                                };
                                            cx.notify();
                                        }))
                                        .children(upd_icon.map(|ico| icon_sized(ico, 11.0, upd_fg)))
                                        .child(
                                            div()
                                                .font_family(t.mono_font_family.clone())
                                                .child(upd_label),
                                        )
                                })
                                .child(
                                    div()
                                        .id("tb-quick-search")
                                        .px(px(9.0))
                                        .py(px(3.0))
                                        .rounded(px(6.0))
                                        .bg(t.secondary.opacity(0.72))
                                        .border_1()
                                        .border_color(t.border)
                                        .cursor_pointer()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            cx.stop_propagation();
                                            this.toggle_palette(w, cx);
                                        }))
                                        .child(icon_sized(Lucide::Search, 12.0, t.muted_foreground))
                                        .child(
                                            div()
                                                .font_family(t.mono_font_family.clone())
                                                .child("Ctrl K"),
                                        ),
                                )
                                .child(status_dot(if is_admin && is_online {
                                    color_success(cx)
                                } else {
                                    color_warning(cx)
                                }))
                                .child(
                                    Button::new("tb-theme")
                                        .xsmall()
                                        .ghost()
                                        .icon(if is_dark { Lucide::Sun } else { Lucide::Moon })
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            cx.stop_propagation();
                                            let next = if cx.theme().is_dark() {
                                                ThemeMode::Light
                                            } else {
                                                ThemeMode::Dark
                                            };
                                            Theme::change(next, Some(window), cx);
                                            tooly_win::sync_thread_windows_dark_mode(
                                                next.is_dark(),
                                            );
                                            this.services.logger.info(
                                                "UI",
                                                format!(
                                                    "Switched appearance to {} theme.",
                                                    if next.is_dark() { "Dark" } else { "Light" }
                                                ),
                                            );
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
            )
            // 2. Main Body: Slim 80px 6-Verb Icon Rail + Centered Visual Canvas
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        // Left 80px 6-Verb Rail
                        div()
                            .w(px(80.0))
                            .h_full()
                            .border_r_1()
                            .border_color(t.border)
                            .bg(t.secondary.opacity(if is_dark { 0.28 } else { 0.45 }))
                            .py(px(12.0))
                            .px(px(8.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(div().flex().flex_col().gap(px(5.0)).children(
                                rail_items.into_iter().map(|(tab, label, ico, has_dot)| {
                                    let active = tab == active_tab;
                                    div()
                                        .id(SharedString::from(format!("rail-{label}")))
                                        .relative()
                                        .w_full()
                                        .py(px(8.0))
                                        .rounded(px(9.0))
                                        .cursor_pointer()
                                        .bg(if active {
                                            color_primary(cx)
                                        } else {
                                            t.transparent
                                        })
                                        .text_color(if active {
                                            t.primary_foreground
                                        } else {
                                            t.muted_foreground
                                        })
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(4.0))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if tab == GuidedTab::Tweak
                                                && this.data.active_tab == GuidedTab::Tweak
                                            {
                                                this.data.tweak_topic = None;
                                            }
                                            this.data.active_tab = tab;
                                            cx.notify();
                                        }))
                                        .child(icon_sized(
                                            ico,
                                            17.0,
                                            if active {
                                                t.primary_foreground
                                            } else {
                                                t.muted_foreground
                                            },
                                        ))
                                        .child(div().text_xs().font_medium().child(label))
                                        .children((has_dot && !active).then(|| {
                                            div()
                                                .absolute()
                                                .top(px(6.0))
                                                .right(px(8.0))
                                                .child(status_dot(color_primary(cx)))
                                        }))
                                }),
                            ))
                            // Bottom Rail Utility Buttons (Undo Rollbacks + Activity Log)
                            .child(
                                div()
                                    .pt(px(10.0))
                                    .border_t_1()
                                    .border_color(t.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .id("rail-undo")
                                            .relative()
                                            .w_full()
                                            .py(px(6.0))
                                            .rounded(px(8.0))
                                            .cursor_pointer()
                                            .text_color(t.muted_foreground)
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(2.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.sheet = SheetKind::Rollbacks;
                                                cx.notify();
                                            }))
                                            .child(icon_sized(
                                                Lucide::Undo2,
                                                15.0,
                                                t.muted_foreground,
                                            ))
                                            .child(div().text_xs().child("Undo"))
                                            .children((active_rb_count > 0).then(|| {
                                                div()
                                                    .absolute()
                                                    .top(px(5.0))
                                                    .right(px(10.0))
                                                    .child(status_dot(color_warning(cx)))
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id("rail-log")
                                            .w_full()
                                            .py(px(6.0))
                                            .rounded(px(8.0))
                                            .cursor_pointer()
                                            .text_color(t.muted_foreground)
                                            .flex()
                                            .flex_col()
                                            .items_center()
                                            .gap(px(2.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.sheet = SheetKind::Activity;
                                                cx.notify();
                                            }))
                                            .child(icon_sized(
                                                Lucide::Terminal,
                                                15.0,
                                                t.muted_foreground,
                                            ))
                                            .child(div().text_xs().child("Log")),
                                    ),
                            ),
                    )
                    // Main Centered Canvas + Floating Live Activity Pill when busy
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(if bounded_canvas {
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .p(px(18.0))
                                    .flex()
                                    .flex_col()
                                    .child(page_content)
                                    .into_any_element()
                            } else {
                                div()
                                    .id("guided-canvas-scroll")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scrollbar()
                                    .p(px(20.0))
                                    .child(page_content)
                                    .into_any_element()
                            })
                            .children(running_banner.map(|op_text| {
                                div()
                                    .mx(px(18.0))
                                    .mb(px(12.0))
                                    .px(px(12.0))
                                    .py(px(8.0))
                                    .rounded(px(10.0))
                                    .bg(t.popover)
                                    .border_1()
                                    .border_color(color_primary(cx))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(10.0))
                                            .child(
                                                div().w(px(64.0)).child(
                                                    Progress::new("live-pill-bar")
                                                        .xsmall()
                                                        .loading(true),
                                                ),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .truncate()
                                                    .text_xs()
                                                    .font_medium()
                                                    .child(op_text),
                                            ),
                                    )
                                    .child(
                                        Button::new("live-pill-cancel")
                                            .xsmall()
                                            .danger()
                                            .icon(Lucide::Ban)
                                            .label("Cancel")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                if let Some(op) = &this.data.active_op {
                                                    op.cancel_token.cancel();
                                                    this.services.logger.warn(
                                                        "Workbench",
                                                        format!("Cancelled '{}'.", op.name),
                                                    );
                                                    cx.notify();
                                                }
                                            })),
                                    )
                            })),
                    ),
            )
            // 3. Slide-Over Right Sheet (Specs / Updates / Activity Log / Registry Rollbacks)
            .children(sheet_open.then(|| self.render_sheet(&rollbacks, window, cx)))
            // 4. Floating Keyboard-Navigable Ctrl+K Command Palette
            .children(palette_open.then(|| self.render_command_palette(cx)))
    }
}

impl ToolyWorkbench {
    fn render_sheet(
        &self,
        rollbacks: &[tooly_core::models::RollbackRecord],
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = cx.theme().clone();
        let kind = self.data.sheet;
        let busy = self.data.is_busy();
        let active_rb = rollbacks.iter().filter(|r| !r.rolled_back).count();

        div()
            .id("sheet-backdrop")
            .absolute()
            .inset_0()
            .bg(rgb(0x000000).opacity(0.36))
            .flex()
            .justify_end()
            .on_click(cx.listener(|this, _, _, cx| {
                this.data.sheet = SheetKind::None;
                cx.notify();
            }))
            .child(
                div()
                    .id("sheet-panel")
                    .w(px(380.0))
                    .h_full()
                    .bg(t.popover)
                    .border_l_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    // Sheet Header
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(10.0))
                            .border_b_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(if kind == SheetKind::Specs {
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .child("Specs")
                                    .into_any_element()
                            } else if kind == SheetKind::Updates {
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .child("Updates")
                                    .into_any_element()
                            } else {
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .child(
                                        Button::new("sh-tab-log")
                                            .xsmall()
                                            .with_variant(if kind == SheetKind::Activity {
                                                gpui_kit::component::button::ButtonVariant::Secondary
                                            } else {
                                                gpui_kit::component::button::ButtonVariant::Ghost
                                            })
                                            .label(format!("Log ({})", self.data.logs.len()))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.sheet = SheetKind::Activity;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("sh-tab-rb")
                                            .xsmall()
                                            .with_variant(if kind == SheetKind::Rollbacks {
                                                gpui_kit::component::button::ButtonVariant::Secondary
                                            } else {
                                                gpui_kit::component::button::ButtonVariant::Ghost
                                            })
                                            .label(format!("Undo ({active_rb})"))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.sheet = SheetKind::Rollbacks;
                                                cx.notify();
                                            })),
                                    )
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children((kind == SheetKind::Activity).then(|| {
                                        Button::new("sh-popout")
                                            .xsmall()
                                            .ghost()
                                            .icon(Lucide::ExternalLink)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.open_popout_log_window(cx);
                                            }))
                                    }))
                                    .child(
                                        Button::new("sh-close")
                                            .xsmall()
                                            .ghost()
                                            .icon(Lucide::Close)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.sheet = SheetKind::None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(match kind {
                        SheetKind::Specs => self.render_specs_sheet(cx).into_any_element(),
                        SheetKind::Updates => {
                            self.render_updates_sheet(busy, cx).into_any_element()
                        }
                        SheetKind::Activity => self.render_log_sheet(cx).into_any_element(),
                        SheetKind::Rollbacks => {
                            self.render_rollbacks_sheet(rollbacks, busy, cx).into_any_element()
                        }
                        SheetKind::None => div().into_any_element(),
                    }),
            )
    }

    fn render_specs_sheet(&self, cx: &Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let snap = &self.data.telemetry;
        let tooly_ver = format!("v{}", self.services.updater.current_version());
        let rows = [
            ("Tooly", tooly_ver.as_str()),
            ("Host", snap.computer_name.as_deref().unwrap_or("N/A")),
            ("OS", snap.os_description.as_str()),
            ("Build", snap.os_build.as_str()),
            ("Uptime", snap.system_uptime.as_deref().unwrap_or("N/A")),
            (
                "Domain",
                snap.domain_or_workgroup.as_deref().unwrap_or("N/A"),
            ),
            ("User", snap.current_user.as_deref().unwrap_or("N/A")),
            (
                "Hardware",
                snap.system_manufacturer_model.as_deref().unwrap_or("N/A"),
            ),
            ("CPU", snap.cpu_model_name.as_deref().unwrap_or("N/A")),
            ("GPU", snap.gpu_model_name.as_deref().unwrap_or("N/A")),
            ("BIOS", snap.bios_and_serial.as_deref().unwrap_or("N/A")),
            (
                "Adapter",
                snap.primary_network_adapter.as_deref().unwrap_or("Offline"),
            ),
            ("IPv4", snap.ipv4_address.as_deref().unwrap_or("N/A")),
            ("Gateway", snap.default_gateway.as_deref().unwrap_or("N/A")),
            ("DNS", snap.dns_servers.as_deref().unwrap_or("N/A")),
            (
                "Drives",
                snap.all_drives_summary.as_deref().unwrap_or("N/A"),
            ),
        ];

        div()
            .id("sheet-specs-scroll")
            .flex_1()
            .overflow_y_scrollbar()
            .p(px(14.0))
            .flex()
            .flex_col()
            .children(rows.into_iter().map(|(k, v)| {
                div()
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .text_xs()
                    .child(div().text_color(t.muted_foreground).child(k))
                    .child(
                        div()
                            .font_family(t.mono_font_family.clone())
                            .truncate()
                            .child(v.to_string()),
                    )
            }))
    }

    fn render_updates_sheet(&self, busy: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let cur_ver = self.services.updater.current_version().to_string();
        let settings = self.data.update_settings.clone();
        let last_check = self.data.last_update_check.clone();
        let checking = self.data.update_check_in_progress
            || matches!(self.data.update_state, UpdateUiState::Checking);
        let updating = matches!(self.data.update_state, UpdateUiState::Updating);
        let has_update = last_check.as_ref().is_some_and(|c| c.update_available);
        let env_disabled = self.services.updater.is_env_auto_update_disabled();

        let (status_label, status_col, header_icon) = match &self.data.update_state {
            UpdateUiState::UpToDate => ("Up to date", color_success(cx), Lucide::CloudCheck),
            UpdateUiState::Available => ("Update ready", color_primary(cx), Lucide::Download),
            UpdateUiState::Checking => ("Checking", color_primary(cx), Lucide::RefreshCw),
            UpdateUiState::Updating => ("Updating", color_warning(cx), Lucide::Download),
            UpdateUiState::Error(_) => ("Error", color_danger(cx), Lucide::ShieldAlert),
            UpdateUiState::Idle => ("Idle", t.muted_foreground, Lucide::CloudCheck),
        };

        let mode_label = if env_disabled {
            "Env Paused"
        } else if settings.auto_check_updates && settings.auto_update {
            "Full Auto"
        } else if settings.auto_check_updates {
            "Auto-Check"
        } else {
            "Manual"
        };

        let checked_label = last_check
            .as_ref()
            .map(|c| {
                c.checked_at
                    .with_timezone(&chrono::Local)
                    .format("%H:%M:%S")
                    .to_string()
            })
            .unwrap_or_else(|| "-".to_string());

        let error_text = match &self.data.update_state {
            UpdateUiState::Error(msg) => Some(msg.clone()),
            _ => None,
        };

        let release_opt = last_check.as_ref().and_then(|c| c.release.clone());
        let version_line = match release_opt.as_ref().filter(|_| has_update) {
            Some(rel) => format!("v{cur_ver} -> v{}", rel.version),
            None => format!("v{cur_ver}"),
        };

        div()
            .id("sheet-updates-scroll")
            .flex_1()
            .overflow_y_scrollbar()
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            // 1. Version & Action Card
            .child(
                surface(cx)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(medallion(
                                        header_icon,
                                        status_col,
                                        MedallionSize::Sm,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.0))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .font_family(t.mono_font_family.clone())
                                                    .child(version_line),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(t.muted_foreground)
                                                    .font_family(t.mono_font_family.clone())
                                                    .child(format!("Checked {checked_label}")),
                                            ),
                                    ),
                            )
                            .child(pill(status_label, tint_bg(status_col, cx), status_col)),
                    )
                    .children(error_text.map(|msg| {
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(tint_bg(color_danger(cx), cx))
                            .text_xs()
                            .text_color(color_danger(cx))
                            .child(msg)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("upd-check-now")
                                    .xsmall()
                                    .secondary()
                                    .disabled(checking || updating)
                                    .icon(Lucide::RefreshCw)
                                    .label("Check")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::CheckForAppUpdate { manual: true },
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                            .children(has_update.then(|| {
                                Button::new("upd-install-now")
                                    .xsmall()
                                    .primary()
                                    .disabled(busy || checking || updating)
                                    .icon(Lucide::Download)
                                    .label("Update Now")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.dispatch_action(ToolyAction::InstallAppUpdate, w, cx);
                                    }))
                            })),
                    ),
            )
            // 2. Auto-Check & Auto-Update Controls
            .child(
                surface(cx)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().font_semibold().child("Automation"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(subtle_chip(mode_label, cx))
                                    .child(subtle_chip("Portable", cx)),
                            ),
                    )
                    .child(
                        Switch::new("upd-switch-auto-check")
                            .small()
                            .checked(settings.auto_check_updates)
                            .label("Auto-check updates")
                            .on_change(cx.listener(|this, checked, window, cx| {
                                let mut next = this.data.update_settings.clone();
                                next.auto_check_updates = *checked;
                                let saved = this
                                    .services
                                    .updater
                                    .save_settings(&next)
                                    .unwrap_or_else(|_| next.normalized());
                                let should_check = saved.auto_check_updates
                                    && this.data.last_update_check.is_none();
                                this.data.update_settings = saved;
                                if should_check {
                                    this.trigger_update_check(false, window, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Switch::new("upd-switch-auto-update")
                            .small()
                            .checked(settings.auto_update)
                            .label("Auto-update")
                            .on_change(cx.listener(|this, checked, _, cx| {
                                let mut next = this.data.update_settings.clone();
                                next.auto_update = *checked;
                                if *checked {
                                    next.auto_check_updates = true;
                                }
                                let saved = this
                                    .services
                                    .updater
                                    .save_settings(&next)
                                    .unwrap_or_else(|_| next.normalized());
                                this.data.update_settings = saved;
                                this.data.auto_update_attempted = false;
                                cx.notify();
                            })),
                    ),
            )
            // 3. Verified Release Metadata Card
            .children(release_opt.map(|rel| {
                let ok_col = color_success(cx);
                let notes_preview: String = rel
                    .release_notes
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .take(10)
                    .collect::<Vec<_>>()
                    .join("\n");
                surface(cx)
                    .p(px(12.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .min_w_0()
                                    .child(
                                        div().text_xs().font_semibold().truncate().child(rel.title),
                                    )
                                    .child(subtle_chip(rel.tag_name, cx)),
                            )
                            .children((!rel.html_url.is_empty()).then(|| {
                                Button::new("upd-open-gh")
                                    .xsmall()
                                    .ghost()
                                    .icon(Lucide::ExternalLink)
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::OpenUpdateReleasePage,
                                            w,
                                            cx,
                                        );
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .font_family(t.mono_font_family.clone())
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .truncate()
                                    .child(rel.asset_name),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .flex_shrink_0()
                                    .children((rel.asset_size_bytes > 0).then(|| {
                                        subtle_chip(format_bytes(rel.asset_size_bytes), cx)
                                    }))
                                    .child(pill("SHA-256", tint_bg(ok_col, cx), ok_col)),
                            ),
                    )
                    .children((!notes_preview.is_empty()).then(|| {
                        div()
                            .p(px(8.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .border_1()
                            .border_color(t.border)
                            .font_family(t.mono_font_family.clone())
                            .text_xs()
                            .text_color(t.muted_foreground)
                            .child(notes_preview)
                    }))
            }))
    }

    fn render_log_sheet(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let query = self
            .inputs
            .log_search
            .read(cx)
            .value()
            .to_string()
            .to_ascii_lowercase();
        let level_filter = self.data.log_level_filter;

        let filtered: Vec<_> = self
            .data
            .logs
            .iter()
            .filter(|e| level_filter.is_none_or(|lvl| e.level == lvl))
            .filter(|e| {
                query.is_empty()
                    || e.component.to_ascii_lowercase().contains(&query)
                    || e.message.to_ascii_lowercase().contains(&query)
            })
            .rev()
            .take(300)
            .cloned()
            .collect();

        let level_buttons: [(&'static str, Option<LogLevel>); 5] = [
            ("All", None),
            ("Info", Some(LogLevel::Info)),
            ("OK", Some(LogLevel::Success)),
            ("Warn", Some(LogLevel::Warning)),
            ("Err", Some(LogLevel::Error)),
        ];

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(12.0))
                    .py(px(8.0))
                    .border_b_1()
                    .border_color(t.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().flex().gap(px(4.0)).children(
                                level_buttons.into_iter().map(|(lbl, lvl)| {
                                    let active = level_filter == lvl;
                                    let mut b =
                                        Button::new(SharedString::from(format!("sh-lvl-{lbl}")))
                                            .xsmall()
                                            .label(lbl);
                                    b = if active { b.secondary() } else { b.ghost() };
                                    b.on_click(cx.listener(move |this, _, _, cx| {
                                        this.data.log_level_filter = lvl;
                                        cx.notify();
                                    }))
                                }),
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(4.0))
                                    .child(
                                        Button::new("sh-log-copy")
                                            .xsmall()
                                            .ghost()
                                            .icon(Lucide::Copy)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let text = this
                                                    .data
                                                    .logs
                                                    .iter()
                                                    .map(|e| {
                                                        format!(
                                                            "[{}] [{}] [{}] {}",
                                                            e.timestamp.format("%H:%M:%S%.3f"),
                                                            e.level.as_tag(),
                                                            e.component,
                                                            e.message
                                                        )
                                                    })
                                                    .collect::<Vec<_>>()
                                                    .join("\r\n");
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    text,
                                                ));
                                            })),
                                    )
                                    .child(
                                        Button::new("sh-log-clear")
                                            .xsmall()
                                            .ghost()
                                            .icon(Lucide::Delete)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.clear_logs();
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                    .child(Input::new(&self.inputs.log_search).xsmall()),
            )
            .child(
                div()
                    .id("sheet-log-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(filtered.into_iter().map(|entry| {
                        let (bg, fg) = log_level_colors(entry.level, cx);
                        div()
                            .p(px(8.0))
                            .rounded(px(7.0))
                            .bg(t.secondary.opacity(0.45))
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .font_family(t.mono_font_family.clone())
                                    .child(div().text_color(t.muted_foreground).child(format!(
                                        "{} [{}]",
                                        entry.timestamp.format("%H:%M:%S"),
                                        entry.component
                                    )))
                                    .child(pill(entry.level.as_tag(), bg, fg)),
                            )
                            .child(div().text_xs().child(entry.message))
                    })),
            )
    }

    fn render_rollbacks_sheet(
        &self,
        rollbacks: &[tooly_core::models::RollbackRecord],
        busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = cx.theme().clone();
        div()
            .id("sheet-rb-scroll")
            .flex_1()
            .overflow_y_scrollbar()
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .children(if rollbacks.is_empty() {
                vec![
                    div()
                        .py(px(24.0))
                        .text_center()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child("No snapshots yet")
                        .into_any_element(),
                ]
            } else {
                rollbacks
                    .iter()
                    .rev()
                    .map(|rec| {
                        let rid = rec.id.clone();
                        div()
                            .p(px(10.0))
                            .rounded(px(8.0))
                            .bg(t.secondary.opacity(0.45))
                            .border_1()
                            .border_color(t.border)
                            .flex()
                            .flex_col()
                            .gap(px(5.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_semibold()
                                            .truncate()
                                            .child(rec.description.clone()),
                                    )
                                    .child(if rec.rolled_back {
                                        icon_sized(Lucide::Check, 14.0, color_success(cx))
                                            .into_any_element()
                                    } else {
                                        Button::new(SharedString::from(format!("sh-rb-{rid}")))
                                            .xsmall()
                                            .warning()
                                            .disabled(busy)
                                            .label("Undo")
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.dispatch_action(
                                                    ToolyAction::RollbackRegistryRecord(
                                                        rid.clone(),
                                                    ),
                                                    w,
                                                    cx,
                                                );
                                            }))
                                            .into_any_element()
                                    }),
                            )
                            .child(
                                div()
                                    .font_family(t.mono_font_family.clone())
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .truncate()
                                    .child(rec.key_path.clone()),
                            )
                            .into_any_element()
                    })
                    .collect()
            })
    }

    fn render_command_palette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let query = self.inputs.palette_search.read(cx).value().to_string();
        let all_cmds = build_command_index(&self.data, &self.services);
        let matches: Vec<_> = filter_commands(&all_cmds, &query)
            .into_iter()
            .cloned()
            .collect();
        let sel_idx = if matches.is_empty() {
            0
        } else {
            self.data.palette_selected_idx.min(matches.len() - 1)
        };

        div()
            .id("cmd-palette-backdrop")
            .absolute()
            .inset_0()
            .bg(rgb(0x000000).opacity(0.42))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(58.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.data.command_palette_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("cmd-palette-panel")
                    .w(px(540.0))
                    .max_h(px(430.0))
                    .bg(t.popover)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(12.0))
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .flex_1()
                                    .child(Input::new(&self.inputs.palette_search).small()),
                            )
                            .child(subtle_chip("Esc", cx)),
                    )
                    .child(
                        div()
                            .id("cmd-palette-list")
                            .flex_1()
                            .overflow_y_scrollbar()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .children(if matches.is_empty() {
                                vec![
                                    div()
                                        .p(px(16.0))
                                        .text_center()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("No matches")
                                        .into_any_element(),
                                ]
                            } else {
                                matches
                                    .into_iter()
                                    .enumerate()
                                    .map(|(idx, entry)| {
                                        let act = entry.action.clone();
                                        let is_sel = idx == sel_idx;
                                        div()
                                            .id(("cmd-row", idx))
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(7.0))
                                            .bg(if is_sel { t.secondary } else { t.transparent })
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(10.0))
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.dispatch_action(act.clone(), w, cx);
                                            }))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_medium()
                                                            .truncate()
                                                            .child(entry.title),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(t.muted_foreground)
                                                            .truncate()
                                                            .child(entry.subtitle),
                                                    ),
                                            )
                                            .child(subtle_chip(entry.category, cx))
                                            .into_any_element()
                                    })
                                    .collect()
                            }),
                    ),
            )
    }
}
