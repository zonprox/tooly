use crate::state::{AppsSegment, InspectorTarget, PackagesFilter, ToolyAction};
use crate::theme::{card, color_amber, color_green, color_red, pill, subtle_chip};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use tooly_core::domains::apps::tuning::{
    DEFAULT_BROWSER_DEBLOAT_URL, DEFAULT_SOPHIA_URL, DEFAULT_WIN11_DEBLOAT_URL, DEFAULT_WINUTIL_URL,
};

pub fn render_apps(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let seg = view.data.apps_segment;
    let upd_count = view.data.winget_updates.len();
    let pkg_label = if upd_count > 0 {
        format!("Packages ({upd_count})")
    } else {
        "Packages".to_string()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    Button::new("apps-seg-pkg")
                        .small()
                        .with_variant(if seg == AppsSegment::Packages {
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Ghost
                        })
                        .label(pkg_label)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.apps_segment = AppsSegment::Packages;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("apps-seg-office")
                        .small()
                        .with_variant(if seg == AppsSegment::OfficeMail {
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Ghost
                        })
                        .label("Office & Mail")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.apps_segment = AppsSegment::OfficeMail;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("apps-seg-tuning")
                        .small()
                        .with_variant(if seg == AppsSegment::Tuning {
                            gpui_kit::component::button::ButtonVariant::Primary
                        } else {
                            gpui_kit::component::button::ButtonVariant::Ghost
                        })
                        .label("Tuning & Debloat")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.apps_segment = AppsSegment::Tuning;
                            cx.notify();
                        })),
                ),
        )
        .child(match seg {
            AppsSegment::Packages => render_packages(view, cx).into_any_element(),
            AppsSegment::OfficeMail => render_office_mail(view, cx).into_any_element(),
            AppsSegment::Tuning => render_tuning(view, cx).into_any_element(),
        })
}

fn render_packages(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let filter = view.data.packages_filter;
    let wg_status = view.data.winget_status.clone();
    let upd_count = view.data.winget_updates.len();
    let query = view
        .inputs
        .pkg_search
        .read(cx)
        .value()
        .to_string()
        .to_ascii_lowercase();

    let catalog = view.services.packages.get_catalog().to_vec();
    let selected_ids = view.data.selected_bundle_ids.clone();
    let create_shortcuts = view.data.create_shortcuts;

    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Unified Search + Filter + Winget Health Toolbar
        .child(
            card(cx)
                .flex()
                .flex_col()
                .gap(px(8.0))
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
                        .child(
                            Button::new("pkg-search-go")
                                .small()
                                .primary()
                                .disabled(busy)
                                .icon(IconName::Search)
                                .label("Search Winget")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let q = this.inputs.pkg_search.read(cx).value().to_string();
                                    this.data.packages_filter = PackagesFilter::Discover;
                                    this.dispatch_action(ToolyAction::WingetSearch(q), w, cx);
                                })),
                        )
                        .children(wg_status.as_ref().map(|st| {
                            pill(
                                if st.healthy {
                                    format!("Winget {}", st.version)
                                } else {
                                    "Winget Needs Repair".into()
                                },
                                if st.healthy {
                                    rgb(0x064E3B).into()
                                } else {
                                    rgb(0x78350F).into()
                                },
                                if st.healthy {
                                    rgb(0x4ADE80).into()
                                } else {
                                    rgb(0xFDE047).into()
                                },
                            )
                        }))
                        .child(
                            Button::new("pkg-wg-repair")
                                .xsmall()
                                .ghost()
                                .disabled(busy)
                                .label("Repair Sources")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::WingetRepairSources, w, cx);
                                })),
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
                                .gap(px(4.0))
                                .child(filter_btn(
                                    "Enterprise Bundle (10)",
                                    PackagesFilter::EnterpriseBundle,
                                    filter,
                                    cx,
                                ))
                                .child(filter_btn(
                                    &format!("Installed ({})", view.data.winget_installed.len()),
                                    PackagesFilter::Installed,
                                    filter,
                                    cx,
                                ))
                                .child(filter_btn(
                                    &format!("Updates ({upd_count})"),
                                    PackagesFilter::Updates,
                                    filter,
                                    cx,
                                ))
                                .child(filter_btn(
                                    &format!(
                                        "Discover ({})",
                                        view.data.winget_search_results.len()
                                    ),
                                    PackagesFilter::Discover,
                                    filter,
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .children((upd_count > 0).then(|| {
                                    Button::new("pkg-upgrade-all")
                                        .xsmall()
                                        .primary()
                                        .disabled(busy)
                                        .label("Upgrade All")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::WingetUpgradeAll,
                                                w,
                                                cx,
                                            );
                                        }))
                                }))
                                .child(
                                    Button::new("pkg-refresh")
                                        .xsmall()
                                        .ghost()
                                        .disabled(busy)
                                        .icon(IconName::RefreshCw)
                                        .label("Refresh")
                                        .on_click(cx.listener(
                                            move |this, _, w, cx| match filter {
                                                PackagesFilter::Installed => this.dispatch_action(
                                                    ToolyAction::WingetLoadInstalled,
                                                    w,
                                                    cx,
                                                ),
                                                PackagesFilter::Updates => this.dispatch_action(
                                                    ToolyAction::WingetCheckUpdates,
                                                    w,
                                                    cx,
                                                ),
                                                _ => this.dispatch_action(
                                                    ToolyAction::WingetRefreshStatus,
                                                    w,
                                                    cx,
                                                ),
                                            },
                                        )),
                                ),
                        ),
                ),
        )
        // Filtered List Content
        .child(match filter {
            PackagesFilter::EnterpriseBundle => {
                let filtered: Vec<_> = catalog
                    .into_iter()
                    .filter(|a| {
                        query.is_empty()
                            || a.display_name.to_ascii_lowercase().contains(&query)
                            || a.app_id.to_ascii_lowercase().contains(&query)
                    })
                    .collect();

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
                                        Button::new("pkg-batch-go")
                                            .small()
                                            .primary()
                                            .disabled(busy || selected_ids.is_empty())
                                            .label(format!(
                                                "Install Selected ({}) - VCRedist First",
                                                selected_ids.len()
                                            ))
                                            .on_click(cx.listener(|this, _, w, cx| {
                                                let ids: Vec<String> = this
                                                    .data
                                                    .selected_bundle_ids
                                                    .iter()
                                                    .cloned()
                                                    .collect();
                                                this.dispatch_action(
                                                    ToolyAction::InstallSelectedBundle {
                                                        app_ids: ids,
                                                        create_shortcuts: this
                                                            .data
                                                            .create_shortcuts,
                                                    },
                                                    w,
                                                    cx,
                                                );
                                            })),
                                    )
                                    .child(
                                        Button::new("pkg-sel-all")
                                            .xsmall()
                                            .ghost()
                                            .label("All")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                for a in this.services.packages.get_catalog() {
                                                    this.data
                                                        .selected_bundle_ids
                                                        .insert(a.app_id.clone());
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        Button::new("pkg-sel-none")
                                            .xsmall()
                                            .ghost()
                                            .label("None")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.data.selected_bundle_ids.clear();
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(
                                Switch::new("pkg-shortcuts")
                                    .small()
                                    .checked(create_shortcuts)
                                    .label("Desktop Shortcuts")
                                    .on_change(cx.listener(|this, checked, _, cx| {
                                        this.data.create_shortcuts = *checked;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .children(filtered.into_iter().map(|app| {
                        let checked = selected_ids.contains(&app.app_id);
                        let id_chk = app.app_id.clone();
                        let id_inst = app.app_id.clone();
                        let detected = view
                            .services
                            .packages
                            .resolve_installed_executable(&app)
                            .is_some();
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        Checkbox::new(SharedString::from(format!(
                                            "bundle-chk-{}",
                                            app.app_id
                                        )))
                                        .checked(checked)
                                        .on_click(
                                            cx.listener(move |this, val, _, cx| {
                                                if *val {
                                                    this.data
                                                        .selected_bundle_ids
                                                        .insert(id_chk.clone());
                                                } else {
                                                    this.data.selected_bundle_ids.remove(&id_chk);
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(div().text_sm().font_medium().child(app.display_name))
                                    .child(subtle_chip(
                                        app.winget_id
                                            .clone()
                                            .unwrap_or_else(|| format!("{:?}", app.install_mode)),
                                        cx,
                                    ))
                                    .children(detected.then(|| {
                                        pill("Detected", rgb(0x064E3B).into(), rgb(0x4ADE80).into())
                                    })),
                            )
                            .child(
                                Button::new(SharedString::from(format!(
                                    "bundle-inst-{}",
                                    app.app_id
                                )))
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Install")
                                .on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::InstallCatalogApp {
                                                app_id: id_inst.clone(),
                                                create_shortcuts: this.data.create_shortcuts,
                                            },
                                            w,
                                            cx,
                                        );
                                    },
                                )),
                            )
                    }))
                    .into_any_element()
            }
            PackagesFilter::Installed => {
                let rows: Vec<_> = view
                    .data
                    .winget_installed
                    .iter()
                    .filter(|a| {
                        query.is_empty()
                            || a.name.to_ascii_lowercase().contains(&query)
                            || a.id.to_ascii_lowercase().contains(&query)
                    })
                    .take(80)
                    .cloned()
                    .collect();

                card(cx)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows.into_iter().map(|app| {
                        let id_open = app.id.clone();
                        let name_open = app.name.clone();
                        let ver_open = app.version.clone();
                        let avail_open = app.available_version.clone();
                        div()
                            .id(SharedString::from(format!("wg-inst-{}", app.id)))
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.data.inspector = InspectorTarget::Package {
                                    id: id_open.clone(),
                                    name: name_open.clone(),
                                    version: ver_open.clone(),
                                    available: avail_open.clone(),
                                    installed: true,
                                };
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().font_medium().child(app.name))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.muted_foreground)
                                            .child(app.id),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(subtle_chip(app.version, cx))
                                    .children(app.available_version.map(|av| {
                                        pill(
                                            format!("-> {av}"),
                                            rgb(0x0C4A6E).into(),
                                            rgb(0x38BDF8).into(),
                                        )
                                    }))
                                    .child(IconName::ChevronRight),
                            )
                    }))
                    .into_any_element()
            }
            PackagesFilter::Updates => {
                let rows = view.data.winget_updates.clone();
                card(cx)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows.into_iter().map(|upd| {
                        let id_u = upd.id.clone();
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().font_medium().child(upd.name))
                                    .child(div().text_xs().text_color(t.muted_foreground).child(
                                        format!(
                                            "{} ({} -> {})",
                                            upd.id, upd.installed_version, upd.available_version
                                        ),
                                    )),
                            )
                            .child(
                                Button::new(SharedString::from(format!("wg-upd-{}", upd.id)))
                                    .xsmall()
                                    .primary()
                                    .disabled(busy)
                                    .label("Update")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::WingetUpgradePackage(id_u.clone()),
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                    }))
                    .into_any_element()
            }
            PackagesFilter::Discover => {
                let rows = view.data.winget_search_results.clone();
                card(cx)
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .children(rows.into_iter().map(|pkg| {
                        let id_i = pkg.id.clone();
                        div()
                            .px(px(8.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(t.background.opacity(0.45))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_sm().font_medium().child(pkg.name))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(t.muted_foreground)
                                            .child(format!("{} | {}", pkg.id, pkg.version)),
                                    ),
                            )
                            .child(
                                Button::new(SharedString::from(format!("wg-disc-inst-{}", pkg.id)))
                                    .xsmall()
                                    .primary()
                                    .disabled(busy)
                                    .label("Install")
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::WingetInstallPackage(id_i.clone()),
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                    }))
                    .into_any_element()
            }
        })
}

fn filter_btn(
    label: &str,
    target: PackagesFilter,
    active: PackagesFilter,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let mut btn = Button::new(SharedString::from(format!("pkg-flt-{label}")))
        .xsmall()
        .label(label.to_string());
    btn = if target == active {
        btn.secondary()
    } else {
        btn.ghost()
    };
    btn.on_click(cx.listener(move |this, _, w, cx| {
        this.data.packages_filter = target;
        if target == PackagesFilter::Installed && this.data.winget_installed.is_empty() {
            this.dispatch_action(ToolyAction::WingetLoadInstalled, w, cx);
        } else if target == PackagesFilter::Updates && this.data.winget_updates.is_empty() {
            this.dispatch_action(ToolyAction::WingetCheckUpdates, w, cx);
        }
        cx.notify();
    }))
}

fn render_office_mail(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let stores = view.data.mapi_stores.clone();
    let adv_open = view.data.office_advanced_open;
    let danger_open = view.data.office_danger_open;
    let online = view.data.office_online_repair;
    let hw_off = view.data.office_disable_hw_accel;

    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // 1. Office Smart Repairs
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
                        .child(div().text_sm().font_semibold().child("Microsoft Office Smart Repairs"))
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .child(
                                    Button::new("off-adv")
                                        .xsmall()
                                        .ghost()
                                        .label("Suite Options")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.office_advanced_open =
                                                !this.data.office_advanced_open;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("off-danger")
                                        .xsmall()
                                        .ghost()
                                        .label("Danger Zone")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.data.office_danger_open =
                                                !this.data.office_danger_open;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            Button::new("off-word")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Word Quick Repair")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::WordQuickRepair, w, cx);
                                })),
                        )
                        .child(
                            Button::new("off-excel")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Excel Quick Repair")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ExcelQuickRepair, w, cx);
                                })),
                        )
                        .child(
                            Button::new("off-ppt")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("PowerPoint Quick Repair")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::PowerPointQuickRepair, w, cx);
                                })),
                        )
                        .child(
                            Button::new("off-id")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Reset WAM Identity")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ResetOfficeIdentity, w, cx);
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
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .gap(px(12.0))
                                .child(
                                    Switch::new("off-online")
                                        .small()
                                        .checked(online)
                                        .label("Online C2R Repair (Full)")
                                        .on_change(cx.listener(|this, val, _, cx| {
                                            this.data.office_online_repair = *val;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Switch::new("off-hw")
                                        .small()
                                        .checked(hw_off)
                                        .label("Disable HW Acceleration")
                                        .on_change(cx.listener(|this, val, _, cx| {
                                            this.data.office_disable_hw_accel = *val;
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
                                    Button::new("off-c2r")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Run C2R Repair")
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
                                        .label("Repair C2R Service")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RepairClickToRunService,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("off-hw-apply")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Apply HW Accel")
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
                                        .label("Close All Office Apps")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::CloseOfficeProcesses,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                }))
                .children(danger_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(color_red().opacity(0.4))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(color_red())
                                .child("6-Phase Clean Office Scrubber: terminates 24 processes, disables services, scrubs tasks, registry & tokens."),
                        )
                        .child(
                            Button::new("off-scrub")
                                .xsmall()
                                .danger()
                                .disabled(busy)
                                .label("Scrub Office Suite")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ScrubOfficeSuite, w, cx);
                                })),
                        )
                })),
        )
        // 2. Outlook MAPI Data Stores (Click to open Slide-Over MAPI Inspector)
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
                                .child(format!("Outlook MAPI Stores ({}) - Click to manage", stores.len())),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(
                                    Button::new("out-100gb")
                                        .xsmall()
                                        .secondary()
                                        .disabled(busy)
                                        .label("Expand All to 100 GB")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::ExpandOutlook100Gb,
                                                w,
                                                cx,
                                            );
                                        })),
                                )
                                .child(
                                    Button::new("out-refresh")
                                        .xsmall()
                                        .ghost()
                                        .icon(IconName::RefreshCw)
                                        .label("Refresh")
                                        .on_click(cx.listener(|this, _, w, cx| {
                                            this.dispatch_action(
                                                ToolyAction::RefreshMapiStores,
                                                w,
                                                cx,
                                            );
                                        })),
                                ),
                        ),
                )
                .children(stores.into_iter().map(|s| {
                    let fp = s.file_path.clone();
                    let selected = view.data.inspector == InspectorTarget::MapiStore(fp.clone());
                    let pct = ((s.file_size_bytes as f64 / (50.0 * 1024.0 * 1024.0 * 1024.0))
                        * 100.0)
                        .clamp(0.0, 100.0) as f32;
                    let col = if pct >= 80.0 {
                        color_red()
                    } else if pct >= 60.0 {
                        color_amber()
                    } else {
                        color_green()
                    };

                    div()
                        .id(SharedString::from(format!("mapi-row-{fp}")))
                        .px(px(10.0))
                        .py(px(8.0))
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
                        .flex_col()
                        .gap(px(5.0))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.open_mapi_inspector(&fp, w, cx);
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
                                        .gap(px(8.0))
                                        .child(subtle_chip(s.format_label(), cx))
                                        .child(div().text_sm().font_medium().child(s.display_name.clone()))
                                        .child(subtle_chip(s.profile_name(), cx)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .child(div().text_xs().font_semibold().child(s.formatted_size()))
                                        .child(IconName::ChevronRight),
                                ),
                        )
                        .child(
                            Progress::new(SharedString::from(format!("mapi-bar-{}", s.file_path)))
                                .xsmall()
                                .value(pct)
                                .color(col),
                        )
                })),
        )
}

fn render_tuning(view: &mut ToolyWorkbench, cx: &mut Context<ToolyWorkbench>) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let custom_open = view.data.tuning_custom_open;

    let suites = [
        (
            "Win11Debloat",
            "Streamlined Windows 11/10 telemetry & bloatware removal",
            DEFAULT_WIN11_DEBLOAT_URL,
        ),
        (
            "BrowserDebloat",
            "Hardened Chromium / Edge privacy & bloat policies",
            DEFAULT_BROWSER_DEBLOAT_URL,
        ),
        (
            "Chris Titus WinUtil",
            "Community Windows utility & tweaks toolkit",
            DEFAULT_WINUTIL_URL,
        ),
        (
            "Sophia Script",
            "Fine-grained Windows configuration automation",
            DEFAULT_SOPHIA_URL,
        ),
    ];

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
                        .text_sm()
                        .font_semibold()
                        .child("Default App Handlers & Chrome Enterprise Policy"),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(8.0))
                        .child(
                            Button::new("tun-chrome")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Set Chrome Default Browser")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::SetDefaultBrowserChrome,
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(
                            Button::new("tun-foxit")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label("Set Foxit Default PDF")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::SetDefaultPdfFoxit, w, cx);
                                })),
                        )
                        .child(
                            Button::new("tun-ublock")
                                .small()
                                .primary()
                                .disabled(busy)
                                .label("Enforce uBlock Origin Lite Policy")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    this.dispatch_action(ToolyAction::ConfigureUblockPolicy, w, cx);
                                })),
                        ),
                ),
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
                        .child(
                            div()
                                .text_sm()
                                .font_semibold()
                                .child("Verified Community Debloat Suites"),
                        )
                        .child(
                            Button::new("tun-custom-tog")
                                .xsmall()
                                .ghost()
                                .label("Custom HTTPS URL")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.tuning_custom_open = !this.data.tuning_custom_open;
                                    cx.notify();
                                })),
                        ),
                )
                .children(suites.into_iter().map(|(name, desc, url)| {
                    let n = name.to_string();
                    let u = url.to_string();
                    div()
                        .px(px(10.0))
                        .py(px(7.0))
                        .rounded(px(6.0))
                        .bg(t.background.opacity(0.45))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().font_medium().child(name))
                                .child(div().text_xs().text_color(t.muted_foreground).child(desc)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("tun-suite-{name}")))
                                .xsmall()
                                .secondary()
                                .disabled(busy)
                                .label("Launch")
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch_action(
                                        ToolyAction::RunDebloatSuite {
                                            tool_name: n.clone(),
                                            url: u.clone(),
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                }))
                .children(custom_open.then(|| {
                    div()
                        .pt(px(8.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&view.inputs.custom_debloat_url).small()),
                        )
                        .child(
                            Button::new("tun-custom-run")
                                .small()
                                .warning()
                                .disabled(busy)
                                .label("Run Whitelisted Script")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let url =
                                        this.inputs.custom_debloat_url.read(cx).value().to_string();
                                    this.dispatch_action(
                                        ToolyAction::RunDebloatSuite {
                                            tool_name: "CustomDebloat".into(),
                                            url,
                                        },
                                        w,
                                        cx,
                                    );
                                })),
                        )
                })),
        )
}
