use crate::Result;
use crate::models::{CertExportFormat, CertStoreLocation, CertificateBackupResult};
use zeroize::Zeroizing;

/// Native certificate store operations (`CurrentUser` & `LocalMachine`, `.pfx` & `.cer`).
pub trait CertificateService: Send + Sync {
    fn export_certificates(
        &self,
        store_name: &str,
        location: CertStoreLocation,
        format: CertExportFormat,
        destination_dir: &str,
        password: Option<&Zeroizing<String>>,
    ) -> Result<CertificateBackupResult>;
}

/// Native Windows security identity and localgroup query abstraction.
pub trait HostIdentityProvider: Send + Sync {
    /// Returns account names belonging to local Administrators group (resolved by well-known SID S-1-5-32-544).
    fn local_administrators_members(&self) -> Vec<String>;
    fn current_username(&self) -> String;
    fn current_user_sid(&self) -> Option<String>;
    fn translate_account_to_sid(&self, account_name: &str) -> Option<String>;
}

/// Native Win32 spooler queue purge (`OpenPrinterW` / `SetPrinterW(PRINTER_CONTROL_PURGE)`).
pub trait PrinterNativeService: Send + Sync {
    fn purge_printer_queue_native(&self, printer_name: &str) -> Result<bool>;
}
