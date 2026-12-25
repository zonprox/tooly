use gpui_kit::component::{ActiveTheme, StyledExt as _};
use gpui_kit::{App, Div, Hsla, IntoElement, ParentElement, Styled, div, px, rgb};
use tooly_core::models::{FindingSeverity, LogLevel};

pub fn color_green() -> Hsla {
    rgb(0x22C55E).into()
}

pub fn color_amber() -> Hsla {
    rgb(0xEAB308).into()
}

pub fn color_red() -> Hsla {
    rgb(0xEF4444).into()
}

pub fn banner_ok_bg() -> Hsla {
    rgb(0x166534).into()
}

pub fn banner_err_bg() -> Hsla {
    rgb(0x991B1B).into()
}

pub fn log_level_colors(level: LogLevel) -> (Hsla, Hsla) {
    match level {
        LogLevel::Info => (rgb(0x0C4A6E).into(), rgb(0x38BDF8).into()),
        LogLevel::Success => (rgb(0x064E3B).into(), rgb(0x4ADE80).into()),
        LogLevel::Warning => (rgb(0x78350F).into(), rgb(0xFBBF24).into()),
        LogLevel::Error => (rgb(0x7F1D1D).into(), rgb(0xF87171).into()),
        LogLevel::Debug => (rgb(0x1E293B).into(), rgb(0x94A3B8).into()),
    }
}

pub fn severity_colors(sev: FindingSeverity) -> (Hsla, Hsla, &'static str) {
    match sev {
        FindingSeverity::Critical => (rgb(0x7F1D1D).into(), rgb(0xFCA5A5).into(), "CRITICAL"),
        FindingSeverity::Warning => (rgb(0x78350F).into(), rgb(0xFDE047).into(), "WARNING"),
        FindingSeverity::Info => (rgb(0x0C4A6E).into(), rgb(0x7DD3FC).into(), "INFO"),
    }
}

pub fn threshold_color(pct: f64, warn_at: f64, crit_at: f64) -> Hsla {
    if pct >= crit_at {
        color_red()
    } else if pct >= warn_at {
        color_amber()
    } else {
        color_green()
    }
}

pub fn disk_color(free_bytes: u64) -> Hsla {
    const TEN_GB: u64 = 10 * 1024 * 1024 * 1024;
    const TWENTY_FIVE_GB: u64 = 25 * 1024 * 1024 * 1024;
    if free_bytes < TEN_GB {
        color_red()
    } else if free_bytes < TWENTY_FIVE_GB {
        color_amber()
    } else {
        color_green()
    }
}

/// Clean translucent card surface that harmonizes with Windows 11 Mica in Light & Dark modes.
pub fn card(cx: &App) -> Div {
    let t = cx.theme();
    div()
        .bg(t.secondary.opacity(if t.is_dark() { 0.52 } else { 0.72 }))
        .border_1()
        .border_color(t.border)
        .rounded(px(8.0))
        .p(px(12.0))
}

/// Compact pill badge with semantic fill and crisp foreground text.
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

/// Subtle metadata chip matching theme surface.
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
