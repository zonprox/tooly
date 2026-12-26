use crate::assets::Lucide;
use crate::state::{AppsMode, AppsStatusFilter, ToolyAction};
use crate::theme::{
    color_accent_cyan, color_accent_indigo, color_accent_rose, color_primary, color_success,
    color_warning, status_dot, subtle_chip, surface,
};
use crate::ui::components::{
    MedallionSize, app_state_button, filter_chip, medallion, selectable_icon_tile, version_chips,
    wizard_stepper,
};
use crate::ui::pages::office_c2r::{
    render_office_c2r_body, render_office_c2r_footer, render_office_c2r_top,
};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use std::collections::HashMap;
use tooly_core::models::{AppCatalogItem, AppVersionState};

#[derive(Clone)]
struct UnifiedAppRow {
    id: String,
    name: String,
    current: Option<String>,
    latest: Option<String>,
    state: AppVersionState,
    icon: Lucide,
    color: gpui_kit::Hsla,
    is_vcredist: bool,
    is_bundle: bool,
    uninstallable: bool,
}

pub fn render_apps(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let mode = view.data.apps_mode;
    let step = view.data.apps_wizard_step;
    let status_filter = view.data.apps_status_filter;
    let query = view
        .inputs
        .pkg_search
        .read(cx)
        .value()
        .to_string()
        .to_ascii_lowercase();

    let bundle_rows = build_bundle_rows(view, cx);
    let winget_rows = build_winget_rows(view, cx);
    let winget_upgrade_count = winget_rows
        .iter()
        .filter(|r| r.state == AppVersionState::UpdateAvailable)
        .count();

    let active_source = match mode {
        AppsMode::BundleWizard => &bundle_rows,
        AppsMode::WingetCatalog | AppsMode::OfficeC2r => &winget_rows,
    };

    let n_up = active_source
        .iter()
        .filter(|r| r.state == AppVersionState::UpdateAvailable)
        .count();
    let n_in = active_source
        .iter()
        .filter(|r| r.state == AppVersionState::NotInstalled)
        .count();
    let n_ok = active_source
        .iter()
        .filter(|r| r.state == AppVersionState::UpToDate)
        .count();
    let n_all = active_source.len();
    let n_pend = n_up + n_in;

    let mut filtered: Vec<UnifiedAppRow> = active_source
        .iter()
        .filter(|r| match status_filter {
            AppsStatusFilter::All => true,
            AppsStatusFilter::Pending => r.state != AppVersionState::UpToDate,
            AppsStatusFilter::Upgrade => r.state == AppVersionState::UpdateAvailable,
            AppsStatusFilter::Install => r.state == AppVersionState::NotInstalled,
            AppsStatusFilter::Installed => r.state == AppVersionState::UpToDate,
        })
        .filter(|r| {
            query.is_empty()
                || r.name.to_ascii_lowercase().contains(&query)
                || r.id.to_ascii_lowercase().contains(&query)
                || r.current
                    .as_deref()
                    .is_some_and(|v| v.to_ascii_lowercase().contains(&query))
                || r.latest
                    .as_deref()
                    .is_some_and(|v| v.to_ascii_lowercase().contains(&query))
        })
        .cloned()
        .collect();

    // Actionable-first priority sort: Upgrade (0) -> Install (1) -> Installed at bottom (2)
    filtered.sort_by(|a, b| {
        a.state
            .sort_rank()
            .cmp(&b.state.sort_rank())
            .then_with(|| b.is_vcredist.cmp(&a.is_vcredist))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
    });

    let actionable_bundle_ids: Vec<String> = bundle_rows
        .iter()
        .filter(|r| {
            view.data.selected_bundle_ids.contains(&r.id) && r.state != AppVersionState::UpToDate
        })
        .map(|r| r.id.clone())
        .collect();
    let upgrade_bundle_ids: Vec<String> = bundle_rows
        .iter()
        .filter(|r| {
            view.data.selected_bundle_ids.contains(&r.id)
                && r.state == AppVersionState::UpdateAvailable
        })
        .map(|r| r.id.clone())
        .collect();
    let pend_bundle_count = actionable_bundle_ids.len();

    let show_filter_bar =
        mode == AppsMode::WingetCatalog || (mode == AppsMode::BundleWizard && step == 0);

    div()
        .w_full()
        .max_w(px(680.0))
        .mx_auto()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Pinned Header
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
                        .gap(px(8.0))
                        .child(medallion(
                            Lucide::Package,
                            color_primary(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(div().text_sm().font_semibold().child("Apps")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .children((mode == AppsMode::WingetCatalog).then(|| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    Button::new("apps-wg-repair")
                                        .xsmall()
                                        .ghost()
                                        .disabled(busy)
                                        .label("Repair")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::WingetRepairSources,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("apps-wg-upall")
                                        .xsmall()
                                        .primary()
                                        .disabled(busy || winget_upgrade_count == 0)
                                        .label(format!("Upgrade All ({winget_upgrade_count})"))
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::WingetUpgradeAll,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                        }))
                        .child(
                            Button::new("apps-refresh")
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .icon(Lucide::RefreshCw)
                                .on_click(cx.listener(move |this, _, w, cx| match mode {
                                    AppsMode::BundleWizard => this.dispatch_action(
                                        ToolyAction::RefreshCatalogVersions,
                                        w,
                                        cx,
                                    ),
                                    AppsMode::WingetCatalog => this.dispatch_action(
                                        ToolyAction::WingetLoadInstalled,
                                        w,
                                        cx,
                                    ),
                                    AppsMode::OfficeC2r => this.dispatch_action(
                                        ToolyAction::RefreshOfficeInventory,
                                        w,
                                        cx,
                                    ),
                                })),
                        )
                        .child(
                            surface(cx)
                                .p(px(3.0))
                                .rounded(px(8.0))
                                .flex()
                                .gap(px(2.0))
                                .child(
                                    Button::new("apps-mode-bundle")
                                        .xsmall()
                                        .with_variant(if mode == AppsMode::BundleWizard {
                                            gpui_kit::component::button::ButtonVariant::Primary
                                        } else {
                                            gpui_kit::component::button::ButtonVariant::Ghost
                                        })
                                        .label("Bundle")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.apps_mode = AppsMode::BundleWizard;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("apps-mode-winget")
                                        .xsmall()
                                        .with_variant(if mode == AppsMode::WingetCatalog {
                                            gpui_kit::component::button::ButtonVariant::Primary
                                        } else {
                                            gpui_kit::component::button::ButtonVariant::Ghost
                                        })
                                        .label(format!("Winget ({winget_upgrade_count})"))
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.data.apps_mode = AppsMode::WingetCatalog;
                                            if this.data.winget_installed.is_empty() {
                                                this.dispatch_action(
                                                    ToolyAction::WingetLoadInstalled,
                                                    w,
                                                    cx,
                                                );
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("apps-mode-office-c2r")
                                        .xsmall()
                                        .with_variant(if mode == AppsMode::OfficeC2r {
                                            gpui_kit::component::button::ButtonVariant::Primary
                                        } else {
                                            gpui_kit::component::button::ButtonVariant::Ghost
                                        })
                                        .label("Office C2R")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.apps_mode = AppsMode::OfficeC2r;
                                            cx.notify();
                                        })),
                                ),
                        ),
                ),
        )
        // Pinned Stepper (Bundle Mode) or Guided Office C2R Top Strip + Stepper
        .children((mode == AppsMode::BundleWizard).then(|| {
            wizard_stepper(
                "apps-wizard-stepper",
                ["Apps", "Defaults", "Deploy"],
                step,
                cx,
                |this, idx, _, cx| {
                    this.data.apps_wizard_step = idx;
                    cx.notify();
                },
            )
        }))
        .children((mode == AppsMode::OfficeC2r).then(|| render_office_c2r_top(view, cx)))
        // Pinned Smart Filter Chips + Search Bar
        .children(show_filter_bar.then(|| {
            let chip_specs = [
                (AppsStatusFilter::All, format!("All {n_all}")),
                (AppsStatusFilter::Pending, format!("Pending {n_pend}")),
                (AppsStatusFilter::Upgrade, format!("Upgrade {n_up}")),
                (AppsStatusFilter::Install, format!("Install {n_in}")),
                (AppsStatusFilter::Installed, format!("Installed {n_ok}")),
            ];
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(6.0))
                        .children(chip_specs.into_iter().map(|(flt, lbl)| {
                            filter_chip(format!("apps-flt-{flt:?}"), lbl, status_filter == flt, cx)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.data.apps_status_filter = flt;
                                    cx.notify();
                                }))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.pkg_search).small()),
                        )
                        .children((mode == AppsMode::WingetCatalog).then(|| {
                            Button::new("apps-wg-search")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .icon(Lucide::Search)
                                .label("Search")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let q = this.inputs.pkg_search.read(cx).value().to_string();
                                    this.dispatch_action(ToolyAction::WingetSearch(q), w, cx);
                                }))
                        })),
                )
        }))
        // Dedicated Scrollable Content Viewport
        .child(
            div()
                .id("apps-scroll-viewport")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .pr(px(4.0))
                .flex()
                .flex_col()
                .gap(px(14.0))
                .child(if mode == AppsMode::OfficeC2r {
                    render_office_c2r_body(view, cx).into_any_element()
                } else if mode == AppsMode::BundleWizard && step == 1 {
                    let sc = view.data.create_shortcuts;
                    let ch = view.data.wizard_set_chrome;
                    let fx = view.data.wizard_set_foxit;
                    let ub = view.data.wizard_enforce_ublock;
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(
                            selectable_icon_tile(
                                "wiz-def-sc",
                                "Shortcuts",
                                Lucide::Monitor,
                                color_primary(cx),
                                sc,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.create_shortcuts = !this.data.create_shortcuts;
                                cx.notify();
                            })),
                        )
                        .child(
                            selectable_icon_tile(
                                "wiz-def-chrome",
                                "Chrome",
                                Lucide::Globe,
                                color_success(cx),
                                ch,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.wizard_set_chrome = !this.data.wizard_set_chrome;
                                cx.notify();
                            })),
                        )
                        .child(
                            selectable_icon_tile(
                                "wiz-def-foxit",
                                "Foxit PDF",
                                Lucide::FileText,
                                color_warning(cx),
                                fx,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.wizard_set_foxit = !this.data.wizard_set_foxit;
                                cx.notify();
                            })),
                        )
                        .child(
                            selectable_icon_tile(
                                "wiz-def-ublock",
                                "uBlock Lite",
                                Lucide::ShieldCheck,
                                color_accent_indigo(cx),
                                ub,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.data.wizard_enforce_ublock = !this.data.wizard_enforce_ublock;
                                cx.notify();
                            })),
                        )
                        .into_any_element()
                } else if mode == AppsMode::BundleWizard && step == 2 {
                    surface(cx)
                        .p(px(16.0))
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(
                            div()
                                .text_xs()
                                .font_semibold()
                                .child(if pend_bundle_count > 0 {
                                    format!("{pend_bundle_count} queued (VCRedist first)")
                                } else {
                                    "Up to date".into()
                                }),
                        )
                        .child(div().flex().flex_wrap().gap(px(6.0)).children(
                            actionable_bundle_ids.iter().map(|id| {
                                let label = view
                                    .services
                                    .packages
                                    .get_app(id)
                                    .map(|a| a.display_name.clone())
                                    .unwrap_or_else(|| id.clone());
                                subtle_chip(label, cx)
                            }),
                        ))
                        .into_any_element()
                } else {
                    render_grouped_app_list(
                        view,
                        &filtered,
                        mode == AppsMode::BundleWizard,
                        busy,
                        cx,
                    )
                    .into_any_element()
                }),
        )
        // Pinned Wizard Footer
        .children((mode == AppsMode::BundleWizard).then(|| {
            let deploy_ids = actionable_bundle_ids.clone();
            let deploy_upgrade_ids = upgrade_bundle_ids.clone();
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("apps-wiz-back")
                        .small()
                        .secondary()
                        .disabled(step == 0)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.apps_wizard_step =
                                this.data.apps_wizard_step.saturating_sub(1);
                            cx.notify();
                        })),
                )
                .child(if step < 2 {
                    Button::new("apps-wiz-next")
                        .small()
                        .primary()
                        .label(format!("Next ({pend_bundle_count})"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.apps_wizard_step = (this.data.apps_wizard_step + 1).min(2);
                            cx.notify();
                        }))
                } else {
                    Button::new("apps-wiz-deploy")
                        .small()
                        .primary()
                        .disabled(busy || deploy_ids.is_empty())
                        .label("Deploy")
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.dispatch_action(
                                ToolyAction::DeployNewPcBundle {
                                    app_ids: deploy_ids.clone(),
                                    upgrade_ids: deploy_upgrade_ids.clone(),
                                    create_shortcuts: this.data.create_shortcuts,
                                    set_chrome_default: this.data.wizard_set_chrome,
                                    set_foxit_default: this.data.wizard_set_foxit,
                                    enforce_ublock: this.data.wizard_enforce_ublock,
                                },
                                w,
                                cx,
                            );
                        }))
                })
        }))
        .children((mode == AppsMode::OfficeC2r).then(|| render_office_c2r_footer(view, cx)))
}

fn render_grouped_app_list(
    view: &ToolyWorkbench,
    rows: &[UnifiedAppRow],
    show_checkbox: bool,
    busy: bool,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    if rows.is_empty() {
        return div()
            .py(px(28.0))
            .text_center()
            .text_xs()
            .text_color(t.muted_foreground)
            .child("No matches")
            .into_any_element();
    }

    let sections = [
        (
            AppVersionState::UpdateAvailable,
            "UPGRADE",
            color_warning(cx),
        ),
        (AppVersionState::NotInstalled, "INSTALL", color_primary(cx)),
        (AppVersionState::UpToDate, "INSTALLED", color_success(cx)),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .children(sections.into_iter().filter_map(|(target_state, title, dot_col)| {
            let group_items: Vec<UnifiedAppRow> = rows
                .iter()
                .filter(|r| r.state == target_state)
                .cloned()
                .collect();
            if group_items.is_empty() {
                return None;
            }
            let is_done = target_state == AppVersionState::UpToDate;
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
                            .child(status_dot(dot_col))
                            .child(format!("{title} ({})", group_items.len())),
                    )
                    .child(
                        surface(cx)
                            .overflow_hidden()
                            .when(is_done, |d| d.opacity(0.76))
                            .flex()
                            .flex_col()
                            .children(group_items.into_iter().enumerate().map(|(i, row)| {
                                let id_chk = row.id.clone();
                                let id_act = row.id.clone();
                                let id_un = row.id.clone();
                                let checked = !is_done
                                    && view.data.selected_bundle_ids.contains(&row.id);
                                let is_bundle = row.is_bundle;
                                let row_state = row.state;

                                div()
                                    .px(px(12.0))
                                    .py(px(8.0))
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
                                            .children(show_checkbox.then(|| {
                                                Checkbox::new(SharedString::from(format!(
                                                    "app-chk-{id_chk}"
                                                )))
                                                .checked(checked)
                                                .disabled(is_done)
                                                .on_click(cx.listener(move |this, val, _, cx| {
                                                    if *val {
                                                        this.data
                                                            .selected_bundle_ids
                                                            .insert(id_chk.clone());
                                                    } else {
                                                        this.data
                                                            .selected_bundle_ids
                                                            .remove(&id_chk);
                                                    }
                                                    cx.notify();
                                                }))
                                            }))
                                            .child(medallion(
                                                row.icon,
                                                row.color,
                                                MedallionSize::Sm,
                                                cx,
                                            ))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .min_w_0()
                                                    .flex_1()
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .gap(px(6.0))
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .font_medium()
                                                                    .truncate()
                                                                    .child(row.name.clone()),
                                                            )
                                                            .children(row.is_vcredist.then(|| {
                                                                subtle_chip("1st", cx)
                                                            })),
                                                    )
                                                    .child(version_chips(
                                                        row.current.as_deref(),
                                                        row.latest.as_deref(),
                                                        row.state,
                                                        cx,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .flex_shrink_0()
                                            .children(row.uninstallable.then(|| {
                                                Button::new(SharedString::from(format!(
                                                    "app-un-{id_un}"
                                                )))
                                                .xsmall()
                                                .ghost()
                                                .disabled(busy)
                                                .icon(Lucide::Trash)
                                                .on_click(cx.listener(move |this, _, w, cx| {
                                                    this.dispatch_action(
                                                        ToolyAction::WingetUninstallPackage(
                                                            id_un.clone(),
                                                        ),
                                                        w,
                                                        cx,
                                                    );
                                                }))
                                            }))
                                            .child(app_state_button(
                                                format!("app-act-{id_act}"),
                                                row_state,
                                                busy,
                                                cx.listener(move |this, _, w, cx| {
                                                    let act = match (is_bundle, row_state) {
                                                        (true, AppVersionState::NotInstalled) => {
                                                            ToolyAction::InstallCatalogApp {
                                                                app_id: id_act.clone(),
                                                                create_shortcuts: this
                                                                    .data
                                                                    .create_shortcuts,
                                                            }
                                                        }
                                                        (true, AppVersionState::UpdateAvailable) => {
                                                            ToolyAction::UpgradeCatalogApp {
                                                                app_id: id_act.clone(),
                                                                create_shortcuts: this
                                                                    .data
                                                                    .create_shortcuts,
                                                            }
                                                        }
                                                        (false, AppVersionState::NotInstalled) => {
                                                            ToolyAction::WingetInstallPackage(
                                                                id_act.clone(),
                                                            )
                                                        }
                                                        (
                                                            false,
                                                            AppVersionState::UpdateAvailable,
                                                        ) => ToolyAction::WingetUpgradePackage(
                                                            id_act.clone(),
                                                        ),
                                                        (_, AppVersionState::UpToDate) => return,
                                                    };
                                                    this.dispatch_action(act, w, cx);
                                                }),
                                            )),
                                    )
                            })),
                    ),
            )
        }))
        .into_any_element()
}

fn build_bundle_rows(view: &ToolyWorkbench, cx: &gpui_kit::App) -> Vec<UnifiedAppRow> {
    view.services
        .packages
        .get_catalog()
        .iter()
        .map(|app| {
            let (current, latest, state) =
                if let Some(st) = view.data.catalog_status_for(&app.app_id) {
                    (
                        st.installed_version.clone(),
                        st.latest_version.clone(),
                        st.state,
                    )
                } else {
                    let cur = view.services.packages.detect_installed_version(
                        app,
                        &view.data.winget_installed,
                        &view.data.winget_updates,
                    );
                    let lat = app.winget_id.as_ref().and_then(|wid| {
                        view.data
                            .winget_updates
                            .iter()
                            .find(|u| u.id.eq_ignore_ascii_case(wid))
                            .map(|u| u.available_version.clone())
                    });
                    let st = match (&cur, &lat) {
                        (None, _) => AppVersionState::NotInstalled,
                        (Some(_), Some(_)) => AppVersionState::UpdateAvailable,
                        (Some(_), None) => AppVersionState::UpToDate,
                    };
                    let lat_final = lat.or_else(|| cur.clone());
                    (cur, lat_final, st)
                };

            let (icon, color) = catalog_icon_color(app, cx);
            UnifiedAppRow {
                id: app.app_id.clone(),
                name: app.display_name.clone(),
                current,
                latest,
                state,
                icon,
                color,
                is_vcredist: app.app_id.eq_ignore_ascii_case("VCRedistAIO"),
                is_bundle: true,
                uninstallable: false,
            }
        })
        .collect()
}

fn build_winget_rows(view: &ToolyWorkbench, cx: &gpui_kit::App) -> Vec<UnifiedAppRow> {
    let mut map: HashMap<String, UnifiedAppRow> = HashMap::new();

    for inst in &view.data.winget_installed {
        let key = inst.id.to_ascii_lowercase();
        let has_upd = inst.available_version.is_some();
        let state = if has_upd {
            AppVersionState::UpdateAvailable
        } else {
            AppVersionState::UpToDate
        };
        let (icon, color) = winget_icon_color(&inst.id, &inst.name, cx);
        map.insert(
            key,
            UnifiedAppRow {
                id: inst.id.clone(),
                name: inst.name.clone(),
                current: Some(inst.version.clone()),
                latest: inst
                    .available_version
                    .clone()
                    .or_else(|| Some(inst.version.clone())),
                state,
                icon,
                color,
                is_vcredist: false,
                is_bundle: false,
                uninstallable: true,
            },
        );
    }

    for upd in &view.data.winget_updates {
        let key = upd.id.to_ascii_lowercase();
        let (icon, color) = winget_icon_color(&upd.id, &upd.name, cx);
        map.insert(
            key,
            UnifiedAppRow {
                id: upd.id.clone(),
                name: upd.name.clone(),
                current: Some(upd.installed_version.clone()),
                latest: Some(upd.available_version.clone()),
                state: AppVersionState::UpdateAvailable,
                icon,
                color,
                is_vcredist: false,
                is_bundle: false,
                uninstallable: true,
            },
        );
    }

    for pkg in &view.data.winget_search_results {
        let key = pkg.id.to_ascii_lowercase();
        if let Some(existing) = map.get_mut(&key) {
            if !pkg.version.trim().is_empty() && existing.latest.is_none() {
                existing.latest = Some(pkg.version.clone());
            }
        } else {
            let (icon, color) = winget_icon_color(&pkg.id, &pkg.name, cx);
            map.insert(
                key,
                UnifiedAppRow {
                    id: pkg.id.clone(),
                    name: pkg.name.clone(),
                    current: None,
                    latest: (!pkg.version.trim().is_empty()).then(|| pkg.version.clone()),
                    state: AppVersionState::NotInstalled,
                    icon,
                    color,
                    is_vcredist: false,
                    is_bundle: false,
                    uninstallable: false,
                },
            );
        }
    }

    map.into_values().collect()
}

fn catalog_icon_color(app: &AppCatalogItem, cx: &gpui_kit::App) -> (Lucide, gpui_kit::Hsla) {
    match app.app_id.to_ascii_lowercase().as_str() {
        "vcredistaio" => (Lucide::Boxes, color_accent_indigo(cx)),
        "chrome" => (Lucide::Globe, color_primary(cx)),
        "foxitreader" => (Lucide::FileText, color_warning(cx)),
        "unikey" => (Lucide::Keyboard, color_accent_cyan(cx)),
        "winrar" => (Lucide::Archive, color_accent_rose(cx)),
        "ultraviewer" | "ultravnc" => (Lucide::Monitor, color_accent_cyan(cx)),
        "klitecodec" => (Lucide::Zap, color_warning(cx)),
        "zalo" => (Lucide::Mail, color_primary(cx)),
        "zoom" => (Lucide::Globe, color_accent_indigo(cx)),
        _ => (Lucide::Package, color_primary(cx)),
    }
}

fn winget_icon_color(id: &str, name: &str, cx: &gpui_kit::App) -> (Lucide, gpui_kit::Hsla) {
    let hay = format!("{} {}", id.to_ascii_lowercase(), name.to_ascii_lowercase());
    if hay.contains("chrome") || hay.contains("firefox") || hay.contains("edge") {
        (Lucide::Globe, color_primary(cx))
    } else if hay.contains("pdf") || hay.contains("foxit") || hay.contains("notepad") {
        (Lucide::FileText, color_warning(cx))
    } else if hay.contains("zip") || hay.contains("rar") {
        (Lucide::Archive, color_accent_rose(cx))
    } else if hay.contains("code") || hay.contains("git") || hay.contains("terminal") {
        (Lucide::Terminal, color_primary(cx))
    } else if hay.contains("wireguard") || hay.contains("vpn") || hay.contains("security") {
        (Lucide::ShieldCheck, color_success(cx))
    } else if hay.contains("powertoys") {
        (Lucide::WandSparkles, color_accent_indigo(cx))
    } else {
        (Lucide::Package, color_accent_cyan(cx))
    }
}
