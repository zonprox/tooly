#![windows_subsystem = "windows"]

mod executor;
mod services;
mod state;
mod theme;
mod ui;

use crate::services::AppServices;
use crate::ui::shell::ToolyWorkbench;
use gpui_kit::component::theme::Theme;
use gpui_kit::{
    AppContext as _, Bounds, KeyBinding, TaskExt as _, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, px, size,
};
use std::sync::Arc;
use tooly_core::safety::ElevationGuard;
use tooly_core::traits::{ActivityLogger, ElevationService};
use tooly_win::{FileActivityLogger, WinElevationService};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::PCWSTR;

gpui_kit::actions!(
    tooly,
    [OpenCommandPalette, ToggleActivityDrawer, CloseOverlay]
);

fn main() {
    let file_logger = Arc::new(FileActivityLogger::new(None));
    let logger_dyn: Arc<dyn ActivityLogger> = file_logger.clone();

    install_panic_hook(Arc::clone(&logger_dyn));

    // Runtime elevation safety gate (manifest requests Administrator; double-checked at runtime).
    let native_elev: Arc<dyn ElevationService> = Arc::new(WinElevationService::new());
    let guard = ElevationGuard::new(Some(native_elev));
    if !guard.is_elevated() {
        let msg = "Tooly requires Windows Administrator privileges to manage services, registry policies, printers, and accounts.\n\nPlease right-click tooly.exe and select 'Run as administrator'.";
        logger_dyn.error("Startup", msg);
        show_native_error_box("Tooly - Administrator Privileges Required", msg);
        std::process::exit(1);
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
        "Tooly workbench initialized (native GPU GPUI shell).",
    );

    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.bind_keys([
                KeyBinding::new("ctrl-k", OpenCommandPalette, None),
                KeyBinding::new("ctrl-j", ToggleActivityDrawer, None),
                KeyBinding::new("escape", CloseOverlay, None),
            ]);

            let bounds = Bounds::centered(None, size(px(1040.0), px(660.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(840.0), px(520.0))),
                window_background: WindowBackgroundAppearance::MicaBackdrop,
                titlebar: Some(TitlebarOptions {
                    title: Some("Tooly - Windows Workstation Administration Workbench".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let svc = Arc::clone(&services);
            gpui_kit::open_window(options, cx, move |window, cx| {
                Theme::sync_system_appearance(Some(window), cx);
                cx.new(|cx| ToolyWorkbench::new(svc, window, cx))
            })
            .detach_and_log_err(cx);
        });
}

fn install_panic_hook(logger: Arc<dyn ActivityLogger>) {
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("Unhandled fatal panic: {info}");
        logger.error("CrashHandler", &msg);
        show_native_error_box("Tooly Unexpected Error", &msg);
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
