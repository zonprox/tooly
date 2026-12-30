use crate::assets::Lucide;
use crate::theme::{
    color_danger, color_primary, color_success, color_warning, tint_bg, tint_border,
};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::stepper::{Stepper, StepperItem};
use gpui_kit::component::{ActiveTheme, Disableable as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::{
    App, Context, Entity, Hsla, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Window, div, px,
};
use tooly_core::models::AppVersionState;

#[derive(Clone, Copy)]
pub enum MedallionSize {
    Sm,
    Md,
    Lg,
}

/// Crisp tinted vector icon container used throughout Visual-First Guided Care screens.
pub fn medallion(icon: Lucide, color: Hsla, size: MedallionSize, cx: &App) -> impl IntoElement {
    let (box_px, radius_px, icon_px) = match size {
        MedallionSize::Sm => (28.0, 7.0, 14.0),
        MedallionSize::Md => (34.0, 9.0, 16.0),
        MedallionSize::Lg => (40.0, 10.0, 19.0),
    };
    div()
        .w(px(box_px))
        .h(px(box_px))
        .rounded(px(radius_px))
        .bg(tint_bg(color, cx))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .child(Icon::new(icon).size(px(icon_px)).text_color(color))
}

/// Compact colored icon without container background.
pub fn icon_sized(icon: Lucide, size_px: f32, color: Hsla) -> impl IntoElement {
    Icon::new(icon).size(px(size_px)).text_color(color)
}

/// Slim rounded progress bar rendered purely via GPU layout quads.
pub fn mini_bar(pct: f32, color: Hsla, cx: &App) -> impl IntoElement {
    let clamped = pct.clamp(3.0, 100.0);
    div()
        .h(px(6.0))
        .w_full()
        .rounded(px(999.0))
        .bg(cx.theme().muted)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui_kit::relative(clamped / 100.0))
                .rounded(px(999.0))
                .bg(color),
        )
}

/// Stacked multi-segment horizontal bar (used for storage cache breakdown).
pub fn stacked_bar(segments: &[(f32, Hsla)], cx: &App) -> impl IntoElement {
    let total: f32 = segments.iter().map(|(v, _)| *v).sum();
    div()
        .h(px(8.0))
        .w_full()
        .rounded(px(999.0))
        .bg(cx.theme().muted)
        .overflow_hidden()
        .flex()
        .gap(px(1.5))
        .children(segments.iter().filter(|(v, _)| *v > 0.0).map(|&(v, col)| {
            let frac = if total > 0.0 {
                (v / total).clamp(0.04, 1.0)
            } else {
                0.0
            };
            div().h_full().w(gpui_kit::relative(frac)).bg(col)
        }))
}

/// Compact circular micro-gauge card (e.g., CPU, RAM, C: Free).
pub fn micro_ring_gauge(
    id: &'static str,
    label: &str,
    value: &str,
    pct: f32,
    icon: Lucide,
    color: Hsla,
    cx: &App,
) -> gpui_kit::Div {
    let t = cx.theme();
    div()
        .flex_1()
        .p(px(10.0))
        .rounded(px(10.0))
        .bg(t.secondary.opacity(if t.is_dark() { 0.42 } else { 0.68 }))
        .border_1()
        .border_color(t.border)
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            div()
                .relative()
                .w(px(36.0))
                .h(px(36.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    ProgressCircle::new(id)
                        .w(px(36.0))
                        .h(px(36.0))
                        .value(pct)
                        .color(color),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon_sized(icon, 13.0, t.muted_foreground)),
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
                        .text_color(t.muted_foreground)
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .text_sm()
                        .font_semibold()
                        .font_family(t.mono_font_family.clone())
                        .truncate()
                        .child(value.to_string()),
                ),
        )
}

/// Visual LED status tile for Port Probe (ICMP, 445, 135, 9100) and Domain Ports (389, 445, 88).
pub fn led_tile(label: &str, open: bool, cx: &App) -> impl IntoElement {
    let col = if open {
        color_success(cx)
    } else {
        color_danger(cx)
    };
    let ico = if open { Lucide::Check } else { Lucide::Close };
    div()
        .flex_1()
        .px(px(9.0))
        .py(px(7.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(tint_border(col, cx))
        .bg(tint_bg(col, cx))
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(col)
        .child(label.to_string())
        .child(icon_sized(ico, 12.0, col))
}

/// Visual version transition chips:
/// - Upgrade: `[134.0]` -> `[135.0]`
/// - Install: `[v7.11]`
/// - Installed: `[check 24.09]`
pub fn version_chips(
    current: Option<&str>,
    latest: Option<&str>,
    state: AppVersionState,
    cx: &App,
) -> impl IntoElement {
    let t = cx.theme();
    let mono = t.mono_font_family.clone();

    match state {
        AppVersionState::UpdateAvailable => {
            let warn = color_warning(cx);
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .font_family(mono)
                .text_xs()
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(5.0))
                        .bg(t.muted)
                        .text_color(t.muted_foreground)
                        .child(current.unwrap_or("-").to_string()),
                )
                .child(icon_sized(Lucide::ArrowRight, 11.0, t.muted_foreground))
                .child(
                    div()
                        .px(px(6.0))
                        .py(px(1.5))
                        .rounded(px(5.0))
                        .bg(tint_bg(warn, cx))
                        .text_color(warn)
                        .font_semibold()
                        .child(latest.unwrap_or("New").to_string()),
                )
        }
        AppVersionState::NotInstalled => {
            let text = latest
                .map(|v| format!("v{}", v.trim_start_matches(['v', 'V'])))
                .unwrap_or_else(|| "-".to_string());
            div().flex().items_center().child(
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .bg(t.muted)
                    .text_color(t.foreground)
                    .font_family(mono)
                    .text_xs()
                    .child(text),
            )
        }
        AppVersionState::UpToDate => {
            let ok = color_success(cx);
            let ver = current.or(latest).unwrap_or("OK");
            div().flex().items_center().child(
                div()
                    .px(px(6.0))
                    .py(px(1.5))
                    .rounded(px(5.0))
                    .bg(tint_bg(ok, cx))
                    .text_color(ok)
                    .font_family(mono)
                    .text_xs()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(icon_sized(Lucide::Check, 11.0, ok))
                    .child(ver.to_string()),
            )
        }
    }
}

/// Consistent 3-state app action button:
/// - `NotInstalled` -> Primary enabled `Install`
/// - `UpdateAvailable` -> Warning enabled `Upgrade`
/// - `UpToDate` -> Secondary disabled `Installed`
pub fn app_state_button(
    id: impl Into<SharedString>,
    state: AppVersionState,
    busy: bool,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let base = Button::new(id.into()).xsmall().w(px(78.0));
    match state {
        AppVersionState::NotInstalled => base
            .primary()
            .disabled(busy)
            .label("Install")
            .on_click(on_click),
        AppVersionState::UpdateAvailable => base
            .warning()
            .disabled(busy)
            .label("Upgrade")
            .on_click(on_click),
        AppVersionState::UpToDate => base.secondary().disabled(true).label("Installed"),
    }
}

/// Clean labeled input field (never placeholder-only guesswork).
pub fn labeled_input(
    label: &str,
    state: &Entity<InputState>,
    masked: bool,
    cx: &App,
) -> impl IntoElement {
    let input = if masked {
        Input::new(state).small().mask_toggle()
    } else {
        Input::new(state).small()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
        .child(input)
}

/// Compact multi-step horizontal Stepper bar wrapping `gpui_component::Stepper`.
pub fn wizard_stepper<V: 'static>(
    id: &'static str,
    labels: impl IntoIterator<Item = &'static str>,
    step: usize,
    cx: &mut Context<V>,
    on_step: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    Stepper::new(id)
        .small()
        .selected_index(step)
        .items(labels.into_iter().map(|lbl| StepperItem::new().child(lbl)))
        .on_click(cx.listener(move |this, idx: &usize, w, cx| {
            on_step(this, *idx, w, cx);
        }))
}

/// Compact pill filter chip with active primary fill.
pub fn filter_chip(
    id: impl Into<SharedString>,
    label: impl Into<String>,
    active: bool,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let t = cx.theme();
    div()
        .id(id.into())
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .cursor_pointer()
        .border_1()
        .border_color(if active { color_primary(cx) } else { t.border })
        .bg(if active {
            color_primary(cx)
        } else {
            t.background.opacity(0.65)
        })
        .text_color(if active {
            t.primary_foreground
        } else {
            t.muted_foreground
        })
        .text_xs()
        .font_medium()
        .child(label.into())
}

/// Visual selectable toggle tile (used in Backup wizard and Apps defaults).
pub fn selectable_icon_tile(
    id: impl Into<SharedString>,
    label: &str,
    icon: Lucide,
    color: Hsla,
    selected: bool,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let t = cx.theme();
    let ok = color_success(cx);
    div()
        .id(id.into())
        .relative()
        .flex_1()
        .p(px(12.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .border_1()
        .border_color(if selected {
            color_primary(cx)
        } else {
            t.border
        })
        .bg(if selected {
            tint_bg(color_primary(cx), cx)
        } else {
            t.secondary.opacity(if t.is_dark() { 0.36 } else { 0.55 })
        })
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.0))
        .children(selected.then(|| {
            div()
                .absolute()
                .top(px(7.0))
                .right(px(7.0))
                .child(icon_sized(Lucide::Check, 12.0, ok))
        }))
        .child(medallion(icon, color, MedallionSize::Md, cx))
        .child(div().text_xs().font_medium().child(label.to_string()))
}
