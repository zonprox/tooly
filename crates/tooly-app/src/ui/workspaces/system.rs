use crate::state::{InspectorTarget, SystemSegment, ToolyAction};
use crate::theme::{card, color_amber, color_green, pill, subtle_chip};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use tooly_core::domains::PRINTER_ERROR_CATALOG;
use tooly_core::models::{PointAndPrintPreset, PrinterRemediationRole};
use tooly_core::utilities::formatters::format_bytes;

pub fn render_system(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let seg = view.data.system_segment;
    let segments = [
        ("OS Health", SystemSegment::OsHealth),
        ("Network", SystemSegment::Network),
        ("Printers", SystemSegment::Printers),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .children(segments.into_iter().map(|(label, s)| {
                    let mut btn = Button::new(SharedString::from(format!("sys-seg-{label}")))
                        .small()
                        .label(label);
                    btn = if seg == s { btn.primary() } else { btn.ghost() };
                    btn.on_click(cx.listener(move |this, _, _, cx| {
                        this.data.system_segment = s;
                        cx.notify();
                    }))
                })),
        )
        .child(match seg {
            SystemSegment::OsHealth => render_os_health(view, cx).into_any_element(),
            SystemSegment::Network => render_network(view, cx).into_any_element(),
            SystemSegment::Printers => render_printers(view, cx).into_any_element(),
        })
}

fn render_os_health(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let wu_blocked = view.data.wu_blocked;
    let est = view.data.storage_estimate.clone();
    let adv_open = view.data.advanced_os_open;
    let reset_base = view.data.win_sxs_reset_base;
    let save_manifest = view.data.save_cleanup_manifest;
    let limit_access = view.data.dism_limit_access;
    let age_h = view.data.temp_age_hours;

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Image & System File Integrity
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child("Windows Image & System Integrity"),
                        )
                        .child(
                            Button::new("os-adv-toggle")
                                .xsmall()
                                .ghost()
                                .icon(if adv_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .label("Offline WIM")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.advanced_os_open = !this.data.advanced_os_open;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            Button::new("os-dism-sfc")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Smart Repair (DISM + SFC)")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let src = this.inputs.wim_source.read(cx).value().to_string();
                                    let wim = if src.trim().is_empty() {
                                        None
                                    } else {
                                        Some(src)
                                    };
                                    this.dispatch_action(
                                        ToolyAction::RunDismSfcCombo {
                                            wim_source: wim,
                                            limit_access: this.data.dism_limit_access,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("os-sfc")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("SFC Only")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RunSfcOnly, w, cx);
                                })),
                        )
                        .child(
                            Button::new("os-dism")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("DISM Only")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let src = this.inputs.wim_source.read(cx).value().to_string();
                                    let wim = if src.trim().is_empty() {
                                        None
                                    } else {
                                        Some(src)
                                    };
                                    this.dispatch_action(
                                        ToolyAction::RunDismOnly {
                                            wim_source: wim,
                                            limit_access: this.data.dism_limit_access,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(adv_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.wim_source).small()),
                                )
                                .child(
                                    Button::new("os-wim-browse")
                                        .small()
                                        .ghost()
                                        .icon(IconName::Folder)
                                        .label("Browse")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            if let Some(p) = rfd::FileDialog::new()
                                                .add_filter("Windows Image", &["wim", "esd"])
                                                .pick_file()
                                            {
                                                let s = p.to_string_lossy().into_owned();
                                                this.inputs
                                                    .wim_source
                                                    .update(cx, |st, cx| st.set_value(s, w, cx));
                                            }
                                        })),
                                ),
                        )
                        .child(
                            Switch::new("os-limit-access")
                                .small()
                                .checked(limit_access)
                                .label("Offline only (/LimitAccess)")
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.data.dism_limit_access = *checked;
                                    cx.notify();
                                })),
                        )
                })),
        )
        // 2. Servicing, Updates, WMI & Clock
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    card(cx)
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_sm().font_semibold().child("Windows Update"))
                                .child(pill(
                                    if wu_blocked { "Blocked" } else { "Active" },
                                    if wu_blocked {
                                        rgb(0x78350F).into()
                                    } else {
                                        rgb(0x064E3B).into()
                                    },
                                    if wu_blocked {
                                        rgb(0xFDE047).into()
                                    } else {
                                        rgb(0x4ADE80).into()
                                    },
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    Button::new("os-wu-reset")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Reset WU (35 DLLs)")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::ResetWindowsUpdate,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("os-wu-toggle")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label(if wu_blocked {
                                            "Unblock Updates"
                                        } else {
                                            "Block Updates"
                                        })
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            let act = if wu_blocked {
                                                ToolyAction::UnblockWindowsUpdates
                                            } else {
                                                ToolyAction::BlockWindowsUpdates
                                            };
                                            this.dispatch_action(act, w, cx);
                                        })),
                                ),
                        ),
                )
                .child(
                    card(cx)
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(div().text_sm().font_semibold().child("WMI & System Clock"))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    Button::new("os-wmi")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Salvage WMI")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(ToolyAction::RepairWmi, w, cx);
                                        })),
                                )
                                .child(
                                    Button::new("os-time")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Sync NTP Clock")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::SyncSystemTime,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                ),
        )
        // 3. Smart Storage Cleaner (with pre-scanned reclaimable estimate)
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child("Smart Storage & WinSxS Cleaner"),
                        )
                        .child(subtle_chip(
                            format!(
                                "Estimated reclaimable: {} ({} files)",
                                format_bytes(est.total_bytes()),
                                est.file_count
                            ),
                            cx,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(format!(
                            "WU Downloads: {}",
                            format_bytes(est.wu_download_bytes)
                        ))
                        .child("|")
                        .child(format!(
                            "Delivery Opt: {}",
                            format_bytes(est.delivery_opt_bytes)
                        ))
                        .child("|")
                        .child(format!(
                            "Dumps/Logs: {}",
                            format_bytes(est.crash_dump_and_archive_bytes)
                        ))
                        .child("|")
                        .child(format!(
                            "Temp (>{age_h}h): {}",
                            format_bytes(est.temp_bytes)
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            Button::new("os-age-24")
                                .xsmall()
                                .with_variant(if age_h == 24 {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("Temp > 24h")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.temp_age_hours = 24;
                                    this.data.storage_estimate =
                                        this.services.system_health.estimate_storage_cleanup(24);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("os-age-168")
                                .xsmall()
                                .with_variant(if age_h == 168 {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("Temp > 7d")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.temp_age_hours = 168;
                                    this.data.storage_estimate =
                                        this.services.system_health.estimate_storage_cleanup(168);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("os-resetbase")
                                .small()
                                .checked(reset_base)
                                .label("Deep WinSxS (/ResetBase)")
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.data.win_sxs_reset_base = *checked;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("os-manifest")
                                .small()
                                .checked(save_manifest)
                                .label("Save Audit Manifest")
                                .on_change(cx.listener(|this, checked, _, cx| {
                                    this.data.save_cleanup_manifest = *checked;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            Button::new("os-clean-all")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Run Unified Cleanup")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RunUnifiedCleanup {
                                            temp_age_hours: this.data.temp_age_hours,
                                            reset_base: this.data.win_sxs_reset_base,
                                            save_manifest: this.data.save_cleanup_manifest,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("os-clean-sxs")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("WinSxS Only")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::CleanWinSxSOnly {
                                            reset_base: this.data.win_sxs_reset_base,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
}

fn render_network(view: &mut ToolyWorkbench, cx: &mut Context<ToolyWorkbench>) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let adv_open = view.data.adapters_advanced_open;
    let adapters = view.data.adapters.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child("Network Stack & SMB Sharing"),
                        )
                        .child(
                            Button::new("net-adv")
                                .xsmall()
                                .ghost()
                                .icon(if adv_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .label("Individual Steps")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.adapters_advanced_open =
                                        !this.data.adapters_advanced_open;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            Button::new("net-full")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Smart Network Stack Reset")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RemediateNetworkStack, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-smb")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Enable SMB Sharing (0x80070035)")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ConfigureSmbSharing, w, cx);
                                })),
                        ),
                )
                .children(adv_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            Button::new("net-dns")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Flush DNS")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::FlushDns, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-dhcp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Renew DHCP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RenewDhcp, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-arp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Clear ARP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ClearArp, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-winsock")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Reset Winsock")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetWinsock, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-tcp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Reset TCP/IP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetTcpIp, w, cx);
                                })),
                        )
                })),
        )
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().font_semibold().child(format!(
                            "Network Adapters ({}) - Click row to inspect",
                            adapters.len()
                        )))
                        .child(
                            Button::new("net-refresh")
                                .xsmall()
                                .ghost()
                                .icon(IconName::RefreshCw)
                                .label("Refresh")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RefreshAdapters, w, cx);
                                })),
                        ),
                )
                .children(adapters.into_iter().map(|a| {
                    let is_up = a.status.eq_ignore_ascii_case("Up");
                    let selected = view.data.inspector == InspectorTarget::Adapter(a.name.clone());
                    let aname = a.name.clone();
                    div()
                        .id(SharedString::from(format!("ad-row-{}", a.id)))
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if selected { t.primary } else { t.border })
                        .bg(if selected {
                            t.primary.opacity(0.12)
                        } else {
                            t.background.opacity(0.45)
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(10.0))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.open_adapter_inspector(&aname, w, cx);
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(pill(
                                    a.status.clone(),
                                    if is_up {
                                        rgb(0x064E3B).into()
                                    } else {
                                        rgb(0x1E293B).into()
                                    },
                                    if is_up {
                                        rgb(0x4ADE80).into()
                                    } else {
                                        rgb(0x94A3B8).into()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().font_medium().child(a.name))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.muted_foreground)
                                                .child(a.description),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_xs()
                                .child(subtle_chip(
                                    a.ip_addresses
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| "No IP".into()),
                                    cx,
                                ))
                                .child(subtle_chip(
                                    if a.dhcp_enabled { "DHCP" } else { "Static" },
                                    cx,
                                ))
                                .child(IconName::ChevronRight),
                        )
                })),
        )
}

fn render_printers(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let spooler = view.data.spooler_status.clone();
    let audit = view.data.pnp_audit.clone();
    let printers = view.data.printers.clone();
    let port_diag = view.data.last_port_diag.clone();
    let adv_open = view.data.printers_advanced_open;
    let err_query = view
        .inputs
        .printer_error_search
        .read(cx)
        .value()
        .to_string()
        .to_ascii_lowercase();

    let matching_codes: Vec<_> = PRINTER_ERROR_CATALOG
        .iter()
        .filter(|e| {
            err_query.is_empty()
                || e.code.to_ascii_lowercase().contains(&err_query)
                || e.symptom.to_ascii_lowercase().contains(&err_query)
                || e.summary.to_ascii_lowercase().contains(&err_query)
        })
        .take(6)
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Spooler & Point & Print Posture Bar
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .child("Print Spooler & Policy"),
                                )
                                .children(spooler.as_ref().map(|s| {
                                    pill(
                                        format!(
                                            "{} ({} jobs)",
                                            s.service_status, s.pending_job_file_count
                                        ),
                                        if s.is_running && !s.has_stalled_jobs {
                                            rgb(0x064E3B).into()
                                        } else {
                                            rgb(0x78350F).into()
                                        },
                                        if s.is_running && !s.has_stalled_jobs {
                                            rgb(0x4ADE80).into()
                                        } else {
                                            rgb(0xFDE047).into()
                                        },
                                    )
                                }))
                                .children(audit.as_ref().map(|a| {
                                    pill(
                                        if a.is_vulnerable() {
                                            "CVE-2021-1678: Relaxed"
                                        } else {
                                            "Point & Print: Hardened"
                                        },
                                        if a.is_vulnerable() {
                                            rgb(0x7F1D1D).into()
                                        } else {
                                            rgb(0x064E3B).into()
                                        },
                                        if a.is_vulnerable() {
                                            rgb(0xFCA5A5).into()
                                        } else {
                                            rgb(0x4ADE80).into()
                                        },
                                    )
                                })),
                        )
                        .child(
                            Button::new("pr-adv")
                                .xsmall()
                                .ghost()
                                .icon(if adv_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .label("Role Batches")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.printers_advanced_open =
                                        !this.data.printers_advanced_open;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            Button::new("pr-purge")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Purge Queue")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::PurgeSpoolerQueue, w, cx);
                                })),
                        )
                        .child(
                            Button::new("pr-unc")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Refresh UNC Links")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RefreshUncPrinters, w, cx);
                                })),
                        )
                        .child(
                            Button::new("pr-ne")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Reset NeXX Ports")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetNePorts, w, cx);
                                })),
                        )
                        .child(
                            Button::new("pr-pnp-strict")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Harden Policy")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::ApplyPointAndPrint(
                                            PointAndPrintPreset::StrictAdminOnly,
                                        ),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("pr-pnp-compat")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Compatibility Mode")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::ApplyPointAndPrint(
                                            PointAndPrintPreset::Compatibility,
                                        ),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(adv_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(
                            Button::new("pr-batch-both")
                                .xsmall()
                                .warning()
                                .disabled(busy)
                                .label("Remediate All (17 Actions)")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RemediatePrinterRole(
                                            PrinterRemediationRole::Both,
                                        ),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("pr-batch-client")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Client Batch (13)")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RemediatePrinterRole(
                                            PrinterRemediationRole::Client,
                                        ),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("pr-batch-server")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Server Batch (9)")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RemediatePrinterRole(
                                            PrinterRemediationRole::Server,
                                        ),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("pr-dlls")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Re-Register Print DLLs/MOF")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RegisterSpoolerComponents,
                                        w,
                                        cx,
                                    );
                                })),
                        )
                })),
        )
        // 2. Smart Symptom & Hex Error Resolver + Port Probe
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .child("Smart Printer Error Resolver & Port Probe"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.printer_error_search).small()),
                        )
                        .child(
                            div()
                                .w(px(190.0))
                                .child(Input::new(&view.inputs.printer_host_probe).small()),
                        )
                        .child(
                            Button::new("pr-probe")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Probe Ports")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let host =
                                        this.inputs.printer_host_probe.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::DiagnosePrinterPorts(host),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .children(port_diag.map(|d| {
                    div()
                        .text_xs()
                        .text_color(if d.is_ping_successful {
                            color_green()
                        } else {
                            color_amber()
                        })
                        .child(d.summary)
                }))
                .child(div().flex().flex_col().gap(px(4.0)).children(
                    matching_codes.into_iter().map(|entry| {
                        let code = entry.code.to_string();
                        div()
                            .px(px(8.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(subtle_chip(entry.code, cx))
                                    .child(div().text_xs().child(entry.symptom)),
                            )
                            .child(
                                Button::new(SharedString::from(format!("pr-fix-{}", entry.code)))
                                    .xsmall()
                                    .primary()
                                    .disabled(busy)
                                    .label("Apply Fix")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::RemediatePrinterCode(code.clone()),
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                    }),
                )),
        )
        // 3. Installed Printers List (Click to open Slide-Over Inspector)
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_sm().font_semibold().child(format!(
                            "Installed Printers ({}) - Click to manage",
                            printers.len()
                        )))
                        .child(
                            Button::new("pr-refresh")
                                .xsmall()
                                .ghost()
                                .icon(IconName::RefreshCw)
                                .label("Refresh")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RefreshPrinters, w, cx);
                                })),
                        ),
                )
                .children(printers.into_iter().map(|p| {
                    let pname = p.name.clone();
                    let selected = view.data.inspector == InspectorTarget::Printer(pname.clone());
                    div()
                        .id(SharedString::from(format!("pr-row-{pname}")))
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .border_1()
                        .border_color(if selected { t.primary } else { t.border })
                        .bg(if selected {
                            t.primary.opacity(0.12)
                        } else {
                            t.background.opacity(0.45)
                        })
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_between()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.data.inspector = InspectorTarget::Printer(pname.clone());
                            cx.notify();
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(div().text_sm().font_medium().child(p.name))
                                .children(p.is_default.then(|| {
                                    pill("Default", rgb(0x064E3B).into(), rgb(0x4ADE80).into())
                                }))
                                .children(p.is_network.then(|| subtle_chip("Network", cx))),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(subtle_chip(p.port_name, cx))
                                .child(subtle_chip(format!("{} jobs", p.pending_job_count), cx))
                                .child(IconName::ChevronRight),
                        )
                })),
        )
}
