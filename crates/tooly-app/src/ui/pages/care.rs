use crate::assets::Lucide;
use crate::state::{CarePhase, SheetKind, ToolyAction};
use crate::theme::{
    color_danger, color_primary, color_success, color_warning, disk_color, score_color, status_dot,
    surface, threshold_color, tint_bg,
};
use crate::ui::components::{MedallionSize, icon_sized, medallion, micro_ring_gauge, mini_bar};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use tooly_core::models::{DiagnosticFinding, FindingSeverity, RecommendedAction};
use tooly_core::utilities::formatters::format_bytes;

pub fn render_care(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let score = view.data.health_score();
    let phase = view.data.care_phase.clone();

    match phase {
        CarePhase::Scanning {
            completed,
            total,
            detail,
        } => {
            let pct = if total > 0 {
                ((completed as f32 / total as f32) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(14.0))
                .child(
                    div()
                        .relative()
                        .w(px(116.0))
                        .h(px(116.0))
                        .child(
                            ProgressCircle::new("care-scan-ring")
                                .w(px(116.0))
                                .h(px(116.0))
                                .loading(true)
                                .color(color_primary(cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_sized(Lucide::HeartPulse, 26.0, color_primary(cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .w_full()
                        .max_w(px(360.0))
                        .child(div().text_sm().font_semibold().child("Scanning"))
                        .child(
                            div()
                                .w_full()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .text_center()
                                .truncate()
                                .child(detail),
                        ),
                )
                .child(
                    div()
                        .w(px(280.0))
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(mini_bar(pct, color_primary(cx), cx))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .text_color(t.muted_foreground)
                                .child(format!("{completed}/{total}"))
                                .child(format!("{pct:.0}%")),
                        ),
                )
                .into_any_element()
        }

        CarePhase::Running { step, total, label } => div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.0))
            .child(
                div()
                    .relative()
                    .w(px(116.0))
                    .h(px(116.0))
                    .child(
                        ProgressCircle::new("care-run-ring")
                            .w(px(116.0))
                            .h(px(116.0))
                            .loading(true)
                            .color(color_primary(cx)),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_base()
                                    .font_bold()
                                    .font_family(t.mono_font_family.clone())
                                    .child(format!("{step}/{total}")),
                            ),
                    ),
            )
            .child(div().text_sm().font_semibold().child(label))
            .child(
                Button::new("care-cancel-batch")
                    .small()
                    .danger()
                    .label("Cancel")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(op) = &this.data.active_op {
                            op.cancel_token.cancel();
                            this.services.logger.warn("Care", "Cancellation requested.");
                            cx.notify();
                        }
                    })),
            )
            .into_any_element(),

        CarePhase::Receipt(items) => {
            let ok_col = color_success(cx);
            let err_col = color_danger(cx);
            div()
                .w_full()
                .max_w(px(560.0))
                .mx_auto()
                .py(px(20.0))
                .flex()
                .flex_col()
                .gap(px(18.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.0))
                        .child(medallion(
                            Lucide::ShieldCheck,
                            ok_col,
                            MedallionSize::Lg,
                            cx,
                        ))
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .font_family(t.mono_font_family.clone())
                                .child(format!("{score} / 100")),
                        ),
                )
                .child(surface(cx).overflow_hidden().flex().flex_col().children(
                    items.into_iter().enumerate().map(|(i, item)| {
                        let col = if item.ok { ok_col } else { err_col };
                        div()
                            .px(px(14.0))
                            .py(px(10.0))
                            .when(i > 0, |d| d.border_t_1().border_color(t.border))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .min_w_0()
                                    .child(status_dot(col))
                                    .child(
                                        div().text_xs().font_medium().truncate().child(item.title),
                                    ),
                            )
                            .child(icon_sized(
                                if item.ok {
                                    Lucide::Check
                                } else {
                                    Lucide::Close
                                },
                                13.0,
                                col,
                            ))
                    }),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(8.0))
                        .child(
                            Button::new("care-receipt-done")
                                .small()
                                .primary()
                                .label("Done")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.care_phase = CarePhase::Ready;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("care-receipt-undo")
                                .small()
                                .secondary()
                                .icon(Lucide::Undo2)
                                .label("Rollbacks")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.sheet = SheetKind::Rollbacks;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element()
        }

        CarePhase::Ready => {
            let snap = view.data.telemetry.clone();
            let cpu_pct = snap.cpu_usage_percent;
            let mem_pct = snap.memory_usage_percent();
            let disk_used_pct = (100.0 - snap.system_drive_free_percent()).clamp(0.0, 100.0);
            let ring_col = score_color(score, cx);
            let findings = view.data.findings.clone();
            let temp_age = view.data.temp_age_hours;

            let selected_batch: Vec<(String, ToolyAction)> = findings
                .iter()
                .filter(|f| view.data.care_selected_ids.contains(&f.id))
                .filter_map(|f| {
                    f.recommended_action
                        .clone()
                        .map(|ra| (short_finding_title(f), map_recommended_action(ra, temp_age)))
                })
                .collect();
            let sel_count = selected_batch.len();

            div()
                .w_full()
                .max_w(px(660.0))
                .mx_auto()
                .flex()
                .flex_col()
                .gap(px(18.0))
                // 1. Hero Health Ring
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(12.0))
                        .pt(px(4.0))
                        .child(
                            div()
                                .relative()
                                .w(px(116.0))
                                .h(px(116.0))
                                .child(
                                    ProgressCircle::new("care-health-ring")
                                        .w(px(116.0))
                                        .h(px(116.0))
                                        .value(score as f32)
                                        .color(ring_col),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .text_2xl()
                                                .font_bold()
                                                .font_family(t.mono_font_family.clone())
                                                .child(format!("{score}")),
                                        )
                                        .child(
                                            div().text_xs().text_color(t.muted_foreground).child(
                                                if findings.is_empty() {
                                                    "OK".to_string()
                                                } else {
                                                    format!("{} open", findings.len())
                                                },
                                            ),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .children((!findings.is_empty()).then(|| {
                                    let batch = selected_batch.clone();
                                    Button::new("care-fix-selected")
                                        .small()
                                        .primary()
                                        .disabled(busy || sel_count == 0)
                                        .label(format!("Fix ({sel_count})"))
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RunGuidedCareBatch(batch.clone()),
                                                w,
                                                cx,
                                            );
                                        }))
                                }))
                                .children(findings.is_empty().then(|| {
                                    Button::new("care-tuneup")
                                        .small()
                                        .primary()
                                        .disabled(busy)
                                        .icon(Lucide::Sparkles)
                                        .label("Tune-Up")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::PlaybookEndpointTuneUp,
                                                w,
                                                cx,
                                            );
                                        }))
                                }))
                                .child(
                                    Button::new("care-rescan")
                                        .small()
                                        .secondary()
                                        .disabled(busy)
                                        .icon(Lucide::RefreshCw)
                                        .label("Scan")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RefreshAllTriage,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                // 2. 3 Visual Micro-Ring Hardware Gauges (Click opens Specs Sheet)
                .child(
                    div()
                        .id("care-hw-gauges")
                        .cursor_pointer()
                        .flex()
                        .gap(px(10.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.sheet = SheetKind::Specs;
                            cx.notify();
                        }))
                        .child(micro_ring_gauge(
                            "gauge-cpu",
                            "CPU",
                            &format!("{cpu_pct:.0}%"),
                            cpu_pct as f32,
                            Lucide::Cpu,
                            threshold_color(cpu_pct, 60.0, 85.0, cx),
                            cx,
                        ))
                        .child(micro_ring_gauge(
                            "gauge-ram",
                            "RAM",
                            &format!("{mem_pct:.0}%"),
                            mem_pct as f32,
                            Lucide::Zap,
                            threshold_color(mem_pct, 70.0, 85.0, cx),
                            cx,
                        ))
                        .child(micro_ring_gauge(
                            "gauge-disk",
                            "C: Free",
                            &format_bytes(snap.system_drive_free_bytes),
                            disk_used_pct as f32,
                            Lucide::HardDrive,
                            disk_color(snap.system_drive_free_bytes, cx),
                            cx,
                        )),
                )
                // 3. Visual Triage Hairline List (or Healthy Banner)
                .child(if findings.is_empty() {
                    surface(cx)
                        .px(px(16.0))
                        .py(px(14.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .child(medallion(
                                    Lucide::ShieldCheck,
                                    color_success(cx),
                                    MedallionSize::Sm,
                                    cx,
                                ))
                                .child(div().text_xs().font_semibold().child("Healthy")),
                        )
                        .child(
                            Button::new("care-quick-bak")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .icon(Lucide::HardDriveUpload)
                                .label("Quick Backup")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::PlaybookQuickSupportBackup,
                                        w,
                                        cx,
                                    );
                                })),
                        )
                } else {
                    surface(cx).overflow_hidden().flex().flex_col().children(
                        findings.into_iter().enumerate().map(|(i, f)| {
                            let checked = view.data.care_selected_ids.contains(&f.id);
                            let fid_chk = f.id.clone();
                            let fid_btn = f.id.clone();
                            let (ico, tint) = finding_visual(&f, cx);
                            let short_title = short_finding_title(&f);
                            let metric = finding_metric(&f, view);
                            let action = f
                                .recommended_action
                                .clone()
                                .map(|ra| map_recommended_action(ra, temp_age));
                            let action_title = short_title.clone();

                            div()
                                .px(px(14.0))
                                .py(px(10.0))
                                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            Checkbox::new(SharedString::from(format!(
                                                "care-chk-{fid_chk}"
                                            )))
                                            .checked(checked)
                                            .disabled(action.is_none())
                                            .on_click(cx.listener(move |this, val, _, cx| {
                                                if *val {
                                                    this.data
                                                        .care_selected_ids
                                                        .insert(fid_chk.clone());
                                                } else {
                                                    this.data.care_selected_ids.remove(&fid_chk);
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(medallion(ico, tint, MedallionSize::Sm, cx))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .truncate()
                                                .child(short_title),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .flex_shrink_0()
                                        .children(metric.map(|(pct_opt, badge)| {
                                            if let Some(pct) = pct_opt {
                                                div()
                                                    .w(px(108.0))
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .child(mini_bar(pct, tint, cx)),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_family(t.mono_font_family.clone())
                                                            .text_color(t.muted_foreground)
                                                            .child(badge),
                                                    )
                                                    .into_any_element()
                                            } else {
                                                div()
                                                    .px(px(8.0))
                                                    .py(px(2.0))
                                                    .rounded(px(999.0))
                                                    .bg(tint_bg(tint, cx))
                                                    .text_color(tint)
                                                    .font_family(t.mono_font_family.clone())
                                                    .text_xs()
                                                    .child(badge)
                                                    .into_any_element()
                                            }
                                        }))
                                        .children(action.map(|act| {
                                            let lbl = action_title.clone();
                                            Button::new(SharedString::from(format!(
                                                "care-fix-{fid_btn}"
                                            )))
                                            .xsmall()
                                            .secondary()
                                            .disabled(busy)
                                            .label("Fix")
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.dispatch_action(
                                                    ToolyAction::RunGuidedCareBatch(vec![(
                                                        lbl.clone(),
                                                        act.clone(),
                                                    )]),
                                                    w,
                                                    cx,
                                                );
                                            }))
                                        })),
                                )
                        }),
                    )
                })
                .into_any_element()
        }
    }
}

fn finding_visual(f: &DiagnosticFinding, cx: &gpui_kit::App) -> (Lucide, gpui_kit::Hsla) {
    let col = match f.severity {
        FindingSeverity::Critical => color_danger(cx),
        FindingSeverity::Warning => color_warning(cx),
        FindingSeverity::Info => color_primary(cx),
    };
    let icon = match f.recommended_action {
        Some(RecommendedAction::PurgeSpoolerQueue)
        | Some(RecommendedAction::CleanStalePrinters) => Lucide::Printer,
        Some(RecommendedAction::HardenPointAndPrint) => Lucide::ShieldAlert,
        Some(RecommendedAction::ExpandOutlook100Gb) => Lucide::Mail,
        Some(RecommendedAction::AuditExcelGdi) => Lucide::FileSpreadsheet,
        Some(RecommendedAction::UpgradeAllWinget) | Some(RecommendedAction::RepairWinget) => {
            Lucide::Package
        }
        Some(RecommendedAction::RunUnifiedCleanup) => Lucide::BroomSparkles,
        Some(RecommendedAction::EnableBuiltInAdmin) => Lucide::UserShield,
        _ => Lucide::ShieldAlert,
    };
    (icon, col)
}

fn short_finding_title(f: &DiagnosticFinding) -> String {
    match f.recommended_action {
        Some(RecommendedAction::PurgeSpoolerQueue) => "Print Queue".into(),
        Some(RecommendedAction::HardenPointAndPrint) => "Point & Print Policy".into(),
        Some(RecommendedAction::ExpandOutlook100Gb) => "Outlook 50 GB Limit".into(),
        Some(RecommendedAction::AuditExcelGdi) => "Excel GDI Leak".into(),
        Some(RecommendedAction::UpgradeAllWinget) => "App Updates".into(),
        Some(RecommendedAction::RepairWinget) => "Winget Sources".into(),
        Some(RecommendedAction::RunUnifiedCleanup) => {
            if f.id.starts_with("disk_") {
                "Low Disk (C:)".into()
            } else {
                "Temp & Cache".into()
            }
        }
        Some(RecommendedAction::EnableBuiltInAdmin) => "Domain Lockout Risk".into(),
        _ => f.title.clone(),
    }
}

fn finding_metric(f: &DiagnosticFinding, view: &ToolyWorkbench) -> Option<(Option<f32>, String)> {
    match f.recommended_action {
        Some(RecommendedAction::PurgeSpoolerQueue) => view
            .data
            .spooler_status
            .as_ref()
            .map(|s| (None, format!("{} jobs", s.pending_job_file_count))),
        Some(RecommendedAction::HardenPointAndPrint) => Some((None, "CVE".into())),
        Some(RecommendedAction::UpgradeAllWinget) => {
            Some((None, format!("{} ready", view.data.winget_updates.len())))
        }
        Some(RecommendedAction::RunUnifiedCleanup) => {
            if f.id.starts_with("disk_") {
                let used = (100.0 - view.data.telemetry.system_drive_free_percent()) as f32;
                Some((
                    Some(used),
                    format_bytes(view.data.telemetry.system_drive_free_bytes),
                ))
            } else {
                let total = view.data.storage_estimate.total_bytes();
                Some((Some(40.0), format_bytes(total)))
            }
        }
        Some(RecommendedAction::ExpandOutlook100Gb) => {
            let max_bytes = view
                .data
                .mapi_stores
                .iter()
                .map(|s| s.file_size_bytes)
                .max()
                .unwrap_or(0);
            let pct = ((max_bytes as f64 / (50.0 * 1024.0 * 1024.0 * 1024.0)) * 100.0)
                .clamp(0.0, 100.0) as f32;
            Some((Some(pct), format_bytes(max_bytes)))
        }
        Some(RecommendedAction::EnableBuiltInAdmin) => Some((None, "No Admin".into())),
        _ => None,
    }
}

pub fn map_recommended_action(ra: RecommendedAction, temp_age_hours: i64) -> ToolyAction {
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
