use crate::assets::Lucide;
use crate::state::{
    FixDetail, FixTopic, PrinterRoleFilter, PrinterViewMode, PstWizardAction, ToolyAction,
};
use crate::theme::{
    color_accent_cyan, color_accent_indigo, color_danger, color_primary, color_success,
    color_warning, disk_color, status_dot, subtle_chip, surface, tint_bg,
};
use crate::ui::components::{
    MedallionSize, filter_chip, icon_sized, labeled_input, led_tile, medallion, mini_bar,
    selectable_icon_tile, stacked_bar, wizard_stepper,
};
use crate::ui::shell::{PathPickerKind, ToolyWorkbench};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use tooly_core::domains::{PRINTER_ERROR_CATALOG, all_printer_role_fixes};
use tooly_core::models::{PointAndPrintPreset, PrinterRemediationRole};
use tooly_core::utilities::formatters::format_bytes;

pub fn render_fix(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    match view.data.fix_topic {
        None => render_fix_hub(view, cx).into_any_element(),
        Some(FixTopic::Windows) => render_fix_windows(view, cx).into_any_element(),
        Some(FixTopic::Network) => render_fix_network(view, cx).into_any_element(),
        Some(FixTopic::Printers) => render_fix_printers(view, cx).into_any_element(),
        Some(FixTopic::Office) => render_fix_office(view, cx).into_any_element(),
    }
}

fn render_fix_hub(view: &mut ToolyWorkbench, cx: &mut Context<ToolyWorkbench>) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let query = view
        .inputs
        .fix_search
        .read(cx)
        .value()
        .to_string()
        .to_ascii_lowercase();

    let est_bytes = view.data.storage_estimate.total_bytes();
    let free_bytes = view.data.telemetry.system_drive_free_bytes;
    let used_pct =
        (100.0 - view.data.telemetry.system_drive_free_percent()).clamp(5.0, 95.0) as f32;
    let online = view.data.telemetry.network_connected;
    let spooler_jobs = view
        .data
        .spooler_status
        .as_ref()
        .map(|s| s.pending_job_file_count)
        .unwrap_or(0);
    let pnp_hardened = view
        .data
        .pnp_audit
        .as_ref()
        .map(|a| !a.is_vulnerable())
        .unwrap_or(true);
    let max_pst_bytes = view
        .data
        .mapi_stores
        .iter()
        .map(|s| s.file_size_bytes)
        .max()
        .unwrap_or(0);
    let max_pst_pct = ((max_pst_bytes as f64 / (50.0 * 1024.0 * 1024.0 * 1024.0)) * 100.0)
        .clamp(0.0, 100.0) as f32;
    let pst_col = if max_pst_pct >= 80.0 {
        color_danger(cx)
    } else if max_pst_pct >= 60.0 {
        color_warning(cx)
    } else {
        color_success(cx)
    };

    let all_pr = all_printer_role_fixes();
    let n_srv = all_pr
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Server)
        .count();
    let n_cli = all_pr
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Client)
        .count();
    let n_both = all_pr
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Both)
        .count();

    let quick_matches: Vec<(String, String, Lucide, gpui_kit::Hsla, ToolyAction)> =
        if query.is_empty() {
            Vec::new()
        } else {
            let mut items = vec![
                (
                    "0x80070035".to_string(),
                    "SMB LAN Sharing".to_string(),
                    Lucide::FolderSync,
                    color_accent_cyan(cx),
                    ToolyAction::ConfigureSmbSharing,
                ),
                (
                    "0x80090016".to_string(),
                    "Office WAM Login".to_string(),
                    Lucide::KeyRound,
                    color_accent_indigo(cx),
                    ToolyAction::ResetOfficeIdentity,
                ),
                (
                    "100 GB".to_string(),
                    "Outlook PST/OST Limit".to_string(),
                    Lucide::Mail,
                    color_warning(cx),
                    ToolyAction::ExpandOutlook100Gb,
                ),
                (
                    "Stack".to_string(),
                    "Reset DNS / Winsock / TCP".to_string(),
                    Lucide::Wifi,
                    color_accent_cyan(cx),
                    ToolyAction::RemediateNetworkStack,
                ),
                (
                    "DISM+SFC".to_string(),
                    "Windows Integrity Repair".to_string(),
                    Lucide::MonitorCog,
                    color_primary(cx),
                    ToolyAction::RunDismSfcCombo {
                        wim_source: None,
                        limit_access: false,
                    },
                ),
            ];
            for entry in PRINTER_ERROR_CATALOG {
                let (ico, col) = role_visual(entry.role, cx);
                items.push((
                    entry.code.to_string(),
                    entry.symptom.to_string(),
                    ico,
                    col,
                    ToolyAction::RemediatePrinterCode(entry.code.to_string()),
                ));
            }
            items
                .into_iter()
                .filter(|(code, title, _, _, _)| {
                    code.to_ascii_lowercase().contains(&query)
                        || title.to_ascii_lowercase().contains(&query)
                })
                .take(8)
                .collect()
        };

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Instant Error Code / Symptom Search Input
        .child(Input::new(&view.inputs.fix_search).small())
        .child(if !query.is_empty() {
            surface(cx)
                .overflow_hidden()
                .flex()
                .flex_col()
                .children(if quick_matches.is_empty() {
                    vec![
                        div()
                            .p(px(20.0))
                            .text_center()
                            .text_xs()
                            .text_color(t.muted_foreground)
                            .child("No matches")
                            .into_any_element(),
                    ]
                } else {
                    quick_matches
                        .into_iter()
                        .enumerate()
                        .map(|(i, (code, title, ico, col, act))| {
                            div()
                                .px(px(14.0))
                                .py(px(9.0))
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
                                        .min_w_0()
                                        .child(medallion(ico, col, MedallionSize::Sm, cx))
                                        .child(
                                            div()
                                                .px(px(6.0))
                                                .py(px(1.5))
                                                .rounded(px(5.0))
                                                .bg(tint_bg(col, cx))
                                                .text_color(col)
                                                .font_family(t.mono_font_family.clone())
                                                .text_xs()
                                                .font_semibold()
                                                .child(code),
                                        )
                                        .child(
                                            div().text_xs().font_medium().truncate().child(title),
                                        ),
                                )
                                .child(
                                    Button::new(("fix-hub-m", i))
                                        .xsmall()
                                        .primary()
                                        .disabled(busy)
                                        .label("Fix")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(act.clone(), w, cx);
                                        })),
                                )
                                .into_any_element()
                        })
                        .collect()
                })
                .into_any_element()
        } else {
            // 4 Visual Live-Widget Cards (2x2 Grid, ZERO description prose!)
            div()
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        // Card 1: Windows & Storage
                        .child(
                            surface(cx)
                                .id("fix-card-windows")
                                .flex_1()
                                .p(px(16.0))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.fix_topic = Some(FixTopic::Windows);
                                    this.data.fix_detail = FixDetail::None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(medallion(
                                                    Lucide::MonitorCog,
                                                    color_primary(cx),
                                                    MedallionSize::Lg,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .child("Windows"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(t.mono_font_family.clone())
                                                .font_semibold()
                                                .text_color(color_primary(cx))
                                                .child(format!("+{}", format_bytes(est_bytes))),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(6.0))
                                        .child(stacked_bar(
                                            &[
                                                (used_pct, t.muted_foreground.opacity(0.45)),
                                                (10.0, color_primary(cx)),
                                                (5.0, color_accent_cyan(cx)),
                                            ],
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .justify_between()
                                                .text_xs()
                                                .font_family(t.mono_font_family.clone())
                                                .text_color(t.muted_foreground)
                                                .child(format!("C: {}", format_bytes(free_bytes)))
                                                .child("OS | Cache"),
                                        ),
                                ),
                        )
                        // Card 2: Network & LAN
                        .child(
                            surface(cx)
                                .id("fix-card-network")
                                .flex_1()
                                .p(px(16.0))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.fix_topic = Some(FixTopic::Network);
                                    this.data.fix_detail = FixDetail::None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(medallion(
                                                    Lucide::Wifi,
                                                    color_accent_cyan(cx),
                                                    MedallionSize::Lg,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .child("Network"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(5.0))
                                                .text_xs()
                                                .text_color(if online {
                                                    color_success(cx)
                                                } else {
                                                    t.muted_foreground
                                                })
                                                .child(status_dot(if online {
                                                    color_success(cx)
                                                } else {
                                                    t.muted_foreground
                                                }))
                                                .child(if online { "Online" } else { "Offline" }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .pt(px(2.0))
                                        .child(medallion(
                                            Lucide::Laptop,
                                            color_primary(cx),
                                            MedallionSize::Sm,
                                            cx,
                                        ))
                                        .child(div().flex_1().h(px(2.0)).bg(if online {
                                            color_success(cx)
                                        } else {
                                            t.border
                                        }))
                                        .child(medallion(
                                            Lucide::Router,
                                            if online {
                                                color_success(cx)
                                            } else {
                                                t.muted_foreground
                                            },
                                            MedallionSize::Sm,
                                            cx,
                                        ))
                                        .child(div().flex_1().h(px(2.0)).bg(if online {
                                            color_success(cx)
                                        } else {
                                            t.border
                                        }))
                                        .child(medallion(
                                            Lucide::Globe,
                                            if online {
                                                color_success(cx)
                                            } else {
                                                t.muted_foreground
                                            },
                                            MedallionSize::Sm,
                                            cx,
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(12.0))
                        // Card 3: Printers
                        .child(
                            surface(cx)
                                .id("fix-card-printers")
                                .flex_1()
                                .p(px(16.0))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.fix_topic = Some(FixTopic::Printers);
                                    this.data.fix_detail = FixDetail::None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(medallion(
                                                    Lucide::Printer,
                                                    if spooler_jobs > 0 {
                                                        color_warning(cx)
                                                    } else {
                                                        color_success(cx)
                                                    },
                                                    MedallionSize::Lg,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .child("Printers"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .px(px(7.0))
                                                .py(px(2.0))
                                                .rounded(px(999.0))
                                                .bg(tint_bg(
                                                    if spooler_jobs > 0 {
                                                        color_warning(cx)
                                                    } else {
                                                        color_success(cx)
                                                    },
                                                    cx,
                                                ))
                                                .text_color(if spooler_jobs > 0 {
                                                    color_warning(cx)
                                                } else {
                                                    color_success(cx)
                                                })
                                                .font_family(t.mono_font_family.clone())
                                                .text_xs()
                                                .child(format!("{spooler_jobs} jobs")),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.0))
                                                .child(role_count_chip(
                                                    Lucide::Server,
                                                    n_srv,
                                                    color_accent_indigo(cx),
                                                    cx,
                                                ))
                                                .child(role_count_chip(
                                                    Lucide::Laptop,
                                                    n_cli,
                                                    color_accent_cyan(cx),
                                                    cx,
                                                ))
                                                .child(role_count_chip(
                                                    Lucide::Layers,
                                                    n_both,
                                                    color_primary(cx),
                                                    cx,
                                                )),
                                        )
                                        .child(icon_sized(
                                            if pnp_hardened {
                                                Lucide::ShieldCheck
                                            } else {
                                                Lucide::ShieldAlert
                                            },
                                            16.0,
                                            if pnp_hardened {
                                                color_success(cx)
                                            } else {
                                                color_danger(cx)
                                            },
                                        )),
                                ),
                        )
                        // Card 4: Office & Outlook
                        .child(
                            surface(cx)
                                .id("fix-card-office")
                                .flex_1()
                                .p(px(16.0))
                                .cursor_pointer()
                                .flex()
                                .flex_col()
                                .gap(px(14.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.fix_topic = Some(FixTopic::Office);
                                    this.data.fix_detail = FixDetail::None;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(10.0))
                                                .child(medallion(
                                                    Lucide::Mail,
                                                    color_accent_indigo(cx),
                                                    MedallionSize::Lg,
                                                    cx,
                                                ))
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .child("Office & Mail"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(t.mono_font_family.clone())
                                                .font_semibold()
                                                .text_color(pst_col)
                                                .child(if max_pst_bytes > 0 {
                                                    format!("{max_pst_pct:.0}%")
                                                } else {
                                                    format!(
                                                        "{} stores",
                                                        view.data.mapi_stores.len()
                                                    )
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.0))
                                                .child(medallion(
                                                    Lucide::FileText,
                                                    color_primary(cx),
                                                    MedallionSize::Sm,
                                                    cx,
                                                ))
                                                .child(medallion(
                                                    Lucide::FileSpreadsheet,
                                                    color_success(cx),
                                                    MedallionSize::Sm,
                                                    cx,
                                                ))
                                                .child(medallion(
                                                    Lucide::Presentation,
                                                    color_warning(cx),
                                                    MedallionSize::Sm,
                                                    cx,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .flex()
                                                .flex_col()
                                                .gap(px(4.0))
                                                .child(mini_bar(max_pst_pct, pst_col, cx))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(t.mono_font_family.clone())
                                                        .text_color(t.muted_foreground)
                                                        .child(if max_pst_bytes > 0 {
                                                            format!(
                                                                "{} / 50G",
                                                                format_bytes(max_pst_bytes)
                                                            )
                                                        } else {
                                                            "50G Cap".into()
                                                        }),
                                                ),
                                        ),
                                ),
                        ),
                )
                .into_any_element()
        })
}

fn topic_breadcrumb(
    title: &'static str,
    icon: Lucide,
    has_detail: bool,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            Button::new("fix-crumb-back")
                .xsmall()
                .secondary()
                .icon(Lucide::ArrowLeft)
                .label("Back")
                .on_click(cx.listener(move |this, _, _, cx| {
                    if has_detail {
                        this.data.fix_detail = FixDetail::None;
                    } else {
                        this.data.fix_topic = None;
                    }
                    cx.notify();
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_xs()
                .font_semibold()
                .child(icon_sized(icon, 14.0, t.foreground))
                .child(title),
        )
}

// ---------- TOPIC 1: WINDOWS & STORAGE ----------
fn render_fix_windows(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let est = view.data.storage_estimate.clone();
    let total_est = est.total_bytes();
    let age_h = view.data.temp_age_hours;
    let wu_blocked = view.data.wu_blocked;
    let reset_base = view.data.win_sxs_reset_base;
    let save_manifest = view.data.save_cleanup_manifest;
    let limit_access = view.data.dism_limit_access;
    let adv_open = view.data.advanced_os_open;
    let free_bytes = view.data.telemetry.system_drive_free_bytes;

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(topic_breadcrumb("Windows", Lucide::MonitorCog, false, cx))
        // Visual Storage Breakdown Card
        .child(
            surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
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
                                    Lucide::BroomSparkles,
                                    color_primary(cx),
                                    MedallionSize::Md,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .child("Storage Cleanup"),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(t.mono_font_family.clone())
                                                .text_color(disk_color(free_bytes, cx))
                                                .child(format!(
                                                    "C: {} free",
                                                    format_bytes(free_bytes)
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    Button::new("win-temp-age")
                                        .xsmall()
                                        .secondary()
                                        .label(if age_h == 24 { ">24h" } else { ">7d" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = if this.data.temp_age_hours == 24 {
                                                168
                                            } else {
                                                24
                                            };
                                            this.data.temp_age_hours = next;
                                            this.data.storage_estimate = this
                                                .services
                                                .system_health
                                                .estimate_storage_cleanup(next);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("win-clean-go")
                                        .xsmall()
                                        .primary()
                                        .disabled(busy)
                                        .label(format!("Clean {}", format_bytes(total_est)))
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
                                ),
                        ),
                )
                .child(stacked_bar(
                    &[
                        (est.wu_download_bytes as f32, color_primary(cx)),
                        (est.delivery_opt_bytes as f32, color_accent_cyan(cx)),
                        (
                            est.crash_dump_and_archive_bytes as f32,
                            color_accent_indigo(cx),
                        ),
                        (est.temp_bytes as f32, color_warning(cx)),
                    ],
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .text_xs()
                        .font_family(t.mono_font_family.clone())
                        .text_color(t.muted_foreground)
                        .child(legend_dot(
                            "WU",
                            &format_bytes(est.wu_download_bytes),
                            color_primary(cx),
                        ))
                        .child(legend_dot(
                            "DO",
                            &format_bytes(est.delivery_opt_bytes),
                            color_accent_cyan(cx),
                        ))
                        .child(legend_dot(
                            "Dumps",
                            &format_bytes(est.crash_dump_and_archive_bytes),
                            color_accent_indigo(cx),
                        ))
                        .child(legend_dot(
                            "Temp",
                            &format_bytes(est.temp_bytes),
                            color_warning(cx),
                        )),
                ),
        )
        // 4 Visual Service Icon Tiles
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    surface(cx)
                        .id("win-tile-dism")
                        .flex_1()
                        .p(px(12.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                let src = this.inputs.wim_source.read(cx).value().to_string();
                                let wim = (!src.trim().is_empty()).then_some(src);
                                this.dispatch_action(
                                    ToolyAction::RunDismSfcCombo {
                                        wim_source: wim,
                                        limit_access: this.data.dism_limit_access,
                                    },
                                    w,
                                    cx,
                                );
                            }
                        }))
                        .child(medallion(
                            Lucide::MonitorCog,
                            color_primary(cx),
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("DISM + SFC")),
                )
                .child(
                    surface(cx)
                        .id("win-tile-wu")
                        .flex_1()
                        .p(px(12.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::ResetWindowsUpdate, w, cx);
                            }
                        }))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(medallion(
                                    Lucide::RefreshCw,
                                    color_warning(cx),
                                    MedallionSize::Md,
                                    cx,
                                ))
                                .child(status_dot(if wu_blocked {
                                    color_warning(cx)
                                } else {
                                    color_success(cx)
                                })),
                        )
                        .child(div().text_xs().font_semibold().child("Reset WU")),
                )
                .child(
                    surface(cx)
                        .id("win-tile-wmi")
                        .flex_1()
                        .p(px(12.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::RepairWmi, w, cx);
                            }
                        }))
                        .child(medallion(
                            Lucide::DatabaseZap,
                            color_accent_indigo(cx),
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("WMI")),
                )
                .child(
                    surface(cx)
                        .id("win-tile-ntp")
                        .flex_1()
                        .p(px(12.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .on_click(cx.listener(|this, _, w, cx| {
                            if !this.data.is_busy() {
                                this.dispatch_action(ToolyAction::SyncSystemTime, w, cx);
                            }
                        }))
                        .child(medallion(
                            Lucide::ClockCheck,
                            color_accent_cyan(cx),
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(div().text_xs().font_semibold().child("NTP Clock")),
                ),
        )
        // Collapsible Advanced
        .child(
            div().flex().items_center().justify_between().child(
                Button::new("win-adv-tog")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::Wrench)
                    .label("Advanced")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.advanced_os_open = !this.data.advanced_os_open;
                        cx.notify();
                    })),
            ),
        )
        .children(adv_open.then(|| {
            surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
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
                            Button::new("win-wim-browse")
                                .small()
                                .secondary()
                                .icon(Lucide::Folder)
                                .label("Browse")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.pick_path_async(
                                        PathPickerKind::OpenFile {
                                            filter_name: "Windows Image",
                                            extensions: &["wim", "esd"],
                                        },
                                        this.inputs.wim_source.clone(),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(12.0))
                        .child(
                            Switch::new("win-sw-limit")
                                .small()
                                .checked(limit_access)
                                .label("/LimitAccess")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.dism_limit_access = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("win-sw-rb")
                                .small()
                                .checked(reset_base)
                                .label("/ResetBase")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.win_sxs_reset_base = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("win-sw-man")
                                .small()
                                .checked(save_manifest)
                                .label("Manifest")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.save_cleanup_manifest = *v;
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
                            Button::new("win-wu-blk")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label(if wu_blocked { "Unblock WU" } else { "Block WU" })
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let act = if wu_blocked {
                                        ToolyAction::UnblockWindowsUpdates
                                    } else {
                                        ToolyAction::BlockWindowsUpdates
                                    };
                                    this.dispatch_action(act, w, cx);
                                })),
                        )
                        .child(
                            Button::new("win-sfc-only")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("SFC Only")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RunSfcOnly, w, cx);
                                })),
                        )
                        .child(
                            Button::new("win-dism-only")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("DISM Only")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let src = this.inputs.wim_source.read(cx).value().to_string();
                                    let wim = (!src.trim().is_empty()).then_some(src);
                                    this.dispatch_action(
                                        ToolyAction::RunDismOnly {
                                            wim_source: wim,
                                            limit_access: this.data.dism_limit_access,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("win-sxs-only")
                                .xsmall()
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
                )
        }))
}

// ---------- TOPIC 2: NETWORK & LAN ----------
fn render_fix_network(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();

    if let FixDetail::Adapter(name) = view.data.fix_detail.clone() {
        return render_adapter_detail(view, name, cx).into_any_element();
    }

    let snap = view.data.telemetry.clone();
    let online = snap.network_connected;
    let adapters = view.data.adapters.clone();
    let adv_open = view.data.adapters_advanced_open;

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(topic_breadcrumb("Network", Lucide::Wifi, false, cx))
        // Visual 3-Node Link Topology
        .child(
            surface(cx)
                .p(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(medallion(
                            Lucide::Laptop,
                            color_primary(cx),
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .child(snap.ipv4_address.unwrap_or_else(|| "No IP".into())),
                        ),
                )
                .child(div().flex_1().h(px(2.0)).bg(if online {
                    color_success(cx)
                } else {
                    t.border
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(medallion(
                            Lucide::Router,
                            if online {
                                color_success(cx)
                            } else {
                                t.muted_foreground
                            },
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .child(snap.default_gateway.unwrap_or_else(|| "-".into())),
                        ),
                )
                .child(div().flex_1().h(px(2.0)).bg(if online {
                    color_success(cx)
                } else {
                    t.border
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(4.0))
                        .child(medallion(
                            Lucide::Globe,
                            if online {
                                color_success(cx)
                            } else {
                                t.muted_foreground
                            },
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(
                            div()
                                .text_xs()
                                .text_color(if online {
                                    color_success(cx)
                                } else {
                                    t.muted_foreground
                                })
                                .child(if online { "Online" } else { "Offline" }),
                        ),
                ),
        )
        // Stack Reset + SMB Share Visual Cards
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(
                    surface(cx)
                        .flex_1()
                        .p(px(14.0))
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
                                        .child(medallion(
                                            Lucide::Wifi,
                                            color_accent_cyan(cx),
                                            MedallionSize::Sm,
                                            cx,
                                        ))
                                        .child(
                                            div().text_xs().font_semibold().child("Stack Reset"),
                                        ),
                                )
                                .child(
                                    Button::new("net-stack-go")
                                        .xsmall()
                                        .primary()
                                        .disabled(busy)
                                        .label("Reset")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RemediateNetworkStack,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(
                            div().flex().flex_wrap().gap(px(4.0)).children(
                                ["DNS", "DHCP", "ARP", "Winsock", "TCP/IP", "Proxy"]
                                    .into_iter()
                                    .map(|s| subtle_chip(s, cx)),
                            ),
                        ),
                )
                .child(
                    surface(cx)
                        .flex_1()
                        .p(px(14.0))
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
                                        .child(medallion(
                                            Lucide::FolderSync,
                                            color_primary(cx),
                                            MedallionSize::Sm,
                                            cx,
                                        ))
                                        .child(div().text_xs().font_semibold().child("SMB Share")),
                                )
                                .child(
                                    Button::new("net-smb-go")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Enable")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::ConfigureSmbSharing,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(
                            div().flex().flex_wrap().gap(px(4.0)).children(
                                ["0x80070035", "0x80070043", "NetBIOS", "Guest"]
                                    .into_iter()
                                    .map(|s| subtle_chip(s, cx)),
                            ),
                        ),
                ),
        )
        // Adapters List
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(t.muted_foreground)
                                .child(format!("ADAPTERS ({})", adapters.len())),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    Button::new("net-steps-tog")
                                        .xsmall()
                                        .ghost()
                                        .icon(Lucide::Wrench)
                                        .label("Steps")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.adapters_advanced_open =
                                                !this.data.adapters_advanced_open;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("net-ad-ref")
                                        .xsmall()
                                        .ghost()
                                        .disabled(busy)
                                        .icon(Lucide::RefreshCw)
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RefreshAdapters,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .children(adv_open.then(|| {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .pb(px(4.0))
                        .child(
                            Button::new("net-s-dns")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("DNS")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::FlushDns, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-s-dhcp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("DHCP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RenewDhcp, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-s-arp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("ARP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ClearArp, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-s-ws")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Winsock")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetWinsock, w, cx);
                                })),
                        )
                        .child(
                            Button::new("net-s-tcp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("TCP/IP")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetTcpIp, w, cx);
                                })),
                        )
                }))
                .child(surface(cx).overflow_hidden().flex().flex_col().children(
                    adapters.into_iter().enumerate().map(|(i, a)| {
                        let is_up = a.status.eq_ignore_ascii_case("Up");
                        let is_wifi = a.name.to_ascii_lowercase().contains("wi-fi")
                            || a.description.to_ascii_lowercase().contains("wireless");
                        let aname = a.name.clone();
                        let ip = a
                            .ip_addresses
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "Offline".into());
                        div()
                            .id(SharedString::from(format!("fix-ad-{}", a.id)))
                            .px(px(14.0))
                            .py(px(10.0))
                            .when(i > 0, |d| d.border_t_1().border_color(t.border))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.open_adapter_detail(&aname, w, cx);
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(medallion(
                                        if is_wifi {
                                            Lucide::Wifi
                                        } else {
                                            Lucide::EthernetPort
                                        },
                                        if is_up {
                                            color_success(cx)
                                        } else {
                                            t.muted_foreground
                                        },
                                        MedallionSize::Sm,
                                        cx,
                                    ))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(div().text_xs().font_semibold().child(a.name))
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_family(t.mono_font_family.clone())
                                                    .text_color(t.muted_foreground)
                                                    .child(ip),
                                            ),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(subtle_chip(
                                        if a.dhcp_enabled { "DHCP" } else { "Static" },
                                        cx,
                                    ))
                                    .child(icon_sized(
                                        Lucide::ChevronRight,
                                        14.0,
                                        t.muted_foreground,
                                    )),
                            )
                    }),
                )),
        )
        .into_any_element()
}

fn render_adapter_detail(
    view: &mut ToolyWorkbench,
    name: String,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let adapter = view.data.adapters.iter().find(|a| a.name == name).cloned();
    let is_up = adapter
        .as_ref()
        .is_some_and(|a| a.status.eq_ignore_ascii_case("Up"));
    let use_dhcp_ip = view.data.adapter_use_dhcp_ip;
    let use_dhcp_dns = view.data.adapter_use_dhcp_dns;
    let (n_tog, n_dhcp, n_rst, n_ip, n_dns, n_mtu) = (
        name.clone(),
        name.clone(),
        name.clone(),
        name.clone(),
        name.clone(),
        name.clone(),
    );

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(topic_breadcrumb("Network", Lucide::EthernetPort, true, cx))
        .child(
            surface(cx)
                .p(px(14.0))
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
                            Lucide::EthernetPort,
                            if is_up {
                                color_success(cx)
                            } else {
                                t.muted_foreground
                            },
                            MedallionSize::Md,
                            cx,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().font_semibold().child(name))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(t.mono_font_family.clone())
                                        .text_color(t.muted_foreground)
                                        .child(
                                            adapter
                                                .map(|a| {
                                                    format!("{} | {}", a.status, a.mac_address)
                                                })
                                                .unwrap_or_default(),
                                        ),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("ad-det-tog")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label(if is_up { "Disable" } else { "Enable" })
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::AdapterToggle {
                                            name: n_tog.clone(),
                                            enable: !is_up,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("ad-det-dhcp")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("DHCP")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::AdapterRenewDhcp(n_dhcp.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("ad-det-rst")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Restart")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::AdapterRestart(n_rst.clone()),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
        // Labeled IPv4 + DNS + MTU Card
        .child(
            surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().font_semibold().child("IPv4"))
                        .child(
                            Switch::new("ad-det-dhcp-ip")
                                .small()
                                .checked(use_dhcp_ip)
                                .label("Auto (DHCP)")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.adapter_use_dhcp_ip = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .children((!use_dhcp_ip).then(|| {
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(labeled_input("IPv4", &view.inputs.adapter_ip, false, cx))
                        .child(labeled_input("Mask", &view.inputs.adapter_mask, false, cx))
                        .child(labeled_input(
                            "Gateway",
                            &view.inputs.adapter_gateway,
                            false,
                            cx,
                        ))
                }))
                .child(
                    div().flex().justify_end().child(
                        Button::new("ad-det-save-ip")
                            .xsmall()
                            .primary()
                            .disabled(busy)
                            .label("Save IPv4")
                            .on_click(cx.listener(move |this, _, w, cx| {
                                let ip = this.inputs.adapter_ip.read(cx).value().to_string();
                                let mask = this.inputs.adapter_mask.read(cx).value().to_string();
                                let gw = this.inputs.adapter_gateway.read(cx).value().to_string();
                                this.dispatch_action(
                                    ToolyAction::AdapterApplyIp {
                                        name: n_ip.clone(),
                                        use_dhcp: this.data.adapter_use_dhcp_ip,
                                        ip,
                                        mask,
                                        gateway: gw,
                                    },
                                    w,
                                    cx,
                                );
                            })),
                    ),
                )
                .child(
                    div()
                        .pt(px(10.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().font_semibold().child("DNS & MTU"))
                        .child(
                            Switch::new("ad-det-dhcp-dns")
                                .small()
                                .checked(use_dhcp_dns)
                                .label("Auto DNS")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.adapter_use_dhcp_dns = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .children((!use_dhcp_dns).then(|| {
                            div()
                                .flex_1()
                                .flex()
                                .gap(px(8.0))
                                .child(labeled_input("DNS 1", &view.inputs.adapter_dns1, false, cx))
                                .child(labeled_input("DNS 2", &view.inputs.adapter_dns2, false, cx))
                        }))
                        .child(div().w(px(120.0)).child(labeled_input(
                            "MTU",
                            &view.inputs.adapter_mtu,
                            false,
                            cx,
                        ))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(6.0))
                        .child(
                            Button::new("ad-det-save-mtu")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Apply MTU")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let raw = this.inputs.adapter_mtu.read(cx).value().to_string();
                                    let mtu = raw.trim().parse::<u32>().unwrap_or(0);
                                    this.dispatch_action(
                                        ToolyAction::AdapterApplyMtu {
                                            name: n_mtu.clone(),
                                            mtu,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("ad-det-save-dns")
                                .xsmall()
                                .primary()
                                .disabled(busy)
                                .label("Save DNS")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let p = this.inputs.adapter_dns1.read(cx).value().to_string();
                                    let a = this.inputs.adapter_dns2.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::AdapterApplyDns {
                                            name: n_dns.clone(),
                                            use_dhcp: this.data.adapter_use_dhcp_dns,
                                            primary: p,
                                            alternate: a,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
}

// ---------- TOPIC 3: PRINTERS (Role-Grouped Server/Client/Both + Checkboxes + Scrollable) ----------
fn render_fix_printers(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let vmode = view.data.printer_view_mode;
    let rf = view.data.printer_role_filter;
    let query = view
        .inputs
        .printer_error_search
        .read(cx)
        .value()
        .to_string()
        .to_ascii_lowercase();

    let all_fixes = all_printer_role_fixes();
    let n_all = all_fixes.len();
    let n_srv = all_fixes
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Server)
        .count();
    let n_cli = all_fixes
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Client)
        .count();
    let n_both = all_fixes
        .iter()
        .filter(|e| e.role == PrinterRemediationRole::Both)
        .count();

    let filtered: Vec<_> = all_fixes
        .iter()
        .copied()
        .filter(|e| match rf {
            PrinterRoleFilter::All => true,
            PrinterRoleFilter::Server => e.role == PrinterRemediationRole::Server,
            PrinterRoleFilter::Client => e.role == PrinterRemediationRole::Client,
            PrinterRoleFilter::Both => e.role == PrinterRemediationRole::Both,
        })
        .filter(|e| {
            query.is_empty()
                || e.code.to_ascii_lowercase().contains(&query)
                || e.symptom.to_ascii_lowercase().contains(&query)
                || e.summary.to_ascii_lowercase().contains(&query)
        })
        .collect();

    let selected_codes: Vec<String> = all_fixes
        .iter()
        .filter(|e| view.data.printer_selected_codes.contains(e.code))
        .map(|e| e.code.to_string())
        .collect();
    let sel_count = selected_codes.len();

    let spooler_jobs = view
        .data
        .spooler_status
        .as_ref()
        .map(|s| s.pending_job_file_count)
        .unwrap_or(0);
    let pnp_hardened = view
        .data
        .pnp_audit
        .as_ref()
        .map(|a| !a.is_vulnerable())
        .unwrap_or(true);
    let printers = view.data.printers.clone();
    let port_diag = view.data.last_port_diag.clone();

    div()
        .w_full()
        .max_w(px(680.0))
        .mx_auto()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Pinned Breadcrumb + Fixes / Devices Switch
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(topic_breadcrumb("Printers", Lucide::Printer, false, cx))
                .child(
                    surface(cx)
                        .p(px(3.0))
                        .rounded(px(8.0))
                        .flex()
                        .gap(px(2.0))
                        .child(
                            Button::new("pr-mode-fixes")
                                .xsmall()
                                .with_variant(if vmode == PrinterViewMode::Fixes {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label("Fixes")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.printer_view_mode = PrinterViewMode::Fixes;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("pr-mode-dev")
                                .xsmall()
                                .with_variant(if vmode == PrinterViewMode::Devices {
                                    gpui_kit::component::button::ButtonVariant::Primary
                                } else {
                                    gpui_kit::component::button::ButtonVariant::Ghost
                                })
                                .label(format!("Devices ({})", printers.len()))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.printer_view_mode = PrinterViewMode::Devices;
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Pinned Compact Spooler + Policy Status Strip
        .child(
            surface(cx)
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.0))
                        .text_xs()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .font_family(t.mono_font_family.clone())
                                .text_color(if spooler_jobs > 0 {
                                    color_warning(cx)
                                } else {
                                    color_success(cx)
                                })
                                .child(icon_sized(
                                    Lucide::Printer,
                                    13.0,
                                    if spooler_jobs > 0 {
                                        color_warning(cx)
                                    } else {
                                        color_success(cx)
                                    },
                                ))
                                .child(format!("{spooler_jobs} jobs")),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.0))
                                .text_color(if pnp_hardened {
                                    color_success(cx)
                                } else {
                                    color_danger(cx)
                                })
                                .child(icon_sized(
                                    if pnp_hardened {
                                        Lucide::ShieldCheck
                                    } else {
                                        Lucide::ShieldAlert
                                    },
                                    13.0,
                                    if pnp_hardened {
                                        color_success(cx)
                                    } else {
                                        color_danger(cx)
                                    },
                                ))
                                .child(if pnp_hardened { "Hardened" } else { "Relaxed" }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("pr-strip-purge")
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Purge")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::PurgeSpoolerQueue, w, cx);
                                })),
                        )
                        .child(
                            Button::new("pr-strip-policy")
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .label(if pnp_hardened { "Compat" } else { "Harden" })
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    let preset = if pnp_hardened {
                                        PointAndPrintPreset::Compatibility
                                    } else {
                                        PointAndPrintPreset::StrictAdminOnly
                                    };
                                    this.dispatch_action(
                                        ToolyAction::ApplyPointAndPrint(preset),
                                        w,
                                        cx,
                                    );
                                })),
                        ),
                ),
        )
        .child(match vmode {
            PrinterViewMode::Fixes => {
                let role_chips = [
                    (PrinterRoleFilter::All, format!("All {n_all}")),
                    (PrinterRoleFilter::Server, format!("Server {n_srv}")),
                    (PrinterRoleFilter::Client, format!("Client {n_cli}")),
                    (PrinterRoleFilter::Both, format!("Both {n_both}")),
                ];
                let groups = [
                    (
                        PrinterRemediationRole::Server,
                        "SERVER",
                        Lucide::Server,
                        color_accent_indigo(cx),
                    ),
                    (
                        PrinterRemediationRole::Client,
                        "CLIENT",
                        Lucide::Laptop,
                        color_accent_cyan(cx),
                    ),
                    (
                        PrinterRemediationRole::Both,
                        "BOTH",
                        Lucide::Layers,
                        color_primary(cx),
                    ),
                ];

                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    // Pinned Role Filters + Search
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .children(role_chips.into_iter().map(|(r, lbl)| {
                                filter_chip(format!("pr-rf-{r:?}"), lbl, rf == r, cx).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.data.printer_role_filter = r;
                                        cx.notify();
                                    }),
                                )
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(150.0))
                                    .child(Input::new(&view.inputs.printer_error_search).xsmall()),
                            ),
                    )
                    // Scrollable Role-Grouped Checklist
                    .child(
                        div()
                            .id("pr-fixes-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .pr(px(4.0))
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .children(if filtered.is_empty() {
                                vec![
                                    div()
                                        .py(px(28.0))
                                        .text_center()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("No matches")
                                        .into_any_element(),
                                ]
                            } else {
                                groups
                                    .into_iter()
                                    .filter_map(|(role, title, ico, col)| {
                                        let items: Vec<_> = filtered
                                            .iter()
                                            .copied()
                                            .filter(|e| e.role == role)
                                            .collect();
                                        if items.is_empty() {
                                            return None;
                                        }
                                        Some(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(6.0))
                                                .child(
                                                    div()
                                                        .px(px(2.0))
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .text_xs()
                                                        .font_medium()
                                                        .text_color(t.muted_foreground)
                                                        .child(icon_sized(ico, 13.0, col))
                                                        .child(format!(
                                                            "{title} ({})",
                                                            items.len()
                                                        )),
                                                )
                                                .child(
                                                    surface(cx)
                                                        .overflow_hidden()
                                                        .flex()
                                                        .flex_col()
                                                        .children(items.into_iter().enumerate().map(
                                                            |(i, entry)| {
                                                                let c_chk = entry.code.to_string();
                                                                let c_fix = entry.code.to_string();
                                                                let checked = view
                                                                    .data
                                                                    .printer_selected_codes
                                                                    .contains(entry.code);
                                                                let applied = view
                                                                    .data
                                                                    .printer_applied_codes
                                                                    .contains(entry.code);

                                                                div()
                                                                    .px(px(12.0))
                                                                    .py(px(8.0))
                                                                    .when(i > 0, |d| {
                                                                        d.border_t_1()
                                                                            .border_color(t.border)
                                                                    })
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .gap(px(8.0))
                                                                    .child(
                                                                        div()
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap(px(8.0))
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .child(
                                                                                Checkbox::new(
                                                                                    SharedString::from(
                                                                                        format!(
                                                                                            "pr-chk-{}",
                                                                                            entry.code
                                                                                        ),
                                                                                    ),
                                                                                )
                                                                                .checked(checked)
                                                                                .on_click(cx.listener(
                                                                                    move |this, val, _, cx| {
                                                                                        if *val {
                                                                                            this.data
                                                                                                .printer_selected_codes
                                                                                                .insert(c_chk.clone());
                                                                                        } else {
                                                                                            this.data
                                                                                                .printer_selected_codes
                                                                                                .remove(&c_chk);
                                                                                        }
                                                                                        cx.notify();
                                                                                    },
                                                                                )),
                                                                            )
                                                                            .child(medallion(
                                                                                ico,
                                                                                col,
                                                                                MedallionSize::Sm,
                                                                                cx,
                                                                            ))
                                                                            .child(
                                                                                div()
                                                                                    .px(px(6.0))
                                                                                    .py(px(1.5))
                                                                                    .rounded(px(5.0))
                                                                                    .bg(tint_bg(
                                                                                        col, cx,
                                                                                    ))
                                                                                    .text_color(col)
                                                                                    .font_family(
                                                                                        t.mono_font_family
                                                                                            .clone(),
                                                                                    )
                                                                                    .text_xs()
                                                                                    .font_semibold()
                                                                                    .flex_shrink_0()
                                                                                    .child(entry.code),
                                                                            )
                                                                            .child(
                                                                                div()
                                                                                    .text_xs()
                                                                                    .font_medium()
                                                                                    .truncate()
                                                                                    .child(
                                                                                        entry.symptom,
                                                                                    ),
                                                                            )
                                                                            .children(applied.then(
                                                                                || {
                                                                                    icon_sized(
                                                                                        Lucide::Check,
                                                                                        13.0,
                                                                                        color_success(
                                                                                            cx,
                                                                                        ),
                                                                                    )
                                                                                },
                                                                            )),
                                                                    )
                                                                    .child(
                                                                        Button::new(
                                                                            SharedString::from(
                                                                                format!(
                                                                                    "pr-run-{}",
                                                                                    entry.code
                                                                                ),
                                                                            ),
                                                                        )
                                                                        .xsmall()
                                                                        .secondary()
                                                                        .disabled(busy)
                                                                        .label("Fix")
                                                                        .on_click(cx.listener(
                                                                            move |this, _, w, cx| {
                                                                                this.dispatch_action(
                                                                                    ToolyAction::RemediatePrinterCode(
                                                                                        c_fix.clone(),
                                                                                    ),
                                                                                    w,
                                                                                    cx,
                                                                                );
                                                                            },
                                                                        )),
                                                                    )
                                                            },
                                                        )),
                                                )
                                                .into_any_element(),
                                        )
                                    })
                                    .collect()
                            }),
                    )
                    // Pinned Action Footer (Server Kit, Client Kit, Clear, Apply (N))
                    .child(
                        div()
                            .pt(px(10.0))
                            .border_t_1()
                            .border_color(t.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        Button::new("pr-kit-srv")
                                            .xsmall()
                                            .secondary()
                                            .icon(Lucide::Server)
                                            .label("Server Kit")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.printer_selected_codes.clear();
                                                for e in all_printer_role_fixes() {
                                                    if e.role == PrinterRemediationRole::Server
                                                        || e.role == PrinterRemediationRole::Both
                                                    {
                                                        this.data
                                                            .printer_selected_codes
                                                            .insert(e.code.to_string());
                                                    }
                                                }
                                                this.data.printer_role_filter =
                                                    PrinterRoleFilter::All;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("pr-kit-cli")
                                            .xsmall()
                                            .secondary()
                                            .icon(Lucide::Laptop)
                                            .label("Client Kit")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.printer_selected_codes.clear();
                                                for e in all_printer_role_fixes() {
                                                    if e.role == PrinterRemediationRole::Client
                                                        || e.role == PrinterRemediationRole::Both
                                                    {
                                                        this.data
                                                            .printer_selected_codes
                                                            .insert(e.code.to_string());
                                                    }
                                                }
                                                this.data.printer_role_filter =
                                                    PrinterRoleFilter::All;
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("pr-kit-clr")
                                            .xsmall()
                                            .ghost()
                                            .label("Clear")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.printer_selected_codes.clear();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                Button::new("pr-apply-sel")
                                    .small()
                                    .primary()
                                    .disabled(busy || sel_count == 0)
                                    .label(format!("Apply ({sel_count})"))
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::RemediateSelectedPrinters(
                                                selected_codes.clone(),
                                            ),
                                            w,
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .into_any_element()
            }
            PrinterViewMode::Devices => div()
                .id("pr-devices-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .gap(px(12.0))
                // Port Probe + 4 Visual LED Tiles
                .child(
                    surface(cx)
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .child(Input::new(&view.inputs.printer_host_probe).small()),
                                )
                                .child(
                                    Button::new("pr-dev-probe")
                                        .small()
                                        .primary()
                                        .disabled(busy)
                                        .icon(Lucide::ScanSearch)
                                        .label("Probe")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            let host = this
                                                .inputs
                                                .printer_host_probe
                                                .read(cx)
                                                .value()
                                                .to_string();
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
                                .flex()
                                .gap(px(8.0))
                                .child(led_tile("ICMP", d.is_ping_successful, cx))
                                .child(led_tile("445", d.is_smb_port_open, cx))
                                .child(led_tile("135", d.is_rpc_port_open, cx))
                                .child(led_tile("9100", d.is_raw_port_open, cx))
                        })),
                )
                // Installed Printers List
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_medium()
                                .text_color(t.muted_foreground)
                                .child(format!("PRINTERS ({})", printers.len())),
                        )
                        .child(
                            Button::new("pr-dev-ref")
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .icon(Lucide::RefreshCw)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RefreshPrinters, w, cx);
                                })),
                        ),
                )
                .child(
                    surface(cx)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .children(printers.into_iter().enumerate().map(|(i, p)| {
                            let (n1, n2, n3, n4) = (
                                p.name.clone(),
                                p.name.clone(),
                                p.name.clone(),
                                p.name.clone(),
                            );
                            div()
                                .px(px(14.0))
                                .py(px(10.0))
                                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .min_w_0()
                                        .child(medallion(
                                            Lucide::Printer,
                                            if p.is_default {
                                                color_success(cx)
                                            } else {
                                                color_primary(cx)
                                            },
                                            MedallionSize::Sm,
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .font_semibold()
                                                                .truncate()
                                                                .child(p.name),
                                                        )
                                                        .children(
                                                            p.is_default
                                                                .then(|| subtle_chip("Default", cx)),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(t.mono_font_family.clone())
                                                        .text_color(t.muted_foreground)
                                                        .truncate()
                                                        .child(format!(
                                                            "{} | {} jobs",
                                                            p.port_name, p.pending_job_count
                                                        )),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(4.0))
                                        .flex_shrink_0()
                                        .child(
                                            Button::new(("pr-tst", i))
                                                .xsmall()
                                                .secondary()
                                                .disabled(busy)
                                                .label("Test")
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.dispatch_action(
                                                        ToolyAction::PrinterTestPage(n1.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new(("pr-prg", i))
                                                .xsmall()
                                                .secondary()
                                                .disabled(busy)
                                                .label("Purge")
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.dispatch_action(
                                                        ToolyAction::PrinterPurgeQueue(n2.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .child(
                                            Button::new(("pr-def", i))
                                                .xsmall()
                                                .ghost()
                                                .disabled(busy)
                                                .label("Default")
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.dispatch_action(
                                                        ToolyAction::PrinterSetDefault(n3.clone()),
                                                        w,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .children(p.is_network.then(|| {
                                            Button::new(("pr-unc", i))
                                                .xsmall()
                                                .ghost()
                                                .disabled(busy)
                                                .label("Reset")
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.dispatch_action(
                                                        ToolyAction::PrinterResetConnection(
                                                            n4.clone(),
                                                        ),
                                                        w,
                                                        cx,
                                                    );
                                                }))
                                        })),
                                )
                        })),
                )
                .into_any_element(),
        })
}

// ---------- TOPIC 4: OFFICE & OUTLOOK (+ Relocate / New Default PST Wizard) ----------
fn render_fix_office(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();

    if let FixDetail::PstWizard {
        source_path,
        registry_path,
        display_name,
    } = view.data.fix_detail.clone()
    {
        return render_pst_wizard(view, source_path, registry_path, display_name, cx)
            .into_any_element();
    }

    let stores = view.data.mapi_stores.clone();
    let adv_open = view.data.office_advanced_open;
    let online = view.data.office_online_repair;
    let hw_off = view.data.office_disable_hw_accel;

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(topic_breadcrumb("Office & Mail", Lucide::Mail, false, cx))
        // 4 Color-Coded App Repair Tiles
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(office_app_tile(
                    "off-t-word",
                    "Word",
                    Lucide::FileText,
                    color_primary(cx),
                    ToolyAction::WordQuickRepair,
                    cx,
                ))
                .child(office_app_tile(
                    "off-t-excel",
                    "Excel",
                    Lucide::FileSpreadsheet,
                    color_success(cx),
                    ToolyAction::ExcelQuickRepair,
                    cx,
                ))
                .child(office_app_tile(
                    "off-t-ppt",
                    "PowerPoint",
                    Lucide::Presentation,
                    color_warning(cx),
                    ToolyAction::PowerPointQuickRepair,
                    cx,
                ))
                .child(office_app_tile(
                    "off-t-wam",
                    "M365 WAM",
                    Lucide::KeyRound,
                    color_accent_indigo(cx),
                    ToolyAction::ResetOfficeIdentity,
                    cx,
                )),
        )
        // Outlook Stores Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .font_medium()
                        .text_color(t.muted_foreground)
                        .child(format!("OUTLOOK STORES ({})", stores.len())),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.0))
                        .child(
                            Button::new("off-new-pst-btn")
                                .xsmall()
                                .secondary()
                                .icon(Lucide::FolderSymlink)
                                .label("Move / New PST")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.open_pst_wizard(None, None, "Outlook Store", w, cx);
                                })),
                        )
                        .child(
                            Button::new("off-100gb-btn")
                                .xsmall()
                                .primary()
                                .disabled(busy)
                                .label("-> 100 GB")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ExpandOutlook100Gb, w, cx);
                                })),
                        )
                        .child(
                            Button::new("off-ref-mapi")
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .icon(Lucide::RefreshCw)
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::RefreshMapiStores, w, cx);
                                })),
                        ),
                ),
        )
        // Outlook Store Cards with Circular 50 GB Cap Gauge
        .child(if stores.is_empty() {
            surface(cx)
                .p(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child("No PST/OST detected"),
                )
                .child(
                    Button::new("off-quick-mail-empty")
                        .xsmall()
                        .secondary()
                        .disabled(busy)
                        .label("Mail Repair")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.dispatch_action(
                                ToolyAction::QuickMailRepair { profile_name: None },
                                w,
                                cx,
                            );
                        })),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .children(stores.into_iter().enumerate().map(|(i, s)| {
                    let pct = ((s.file_size_bytes as f64 / (50.0 * 1024.0 * 1024.0 * 1024.0))
                        * 100.0)
                        .clamp(0.0, 100.0) as f32;
                    let col = if pct >= 80.0 {
                        color_danger(cx)
                    } else if pct >= 60.0 {
                        color_warning(cx)
                    } else {
                        color_success(cx)
                    };
                    let fp_wiz = s.file_path.clone();
                    let reg_wiz = (!s.registry_path.is_empty()).then(|| s.registry_path.clone());
                    let name_wiz = s.display_name.clone();
                    let prof = s.profile_name();
                    let fp_scan = s.file_path.clone();

                    surface(cx)
                        .p(px(14.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(10.0))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .relative()
                                                .w(px(42.0))
                                                .h(px(42.0))
                                                .child(
                                                    ProgressCircle::new(("pst-ring", i))
                                                        .w(px(42.0))
                                                        .h(px(42.0))
                                                        .value(pct)
                                                        .color(col),
                                                )
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .inset_0()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .text_xs()
                                                        .font_family(t.mono_font_family.clone())
                                                        .font_semibold()
                                                        .text_color(col)
                                                        .child(format!("{pct:.0}%")),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_semibold()
                                                        .truncate()
                                                        .child(s.display_name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(t.mono_font_family.clone())
                                                        .text_color(t.muted_foreground)
                                                        .child(format!(
                                                            "{} | {} / 50G",
                                                            s.format_label(),
                                                            s.formatted_size()
                                                        )),
                                                ),
                                        ),
                                )
                                .child(
                                    Button::new(("pst-move", i))
                                        .xsmall()
                                        .primary()
                                        .icon(Lucide::FolderSymlink)
                                        .label("Move / New PST")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.open_pst_wizard(
                                                Some(fp_wiz.clone()),
                                                reg_wiz.clone(),
                                                &name_wiz,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .pt(px(8.0))
                                .border_t_1()
                                .border_color(t.border)
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new(("pst-mail-rep", i))
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Mail Repair")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::QuickMailRepair {
                                                    profile_name: Some(prof.clone()),
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new(("pst-scanpst", i))
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("SCANPST")
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::InspectStoreCompaction {
                                                    file_path: fp_scan.clone(),
                                                    launch_scanpst: true,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                }))
                .into_any_element()
        })
        // Collapsible Suite Options & Danger Scrubber
        .child(
            div().flex().child(
                Button::new("off-adv-tog")
                    .xsmall()
                    .ghost()
                    .icon(Lucide::Wrench)
                    .label("Suite & Scrubber")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.office_advanced_open = !this.data.office_advanced_open;
                        cx.notify();
                    })),
            ),
        )
        .children(adv_open.then(|| {
            surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .gap(px(14.0))
                        .child(
                            Switch::new("off-sw-online")
                                .small()
                                .checked(online)
                                .label("C2R Online")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.office_online_repair = *v;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("off-sw-hw")
                                .small()
                                .checked(hw_off)
                                .label("Disable GPU")
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.office_disable_hw_accel = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.0))
                                .child(
                                    Button::new("off-c2r")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("C2R Repair")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RunClickToRunRepair {
                                                    online: this.data.office_online_repair,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("off-c2r-svc")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("C2R Service")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RepairClickToRunService,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("off-hw-go")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Apply GPU")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::SetOfficeHardwareAccel {
                                                    disable: this.data.office_disable_hw_accel,
                                                },
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("off-close")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Close All")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::CloseOfficeProcesses,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                        .child(
                            Button::new("off-scrub")
                                .xsmall()
                                .danger()
                                .disabled(busy)
                                .icon(Lucide::Trash)
                                .label("Scrub")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ScrubOfficeSuite, w, cx);
                                })),
                        ),
                )
        }))
        .into_any_element()
}

/// Wizard #4: Relocate Store / New Default PST / Backup Store
/// Defaults Target Folder to `D:\Outlook Files` with off-thread Browse folder picker.
fn render_pst_wizard(
    view: &mut ToolyWorkbench,
    source_path: Option<String>,
    registry_path: Option<String>,
    display_name: String,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let step = view.data.pst_wizard_step;
    let action = view.data.pst_wizard_action;
    let folder = view.inputs.pst_dest_dir.read(cx).value().to_string();
    let fname = view.inputs.pst_filename.read(cx).value().to_string();
    let clean_dir = folder.trim().trim_end_matches(['\\', '/']).to_string();
    let clean_file = if fname.trim().is_empty() {
        crate::state::DEFAULT_PST_FILENAME.to_string()
    } else if fname.trim().to_ascii_lowercase().ends_with(".pst") {
        fname.trim().to_string()
    } else {
        format!("{}.pst", fname.trim())
    };
    let resolved_target = match action {
        PstWizardAction::NewDefaultPst => format!("{clean_dir}\\{clean_file}"),
        PstWizardAction::Relocate | PstWizardAction::Backup => clean_dir.clone(),
    };
    let needs_source = action != PstWizardAction::NewDefaultPst && source_path.is_none();

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(topic_breadcrumb(
            "Office & Mail",
            Lucide::FolderSymlink,
            true,
            cx,
        ))
        .child(wizard_stepper(
            "pst-wizard-stepper",
            ["Mode", "Folder", "Run"],
            step,
            cx,
            |this, idx, _, cx| {
                this.data.pst_wizard_step = idx;
                cx.notify();
            },
        ))
        .child(match step {
            0 => div()
                .flex()
                .gap(px(10.0))
                .child(
                    selectable_icon_tile(
                        "pst-m-reloc",
                        "Relocate Store",
                        Lucide::FolderSymlink,
                        color_primary(cx),
                        action == PstWizardAction::Relocate,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.pst_wizard_action = PstWizardAction::Relocate;
                        cx.notify();
                    })),
                )
                .child(
                    selectable_icon_tile(
                        "pst-m-new",
                        "New Default PST",
                        Lucide::Mail,
                        color_accent_indigo(cx),
                        action == PstWizardAction::NewDefaultPst,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.pst_wizard_action = PstWizardAction::NewDefaultPst;
                        cx.notify();
                    })),
                )
                .child(
                    selectable_icon_tile(
                        "pst-m-bak",
                        "Backup Store",
                        Lucide::HardDriveUpload,
                        color_success(cx),
                        action == PstWizardAction::Backup,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.pst_wizard_action = PstWizardAction::Backup;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            1 => {
                surface(cx)
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .child("Target Folder"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .child(Input::new(&view.inputs.pst_dest_dir).small()),
                                    )
                                    .child(
                                        Button::new("pst-folder-browse")
                                            .small()
                                            .secondary()
                                            .icon(Lucide::Folder)
                                            .label("Browse")
                                            .on_click(cx.listener(|this, _, w, cx| {
                                                this.pick_path_async(
                                                    PathPickerKind::Folder,
                                                    this.inputs.pst_dest_dir.clone(),
                                                    w,
                                                    cx,
                                                );
                                            })),
                                    ),
                            ),
                    )
                    .children((action == PstWizardAction::NewDefaultPst).then(|| {
                        labeled_input("PST Filename", &view.inputs.pst_filename, false, cx)
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .font_family(t.mono_font_family.clone())
                            .text_color(t.muted_foreground)
                            .child(resolved_target.clone())
                            .child(div().text_color(color_success(cx)).child("1.2x Guard")),
                    )
                    .into_any_element()
            }
            _ => surface(cx)
                .p(px(14.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .font_family(t.mono_font_family.clone())
                .text_xs()
                .child(display_name)
                .child(icon_sized(Lucide::ArrowRight, 14.0, t.muted_foreground))
                .child(div().flex_1().truncate().child(resolved_target.clone()))
                .child(div().text_color(color_success(cx)).child("SHA-256"))
                .into_any_element(),
        })
        .child(
            div()
                .pt(px(8.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("pst-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.pst_wizard_step = this.data.pst_wizard_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("pst-wiz-next")
                        .small()
                        .primary()
                        .label("Next")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.pst_wizard_step = (this.data.pst_wizard_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    Button::new("pst-wiz-start")
                        .small()
                        .primary()
                        .disabled(busy || clean_dir.is_empty() || needs_source)
                        .label("Start")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            let act = match action {
                                PstWizardAction::NewDefaultPst => {
                                    ToolyAction::RunNewDefaultPstPipeline {
                                        source_path: source_path.clone(),
                                        target_path: resolved_target.clone(),
                                    }
                                }
                                PstWizardAction::Relocate => {
                                    let Some(src) = source_path.clone() else {
                                        return;
                                    };
                                    ToolyAction::RelocateMapiStore {
                                        source_path: src,
                                        dest_dir: clean_dir.clone(),
                                        registry_path: registry_path.clone(),
                                    }
                                }
                                PstWizardAction::Backup => {
                                    let Some(src) = source_path.clone() else {
                                        return;
                                    };
                                    ToolyAction::BackupMapiStore {
                                        source_path: src,
                                        backup_dir: clean_dir.clone(),
                                    }
                                }
                            };
                            this.dispatch_action(act, w, cx);
                        }))
                }),
        )
}

fn office_app_tile(
    id: &'static str,
    label: &'static str,
    icon: Lucide,
    color: gpui_kit::Hsla,
    action: ToolyAction,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    surface(cx)
        .id(id)
        .flex_1()
        .p(px(14.0))
        .cursor_pointer()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .on_click(cx.listener(move |this, _, w, cx| {
            if !this.data.is_busy() {
                this.dispatch_action(action.clone(), w, cx);
            }
        }))
        .child(medallion(icon, color, MedallionSize::Lg, cx))
        .child(div().text_xs().font_semibold().child(label))
}

fn role_visual(role: PrinterRemediationRole, cx: &gpui_kit::App) -> (Lucide, gpui_kit::Hsla) {
    match role {
        PrinterRemediationRole::Server => (Lucide::Server, color_accent_indigo(cx)),
        PrinterRemediationRole::Client => (Lucide::Laptop, color_accent_cyan(cx)),
        PrinterRemediationRole::Both => (Lucide::Layers, color_primary(cx)),
    }
}

fn role_count_chip(
    icon: Lucide,
    count: usize,
    color: gpui_kit::Hsla,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    div()
        .px(px(7.0))
        .py(px(3.0))
        .rounded(px(6.0))
        .bg(cx.theme().background.opacity(0.6))
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .items_center()
        .gap(px(4.0))
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(color)
        .child(icon_sized(icon, 12.0, color))
        .child(format!("{count}"))
}

fn legend_dot(label: &str, value: &str, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .child(status_dot(color))
        .child(format!("{label} {value}"))
}
