use crate::executor::{execute_confirmed_action, open_preflight_dialog, preflight_spec_for};
use crate::services::AppServices;
use crate::state::{AppData, DrawerTab, InspectorTarget, ToolyAction};
use crate::theme::{banner_err_bg, banner_ok_bg, log_level_colors, pill, subtle_chip};
use crate::ui::command_palette::{build_command_index, filter_commands};
use crate::ui::inspectors::render_inspector;
use crate::ui::popout_log::PopoutLogWindow;
use crate::ui::workspaces::{
    apps::render_apps, identity::render_identity, overview::render_overview, system::render_system,
};
use crate::{CloseOverlay, OpenCommandPalette, ToggleActivityDrawer};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, TaskExt as _, Window, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, div, px, rgb, size,
};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{LogLevel, WorkspaceDomain};
use tooly_core::traits::ElevationService as _;

/// All reactive input field entities shared across workspaces, inspectors, palette, and console.
pub struct WorkbenchInputs {
    pub palette_search: Entity<InputState>,
    pub log_search: Entity<InputState>,

    // System
    pub wim_source: Entity<InputState>,
    pub printer_error_search: Entity<InputState>,
    pub printer_host_probe: Entity<InputState>,
    pub adapter_ip: Entity<InputState>,
    pub adapter_mask: Entity<InputState>,
    pub adapter_gateway: Entity<InputState>,
    pub adapter_dns1: Entity<InputState>,
    pub adapter_dns2: Entity<InputState>,
    pub adapter_mtu: Entity<InputState>,

    // Apps
    pub pkg_search: Entity<InputState>,
    pub pst_target_path: Entity<InputState>,
    pub pst_dest_dir: Entity<InputState>,
    pub custom_debloat_url: Entity<InputState>,

    // Identity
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
            palette_search: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Type an action, printer error (0x0000011b), app, or device...")
            }),
            log_search: cx.new(|cx| InputState::new(window, cx).placeholder("Filter console...")),
            wim_source: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"Optional offline WIM/ESD path (e.g. D:\sources\install.wim)")
            }),
            printer_error_search: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Filter by code (0x00000709) or symptom...")
            }),
            printer_host_probe: cx
                .new(|cx| InputState::new(window, cx).placeholder("Print server IP / hostname")),
            adapter_ip: cx
                .new(|cx| InputState::new(window, cx).placeholder("IPv4 (e.g. 192.168.1.50)")),
            adapter_mask: cx
                .new(|cx| InputState::new(window, cx).placeholder("Subnet Mask (255.255.255.0)")),
            adapter_gateway: cx
                .new(|cx| InputState::new(window, cx).placeholder("Default Gateway")),
            adapter_dns1: cx
                .new(|cx| InputState::new(window, cx).placeholder("Preferred DNS (e.g. 1.1.1.1)")),
            adapter_dns2: cx
                .new(|cx| InputState::new(window, cx).placeholder("Alternate DNS (e.g. 8.8.8.8)")),
            adapter_mtu: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("1500")
                    .default_value("1500")
            }),
            pkg_search: cx.new(|cx| {
                InputState::new(window, cx).placeholder("Filter bundle or search Winget catalog...")
            }),
            pst_target_path: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"Target new PST (e.g. D:\Mail\NewDefault.pst)")
            }),
            pst_dest_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"Destination folder (e.g. D:\OutlookBackup)")
            }),
            custom_debloat_url: cx.new(|cx| {
                InputState::new(window, cx).placeholder("https://raw.githubusercontent.com/...")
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
            new_acc_desc: cx
                .new(|cx| InputState::new(window, cx).placeholder("Description (optional)")),
            domain_name: cx
                .new(|cx| InputState::new(window, cx).placeholder("Domain FQDN (e.g. corp.local)")),
            domain_unlock_user: cx
                .new(|cx| InputState::new(window, cx).placeholder("Domain sAMAccountName")),
            domain_join_user: cx
                .new(|cx| InputState::new(window, cx).placeholder("Domain Admin User")),
            domain_join_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Domain Admin Password")
                    .masked(true)
            }),
            backup_dest_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"Backup directory (e.g. D:\ToolyBackups)")
                    .default_value(r"C:\ToolyBackups")
            }),
            backup_cert_pass: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("PFX Password (optional)")
                    .masked(true)
            }),
            restore_src_dir: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(r"Backup directory containing manifest")
                    .default_value(r"C:\ToolyBackups")
            }),
        }
    }
}

/// Root GPUI view implementing the 4-workspace clean-room `Tooly` workbench.
pub struct ToolyWorkbench {
    pub services: Arc<AppServices>,
    pub data: AppData,
    pub inputs: WorkbenchInputs,
    focus_handle: FocusHandle,
}

impl ToolyWorkbench {
    pub fn new(services: Arc<AppServices>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let inputs = WorkbenchInputs::new(window, cx);
        let focus_handle = cx.focus_handle();

        let data = AppData {
            wu_blocked: services.system_health.is_windows_updates_blocked(),
            pnp_audit: Some(services.printers.audit_point_and_print_policy()),
            profile_map: Some(services.backup.get_user_profile_map(None)),
            ..Default::default()
        };

        let mut view = Self {
            services: Arc::clone(&services),
            data,
            inputs,
            focus_handle,
        };

        view.start_log_subscription(cx);
        view.start_telemetry_loop(cx);
        view.run_startup_triage(cx);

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

    pub fn open_adapter_inspector(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.data.inspector = InspectorTarget::Adapter(name.to_string());
        cx.notify();
    }

    pub fn open_mapi_inspector(
        &mut self,
        file_path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.inputs.pst_dest_dir.read(cx).value().trim().is_empty() {
            self.inputs
                .pst_dest_dir
                .update(cx, |st, cx| st.set_value(r"C:\OutlookBackups", window, cx));
        }
        if self
            .inputs
            .pst_target_path
            .read(cx)
            .value()
            .trim()
            .is_empty()
        {
            self.inputs.pst_target_path.update(cx, |st, cx| {
                st.set_value(r"C:\OutlookBackups\NewDefaultStore.pst", window, cx)
            });
        }
        self.data.inspector = InspectorTarget::MapiStore(file_path.to_string());
        cx.notify();
    }

    /// Runs parallel read-only endpoint inventory and smart diagnostic triage.
    pub fn run_startup_triage(&mut self, cx: &mut Context<Self>) {
        self.data.scan_in_progress = true;
        self.data.scan_status = "Scanning workstation health & inventory...".into();
        cx.notify();

        let svc = Arc::clone(&self.services);
        let temp_age = self.data.temp_age_hours;
        let rt = svc.rt.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();

        rt.spawn(async move {
            let ct = CancellationToken::new();
            let telemetry = svc.telemetry.get_snapshot_async(ct.clone()).await;

            let (findings, spooler_status, winget_status, updates_res, local_accounts) = tokio::join!(
                svc.diagnostics.run_triage(&telemetry, &ct),
                svc.printers.get_spooler_status(&ct),
                svc.packages.get_winget_status(&ct),
                svc.packages.get_available_updates(&ct),
                svc.identity.get_local_accounts(&ct),
            );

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

            let updates = updates_res.unwrap_or_default();
            let _ = tx.send((
                telemetry,
                findings,
                spooler_status,
                winget_status,
                updates,
                local_accounts,
                adapters,
                printers,
                mapi_stores,
                storage_est,
                wu_blocked,
                pnp_audit,
                profile_map,
            ));
        });

        cx.spawn(async move |this, cx| {
            if let Ok((
                telemetry,
                findings,
                spooler_status,
                winget_status,
                updates,
                local_accounts,
                adapters,
                printers,
                mapi_stores,
                storage_est,
                wu_blocked,
                pnp_audit,
                profile_map,
            )) = rx.await
            {
                let _ = this.update(cx, |view, cx| {
                    let count = findings.len();
                    view.data.telemetry = telemetry;
                    view.data.findings = findings;
                    view.data.spooler_status = Some(spooler_status);
                    view.data.winget_status = Some(winget_status);
                    view.data.winget_updates = updates;
                    view.data.local_accounts = local_accounts;
                    view.data.adapters = adapters;
                    view.data.printers = printers;
                    view.data.mapi_stores = mapi_stores;
                    view.data.storage_estimate = storage_est;
                    view.data.wu_blocked = wu_blocked;
                    view.data.pnp_audit = pnp_audit;
                    view.data.profile_map = profile_map;
                    view.data.scan_in_progress = false;
                    view.data.scan_status = format!("Triage complete ({count} finding(s))");
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn start_log_subscription(&self, cx: &mut Context<Self>) {
        let mut rx = self.services.logger.subscribe();
        let services = Arc::clone(&self.services);
        let rt = services.rt.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let (tx_one, rx_one) = tokio::sync::oneshot::channel();
                let mut rx_next = rx.resubscribe();
                rt.spawn(async move {
                    let res = rx_next.recv().await;
                    let _ = tx_one.send(res);
                });
                match rx_one.await {
                    Ok(Ok(entry)) => {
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
                    Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                        rx = services.logger.subscribe();
                    }
                    _ => break,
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

    fn open_popout_log_window(&mut self, cx: &mut Context<Self>) {
        let svc = Arc::clone(&self.services);
        let snapshot = self.data.logs.clone();
        let bounds = Bounds::centered(None, size(px(780.0), px(460.0)), cx);
        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(540.0), px(320.0))),
            window_background: WindowBackgroundAppearance::MicaBackdrop,
            titlebar: Some(gpui_kit::TitlebarOptions {
                title: Some("Tooly Live Activity Log".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        gpui_kit::open_window(opts, cx, move |window, cx| {
            cx.new(|cx| PopoutLogWindow::new(svc, snapshot, window, cx))
        })
        .detach_and_log_err(cx);
    }

    fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data.command_palette_open = !self.data.command_palette_open;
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
        let nav_expanded = self.data.nav_expanded;
        let active_ws = self.data.active_workspace;
        let upd_count = self.data.winget_updates.len();
        let rollbacks = self.services.atomic_registry.session_rollbacks();
        let rollback_count = rollbacks.len();
        let drawer_open = self.data.drawer_open;
        let palette_open = self.data.command_palette_open;
        let banner = self.data.completion_banner.clone();

        let workspace_content = match active_ws {
            WorkspaceDomain::Overview => render_overview(self, window, cx).into_any_element(),
            WorkspaceDomain::System => render_system(self, window, cx).into_any_element(),
            WorkspaceDomain::Apps => render_apps(self, window, cx).into_any_element(),
            WorkspaceDomain::Identity => render_identity(self, window, cx).into_any_element(),
        };
        let inspector = render_inspector(self, window, cx);

        let nav_items: [(WorkspaceDomain, &'static str, IconName); 4] = [
            (
                WorkspaceDomain::Overview,
                "Overview",
                IconName::LayoutDashboard,
            ),
            (WorkspaceDomain::System, "System", IconName::Cpu),
            (WorkspaceDomain::Apps, "Apps", IconName::Settings),
            (WorkspaceDomain::Identity, "Identity", IconName::User),
        ];

        div()
            .id("tooly-workbench-root")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.toggle_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleActivityDrawer, _, cx| {
                this.data.drawer_open = !this.data.drawer_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                if this.data.command_palette_open {
                    this.data.command_palette_open = false;
                } else if this.data.inspector != InspectorTarget::None {
                    this.data.inspector = InspectorTarget::None;
                } else if this.data.drawer_open {
                    this.data.drawer_open = false;
                }
                cx.notify();
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.background.opacity(if is_dark { 0.80 } else { 0.86 }))
            .text_color(t.foreground)
            // 1. Top Header Bar (48px)
            .child(
                div()
                    .h(px(48.0))
                    .px(px(12.0))
                    .border_b_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                Button::new("hdr-nav-toggle")
                                    .xsmall()
                                    .ghost()
                                    .icon(if nav_expanded {
                                        IconName::PanelLeftClose
                                    } else {
                                        IconName::PanelLeftOpen
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.nav_expanded = !this.data.nav_expanded;
                                        cx.notify();
                                    })),
                            )
                            .child(div().text_base().font_bold().child("Tooly"))
                            .child(subtle_chip("v1.0", cx)),
                    )
                    .child(
                        div()
                            .id("hdr-cmd-palette-trigger")
                            .w(px(340.0))
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(t.secondary.opacity(0.75))
                            .border_1()
                            .border_color(t.border)
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(t.muted_foreground)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_palette(window, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(IconName::Search)
                                    .child("Search actions, error codes, devices..."),
                            )
                            .child(subtle_chip("Ctrl+K", cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(pill(
                                if is_admin { "Admin" } else { "Standard" },
                                if is_admin {
                                    rgb(0x064E3B).into()
                                } else {
                                    rgb(0x78350F).into()
                                },
                                if is_admin {
                                    rgb(0x4ADE80).into()
                                } else {
                                    rgb(0xFDE047).into()
                                },
                            ))
                            .child(pill(
                                if is_online { "Online" } else { "Offline" },
                                if is_online {
                                    rgb(0x0C4A6E).into()
                                } else {
                                    rgb(0x1E293B).into()
                                },
                                if is_online {
                                    rgb(0x38BDF8).into()
                                } else {
                                    rgb(0x94A3B8).into()
                                },
                            ))
                            .child(
                                Button::new("hdr-theme-toggle")
                                    .xsmall()
                                    .ghost()
                                    .icon(if is_dark {
                                        IconName::Sun
                                    } else {
                                        IconName::Moon
                                    })
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        let next = if is_dark {
                                            ThemeMode::Light
                                        } else {
                                            ThemeMode::Dark
                                        };
                                        Theme::change(next, Some(window), cx);
                                    })),
                            ),
                    ),
            )
            // 2. Sticky Completion Banner (non-modal operation result feedback)
            .children(banner.map(|(ok, msg)| {
                div()
                    .px(px(14.0))
                    .py(px(6.0))
                    .bg(if ok { banner_ok_bg() } else { banner_err_bg() })
                    .text_color(rgb(0xFFFFFF))
                    .text_xs()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(div().flex_1().child(msg))
                    .child(
                        Button::new("banner-dismiss")
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.completion_banner = None;
                                cx.notify();
                            })),
                    )
            }))
            // 3. Center Row: Slim 4-Item Nav Rail + Scrollable Workspace Canvas + Right Inspector
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        // Left Slim Nav Rail
                        div()
                            .w(px(if nav_expanded { 184.0 } else { 54.0 }))
                            .h_full()
                            .border_r_1()
                            .border_color(t.border)
                            .p(px(8.0))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .child(div().flex().flex_col().gap(px(4.0)).children(
                                nav_items.into_iter().map(|(ws, label, icon)| {
                                    let selected = ws == active_ws;
                                    let badge = if ws == WorkspaceDomain::Apps && upd_count > 0 {
                                        Some(format!("{upd_count}"))
                                    } else {
                                        None
                                    };
                                    div()
                                        .id(SharedString::from(format!("nav-ws-{label}")))
                                        .px(px(10.0))
                                        .py(px(8.0))
                                        .rounded(px(6.0))
                                        .cursor_pointer()
                                        .bg(if selected {
                                            t.primary.opacity(0.18)
                                        } else {
                                            t.transparent
                                        })
                                        .text_color(if selected { t.primary } else { t.foreground })
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.data.active_workspace = ws;
                                            this.data.inspector = InspectorTarget::None;
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.0))
                                                .child(icon)
                                                .children(nav_expanded.then(|| {
                                                    div().text_sm().font_medium().child(label)
                                                })),
                                        )
                                        .children((nav_expanded && badge.is_some()).then(|| {
                                            pill(
                                                badge.unwrap_or_default(),
                                                rgb(0x0C4A6E).into(),
                                                rgb(0x38BDF8).into(),
                                            )
                                        }))
                                }),
                            ))
                            .child(
                                div()
                                    .id("nav-rollbacks")
                                    .px(px(10.0))
                                    .py(px(7.0))
                                    .rounded(px(6.0))
                                    .cursor_pointer()
                                    .bg(t.secondary.opacity(0.55))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.drawer_open = true;
                                        this.data.drawer_tab = DrawerTab::Rollbacks;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.0))
                                            .child(IconName::Undo)
                                            .children(nav_expanded.then(|| {
                                                div().text_xs().font_medium().child("Rollbacks")
                                            })),
                                    )
                                    .children(
                                        (nav_expanded && rollback_count > 0)
                                            .then(|| subtle_chip(format!("{rollback_count}"), cx)),
                                    ),
                            ),
                    )
                    .child(
                        // Main Scrollable Workspace Canvas
                        div()
                            .id("workspace-canvas-scroll")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_y_scrollbar()
                            .p(px(16.0))
                            .child(workspace_content),
                    )
                    .children(inspector),
            )
            // 4. Collapsible Activity & 1-Click Rollback Drawer (Ctrl+J)
            .children(drawer_open.then(|| self.render_drawer(&rollbacks, cx)))
            // 5. Bottom 34px Global Status Bar
            .child(self.render_status_bar(rollback_count, cx))
            // 6. Floating Centered Ctrl+K Command Palette Overlay
            .children(palette_open.then(|| self.render_command_palette(cx)))
    }
}

impl ToolyWorkbench {
    fn render_drawer(
        &self,
        rollbacks: &[tooly_core::models::RollbackRecord],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = cx.theme().clone();
        let tab = self.data.drawer_tab;
        let query = self
            .inputs
            .log_search
            .read(cx)
            .value()
            .to_string()
            .to_ascii_lowercase();
        let level_filter = self.data.log_level_filter;
        let busy = self.data.is_busy();

        let filtered_logs: Vec<_> = self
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
            ("Success", Some(LogLevel::Success)),
            ("Warn", Some(LogLevel::Warning)),
            ("Error", Some(LogLevel::Error)),
        ];

        div()
            .h(px(220.0))
            .border_t_1()
            .border_color(t.border)
            .bg(t.background.opacity(0.92))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(10.0))
                    .py(px(5.0))
                    .border_b_1()
                    .border_color(t.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                Button::new("drw-tab-console")
                                    .xsmall()
                                    .with_variant(if tab == DrawerTab::Console {
                                        gpui_kit::component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_kit::component::button::ButtonVariant::Ghost
                                    })
                                    .icon(IconName::SquareTerminal)
                                    .label(format!("Console ({})", self.data.logs.len()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.drawer_tab = DrawerTab::Console;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("drw-tab-rb")
                                    .xsmall()
                                    .with_variant(if tab == DrawerTab::Rollbacks {
                                        gpui_kit::component::button::ButtonVariant::Primary
                                    } else {
                                        gpui_kit::component::button::ButtonVariant::Ghost
                                    })
                                    .icon(IconName::Undo)
                                    .label(format!("Session Rollbacks ({})", rollbacks.len()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.drawer_tab = DrawerTab::Rollbacks;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.0))
                            .children((tab == DrawerTab::Console).then(|| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children(level_buttons.into_iter().map(|(lbl, lvl)| {
                                        let active = level_filter == lvl;
                                        let mut b = Button::new(SharedString::from(format!(
                                            "drw-lvl-{lbl}"
                                        )))
                                        .xsmall()
                                        .label(lbl);
                                        b = if active { b.secondary() } else { b.ghost() };
                                        b.on_click(cx.listener(move |this, _, _, cx| {
                                            this.data.log_level_filter = lvl;
                                            cx.notify();
                                        }))
                                    }))
                                    .child(
                                        div()
                                            .w(px(150.0))
                                            .child(Input::new(&self.inputs.log_search).xsmall()),
                                    )
                                    .child(
                                        Button::new("drw-copy")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::Copy)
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
                                        Button::new("drw-clear")
                                            .xsmall()
                                            .ghost()
                                            .icon(IconName::Delete)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.clear_logs();
                                                cx.notify();
                                            })),
                                    )
                            }))
                            .child(
                                Button::new("drw-close")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.drawer_open = false;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(match tab {
                DrawerTab::Console => div()
                    .id("drawer-console-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .p(px(8.0))
                    .font_family(t.mono_font_family.clone())
                    .text_xs()
                    .children(filtered_logs.into_iter().map(|entry| {
                        let (bg, fg) = log_level_colors(entry.level);
                        div()
                            .flex()
                            .items_start()
                            .gap(px(6.0))
                            .py(px(1.5))
                            .child(
                                div()
                                    .text_color(t.muted_foreground)
                                    .child(entry.timestamp.format("%H:%M:%S%.3f").to_string()),
                            )
                            .child(pill(entry.level.as_tag(), bg, fg))
                            .child(
                                div()
                                    .text_color(t.muted_foreground)
                                    .child(format!("[{}]", entry.component)),
                            )
                            .child(div().flex_1().child(entry.message))
                    }))
                    .into_any_element(),
                DrawerTab::Rollbacks => div()
                    .id("drawer-rollbacks-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(if rollbacks.is_empty() {
                        vec![
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .p(px(8.0))
                                .child("No registry snapshots recorded yet in this session.")
                                .into_any_element(),
                        ]
                    } else {
                        rollbacks
                            .iter()
                            .rev()
                            .map(|rec| {
                                let rid = rec.id.clone();
                                div()
                                    .px(px(8.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .bg(t.secondary.opacity(0.6))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_xs().font_semibold().child(format!(
                                                "[{}] {}",
                                                rec.created_at.format("%H:%M:%S"),
                                                rec.description
                                            )))
                                            .child(
                                                div()
                                                    .font_family(t.mono_font_family.clone())
                                                    .text_xs()
                                                    .text_color(t.muted_foreground)
                                                    .child(rec.key_path.clone()),
                                            ),
                                    )
                                    .child(if rec.rolled_back {
                                        pill(
                                            "Rolled Back",
                                            rgb(0x064E3B).into(),
                                            rgb(0x4ADE80).into(),
                                        )
                                        .into_any_element()
                                    } else {
                                        Button::new(SharedString::from(format!("rb-btn-{rid}")))
                                            .xsmall()
                                            .warning()
                                            .disabled(busy)
                                            .icon(IconName::Undo)
                                            .label("Rollback")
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
                                    })
                                    .into_any_element()
                            })
                            .collect()
                    })
                    .into_any_element(),
            })
    }

    fn render_status_bar(&self, rollback_count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let active_label = self
            .data
            .active_op
            .as_ref()
            .map(|op| format!("{} ({}s)", op.name, op.started_at.elapsed().as_secs()));
        let is_busy = active_label.is_some();
        let err_cnt = self.data.error_count;
        let warn_cnt = self.data.warning_count;
        let status_text = if self.data.scan_in_progress {
            self.data.scan_status.clone()
        } else {
            self.data.latest_log_line.clone()
        };

        div()
            .h(px(34.0))
            .px(px(10.0))
            .border_t_1()
            .border_color(t.border)
            .bg(t.secondary.opacity(0.65))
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
                    .gap(px(8.0))
                    .children(is_busy.then(|| {
                        div()
                            .w(px(72.0))
                            .child(Progress::new("sb-busy").xsmall().loading(true))
                    }))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .text_color(if is_busy {
                                t.foreground
                            } else {
                                t.muted_foreground
                            })
                            .child(active_label.unwrap_or(status_text)),
                    )
                    .children(is_busy.then(|| {
                        Button::new("sb-cancel-op")
                            .xsmall()
                            .danger()
                            .icon(IconName::Ban)
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(op) = &this.data.active_op {
                                    op.cancel_token.cancel();
                                    this.services.logger.warn(
                                        "Workbench",
                                        format!("Cancellation requested for '{}'.", op.name),
                                    );
                                    cx.notify();
                                }
                            }))
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .children((err_cnt > 0).then(|| {
                        pill(
                            format!("{err_cnt} Err"),
                            rgb(0x7F1D1D).into(),
                            rgb(0xFCA5A5).into(),
                        )
                    }))
                    .children((warn_cnt > 0).then(|| {
                        pill(
                            format!("{warn_cnt} Warn"),
                            rgb(0x78350F).into(),
                            rgb(0xFDE047).into(),
                        )
                    }))
                    .children(
                        (rollback_count > 0)
                            .then(|| subtle_chip(format!("{rollback_count} Rollbacks"), cx)),
                    )
                    .child(
                        Button::new("sb-console-tog")
                            .xsmall()
                            .ghost()
                            .icon(IconName::SquareTerminal)
                            .label("Console (Ctrl+J)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.drawer_open = !this.data.drawer_open;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("sb-popout")
                            .xsmall()
                            .ghost()
                            .icon(IconName::ExternalLink)
                            .label("Pop Out")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_popout_log_window(cx);
                            })),
                    ),
            )
    }

    fn render_command_palette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme().clone();
        let query = self.inputs.palette_search.read(cx).value().to_string();
        let all_cmds = build_command_index(&self.data, &self.services);
        let matches: Vec<_> = filter_commands(&all_cmds, &query)
            .into_iter()
            .cloned()
            .collect();

        div()
            .id("cmd-palette-backdrop")
            .absolute()
            .inset_0()
            .bg(rgb(0x000000).opacity(0.45))
            .flex()
            .justify_center()
            .items_start()
            .pt(px(64.0))
            .on_click(cx.listener(|this, _, _, cx| {
                this.data.command_palette_open = false;
                cx.notify();
            }))
            .child(
                div()
                    .id("cmd-palette-panel")
                    .w(px(580.0))
                    .max_h(px(460.0))
                    .bg(t.popover)
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(10.0))
                    .p(px(10.0))
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .on_click(|_, _, cx| {
                        cx.stop_propagation();
                    })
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
                            .child(
                                Button::new("cmd-pal-close")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Close)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.command_palette_open = false;
                                        cx.notify();
                                    })),
                            ),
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
                                        .p(px(12.0))
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("No matching actions, error codes, or devices.")
                                        .into_any_element(),
                                ]
                            } else {
                                matches
                                    .into_iter()
                                    .enumerate()
                                    .map(|(idx, entry)| {
                                        let act = entry.action.clone();
                                        div()
                                            .id(("cmd-row", idx))
                                            .px(px(10.0))
                                            .py(px(7.0))
                                            .rounded(px(6.0))
                                            .bg(t.secondary.opacity(0.45))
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
                                                            .text_sm()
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
