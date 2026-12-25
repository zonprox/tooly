use tooly_core::traits::PrinterNativeService;
use tooly_core::{Result, ToolyError};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, OpenPrinterW, PRINTER_CONTROL_PURGE, PRINTER_HANDLE, SetPrinterW,
};
use windows::core::PWSTR;

struct OwnedPrinter(PRINTER_HANDLE);

impl Drop for OwnedPrinter {
    fn drop(&mut self) {
        if !self.0.Value.is_null() {
            // SAFETY: Valid PRINTER_HANDLE opened by OpenPrinterW.
            unsafe {
                let _ = ClosePrinter(self.0);
            }
        }
    }
}

/// Native Win32 `winspool.drv` printer queue purge wrapper.
pub struct WinPrinterNativeService;

impl Default for WinPrinterNativeService {
    fn default() -> Self {
        Self::new()
    }
}

impl WinPrinterNativeService {
    pub fn new() -> Self {
        Self
    }
}

impl PrinterNativeService for WinPrinterNativeService {
    fn purge_printer_queue_native(&self, printer_name: &str) -> Result<bool> {
        let mut wide: Vec<u16> = printer_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: `wide` is null-terminated mutable UTF-16 buffer for OpenPrinterW.
        unsafe {
            OpenPrinterW(PWSTR(wide.as_mut_ptr()), &mut handle, None)
                .map_err(|e| ToolyError::Io(format!("OpenPrinterW('{printer_name}'): {e}")))?;
            let _guard = OwnedPrinter(handle);
            let ok = SetPrinterW(handle, 0, None, PRINTER_CONTROL_PURGE).is_ok();
            Ok(ok)
        }
    }
}
