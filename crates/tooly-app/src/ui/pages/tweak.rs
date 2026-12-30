use crate::assets::Lucide;
use crate::state::{
    BloatAppCategoryFilter, SheetKind, ToolyAction, TweakCategoryFilter, TweakTopic,
};
use crate::theme::{
    color_accent_cyan, color_accent_indigo, color_primary, color_success, color_warning, pill,
    status_dot, subtle_chip, surface, tint_bg,
};
use crate::ui::components::{
    MedallionSize, filter_chip, icon_sized, medallion, mini_bar, wizard_stepper,
};
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use tooly_core::models::{
    BloatAppCategory, BloatServiceState, BrowserDebloatInventory, BrowserOptionId,
    SupportedBrowser, TweakApplyState, TweakCategory,
};

pub fn render_tweak(
    view: &mut ToolyWorkbench,
    _window: &mut Window,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    match view.data.tweak_topic {
        None => render_tweak_hub(view, cx).into_any_element(),
        Some(TweakTopic::Windows) => render_windows_wizard(view, cx).into_any_element(),
        Some(TweakTopic::Browsers) => render_browsers_wizard(view, cx).into_any_element(),
    }
}

fn os_build_badge(view: &ToolyWorkbench) -> String {
    let env = &view.data.tweak_env;
    let family = if env.is_windows_11 { "Win11" } else { "Win10" };
    match env.os_build {
        Some(b) => format!("{family} {b}"),
        None => family.to_string(),
    }
}

fn render_tweak_hub(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let env = &view.data.tweak_env;
    let os_label = os_build_badge(view);

    let total_tweaks = env.tweaks.len();
    let applied_tweaks = env
        .tweaks
        .iter()
        .filter(|tw| tw.state == TweakApplyState::Applied)
        .count();
    let total_svcs = env.services.len();
    let detected_apps = env.bloat_apps.iter().filter(|a| a.is_detected()).count();
    let bloat_scanned = env.bloat_scanned;

    let applied_pct = if total_tweaks > 0 {
        (applied_tweaks as f32 / total_tweaks as f32) * 100.0
    } else {
        0.0
    };

    let installed_browsers = env.browsers.iter().filter(|b| b.installed).count();
    let browsers_snapshot: Vec<BrowserDebloatInventory> = env.browsers.clone();

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .flex()
        .flex_col()
        .gap(px(14.0))
        // Hub Header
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
                            Lucide::WandSparkles,
                            color_accent_indigo(cx),
                            MedallionSize::Sm,
                            cx,
                        ))
                        .child(div().text_sm().font_semibold().child("Tweak"))
                        .child(subtle_chip(os_label, cx)),
                )
                .child(
                    Button::new("tweak-hub-scan")
                        .xsmall()
                        .secondary()
                        .disabled(busy)
                        .icon(Lucide::RefreshCw)
                        .label("Scan")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.dispatch_action(ToolyAction::ScanTweakEnvironment, w, cx);
                        })),
                ),
        )
        // 2 Visual Live-Widget Cards
        .child(
            div()
                .flex()
                .gap(px(12.0))
                // Card 1: Windows
                .child(
                    surface(cx)
                        .id("tweak-card-windows")
                        .flex_1()
                        .p(px(16.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(14.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.tweak_topic = Some(TweakTopic::Windows);
                            this.data.win_debloat_step = 0;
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
                                        .child(div().text_sm().font_semibold().child("Windows")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(t.mono_font_family.clone())
                                        .font_semibold()
                                        .text_color(color_primary(cx))
                                        .child(format!("{applied_tweaks}/{total_tweaks}")),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(mini_bar(applied_pct, color_primary(cx), cx))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_xs()
                                        .font_family(t.mono_font_family.clone())
                                        .text_color(t.muted_foreground)
                                        .child(format!("{total_tweaks} tweaks | {total_svcs} svcs"))
                                        .child(if bloat_scanned {
                                            format!("{detected_apps} bloat")
                                        } else {
                                            "Apps: -".to_string()
                                        }),
                                ),
                        ),
                )
                // Card 2: Browsers
                .child(
                    surface(cx)
                        .id("tweak-card-browsers")
                        .flex_1()
                        .p(px(16.0))
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.tweak_topic = Some(TweakTopic::Browsers);
                            this.data.browser_debloat_step = 0;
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
                                            Lucide::Globe,
                                            color_accent_cyan(cx),
                                            MedallionSize::Lg,
                                            cx,
                                        ))
                                        .child(div().text_sm().font_semibold().child("Browsers")),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(t.mono_font_family.clone())
                                        .font_semibold()
                                        .text_color(color_accent_cyan(cx))
                                        .child(format!("{installed_browsers}/2")),
                                ),
                        )
                        .child(div().flex().flex_col().gap(px(5.0)).children(
                            browsers_snapshot.into_iter().map(|b| {
                                let dot_col = if b.installed {
                                    color_success(cx)
                                } else {
                                    t.muted_foreground
                                };
                                let meta = if !b.installed {
                                    "Not installed".to_string()
                                } else if b.managed_policy_count > 0 {
                                    format!("{} policies", b.managed_policy_count)
                                } else {
                                    "Installed".to_string()
                                };
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(status_dot(dot_col))
                                            .child(
                                                div()
                                                    .font_medium()
                                                    .text_color(if b.installed {
                                                        t.foreground
                                                    } else {
                                                        t.muted_foreground
                                                    })
                                                    .child(b.browser.short_name()),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_family(t.mono_font_family.clone())
                                            .text_color(t.muted_foreground)
                                            .child(meta),
                                    )
                            }),
                        )),
                ),
        )
}

fn tweak_breadcrumb(
    title: &'static str,
    icon: Lucide,
    right_badge: String,
    busy: bool,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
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
                .child(
                    Button::new("tweak-crumb-back")
                        .xsmall()
                        .secondary()
                        .icon(Lucide::ArrowLeft)
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.tweak_topic = None;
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
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(subtle_chip(right_badge, cx))
                .child(
                    Button::new("tweak-crumb-scan")
                        .xsmall()
                        .ghost()
                        .disabled(busy)
                        .icon(Lucide::RefreshCw)
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.dispatch_action(ToolyAction::ScanTweakEnvironment, w, cx);
                        })),
                ),
        )
}

fn render_windows_wizard(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let step = view.data.win_debloat_step.min(3);
    let os_label = os_build_badge(view);

    let sel_tweaks = view.data.selected_tweak_ids.len();
    let sel_apps = view.data.selected_bloat_ids.len();
    let sel_svcs = view.data.selected_service_ids.len();
    let total_sel = sel_tweaks + sel_apps + sel_svcs;
    let revert_count = sel_tweaks + sel_svcs;

    let body = match step {
        0 => render_win_step_tweaks(view, cx).into_any_element(),
        1 => render_win_step_bloat_apps(view, cx).into_any_element(),
        2 => render_win_step_services(view, cx).into_any_element(),
        _ => render_win_step_start(view, cx).into_any_element(),
    };

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Pinned Top
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(tweak_breadcrumb(
                    "Windows",
                    Lucide::MonitorCog,
                    os_label,
                    busy,
                    cx,
                ))
                .child(wizard_stepper(
                    "win-tweak-stepper",
                    ["Tweaks", "Bloat Apps", "Services", "Start"],
                    step,
                    cx,
                    |this, idx, _, cx| {
                        this.data.win_debloat_step = idx;
                        cx.notify();
                    },
                )),
        )
        // Middle (Scrollable)
        .child(body)
        // Pinned Footer
        .child(
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("win-wiz-back")
                        .small()
                        .secondary()
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.data.win_debloat_step == 0 {
                                this.data.tweak_topic = None;
                            } else {
                                this.data.win_debloat_step =
                                    this.data.win_debloat_step.saturating_sub(1);
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .text_color(t.muted_foreground)
                                .child(format!("{total_sel} selected")),
                        )
                        .children((step == 3 && revert_count > 0).then(|| {
                            Button::new("win-wiz-revert")
                                .small()
                                .secondary()
                                .disabled(busy)
                                .label(format!("Revert ({revert_count})"))
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let plan = this.data.build_windows_debloat_plan();
                                    this.dispatch_action(
                                        ToolyAction::RevertWindowsDebloat {
                                            tweak_ids: plan.tweak_ids,
                                            service_ids: plan.service_ids,
                                            restart_explorer: plan.restart_explorer,
                                        },
                                        w,
                                        cx,
                                    );
                                }))
                        }))
                        .child(if step < 3 {
                            Button::new("win-wiz-next")
                                .small()
                                .primary()
                                .label("Next")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.win_debloat_step =
                                        (this.data.win_debloat_step + 1).min(3);
                                    cx.notify();
                                }))
                        } else {
                            Button::new("win-wiz-start")
                                .small()
                                .primary()
                                .disabled(busy || total_sel == 0)
                                .label("Start")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let plan = this.data.build_windows_debloat_plan();
                                    this.dispatch_action(
                                        ToolyAction::RunWindowsDebloatPlan(plan),
                                        w,
                                        cx,
                                    );
                                }))
                        }),
                ),
        )
}

fn render_win_step_tweaks(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let cat_filter = view.data.tweak_cat_filter;
    let rows: Vec<_> = view
        .data
        .tweak_env
        .tweaks
        .iter()
        .filter(|tw| match cat_filter {
            TweakCategoryFilter::All => true,
            TweakCategoryFilter::PrivacyAds => tw.category == TweakCategory::PrivacyAds,
            TweakCategoryFilter::AiSearch => tw.category == TweakCategory::AiSearch,
            TweakCategoryFilter::ExplorerTaskbar => tw.category == TweakCategory::ExplorerTaskbar,
            TweakCategoryFilter::Performance => tw.category == TweakCategory::Performance,
        })
        .cloned()
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Filter Chips + Recommended / Clear
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.0))
                .child(
                    div().flex().items_center().gap(px(5.0)).children(
                        [
                            (TweakCategoryFilter::All, "All"),
                            (TweakCategoryFilter::PrivacyAds, "Privacy"),
                            (TweakCategoryFilter::AiSearch, "AI"),
                            (TweakCategoryFilter::ExplorerTaskbar, "Explorer"),
                            (TweakCategoryFilter::Performance, "Perf"),
                        ]
                        .into_iter()
                        .map(|(f, lbl)| {
                            filter_chip(
                                SharedString::from(format!("tw-cat-{lbl}")),
                                lbl,
                                cat_filter == f,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.data.tweak_cat_filter = f;
                                    cx.notify();
                                },
                            ))
                        }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("tw-sel-rec")
                                .xsmall()
                                .secondary()
                                .label("Recommended")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.select_recommended_tweaks();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tw-sel-clr")
                                .xsmall()
                                .ghost()
                                .label("Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.selected_tweak_ids.clear();
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Scrollable Tweak Checklist
        .child(
            surface(cx)
                .id("win-tweaks-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .children(rows.into_iter().enumerate().map(|(i, tw)| {
                    let checked = view.data.selected_tweak_ids.contains(&tw.id);
                    let id_chk = tw.id.clone();
                    let (st_label, st_col) = match tw.state {
                        TweakApplyState::Applied => ("Applied", color_success(cx)),
                        TweakApplyState::Partial => ("Partial", color_warning(cx)),
                        TweakApplyState::Default => ("Default", t.muted_foreground),
                    };
                    div()
                        .px(px(12.0))
                        .py(px(8.0))
                        .when(i > 0, |d| d.border_t_1().border_color(t.border))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    Checkbox::new(SharedString::from(format!("tw-chk-{}", tw.id)))
                                        .checked(checked)
                                        .label(tw.title.clone())
                                        .on_click(cx.listener(move |this, val, _, cx| {
                                            if *val {
                                                this.data.selected_tweak_ids.insert(id_chk.clone());
                                            } else {
                                                this.data.selected_tweak_ids.remove(&id_chk);
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(subtle_chip(tw.tag, cx)),
                        )
                        .child(pill(st_label, tint_bg(st_col, cx), st_col))
                })),
        )
}

fn render_win_step_bloat_apps(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let cat_filter = view.data.bloat_cat_filter;
    let installed_only = view.data.bloat_installed_only;
    let all_users = view.data.bloat_all_users;
    let bloat_scanned = view.data.tweak_env.bloat_scanned;
    let total_catalog = view.data.tweak_env.bloat_apps.len();
    let detected_count = view
        .data
        .tweak_env
        .bloat_apps
        .iter()
        .filter(|a| a.is_detected())
        .count();
    let query = view
        .inputs
        .bloat_app_search
        .read(cx)
        .value()
        .to_string()
        .trim()
        .to_ascii_lowercase();

    let rows: Vec<_> = view
        .data
        .tweak_env
        .bloat_apps
        .iter()
        .filter(|app| !installed_only || app.is_detected())
        .filter(|app| match cat_filter {
            BloatAppCategoryFilter::All => true,
            BloatAppCategoryFilter::Microsoft => app.category == BloatAppCategory::Microsoft,
            BloatAppCategoryFilter::Ai => app.category == BloatAppCategory::Ai,
            BloatAppCategoryFilter::ThirdParty => app.category == BloatAppCategory::ThirdParty,
            BloatAppCategoryFilter::Xbox => app.category == BloatAppCategory::Xbox,
            BloatAppCategoryFilter::Oem => app.category == BloatAppCategory::Oem,
        })
        .filter(|app| {
            query.is_empty()
                || app.display_name.to_ascii_lowercase().contains(&query)
                || app.id.to_ascii_lowercase().contains(&query)
        })
        .cloned()
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(8.0))
        // Row 1: Category Chips + Search
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div().flex().items_center().gap(px(4.0)).children(
                        [
                            (BloatAppCategoryFilter::All, "All"),
                            (BloatAppCategoryFilter::Microsoft, "Microsoft"),
                            (BloatAppCategoryFilter::Ai, "AI"),
                            (BloatAppCategoryFilter::ThirdParty, "3rd-Party"),
                            (BloatAppCategoryFilter::Xbox, "Xbox"),
                            (BloatAppCategoryFilter::Oem, "OEM"),
                        ]
                        .into_iter()
                        .map(|(f, lbl)| {
                            filter_chip(
                                SharedString::from(format!("bl-cat-{lbl}")),
                                lbl,
                                cat_filter == f,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.data.bloat_cat_filter = f;
                                    cx.notify();
                                },
                            ))
                        }),
                    ),
                )
                .child(
                    div()
                        .w(px(160.0))
                        .child(Input::new(&view.inputs.bloat_app_search).small()),
                ),
        )
        // Row 2: Installed Only / All Users + Presets (Recommended, Xbox, OEM, Clear)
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
                        .child(
                            Checkbox::new("tw-bloat-installed-only")
                                .checked(installed_only)
                                .label(format!("Installed ({detected_count})"))
                                .on_click(cx.listener(|this, val, _, cx| {
                                    this.data.bloat_installed_only = *val;
                                    cx.notify();
                                })),
                        )
                        .child(
                            Checkbox::new("tw-bloat-all-users")
                                .checked(all_users)
                                .label("All Users")
                                .on_click(cx.listener(|this, val, _, cx| {
                                    this.data.bloat_all_users = *val;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("tw-bloat-rec")
                                .xsmall()
                                .secondary()
                                .label("Recommended")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.select_recommended_bloat_apps();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tw-bloat-xbox")
                                .xsmall()
                                .secondary()
                                .label("Xbox")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.select_bloat_preset(BloatAppCategory::Xbox);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tw-bloat-oem")
                                .xsmall()
                                .secondary()
                                .label("OEM")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.select_bloat_preset(BloatAppCategory::Oem);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tw-bloat-clr")
                                .xsmall()
                                .ghost()
                                .label("Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.selected_bloat_ids.clear();
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Scrollable Bloat App Checklist
        .child(
            surface(cx)
                .id("win-apps-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .children(if !bloat_scanned {
                    vec![
                        div()
                            .p(px(24.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.muted_foreground)
                                    .child("AppX inventory not scanned"),
                            )
                            .child(
                                Button::new("tw-apps-scan-now")
                                    .small()
                                    .primary()
                                    .disabled(busy)
                                    .icon(Lucide::RefreshCw)
                                    .label("Scan Apps")
                                    .on_click(cx.listener(|this, _, w, cx| {
                                        this.dispatch_action(
                                            ToolyAction::ScanTweakEnvironment,
                                            w,
                                            cx,
                                        );
                                    })),
                            )
                            .into_any_element(),
                    ]
                } else if rows.is_empty() {
                    vec![
                        div()
                            .p(px(24.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if installed_only && query.is_empty() {
                                        color_success(cx)
                                    } else {
                                        t.muted_foreground
                                    })
                                    .child(if installed_only && query.is_empty() {
                                        "0 installed bloat apps detected"
                                    } else {
                                        "No matching apps"
                                    }),
                            )
                            .children(installed_only.then(|| {
                                Button::new("tw-apps-show-all")
                                    .xsmall()
                                    .secondary()
                                    .label(format!("Show All Catalog ({total_catalog})"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.data.bloat_installed_only = false;
                                        cx.notify();
                                    }))
                            }))
                            .into_any_element(),
                    ]
                } else {
                    rows.into_iter()
                        .enumerate()
                        .map(|(i, app)| {
                            let checked = view.data.selected_bloat_ids.contains(&app.id);
                            let id_chk = app.id.clone();
                            let detected = app.is_detected();
                            let status_lbl = if !detected {
                                "Not installed"
                            } else if app.installed_desktop {
                                if app.installed_for_user || app.provisioned_online {
                                    "AppX + Desktop"
                                } else {
                                    "Desktop"
                                }
                            } else if app.installed_for_user && app.provisioned_online {
                                "User + Prov"
                            } else if app.installed_for_user {
                                "Installed"
                            } else {
                                "Provisioned"
                            };
                            let status_col = if detected {
                                color_warning(cx)
                            } else {
                                t.muted_foreground
                            };
                            div()
                                .px(px(12.0))
                                .py(px(7.5))
                                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.0))
                                        .min_w_0()
                                        .flex_1()
                                        .child(
                                            Checkbox::new(SharedString::from(format!(
                                                "ap-chk-{}",
                                                app.id
                                            )))
                                            .checked(checked)
                                            .label(app.display_name.clone())
                                            .on_click(cx.listener(move |this, val, _, cx| {
                                                if *val {
                                                    this.data
                                                        .selected_bloat_ids
                                                        .insert(id_chk.clone());
                                                } else {
                                                    this.data.selected_bloat_ids.remove(&id_chk);
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(subtle_chip(app.category.label(), cx))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(t.mono_font_family.clone())
                                                .text_color(t.muted_foreground)
                                                .truncate()
                                                .child(app.id),
                                        ),
                                )
                                .child(pill(status_lbl, tint_bg(status_col, cx), status_col))
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

fn render_win_step_services(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let svc_sel = view.data.selected_service_ids.len();
    let svc_tot = view.data.tweak_env.services.len();
    let services = view.data.tweak_env.services.clone();

    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Toolbar
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(subtle_chip(format!("Services {svc_sel}/{svc_tot}"), cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .child(
                            Button::new("tw-svc-rec")
                                .xsmall()
                                .secondary()
                                .label("Recommended")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.select_recommended_services();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("tw-svc-clr")
                                .xsmall()
                                .ghost()
                                .label("Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.selected_service_ids.clear();
                                    cx.notify();
                                })),
                        ),
                ),
        )
        // Scrollable Service List
        .child(
            surface(cx)
                .id("win-svcs-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .flex()
                .flex_col()
                .children(if services.is_empty() {
                    vec![
                        div()
                            .p(px(20.0))
                            .text_center()
                            .text_xs()
                            .text_color(t.muted_foreground)
                            .child("No matching services detected")
                            .into_any_element(),
                    ]
                } else {
                    services
                        .into_iter()
                        .enumerate()
                        .map(|(i, sv)| {
                            let checked = view.data.selected_service_ids.contains(&sv.id);
                            let id_chk = sv.id.clone();
                            let svc_tag = sv.service_names.join(", ");
                            let (st_lbl, st_col) = match sv.state {
                                BloatServiceState::DisabledOrManual => {
                                    (sv.target_label.as_str(), color_success(cx))
                                }
                                BloatServiceState::Active => ("Active", color_warning(cx)),
                            };
                            div()
                                .px(px(12.0))
                                .py(px(8.0))
                                .when(i > 0, |d| d.border_t_1().border_color(t.border))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .min_w_0()
                                        .flex_1()
                                        .child(
                                            Checkbox::new(SharedString::from(format!(
                                                "sv-chk-{}",
                                                sv.id
                                            )))
                                            .checked(checked)
                                            .label(sv.title.clone())
                                            .on_click(cx.listener(move |this, val, _, cx| {
                                                if *val {
                                                    this.data
                                                        .selected_service_ids
                                                        .insert(id_chk.clone());
                                                } else {
                                                    this.data.selected_service_ids.remove(&id_chk);
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(subtle_chip(svc_tag, cx)),
                                )
                                .child(pill(st_lbl, tint_bg(st_col, cx), st_col))
                                .into_any_element()
                        })
                        .collect()
                }),
        )
}

fn render_win_step_start(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let sel_tweaks = view.data.selected_tweak_ids.len();
    let sel_apps = view.data.selected_bloat_ids.len();
    let sel_svcs = view.data.selected_service_ids.len();
    let restart_exp = view.data.tweak_restart_explorer;
    let create_rp = view.data.tweak_create_restore_point;
    let receipt = view.data.last_win_debloat_receipt.clone();

    div()
        .id("win-start-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap(px(10.0))
        // Optional Last Receipt Strip
        .children(receipt.map(|r| {
            let col = if r.success {
                color_success(cx)
            } else {
                color_warning(cx)
            };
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
                        .gap(px(8.0))
                        .min_w_0()
                        .child(status_dot(col))
                        .child(div().text_xs().font_medium().truncate().child(r.summary)),
                )
                .child(
                    Button::new("win-rec-undo")
                        .xsmall()
                        .secondary()
                        .label("Undo")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.sheet = SheetKind::Rollbacks;
                            cx.notify();
                        })),
                )
        }))
        // 3 Count Tiles
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(summary_count_tile(
                    "Tweaks",
                    sel_tweaks,
                    color_primary(cx),
                    cx,
                ))
                .child(summary_count_tile(
                    "Bloat Apps",
                    sel_apps,
                    color_accent_indigo(cx),
                    cx,
                ))
                .child(summary_count_tile(
                    "Services",
                    sel_svcs,
                    color_accent_cyan(cx),
                    cx,
                )),
        )
        // Safety & Execution Switches
        .child(
            surface(cx)
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .text_xs()
                                .font_medium()
                                .child(icon_sized(Lucide::ShieldCheck, 14.0, color_success(cx)))
                                .child("Registry Backup (.reg)"),
                        )
                        .child(pill(
                            "Auto",
                            tint_bg(color_success(cx), cx),
                            color_success(cx),
                        )),
                )
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().font_medium().child("Restart Explorer"))
                        .child(
                            Switch::new("tw-opt-explorer")
                                .small()
                                .checked(restart_exp)
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.tweak_restart_explorer = *v;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .px(px(14.0))
                        .py(px(10.0))
                        .border_t_1()
                        .border_color(t.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(div().text_xs().font_medium().child("Create Restore Point"))
                        .child(
                            Switch::new("tw-opt-rp")
                                .small()
                                .checked(create_rp)
                                .on_change(cx.listener(|this, v, _, cx| {
                                    this.data.tweak_create_restore_point = *v;
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn summary_count_tile(
    label: &'static str,
    count: usize,
    accent: gpui_kit::Hsla,
    cx: &gpui_kit::App,
) -> impl IntoElement {
    let t = cx.theme();
    surface(cx)
        .flex_1()
        .p(px(12.0))
        .flex()
        .items_center()
        .justify_between()
        .child(div().text_xs().text_color(t.muted_foreground).child(label))
        .child(
            div()
                .text_sm()
                .font_semibold()
                .font_family(t.mono_font_family.clone())
                .text_color(if count > 0 {
                    accent
                } else {
                    t.muted_foreground
                })
                .child(count.to_string()),
        )
}

fn render_browsers_wizard(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let step = view.data.browser_debloat_step.min(1);
    let installed_count = view
        .data
        .tweak_env
        .browsers
        .iter()
        .filter(|b| b.installed)
        .count();
    let enabled_count = view.data.enabled_browsers.len();

    let body = match step {
        0 => render_browsers_step_options(view, cx).into_any_element(),
        _ => render_browsers_step_start(view, cx).into_any_element(),
    };

    div()
        .w_full()
        .max_w(px(660.0))
        .mx_auto()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(12.0))
        // Pinned Top
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(tweak_breadcrumb(
                    "Browsers",
                    Lucide::Globe,
                    format!("{installed_count}/2 Installed"),
                    busy,
                    cx,
                ))
                .child(wizard_stepper(
                    "br-tweak-stepper",
                    ["Options", "Start"],
                    step,
                    cx,
                    |this, idx, _, cx| {
                        this.data.browser_debloat_step = idx;
                        cx.notify();
                    },
                )),
        )
        // Middle (Scrollable)
        .child(body)
        // Pinned Footer
        .child(
            div()
                .pt(px(10.0))
                .border_t_1()
                .border_color(t.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    Button::new("br-wiz-back")
                        .small()
                        .secondary()
                        .label("Back")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.data.browser_debloat_step == 0 {
                                this.data.tweak_topic = None;
                            } else {
                                this.data.browser_debloat_step = 0;
                            }
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .text_xs()
                                .font_family(t.mono_font_family.clone())
                                .text_color(t.muted_foreground)
                                .child(format!("{enabled_count} selected")),
                        )
                        .child(if step == 0 {
                            Button::new("br-wiz-next")
                                .small()
                                .primary()
                                .disabled(enabled_count == 0)
                                .label("Next")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.data.browser_debloat_step = 1;
                                    cx.notify();
                                }))
                        } else {
                            Button::new("br-wiz-start")
                                .small()
                                .primary()
                                .disabled(busy || enabled_count == 0)
                                .label("Start")
                                .on_click(cx.listener(|this, _, w, cx| {
                                    let plan = this.data.build_browser_debloat_plan();
                                    this.dispatch_action(
                                        ToolyAction::RunBrowserDebloatPlan(plan),
                                        w,
                                        cx,
                                    );
                                }))
                        }),
                ),
        )
}

fn render_browsers_step_options(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let busy = view.data.is_busy();
    let show_uninstalled = view.data.show_uninstalled_browsers;
    let browsers = view.data.tweak_env.browsers.clone();
    let missing_names: Vec<&str> = browsers
        .iter()
        .filter(|b| !b.installed)
        .map(|b| b.browser.short_name())
        .collect();
    let visible: Vec<BrowserDebloatInventory> = browsers
        .into_iter()
        .filter(|b| b.installed || show_uninstalled)
        .collect();

    div()
        .id("br-options-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .children(if visible.is_empty() {
            vec![
                surface(cx)
                    .p(px(20.0))
                    .text_center()
                    .text_xs()
                    .text_color(t.muted_foreground)
                    .child("Chrome and Edge not detected")
                    .into_any_element(),
            ]
        } else {
            visible
                .into_iter()
                .map(|inv| {
                    let browser = inv.browser;
                    let enabled = view.data.enabled_browsers.contains(&browser);
                    let dot_col = if inv.installed {
                        color_success(cx)
                    } else {
                        t.muted_foreground
                    };
                    let default_reg_name = match browser {
                        SupportedBrowser::Chrome => "tooly_chrome_policies.reg",
                        SupportedBrowser::Edge => "tooly_edge_policies.reg",
                    };
                    let selected_opts = view
                        .data
                        .selected_browser_options
                        .get(&browser)
                        .cloned()
                        .unwrap_or_default();

                    surface(cx)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(12.0))
                                .py(px(10.0))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            Checkbox::new(SharedString::from(format!(
                                                "br-en-{:?}",
                                                browser
                                            )))
                                            .checked(enabled)
                                            .label(inv.display_name.clone())
                                            .on_click(cx.listener(move |this, val, _, cx| {
                                                if *val {
                                                    this.data.enabled_browsers.insert(browser);
                                                } else {
                                                    this.data.enabled_browsers.remove(&browser);
                                                }
                                                cx.notify();
                                            })),
                                        )
                                        .child(status_dot(dot_col))
                                        .child(subtle_chip(
                                            if inv.installed {
                                                "Installed"
                                            } else {
                                                "Not installed"
                                            },
                                            cx,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "br-reg-{:?}",
                                                browser
                                            )))
                                            .xsmall()
                                            .secondary()
                                            .disabled(busy)
                                            .label(".reg")
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                let sel =
                                                    this.data.build_browser_selection(browser);
                                                this.pick_save_file_async(
                                                    "Windows Registry File",
                                                    &["reg"],
                                                    default_reg_name,
                                                    move |this, path, w, cx| {
                                                        this.dispatch_action(
                                                            ToolyAction::ExportBrowserPoliciesReg {
                                                                selection: sel,
                                                                dest_path: path,
                                                            },
                                                            w,
                                                            cx,
                                                        );
                                                    },
                                                    w,
                                                    cx,
                                                );
                                            })),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "br-clr-{:?}",
                                                browser
                                            )))
                                            .xsmall()
                                            .ghost()
                                            .disabled(busy || inv.managed_policy_count == 0)
                                            .label("Clear")
                                            .on_click(cx.listener(move |this, _, w, cx| {
                                                this.dispatch_action(
                                                    ToolyAction::ClearBrowserPolicies(browser),
                                                    w,
                                                    cx,
                                                );
                                            })),
                                        ),
                                ),
                        )
                        .children(inv.options.into_iter().map(|opt| {
                            let opt_id = opt.id;
                            let checked = selected_opts.contains(&opt_id);
                            let full = opt.is_fully_applied();
                            let right_badge = if full {
                                pill("Active", tint_bg(color_success(cx), cx), color_success(cx))
                                    .into_any_element()
                            } else {
                                div()
                                    .text_xs()
                                    .font_family(t.mono_font_family.clone())
                                    .text_color(t.muted_foreground)
                                    .child(format!(
                                        "{}/{}",
                                        opt.applied_policies, opt.total_policies
                                    ))
                                    .into_any_element()
                            };
                            div()
                                .px(px(14.0))
                                .py(px(7.5))
                                .border_t_1()
                                .border_color(t.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    Checkbox::new(SharedString::from(format!(
                                        "br-opt-{:?}-{:?}",
                                        browser, opt_id
                                    )))
                                    .checked(checked)
                                    .label(opt.title)
                                    .on_click(cx.listener(move |this, val, _, cx| {
                                        let set = this
                                            .data
                                            .selected_browser_options
                                            .entry(browser)
                                            .or_default();
                                        if *val {
                                            set.insert(opt_id);
                                        } else {
                                            set.remove(&opt_id);
                                        }
                                        cx.notify();
                                    })),
                                )
                                .child(right_badge)
                        }))
                        .into_any_element()
                })
                .collect()
        })
        // Optional Missing Browsers Bar
        .children((!missing_names.is_empty()).then(|| {
            surface(cx)
                .px(px(12.0))
                .py(px(8.0))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(t.muted_foreground)
                        .child(format!("Not installed: {}", missing_names.join(", "))),
                )
                .child(
                    Button::new("br-toggle-missing")
                        .xsmall()
                        .ghost()
                        .label(if show_uninstalled { "Hide" } else { "Show" })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.show_uninstalled_browsers =
                                !this.data.show_uninstalled_browsers;
                            cx.notify();
                        })),
                )
        }))
}

fn render_browsers_step_start(
    view: &mut ToolyWorkbench,
    cx: &mut Context<ToolyWorkbench>,
) -> impl IntoElement {
    let t = cx.theme().clone();
    let plan = view.data.build_browser_debloat_plan();
    let receipt = view.data.last_browser_debloat_receipt.clone();

    div()
        .id("br-start-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scrollbar()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .children(receipt.map(|r| {
            let col = if r.success {
                color_success(cx)
            } else {
                color_warning(cx)
            };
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
                        .gap(px(8.0))
                        .min_w_0()
                        .child(status_dot(col))
                        .child(div().text_xs().font_medium().truncate().child(r.summary)),
                )
                .child(
                    Button::new("br-rec-undo")
                        .xsmall()
                        .secondary()
                        .label("Undo")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.data.sheet = SheetKind::Rollbacks;
                            cx.notify();
                        })),
                )
        }))
        .child(surface(cx).overflow_hidden().flex().flex_col().children(
            plan.browsers.into_iter().enumerate().map(|(i, sel)| {
                let policy_total: usize = sel
                    .option_ids
                    .iter()
                    .map(|&opt| {
                        if opt == BrowserOptionId::UblockOriginLite {
                            1
                        } else {
                            tooly_core::domains::policies_for(sel.browser, opt).len()
                        }
                    })
                    .sum();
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
                            .flex_col()
                            .gap(px(2.0))
                            .min_w_0()
                            .child(
                                div()
                                    .text_xs()
                                    .font_semibold()
                                    .child(sel.browser.display_name()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(t.mono_font_family.clone())
                                    .text_color(t.muted_foreground)
                                    .truncate()
                                    .child(sel.browser.policy_root()),
                            ),
                    )
                    .child(subtle_chip(
                        format!("{} opts | {} pol", sel.option_ids.len(), policy_total),
                        cx,
                    ))
            }),
        ))
        .child(
            surface(cx)
                .px(px(14.0))
                .py(px(10.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_xs()
                        .child(icon_sized(Lucide::ShieldCheck, 14.0, color_success(cx)))
                        .child("Preserved: Sign-In, Sync, Cookies, Passwords, SmartScreen"),
                )
                .child(pill(
                    "Auto .reg",
                    tint_bg(color_success(cx), cx),
                    color_success(cx),
                )),
        )
}
