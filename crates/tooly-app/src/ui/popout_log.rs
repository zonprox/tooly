use crate::services::AppServices;
use crate::theme::{log_level_colors, pill};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme, IconName, Sizable as _, StyledExt as _};
use gpui_kit::{
    AppContext as _, ClipboardItem, Context, Entity, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, Styled, Window, div, px,
};
use std::collections::VecDeque;
use std::sync::Arc;
use tooly_core::models::{ActivityLogEntry, LogLevel};

const MAX_POPOUT_LOGS: usize = 5000;

/// Secondary independent GPUI window (`780x460`) for dedicated live log monitoring.
pub struct PopoutLogWindow {
    logs: VecDeque<ActivityLogEntry>,
    level_filter: Option<LogLevel>,
    search_input: Entity<InputState>,
}

impl PopoutLogWindow {
    pub fn new(
        services: Arc<AppServices>,
        initial_logs: VecDeque<ActivityLogEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter log lines..."));

        let mut rx = services.logger.subscribe();
        let rt = services.rt.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let (tx_one, rx_one) = tokio::sync::oneshot::channel();
                let mut rx_next = rx.resubscribe();
                rt.spawn(async move {
                    let res = rx_next.recv().await;
                    let _ = tx_one.send(res);
                });
                match rx_one.await {
                    Ok(Ok(entry)) => {
                        let keep = this
                            .update(cx, |view, cx| {
                                if view.logs.len() >= MAX_POPOUT_LOGS {
                                    view.logs.pop_front();
                                }
                                view.logs.push_back(entry);
                                cx.notify();
                            })
                            .is_ok();
                        if !keep {
                            break;
                        }
                    }
                    Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                        rx = services.logger.subscribe();
                    }
                    _ => break,
                }
            }
        })
        .detach();

        Self {
            logs: initial_logs,
            level_filter: None,
            search_input,
        }
    }
}

impl Render for PopoutLogWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self
            .search_input
            .read(cx)
            .value()
            .to_string()
            .to_ascii_lowercase();
        let t = cx.theme().clone();

        let filtered: Vec<&ActivityLogEntry> = self
            .logs
            .iter()
            .filter(|e| self.level_filter.is_none_or(|lvl| e.level == lvl))
            .filter(|e| {
                query.is_empty()
                    || e.component.to_ascii_lowercase().contains(&query)
                    || e.message.to_ascii_lowercase().contains(&query)
            })
            .collect();

        let level_buttons: Vec<(&'static str, Option<LogLevel>)> = vec![
            ("All", None),
            ("Info", Some(LogLevel::Info)),
            ("Success", Some(LogLevel::Success)),
            ("Warn", Some(LogLevel::Warning)),
            ("Error", Some(LogLevel::Error)),
        ];

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(t.background.opacity(0.92))
            .text_color(t.foreground)
            .p(px(12.0))
            .gap(px(8.0))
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
                            .child(
                                div().text_sm().font_semibold().child(format!(
                                    "Tooly Activity Log ({} entries)",
                                    filtered.len()
                                )),
                            )
                            .children(level_buttons.into_iter().map(|(label, lvl)| {
                                let active = self.level_filter == lvl;
                                let mut btn =
                                    Button::new(SharedString::from(format!("pop-lvl-{label}")))
                                        .xsmall()
                                        .label(label);
                                btn = if active { btn.primary() } else { btn.ghost() };
                                btn.on_click(cx.listener(move |this, _, _, cx| {
                                    this.level_filter = lvl;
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
                                    .w(px(180.0))
                                    .child(Input::new(&self.search_input).xsmall()),
                            )
                            .child(
                                Button::new("pop-copy")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Copy)
                                    .label("Copy")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let text = this
                                            .logs
                                            .iter()
                                            .map(|e| {
                                                format!(
                                                    "[{}] [{}] [{}] {}",
                                                    e.timestamp.format("%H:%M:%S%.3f"),
                                                    e.level.as_tag(),
                                                    e.component,
                                                    e.message
                                                )
                                            })
                                            .collect::<Vec<_>>()
                                            .join("\r\n");
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    })),
                            )
                            .child(
                                Button::new("pop-clear")
                                    .xsmall()
                                    .ghost()
                                    .icon(IconName::Delete)
                                    .label("Clear")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.logs.clear();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .id("popout-log-scroll")
                    .flex_1()
                    .overflow_y_scrollbar()
                    .bg(t.secondary.opacity(0.6))
                    .border_1()
                    .border_color(t.border)
                    .rounded(px(6.0))
                    .p(px(8.0))
                    .font_family(t.mono_font_family.clone())
                    .text_xs()
                    .children(filtered.into_iter().rev().take(600).map(|entry| {
                        let (bg, fg) = log_level_colors(entry.level);
                        div()
                            .flex()
                            .items_start()
                            .gap(px(6.0))
                            .py(px(2.0))
                            .child(
                                div()
                                    .text_color(t.muted_foreground)
                                    .child(entry.timestamp.format("%H:%M:%S%.3f").to_string()),
                            )
                            .child(pill(entry.level.as_tag(), bg, fg))
                            .child(
                                div()
                                    .text_color(t.muted_foreground)
                                    .child(format!("[{}]", entry.component)),
                            )
                            .child(div().flex_1().child(entry.message.clone()))
                    })),
            )
    }
}
