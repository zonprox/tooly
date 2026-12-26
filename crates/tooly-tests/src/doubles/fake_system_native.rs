use parking_lot::Mutex;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{
    CertExportFormat, CertStoreLocation, CertificateBackupResult, TelemetrySnapshot,
};
use tooly_core::traits::{
    CertificateService, ElevationRelaunchOutcome, ElevationService, FileSystemService,
    HostIdentityProvider, PrinterNativeService, SystemTelemetryService,
};
use tooly_core::{BoxFuture, Result};
use zeroize::Zeroizing;

pub struct FakeCertificateStore {
    fs: Arc<dyn FileSystemService>,
    cert_count: Mutex<usize>,
}

impl FakeCertificateStore {
    pub fn new(fs: Arc<dyn FileSystemService>, cert_count: usize) -> Self {
        Self {
            fs,
            cert_count: Mutex::new(cert_count),
        }
    }

    pub fn set_cert_count(&self, count: usize) {
        *self.cert_count.lock() = count;
    }
}

impl CertificateService for FakeCertificateStore {
    fn export_certificates(
        &self,
        store_name: &str,
        location: CertStoreLocation,
        format: CertExportFormat,
        destination_dir: &str,
        _password: Option<&Zeroizing<String>>,
    ) -> Result<CertificateBackupResult> {
        let count = *self.cert_count.lock();
        if count == 0 {
            return Ok(CertificateBackupResult {
                store_name: store_name.to_string(),
                location,
                format,
                exported_count: 0,
                export_path: None,
                success: true,
                message: format!(
                    "No certificates found in {}\\{store_name}; skipped empty export.",
                    location.as_str()
                ),
            });
        }
        self.fs.create_dir_all(destination_dir)?;
        let ext = match format {
            CertExportFormat::Pfx => "pfx",
            CertExportFormat::Cer => "cer",
        };
        let path = format!(
            "{}\\{}_{}_Certificates.{ext}",
            destination_dir.trim_end_matches(['\\', '/']),
            location.as_str(),
            store_name
        );
        self.fs.write_bytes(&path, b"FAKE_CERT_BYTES")?;
        Ok(CertificateBackupResult {
            store_name: store_name.to_string(),
            location,
            format,
            exported_count: count,
            export_path: Some(path),
            success: true,
            message: format!("Exported {count} certificate(s)."),
        })
    }
}

pub struct FakeHostIdentity {
    admin_members: Mutex<Vec<String>>,
    current_user: Mutex<String>,
    current_sid: Mutex<Option<String>>,
}

impl Default for FakeHostIdentity {
    fn default() -> Self {
        Self {
            admin_members: Mutex::new(vec!["Administrator".into(), "LocalOps".into()]),
            current_user: Mutex::new("TestUser".into()),
            current_sid: Mutex::new(Some("S-1-5-21-1000-1000-1000-1001".into())),
        }
    }
}

impl FakeHostIdentity {
    pub fn set_admin_members(&self, members: Vec<String>) {
        *self.admin_members.lock() = members;
    }

    pub fn set_current_user(&self, name: &str, sid: Option<&str>) {
        *self.current_user.lock() = name.to_string();
        *self.current_sid.lock() = sid.map(str::to_string);
    }
}

impl HostIdentityProvider for FakeHostIdentity {
    fn local_administrators_members(&self) -> Vec<String> {
        self.admin_members.lock().clone()
    }

    fn current_username(&self) -> String {
        self.current_user.lock().clone()
    }

    fn current_user_sid(&self) -> Option<String> {
        self.current_sid.lock().clone()
    }

    fn translate_account_to_sid(&self, account_name: &str) -> Option<String> {
        if account_name.eq_ignore_ascii_case("Administrator") {
            Some("S-1-5-21-1000-1000-1000-500".into())
        } else {
            Some(format!(
                "S-1-5-21-1000-1000-1000-{}",
                account_name.len() + 1000
            ))
        }
    }
}

#[derive(Default)]
pub struct FakePrinterNative {
    pub purged: Mutex<Vec<String>>,
}

impl PrinterNativeService for FakePrinterNative {
    fn purge_printer_queue_native(&self, printer_name: &str) -> Result<bool> {
        self.purged.lock().push(printer_name.to_string());
        Ok(true)
    }
}

pub struct FakeElevation {
    elevated: Mutex<bool>,
    relaunch_outcome: Mutex<ElevationRelaunchOutcome>,
    relaunch_calls: Mutex<Vec<Vec<String>>>,
}

impl FakeElevation {
    pub fn new(elevated: bool) -> Self {
        Self {
            elevated: Mutex::new(elevated),
            relaunch_outcome: Mutex::new(ElevationRelaunchOutcome::Relaunched),
            relaunch_calls: Mutex::new(Vec::new()),
        }
    }

    pub fn set_elevated(&self, val: bool) {
        *self.elevated.lock() = val;
    }

    pub fn set_relaunch_outcome(&self, outcome: ElevationRelaunchOutcome) {
        *self.relaunch_outcome.lock() = outcome;
    }

    pub fn relaunch_calls(&self) -> Vec<Vec<String>> {
        self.relaunch_calls.lock().clone()
    }
}

impl ElevationService for FakeElevation {
    fn is_elevated(&self) -> bool {
        *self.elevated.lock()
    }

    fn relaunch_elevated(&self, args: &[String]) -> ElevationRelaunchOutcome {
        self.relaunch_calls.lock().push(args.to_vec());
        self.relaunch_outcome.lock().clone()
    }
}

pub struct FakeTelemetry {
    snapshot: Mutex<TelemetrySnapshot>,
}

impl FakeTelemetry {
    pub fn new(snapshot: TelemetrySnapshot) -> Self {
        Self {
            snapshot: Mutex::new(snapshot),
        }
    }
}

impl SystemTelemetryService for FakeTelemetry {
    fn get_snapshot_async<'a>(
        &'a self,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, TelemetrySnapshot> {
        Box::pin(async move { self.snapshot.lock().clone() })
    }
}
