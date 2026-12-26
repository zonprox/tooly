use crate::assets::Lucide;
use crate::state::{OfficeC2rActionTab, ToolyAction};
use crate::theme::{
    color_accent_indigo, color_danger, color_primary, color_success, color_warning, pill,
    status_dot, subtle_chip, surface, tint_bg, tint_border,
};
use crate::ui::components::{filter_chip, icon_sized, wizard_stepper};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use tooly_core::domains::{find_office_product, office_app_display_name};
use tooly_core::models::{
    OfficeArchitecture, OfficeC2rInventory, OfficeInstallConfig, OfficeProductFamily,
    OfficeUpdateChannel, OfficeValidationSeverity,
};

const GUIDED_FAMILIES: &[OfficeProductFamily] = &[
    OfficeProductFamily::Microsoft365,
    OfficeProductFamily::Office2024,
    OfficeProductFamily::Office2021,
    OfficeProductFamily::Office2019,
];

/// Curated practical editions shown in the guided wizard (hides niche SPLA / EduCloud / legacy 2016 SKUs).
const GUIDED_EDITION_IDS: &[&str] = &[
    // Microsoft 365
    "O365ProPlusRetail",
    "O365BusinessRetail",
    "O365HomePremRetail",
    // Office 2024
    "ProPlus2024Volume",
    "Standard2024Volume",
    "ProPlus2024Retail",
    "HomeBusiness2024Retail",
    "Home2024Retail",
    // Office 2021
    "ProPlus2021Volume",
    "Standard2021Volume",
    "ProPlus2021Retail",
    "HomeBusiness2021Retail",
    "HomeStudent2021Retail",
    // Office 2019
    "ProPlus2019Volume",
    "Standard2019Volume",
    "ProPlus2019Retail",
    "HomeBusiness2019Retail",
];

const GUIDED_LANGUAGES: &[(&str, &str)] = &[
    ("en-us", "English (US)"),
    ("vi-vn", "Vietnamese"),
    ("MatchOS", "Match OS"),
    ("ja-jp", "Japanese"),
    ("ko-kr", "Korean"),
    ("zh-cn", "Chinese (SC)"),
];

const RETAIL_CHANNELS: &[OfficeUpdateChannel] = &[
    OfficeUpdateChannel::Current,
    OfficeUpdateChannel::MonthlyEnterprise,
    OfficeUpdateChannel::SemiAnnual,
];

/// Internal/legacy components kept excluded automatically so the guided app checklist stays clean.
const HIDDEN_BLOAT_APPS: &[&str] = &["Groove", "Lync", "OutlookForWindows", "M365Companion"];

/// Pinned top strip for Office C2R mode: compact detected-Office summary + Install/Clean Uninstall toggle
/// + 3-step guided wizard stepper when installing.
pub fn render_office_c2r_top(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let active_tab = view.data.office_c2r_tab;
    let step = view.data.office_c2r_step.min(2);
    let inv = view.data.office_inventory.clone().unwrap_or_default();
    let detected = inv.is_any_office_installed();

    let status_col = if detected {
        color_success(cx)
    } else {
        t.muted_foreground
    };

    let status_text = format_inventory_line(&inv);

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Compact Detected Office + 2-Function Switcher Strip
        .child(
            surface(cx)
                .px(px(12.0))
                .py(px(8.0))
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
                        .flex_1()
                        .child(status_dot(status_col))
                        .child(div().text_xs().font_medium().truncate().child(status_text)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .flex_shrink_0()
                        .child(
                            Button::new("off-c2r-tab-install")
                                .xsmall()
                                .with_variant(if active_tab == OfficeC2rActionTab::Install {
                                    ButtonVariant::Primary
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .label("Install")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.office_c2r_tab = OfficeC2rActionTab::Install;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("off-c2r-tab-uninstall")
                                .xsmall()
                                .with_variant(if active_tab == OfficeC2rActionTab::CleanUninstall {
                                    ButtonVariant::Danger
                                } else {
                                    ButtonVariant::Ghost
                                })
                                .icon(Lucide::Trash)
                                .label("Clean Uninstall")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.office_c2r_tab = OfficeC2rActionTab::CleanUninstall;
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Pinned 3-Step Guided Wizard Stepper (Install mode only)
        .children((active_tab == OfficeC2rActionTab::Install).then(|| {
            wizard_stepper(
                "office-c2r-stepper",
                ["Edition", "Apps & Lang", "Install"],
                step,
                cx,
                |this, idx, _, cx| {
                    this.data.office_c2r_step = idx.min(2);
                    cx.notify();
                },
            )
        }))
}

/// Scrollable body for the active Office C2R step or Clean Uninstall panel.
pub fn render_office_c2r_body(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let inv = view.data.office_inventory.clone().unwrap_or_default();
    match view.data.office_c2r_tab {
        OfficeC2rActionTab::Install => match view.data.office_c2r_step.min(2) {
            0 => render_step_edition(view, &inv, cx).into_any_element(),
            1 => render_step_apps_and_lang(view, cx).into_any_element(),
            _ => render_step_review(view, &inv, cx).into_any_element(),
        },
        OfficeC2rActionTab::CleanUninstall => {
            render_clean_uninstall(view, &inv, cx).into_any_element()
        }
    }
}

/// Pinned bottom footer matching Bundle Wizard (`Back` / `Next` / `Install Office` or `Clean Uninstall`).
pub fn render_office_c2r_footer(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let inv = view.data.office_inventory.clone().unwrap_or_default();

    match view.data.office_c2r_tab {
        OfficeC2rActionTab::Install => {
            let step = view.data.office_c2r_step.min(2);
            let cfg = view.data.office_c2r_config.clone();
            let issues = view.services.office_c2r.validate_config(&cfg, &inv);
            let has_errors = issues
                .iter()
                .any(|i| i.severity == OfficeValidationSeverity::Error);

            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("off-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.office_c2r_step = this.data.office_c2r_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("off-wiz-next")
                        .small()
                        .primary()
                        .label("Next")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.office_c2r_step = (this.data.office_c2r_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    Button::new("off-wiz-install")
                        .small()
                        .primary()
                        .disabled(busy || has_errors)
                        .icon(Lucide::Package)
                        .label("Install Office")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.dispatch_action(ToolyAction::DeployOfficeC2r(cfg.clone()), w, cx);
                        }))
                })
                .into_any_element()
        }
        OfficeC2rActionTab::CleanUninstall => {
            let opts = view.data.office_c2r_uninstall.clone();
            let mode_note = if opts.force_scrub_only {
                "Direct Force Scrub"
            } else {
                "2-Stage ODT + Deep Clean"
            };

            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(mode_note),
                )
                .child(
                    Button::new("off-un-execute")
                        .small()
                        .danger()
                        .disabled(busy)
                        .icon(Lucide::Trash)
                        .label(if opts.force_scrub_only {
                            "Force Scrub Office"
                        } else {
                            "Clean Uninstall Office"
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.dispatch_action(
                                ToolyAction::CleanUninstallOffice(opts.clone()),
                                w,
                                cx,
                            );
                        })),
                )
                .into_any_element()
        }
    }
}

// ---- STEP 1: EDITION, ADD-ONS & ARCHITECTURE ----
fn render_step_edition(
    view: &mut ToolyWorkbench,
    inventory: &OfficeC2rInventory,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let cfg = view.data.office_c2r_config.clone();
    let selected_family = view.data.office_c2r_family;
    let pri = color_primary(cx);
    let ind = color_accent_indigo(cx);

    let editions: Vec<_> = GUIDED_EDITION_IDS
        .iter()
        .filter_map(|id| find_office_product(id))
        .filter(|p| p.family == selected_family)
        .collect();

    let primary_def = find_office_product(&cfg.primary_product_id);
    let has_visio = cfg
        .addon_product_ids
        .iter()
        .any(|id| id.to_ascii_lowercase().starts_with("visio"));
    let has_project = cfg
        .addon_product_ids
        .iter()
        .any(|id| id.to_ascii_lowercase().starts_with("project"));

    let arch_differs = inventory
        .architecture
        .is_some_and(|a| a != cfg.architecture);
    let show_retail_channels = primary_def.is_some_and(|p| p.required_channel.is_none());

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Suite Family + Curated Editions List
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
                                .text_xs()
                                .font_semibold()
                                .text_color(t.muted_foreground)
                                .child("VERSION"),
                        )
                        .child(div().flex().flex_wrap().gap(px(4.0)).children(
                            GUIDED_FAMILIES.iter().map(|&fam| {
                                filter_chip(
                                    format!("off-fam-{fam:?}"),
                                    fam.label(),
                                    selected_family == fam,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.data.office_c2r_family = fam;
                                        if let Some(first) = GUIDED_EDITION_IDS
                                            .iter()
                                            .filter_map(|id| find_office_product(id))
                                            .find(|p| p.family == fam)
                                        {
                                            select_primary_edition(
                                                &mut this.data.office_c2r_config,
                                                first.product_id,
                                            );
                                        }
                                        cx.notify();
                                    },
                                ))
                            }),
                        )),
                )
                .child(
                    div()
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .children(editions.into_iter().enumerate().map(|(i, prod)| {
                            let is_sel =
                                cfg.primary_product_id.eq_ignore_ascii_case(prod.product_id);
                            let pid = prod.product_id;
                            div()
                                .id(SharedString::from(format!("off-ed-{pid}")))
                                .px(px(12.0))
                                .py(px(8.0))
                                .cursor_pointer()
                                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                                .when(is_sel, |d| d.bg(tint_bg(pri, cx)))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    select_primary_edition(&mut this.data.office_c2r_config, pid);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .min_w_0()
                                        .child(if is_sel {
                                            icon_sized(Lucide::Check, 13.0, pri).into_any_element()
                                        } else {
                                            div().w(px(13.0)).into_any_element()
                                        })
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_medium()
                                                .truncate()
                                                .child(prod.display_name),
                                        ),
                                )
                                .child(if prod.is_volume {
                                    pill("Volume", tint_bg(ind, cx), ind).into_any_element()
                                } else {
                                    subtle_chip("Retail", cx).into_any_element()
                                })
                        })),
                ),
        )
        // Optional Add-ons (Visio / Project) + Architecture + Channel
        .child(
            surface(cx)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child("Add-ons (auto-matched)"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    filter_chip("off-addon-visio", "+ Visio Pro", has_visio, cx)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            toggle_matched_addon(
                                                &mut this.data.office_c2r_config,
                                                true,
                                            );
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    filter_chip(
                                        "off-addon-project",
                                        "+ Project Pro",
                                        has_project,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            toggle_matched_addon(
                                                &mut this.data.office_c2r_config,
                                                false,
                                            );
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child("Architecture"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    filter_chip(
                                        "off-arch-64",
                                        "64-bit",
                                        cfg.architecture == OfficeArchitecture::X64,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.data.office_c2r_config.architecture =
                                                OfficeArchitecture::X64;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    filter_chip(
                                        "off-arch-32",
                                        "32-bit",
                                        cfg.architecture == OfficeArchitecture::X86,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.data.office_c2r_config.architecture =
                                                OfficeArchitecture::X86;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .children((arch_differs || cfg.migrate_arch).then(|| {
                                    Switch::new("off-sw-migrate-arch")
                                        .small()
                                        .checked(cfg.migrate_arch)
                                        .label("Migrate")
                                        .on_change(cx.listener(|this, v, _, cx| {
                                            this.data.office_c2r_config.migrate_arch = *v;
                                            cx.notify();
                                        }))
                                })),
                        ),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.muted_foreground)
                                .child("Update Channel"),
                        )
                        .child(if show_retail_channels {
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(5.0))
                                .children(RETAIL_CHANNELS.iter().map(|&ch| {
                                    let lbl = match ch {
                                        OfficeUpdateChannel::Current => "Current",
                                        OfficeUpdateChannel::MonthlyEnterprise => "Monthly",
                                        OfficeUpdateChannel::SemiAnnual => "Semi-Annual",
                                        _ => ch.display_name(),
                                    };
                                    filter_chip(
                                        format!("off-ch-{ch:?}"),
                                        lbl,
                                        cfg.channel == ch,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.data.office_c2r_config.channel = ch;
                                            cx.notify();
                                        },
                                    ))
                                }))
                                .into_any_element()
                        } else {
                            subtle_chip(format!("{} (Auto)", cfg.channel.channel_id()), cx)
                                .into_any_element()
                        }),
                ),
        )
}

// ---- STEP 2: APPS & LANGUAGE ----
fn render_step_apps_and_lang(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let cfg = view.data.office_c2r_config.clone();

    let visible_apps: Vec<&'static str> = find_office_product(&cfg.primary_product_id)
        .map(|p| {
            p.included_apps
                .iter()
                .copied()
                .filter(|app| {
                    !HIDDEN_BLOAT_APPS
                        .iter()
                        .any(|b| b.eq_ignore_ascii_case(app))
                })
                .collect()
        })
        .unwrap_or_default();

    let selected_count = visible_apps
        .iter()
        .filter(|app| {
            !cfg.excluded_apps
                .iter()
                .any(|ex| ex.eq_ignore_ascii_case(app))
        })
        .count();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Applications Selection Card
        .child(
            surface(cx)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(t.muted_foreground)
                                .child(format!(
                                    "APPLICATIONS ({selected_count}/{})",
                                    visible_apps.len()
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    Button::new("off-preset-core")
                                        .xsmall()
                                        .secondary()
                                        .label("Core (W/E/P)")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            apply_visible_app_preset(
                                                &mut this.data.office_c2r_config,
                                                &["Word", "Excel", "PowerPoint"],
                                            );
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("off-preset-std")
                                        .xsmall()
                                        .secondary()
                                        .label("+ Outlook")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            apply_visible_app_preset(
                                                &mut this.data.office_c2r_config,
                                                &[
                                                    "Word",
                                                    "Excel",
                                                    "PowerPoint",
                                                    "Outlook",
                                                    "OneNote",
                                                ],
                                            );
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("off-preset-all")
                                        .xsmall()
                                        .secondary()
                                        .label("All")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            apply_all_visible_apps(
                                                &mut this.data.office_c2r_config,
                                            );
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(div().flex().flex_wrap().gap(px(10.0)).children(
                    visible_apps.into_iter().map(|app_id| {
                        let included = !cfg
                            .excluded_apps
                            .iter()
                            .any(|ex| ex.eq_ignore_ascii_case(app_id));
                        Checkbox::new(SharedString::from(format!("off-app-{app_id}")))
                            .checked(included)
                            .label(office_app_display_name(app_id))
                            .on_click(cx.listener(move |this, val, _, cx| {
                                let ex = &mut this.data.office_c2r_config.excluded_apps;
                                ex.retain(|x| !x.eq_ignore_ascii_case(app_id));
                                if !*val {
                                    ex.push(app_id.to_string());
                                }
                                cx.notify();
                            }))
                    }),
                )),
        )
        // Language Selection Card
        .child(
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
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(t.muted_foreground)
                                .child("LANGUAGE"),
                        )
                        .child(subtle_chip(
                            format!(
                                "Primary: {}",
                                cfg.languages.first().map(String::as_str).unwrap_or("en-us")
                            ),
                            cx,
                        )),
                )
                .child(div().flex().flex_wrap().gap(px(6.0)).children(
                    GUIDED_LANGUAGES.iter().map(|&(code, label)| {
                        let active = cfg.languages.iter().any(|l| l.eq_ignore_ascii_case(code));
                        filter_chip(format!("off-lang-{code}"), label, active, cx).on_click(
                            cx.listener(move |this, _, _, cx| {
                                toggle_language(&mut this.data.office_c2r_config.languages, code);
                                cx.notify();
                            }),
                        )
                    }),
                )),
        )
}

// ---- STEP 3: REVIEW & INSTALL ----
fn render_step_review(
    view: &mut ToolyWorkbench,
    inventory: &OfficeC2rInventory,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let cfg = view.data.office_c2r_config.clone();
    let issues = view.services.office_c2r.validate_config(&cfg, inventory);

    let edition_name = find_office_product(&cfg.primary_product_id)
        .map(|p| p.display_name.to_string())
        .unwrap_or_else(|| cfg.primary_product_id.clone());

    let selected_apps: Vec<&'static str> = find_office_product(&cfg.primary_product_id)
        .map(|p| {
            p.included_apps
                .iter()
                .copied()
                .filter(|app| {
                    !cfg.excluded_apps
                        .iter()
                        .any(|ex| ex.eq_ignore_ascii_case(app))
                })
                .collect()
        })
        .unwrap_or_default();

    let addon_labels: Vec<String> = cfg
        .addon_product_ids
        .iter()
        .map(|id| {
            find_office_product(id)
                .map(|p| p.display_name.to_string())
                .unwrap_or_else(|| id.clone())
        })
        .collect();

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Validation / Coexistence Banners
        .children((!issues.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .children(issues.iter().map(|iss| {
                    let col = match iss.severity {
                        OfficeValidationSeverity::Error => color_danger(cx),
                        OfficeValidationSeverity::Warning => color_warning(cx),
                    };
                    div()
                        .px(px(10.0))
                        .py(px(8.0))
                        .rounded(px(8.0))
                        .border_1()
                        .border_color(tint_border(col, cx))
                        .bg(tint_bg(col, cx))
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
                                .text_xs()
                                .text_color(col)
                                .child(icon_sized(Lucide::ShieldAlert, 13.0, col))
                                .child(iss.message.clone()),
                        )
                        .children(inventory.is_any_office_installed().then(|| {
                            Button::new("off-warn-go-uninstall")
                                .xsmall()
                                .secondary()
                                .label("Clean Uninstall")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.office_c2r_tab = OfficeC2rActionTab::CleanUninstall;
                                    cx.notify();
                                }))
                        }))
                }))
        }))
        // Review Summary Card
        .child(
            surface(cx)
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(t.muted_foreground)
                        .child("READY TO INSTALL"),
                )
                .child(div().text_sm().font_semibold().child(edition_name))
                .children((!addon_labels.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(addon_labels.into_iter().map(|a| {
                            let ind = color_accent_indigo(cx);
                            pill(format!("+ {a}"), tint_bg(ind, cx), ind)
                        }))
                }))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .child(subtle_chip(cfg.architecture.display_name(), cx))
                        .child(subtle_chip(cfg.channel.display_name(), cx))
                        .child(subtle_chip(cfg.languages.join(", "), cx)),
                )
                .child(
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .flex_wrap()
                        .gap(px(5.0))
                        .children(
                            selected_apps
                                .into_iter()
                                .map(|app| subtle_chip(office_app_display_name(app), cx)),
                        ),
                ),
        )
        // Essential Switches (only 3 meaningful toggles)
        .child(
            surface(cx)
                .p(px(12.0))
                .flex()
                .flex_wrap()
                .gap(px(14.0))
                .child(
                    Switch::new("off-sw-ui")
                        .small()
                        .checked(!cfg.silent_display)
                        .label("Show Setup Window")
                        .on_change(cx.listener(|this, v, _, cx| {
                            this.data.office_c2r_config.silent_display = !*v;
                            cx.notify();
                        })),
                )
                .child(
                    Switch::new("off-sw-rm-msi")
                        .small()
                        .checked(cfg.remove_msi)
                        .label("Remove Legacy MSI")
                        .on_change(cx.listener(|this, v, _, cx| {
                            this.data.office_c2r_config.remove_msi = *v;
                            cx.notify();
                        })),
                )
                .child(
                    Switch::new("off-sw-sc")
                        .small()
                        .checked(cfg.create_shortcuts)
                        .label("Desktop Shortcuts")
                        .on_change(cx.listener(|this, v, _, cx| {
                            this.data.office_c2r_config.create_shortcuts = *v;
                            cx.notify();
                        })),
                ),
        )
}

// ---- CLEAN UNINSTALL VIEW ----
fn render_clean_uninstall(
    view: &mut ToolyWorkbench,
    inv: &OfficeC2rInventory,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let opts = view.data.office_c2r_uninstall.clone();
    let pri_col = color_primary(cx);
    let warn_col = color_warning(cx);
    let ok_col = color_success(cx);

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Uninstall Mode (2 Clean Choices)
        .child(
            surface(cx)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .font_semibold()
                        .text_color(t.muted_foreground)
                        .child("UNINSTALL MODE"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("off-un-mode-std")
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .border_color(if !opts.force_scrub_only {
                                    pri_col
                                } else {
                                    t.border
                                })
                                .bg(if !opts.force_scrub_only {
                                    tint_bg(pri_col, cx)
                                } else {
                                    t.background.opacity(0.45)
                                })
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.office_c2r_uninstall.force_scrub_only = false;
                                    this.data.office_c2r_uninstall.remove_msi = true;
                                    this.data
                                        .office_c2r_uninstall
                                        .reset_identity_and_user_settings = true;
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .child("Standard Clean (Recommended)"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("Official ODT uninstall (C2R + MSI), then sweeps leftover services, tasks, registry, and folders."),
                                ),
                        )
                        .child(
                            div()
                                .id("off-un-mode-force")
                                .flex_1()
                                .p(px(10.0))
                                .rounded(px(8.0))
                                .cursor_pointer()
                                .border_1()
                                .border_color(if opts.force_scrub_only {
                                    warn_col
                                } else {
                                    t.border
                                })
                                .bg(if opts.force_scrub_only {
                                    tint_bg(warn_col, cx)
                                } else {
                                    t.background.opacity(0.45)
                                })
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.office_c2r_uninstall.force_scrub_only = true;
                                    this.data
                                        .office_c2r_uninstall
                                        .reset_identity_and_user_settings = true;
                                    cx.notify();
                                }))
                                .child(div().text_xs().font_semibold().child("Force Scrub"))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.muted_foreground)
                                        .child("Use when Office setup is corrupted or hangs during normal uninstall."),
                                ),
                        ),
                ),
        )
        // 2 Essential User Checkboxes
        .child(
            surface(cx)
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(9.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .text_color(t.muted_foreground)
                                .child("OPTIONS"),
                        )
                        .children((!inv.store_appx_packages.is_empty()).then(|| {
                            pill(
                                format!("{} Store AppX found", inv.store_appx_packages.len()),
                                tint_bg(warn_col, cx),
                                warn_col,
                            )
                        })),
                )
                .child(
                    Checkbox::new("off-un-chk-appx")
                        .checked(opts.remove_store_appx)
                        .label("Also remove Microsoft Store Office (Microsoft.Office.Desktop)")
                        .on_click(cx.listener(|this, val, _, cx| {
                            this.data.office_c2r_uninstall.remove_store_appx = *val;
                            cx.notify();
                        })),
                )
                .child(
                    Checkbox::new("off-un-chk-lic")
                        .checked(opts.clear_activation_licenses)
                        .label("Also clear Office activation & licenses (Windows license stays safe)")
                        .on_click(cx.listener(|this, val, _, cx| {
                            this.data.office_c2r_uninstall.clear_activation_licenses = *val;
                            cx.notify();
                        })),
                ),
        )
        // Safety Guarantee Banner
        .child(
            div()
                .px(px(10.0))
                .py(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(tint_border(ok_col, cx))
                .bg(tint_bg(ok_col, cx))
                .flex()
                .items_center()
                .gap(px(8.0))
                .text_xs()
                .text_color(ok_col)
                .child(icon_sized(Lucide::ShieldCheck, 14.0, ok_col))
                .child(
                    "Personal documents and Outlook .pst / .ost files are never touched. Registry keys are backed up automatically before deletion.",
                ),
        )
}

fn format_inventory_line(inv: &OfficeC2rInventory) -> String {
    if !inv.installed_products.is_empty() {
        let mut parts = vec![inv.installed_products.join(", ")];
        if let Some(v) = &inv.version {
            parts.push(format!("v{v}"));
        }
        if let Some(a) = inv.architecture {
            parts.push(a.platform_tag().to_string());
        }
        if let Some(c) = inv.channel {
            parts.push(c.channel_id().to_string());
        }
        parts.join(" | ")
    } else if !inv.msi_products.is_empty() {
        format!("Legacy MSI: {}", inv.msi_products.join(", "))
    } else if !inv.store_appx_packages.is_empty() {
        "Microsoft Store Office stub detected".to_string()
    } else if inv.click_to_run_present {
        "Click-to-Run runtime present".to_string()
    } else {
        "No Microsoft Office installed".to_string()
    }
}

fn select_primary_edition(cfg: &mut OfficeInstallConfig, product_id: &str) {
    cfg.primary_product_id = product_id.to_string();
    if let Some(prod) = find_office_product(product_id) {
        if let Some(req) = prod.required_channel {
            cfg.channel = req;
        } else if !prod.is_volume && cfg.channel.is_perpetual() {
            cfg.channel = OfficeUpdateChannel::Current;
        }
        // Keep internal bloat apps excluded automatically
        for &bloat in HIDDEN_BLOAT_APPS {
            if !cfg
                .excluded_apps
                .iter()
                .any(|x| x.eq_ignore_ascii_case(bloat))
            {
                cfg.excluded_apps.push(bloat.to_string());
            }
        }
    }
    // Keep any enabled Visio / Project addon aligned with the new edition's family & license type
    let had_visio = cfg
        .addon_product_ids
        .iter()
        .any(|id| id.to_ascii_lowercase().starts_with("visio"));
    let had_project = cfg
        .addon_product_ids
        .iter()
        .any(|id| id.to_ascii_lowercase().starts_with("project"));
    cfg.addon_product_ids.clear();
    if had_visio {
        cfg.addon_product_ids
            .push(matching_addon_id(&cfg.primary_product_id, true).to_string());
    }
    if had_project {
        cfg.addon_product_ids
            .push(matching_addon_id(&cfg.primary_product_id, false).to_string());
    }
}

fn toggle_matched_addon(cfg: &mut OfficeInstallConfig, is_visio: bool) {
    let prefix = if is_visio { "visio" } else { "project" };
    let exists = cfg
        .addon_product_ids
        .iter()
        .any(|id| id.to_ascii_lowercase().starts_with(prefix));
    cfg.addon_product_ids
        .retain(|id| !id.to_ascii_lowercase().starts_with(prefix));
    if !exists {
        cfg.addon_product_ids
            .push(matching_addon_id(&cfg.primary_product_id, is_visio).to_string());
    }
}

fn matching_addon_id(primary_product_id: &str, is_visio: bool) -> &'static str {
    let Some(prod) = find_office_product(primary_product_id) else {
        return if is_visio {
            "VisioPro2024Retail"
        } else {
            "ProjectPro2024Retail"
        };
    };
    match (prod.family, prod.is_volume, is_visio) {
        (OfficeProductFamily::Office2024, true, true) => "VisioPro2024Volume",
        (OfficeProductFamily::Office2024, true, false) => "ProjectPro2024Volume",
        (OfficeProductFamily::Office2021, true, true) => "VisioPro2021Volume",
        (OfficeProductFamily::Office2021, true, false) => "ProjectPro2021Volume",
        (OfficeProductFamily::Office2019, true, true) => "VisioPro2019Volume",
        (OfficeProductFamily::Office2019, true, false) => "ProjectPro2019Volume",
        (OfficeProductFamily::Office2021, false, true) => "VisioPro2021Retail",
        (OfficeProductFamily::Office2021, false, false) => "ProjectPro2021Retail",
        (OfficeProductFamily::Office2019, false, true) => "VisioPro2019Retail",
        (OfficeProductFamily::Office2019, false, false) => "ProjectPro2019Retail",
        (_, _, true) => "VisioPro2024Retail",
        (_, _, false) => "ProjectPro2024Retail",
    }
}

fn toggle_language(langs: &mut Vec<String>, code: &str) {
    if let Some(pos) = langs.iter().position(|l| l.eq_ignore_ascii_case(code)) {
        if langs.len() > 1 {
            langs.remove(pos);
        }
    } else {
        langs.push(code.to_string());
    }
}

fn apply_visible_app_preset(cfg: &mut OfficeInstallConfig, keep: &[&str]) {
    let Some(def) = find_office_product(&cfg.primary_product_id) else {
        return;
    };
    cfg.excluded_apps = def
        .included_apps
        .iter()
        .filter(|app| !keep.iter().any(|k| k.eq_ignore_ascii_case(app)))
        .map(|s| (*s).to_string())
        .collect();
}

fn apply_all_visible_apps(cfg: &mut OfficeInstallConfig) {
    let Some(def) = find_office_product(&cfg.primary_product_id) else {
        cfg.excluded_apps.clear();
        return;
    };
    cfg.excluded_apps = def
        .included_apps
        .iter()
        .filter(|app| {
            HIDDEN_BLOAT_APPS
                .iter()
                .any(|b| b.eq_ignore_ascii_case(app))
        })
        .map(|s| (*s).to_string())
        .collect();
}
