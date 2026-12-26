#![windows_subsystem = "windows"]

mod assets;
mod executor;
mod services;
mod state;
mod theme;
mod ui;

use crate::assets::ToolyAssets;
use crate::services::AppServices;
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::TitleBar;
use gpui_kit::component::theme::Theme;
use gpui_kit::{
    AppContext as _, Bounds, KeyBinding, TaskExt as _, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, px, size,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tooly_core::safety::{ElevationGuard, StartupElevationDecision};
use tooly_core::traits::{ActivityLogger, ElevationService};
use tooly_win::{FileActivityLogger, WinElevationService};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::PCWSTR;

gpui_kit::actions!(
    tooly,
    [
        OpenCommandPalette,
        ToggleActivityDrawer,
        CloseOverlay,
        PaletteUp,
        PaletteDown,
        PaletteConfirm
    ]
);

fn main() {
    let file_logger = Arc::new(FileActivityLogger::new(None));
    let logger_dyn: Arc<dyn ActivityLogger> = file_logger.clone();

    install_panic_hook(Arc::clone(&logger_dyn));

    // Automatic UAC Administrator elevation with infinite-loop protection.
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let native_elev: Arc<dyn ElevationService> = Arc::new(WinElevationService::new());
    let guard = ElevationGuard::new(Some(native_elev));
    match guard.ensure_elevated_or_relaunch(&raw_args) {
        StartupElevationDecision::Proceed => {}
        StartupElevationDecision::Relaunched => {
            logger_dyn.info(
                "Startup",
                "Relaunched Tooly with Administrator privileges via Windows UAC.",
            );
            std::process::exit(0);
        }
        StartupElevationDecision::CancelledByUser => {
            logger_dyn.warn(
                "Startup",
                "Administrator elevation prompt was cancelled by the user.",
            );
            std::process::exit(0);
        }
        StartupElevationDecision::SimulatedDenied => {
            let msg = "Tooly requires Windows Administrator privileges (TOOLY_SIMULATE_ADMIN=0).";
            logger_dyn.error("Startup", msg);
            show_native_error_box("Tooly - Administrator Privileges Required", msg);
            std::process::exit(1);
        }
        StartupElevationDecision::LoopBlocked => {
            let msg = "Tooly requires Windows Administrator privileges to manage services, registry policies, printers, and accounts.\n\nAutomatic UAC elevation did not grant an Administrator token. Please right-click tooly.exe and select 'Run as administrator'.";
            logger_dyn.error("Startup", msg);
            show_native_error_box("Tooly - Administrator Privileges Required", msg);
            std::process::exit(1);
        }
        StartupElevationDecision::Failed(err) => {
            let msg = format!(
                "Tooly could not automatically elevate to Administrator ({err}).\n\nPlease right-click tooly.exe and select 'Run as administrator'."
            );
            logger_dyn.error("Startup", &msg);
            show_native_error_box("Tooly - Administrator Privileges Required", &msg);
            std::process::exit(1);
        }
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("tooly-worker")
        .build()
    {
        Ok(rt) => Arc::new(rt),
        Err(err) => {
            let msg = format!("Failed to initialize Tokio async runtime: {err}");
            logger_dyn.error("Startup", &msg);
            show_native_error_box("Tooly Startup Error", &msg);
            std::process::exit(1);
        }
    };

    let services = AppServices::build(rt, file_logger);
    services.logger.info(
        "Startup",
        "Tooly Guided Care workbench initialized (frameless GPUI shell).",
    );

    gpui_kit::application()
        .with_assets(ToolyAssets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.bind_keys([
                KeyBinding::new("ctrl-k", OpenCommandPalette, None),
                KeyBinding::new("ctrl-j", ToggleActivityDrawer, None),
                KeyBinding::new("escape", CloseOverlay, None),
                KeyBinding::new("up", PaletteUp, Some("CommandPalette")),
                KeyBinding::new("down", PaletteDown, Some("CommandPalette")),
                KeyBinding::new("enter", PaletteConfirm, Some("CommandPalette")),
            ]);

            let bounds = Bounds::centered(None, size(px(920.0), px(640.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(780.0), px(520.0))),
                window_background: WindowBackgroundAppearance::MicaBackdrop,
                ..TitleBar::window_options()
            };

            let svc = Arc::clone(&services);
            gpui_kit::open_window(options, cx, move |window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
                tooly_win::sync_thread_windows_dark_mode(Theme::global(cx).is_dark());
                cx.new(|cx| ToolyWorkbench::new(svc, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

fn install_panic_hook(logger: Arc<dyn ActivityLogger>) {
    static PANIC_IN_PROGRESS: AtomicBool = AtomicBool::new(false);
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("Unhandled fatal panic: {info}");
        logger.error("CrashHandler", &msg);
        if !PANIC_IN_PROGRESS.swap(true, Ordering::SeqCst) {
            let msg_owned = msg.clone();
            if let Ok(handle) = std::thread::Builder::new()
                .name("tooly-crash-dialog".into())
                .spawn(move || {
                    show_native_error_box("Tooly Unexpected Error", &msg_owned);
                })
            {
                let _ = handle.join();
            }
        }
    }));
}

fn show_native_error_box(title: &str, message: &str) {
    let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let wide_msg: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = MessageBoxW(
            None,
            PCWSTR(wide_msg.as_ptr()),
            PCWSTR(wide_title.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}
