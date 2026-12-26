use gpui_kit::component::{ActiveTheme, StyledExt as _};
use gpui_kit::{App, Div, Hsla, IntoElement, ParentElement, Styled, div, px};
use tooly_core::models::LogLevel;

pub fn color_success(cx: &App) -> Hsla {
    cx.theme().success
}

pub fn color_warning(cx: &App) -> Hsla {
    cx.theme().warning
}

pub fn color_danger(cx: &App) -> Hsla {
    cx.theme().danger
}

pub fn color_info(cx: &App) -> Hsla {
    cx.theme().info
}

pub fn color_primary(cx: &App) -> Hsla {
    cx.theme().primary
}

pub fn color_accent_cyan(cx: &App) -> Hsla {
    cx.theme().chart_2
}

pub fn color_accent_indigo(cx: &App) -> Hsla {
    cx.theme().chart_4
}

pub fn color_accent_rose(cx: &App) -> Hsla {
    cx.theme().chart_5
}

pub fn tint_bg(color: Hsla, cx: &App) -> Hsla {
    let alpha = if cx.theme().is_dark() { 0.16 } else { 0.12 };
    color.opacity(alpha)
}

pub fn tint_border(color: Hsla, cx: &App) -> Hsla {
    let alpha = if cx.theme().is_dark() { 0.42 } else { 0.34 };
    color.opacity(alpha)
}

pub fn log_level_colors(level: LogLevel, cx: &App) -> (Hsla, Hsla) {
    let fg = match level {
        LogLevel::Info => color_info(cx),
        LogLevel::Success => color_success(cx),
        LogLevel::Warning => color_warning(cx),
        LogLevel::Error => color_danger(cx),
        LogLevel::Debug => cx.theme().muted_foreground,
    };
    (tint_bg(fg, cx), fg)
}

pub fn score_color(score: u8, cx: &App) -> Hsla {
    if score >= 90 {
        color_success(cx)
    } else if score >= 65 {
        color_warning(cx)
    } else {
        color_danger(cx)
    }
}

pub fn threshold_color(pct: f64, warn_at: f64, crit_at: f64, cx: &App) -> Hsla {
    if pct >= crit_at {
        color_danger(cx)
    } else if pct >= warn_at {
        color_warning(cx)
    } else {
        color_success(cx)
    }
}

pub fn disk_color(free_bytes: u64, cx: &App) -> Hsla {
    const TEN_GB: u64 = 10 * 1024 * 1024 * 1024;
    const TWENTY_FIVE_GB: u64 = 25 * 1024 * 1024 * 1024;
    if free_bytes < TEN_GB {
        color_danger(cx)
    } else if free_bytes < TWENTY_FIVE_GB {
        color_warning(cx)
    } else {
        color_success(cx)
    }
}

/// Calm translucent surface container harmonized with Windows 11 Mica in Light & Dark modes.
pub fn surface(cx: &App) -> Div {
    let t = cx.theme();
    div()
        .bg(t.secondary.opacity(if t.is_dark() { 0.42 } else { 0.68 }))
        .border_1()
        .border_color(t.border)
        .rounded(px(10.0))
}

/// Small 7px semantic status dot.
pub fn status_dot(color: Hsla) -> impl IntoElement {
    div()
        .w(px(7.0))
        .h(px(7.0))
        .rounded(px(999.0))
        .bg(color)
        .flex_shrink_0()
}

/// Compact adaptive tinted pill badge.
pub fn pill(text: impl Into<String>, bg: Hsla, fg: Hsla) -> impl IntoElement {
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_semibold()
        .child(text.into())
}

/// Subtle neutral metadata chip.
pub fn subtle_chip(text: impl Into<String>, cx: &App) -> impl IntoElement {
    let t = cx.theme();
    div()
        .px(px(7.0))
        .py(px(2.0))
        .rounded(px(6.0))
        .bg(t.muted)
        .text_color(t.muted_foreground)
        .text_xs()
        .child(text.into())
}
