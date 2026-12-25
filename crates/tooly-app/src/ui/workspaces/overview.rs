use crate::state::{AppsSegment, PackagesFilter, ToolyAction};
use crate::theme::{
    card, color_green, disk_color, pill, severity_colors, subtle_chip, threshold_color,
};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{Context, IntoElement, ParentElement, SharedString, Styled, Window, div, px};
use tooly_core::models::{RecommendedAction, WorkspaceDomain};
use tooly_core::utilities::formatters::format_bytes;

pub fn render_overview(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let snap = view.data.telemetry.clone();
    let cpu_pct = snap.cpu_usage_percent;
    let mem_pct = snap.memory_usage_percent();
    let disk_free_pct = snap.system_drive_free_percent();

    let findings = view.data.findings.clone();
    let specs_open = view.data.specs_expanded;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // 1. Compact Hardware Telemetry Ribbon
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(10.0))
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
                                        .text_base()
                                        .font_semibold()
                                        .child(
                                            snap.computer_name
                                                .clone()
                                                .unwrap_or_else(|| "Workstation".into()),
                                        ),
                                )
                                .child(subtle_chip(
                                    format!("{} ({})", snap.os_description, snap.os_build),
                                    cx,
                                ))
                                .children(snap.system_uptime.as_ref().map(|up| {
                                    subtle_chip(format!("Up {up}"), cx)
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    Button::new("ov-specs-toggle")
                                        .xsmall()
                                        .ghost()
                                        .icon(if specs_open {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .label("Specs")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.specs_expanded = !this.data.specs_expanded;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("ov-rescan")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(IconName::RefreshCw)
                                        .label("Re-Scan")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(ToolyAction::RefreshAllTriage, w, cx);
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(kpi_meter(
                            "kpi-cpu",
                            "CPU",
                            &format!("{cpu_pct:.0}%"),
                            snap.cpu_model_name.as_deref().unwrap_or("x64 Processor"),
                            cpu_pct as f32,
                            threshold_color(cpu_pct, 60.0, 85.0),
                            &t,
                        ))
                        .child(kpi_meter(
                            "kpi-ram",
                            "Memory",
                            &format!("{mem_pct:.0}%"),
                            &format!(
                                "{} / {}",
                                format_bytes(snap.memory_used_bytes),
                                format_bytes(snap.memory_total_bytes)
                            ),
                            mem_pct as f32,
                            threshold_color(mem_pct, 70.0, 85.0),
                            &t,
                        ))
                        .child(kpi_meter(
                            "kpi-disk",
                            "System Drive (C:)",
                            &format!("{} free", format_bytes(snap.system_drive_free_bytes)),
                            &format!(
                                "of {} ({disk_free_pct:.0}% free)",
                                format_bytes(snap.system_drive_total_bytes)
                            ),
                            (100.0 - disk_free_pct) as f32,
                            disk_color(snap.system_drive_free_bytes),
                            &t,
                        )),
                )
                .children(specs_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .gap(px(16.0))
                        .text_xs()
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(spec_row("Domain", snap.domain_or_workgroup.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("User", snap.current_user.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("Hardware", snap.system_manufacturer_model.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("GPU", snap.gpu_model_name.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("BIOS / S/N", snap.bios_and_serial.as_deref().unwrap_or("N/A"), &t)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap(px(3.0))
                                .child(spec_row("Adapter", snap.primary_network_adapter.as_deref().unwrap_or("Offline"), &t))
                                .child(spec_row("IPv4", snap.ipv4_address.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("Gateway", snap.default_gateway.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("DNS", snap.dns_servers.as_deref().unwrap_or("N/A"), &t))
                                .child(spec_row("Drives", snap.all_drives_summary.as_deref().unwrap_or("N/A"), &t)),
                        )
                })),
        )
        // 2. Smart Triage Findings (Diagnosis-First!)
        .child(
            div()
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
                                .child(format!("Smart Endpoint Triage ({})", findings.len())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child("Press Ctrl+K to jump to any fix, error code, or device"),
                        ),
                )
                .child(if findings.is_empty() {
                    card(cx)
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().text_color(color_green()).child(IconName::CircleCheck))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_semibold()
                                        .child("Endpoint Healthy - No Urgent Issues Detected"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("Spooler, Point & Print posture, Outlook limits, Winget sources, and disk headroom passed triage."),
                                ),
                        )
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(findings.into_iter().map(|f| {
                            let (bg, fg, label) = severity_colors(f.severity);
                            let maybe_action = f.recommended_action.clone().map(|ra| {
                                map_recommended_action(ra, view.data.temp_age_hours)
                            });
                            let btn_label = f.action_label.clone().unwrap_or_else(|| "Fix".into());
                            let fid = f.id.clone();

                            card(cx)
                                .py(px(9.0))
                                .px(px(12.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_start()
                                        .gap(px(8.0))
                                        .flex_1()
                                        .child(pill(label, bg, fg))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(2.0))
                                                .child(div().text_sm().font_medium().child(f.title))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(t.muted_foreground)
                                                        .child(f.detail),
                                                ),
                                        ),
                                )
                                .children(maybe_action.map(|act| {
                                    Button::new(SharedString::from(format!("triage-fix-{fid}")))
                                        .small()
                                        .primary()
                                        .disabled(busy)
                                        .label(btn_label)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(act.clone(), w, cx);
                                        }))
                                }))
                        }))
                }),
        )
        // 3. One-Click IT Playbooks
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(div().text_sm().font_semibold().child("One-Click Playbooks"))
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(
                            card(cx)
                                .flex_1()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(div().text_sm().font_semibold().child("Endpoint Health Tune-Up"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.muted_foreground)
                                                .child("DISM + SFC repair, unified storage cleanup, and Winget batch upgrades."),
                                        ),
                                )
                                .child(
                                    Button::new("pb-tuneup")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(IconName::Play)
                                        .label("Run Tune-Up")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::PlaybookEndpointTuneUp,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(
                            card(cx)
                                .flex_1()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(div().text_sm().font_semibold().child("New PC Provisioning"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.muted_foreground)
                                                .child("Deploy the 10-app enterprise bundle (VCRedistAIO first) + defaults + uBlock."),
                                        ),
                                )
                                .child(
                                    Button::new("pb-provision")
                                        .small()
                                        .secondary()
                                        .icon(IconName::ChevronRight)
                                        .label("Open Bundle")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.active_workspace = WorkspaceDomain::Apps;
                                            this.data.apps_segment = AppsSegment::Packages;
                                            this.data.packages_filter =
                                                PackagesFilter::EnterpriseBundle;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            card(cx)
                                .flex_1()
                                .flex()
                                .flex_col()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(3.0))
                                        .child(div().text_sm().font_semibold().child("Quick Support Backup"))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.muted_foreground)
                                                .child("Robocopy profile sync + browser bookmarks + SHA-256 verification manifest."),
                                        ),
                                )
                                .child(
                                    Button::new("pb-backup")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(IconName::Play)
                                        .label("Backup Now")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::PlaybookQuickSupportBackup,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                ),
        )
}

fn kpi_meter(
    id: &'static str,
    title: &str,
    primary: &str,
    sub: &str,
    pct: f32,
    color: gpui_kit::Hsla,
    t: &gpui_kit::component::theme::Theme,
) -> impl IntoElement {
    div()
        .flex_1()
        .p(px(10.0))
        .rounded(px(6.0))
        .bg(t.background.opacity(0.55))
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
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(title.to_string()),
                )
                .child(div().text_sm().font_semibold().child(primary.to_string())),
        )
        .child(Progress::new(id).xsmall().value(pct).color(color))
        .child(
            div()
                .text_xs()
                .text_color(t.muted_foreground)
                .truncate()
                .child(sub.to_string()),
        )
}

fn spec_row(label: &str, value: &str, t: &gpui_kit::component::theme::Theme) -> impl IntoElement {
    div()
        .flex()
        .gap(px(6.0))
        .child(
            div()
                .w(px(74.0))
                .text_color(t.muted_foreground)
                .child(format!("{label}:")),
        )
        .child(div().flex_1().truncate().child(value.to_string()))
}

fn map_recommended_action(ra: RecommendedAction, temp_age_hours: i64) -> ToolyAction {
    match ra {
        RecommendedAction::PurgeSpoolerQueue => ToolyAction::PurgeSpoolerQueue,
        RecommendedAction::HardenPointAndPrint => ToolyAction::ApplyPointAndPrint(
            tooly_core::models::PointAndPrintPreset::StrictAdminOnly,
        ),
        RecommendedAction::CleanStalePrinters => ToolyAction::RefreshUncPrinters,
        RecommendedAction::ExpandOutlook100Gb => ToolyAction::ExpandOutlook100Gb,
        RecommendedAction::AuditExcelGdi => ToolyAction::AuditExcelGdi,
        RecommendedAction::UpgradeAllWinget => ToolyAction::WingetUpgradeAll,
        RecommendedAction::RepairWinget => ToolyAction::WingetRepairSources,
        RecommendedAction::RunUnifiedCleanup => ToolyAction::RunUnifiedCleanup {
            temp_age_hours,
            reset_base: false,
            save_manifest: true,
        },
        RecommendedAction::EnableBuiltInAdmin => ToolyAction::EnableBuiltInAdmin,
        RecommendedAction::OpenWorkspace(ws) => ToolyAction::SwitchWorkspace(ws),
    }
}
