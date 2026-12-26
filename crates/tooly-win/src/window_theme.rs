//! Safe Win32 DWM helpers for synchronizing Windows 11 Mica dark/light backdrop mode.

use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::EnumThreadWindows;
use windows::core::BOOL;

/// Applies `DWMWA_USE_IMMERSIVE_DARK_MODE` to all top-level windows owned by the current UI thread
/// so Windows 11 Mica backdrops and frame chrome match runtime Light/Dark theme toggles.
pub fn sync_thread_windows_dark_mode(dark: bool) {
    unsafe extern "system" fn enum_thread_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let dark_flag = BOOL::from(lparam.0 != 0);
        // SAFETY: `hwnd` is a valid top-level window enumerated on the current thread and
        // `dark_flag` is a valid 4-byte Win32 BOOL for DWMWA_USE_IMMERSIVE_DARK_MODE.
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark_flag).cast::<c_void>(),
                std::mem::size_of::<BOOL>() as u32,
            );
        }
        BOOL(1)
    }

    // SAFETY: `GetCurrentThreadId` has no preconditions and `EnumThreadWindows` invokes the
    // callback synchronously before returning.
    unsafe {
        let tid = GetCurrentThreadId();
        let _ = EnumThreadWindows(tid, Some(enum_thread_window), LPARAM(isize::from(dark)));
    }
}
