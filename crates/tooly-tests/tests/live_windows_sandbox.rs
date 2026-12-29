//! Opt-in live Windows host verification tests.
//! Every test isolates state inside a UUID-scoped HKCU key and `%TEMP%` directory
//! with RAII Drop cleanup guaranteeing zero host residue.

use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;
use tooly_core::models::LogLevel;
use tooly_core::safety::{AtomicRegistryService, ResourceGuard};
use tooly_core::traits::{
    ActivityLogger, ElevationService, FileSystemService, HostIdentityProvider, NetworkService,
    ProcessRunner, RegistryService, RegistryValue, SystemTelemetryService, WmiService,
};
use tooly_win::{
    FileActivityLogger, WinElevationService, WinFileSystemService, WinHostIdentityProvider,
    WinNetworkService, WinProcessRunner, WinRegistryService, WinTelemetryService, WinWmiService,
};
use uuid::Uuid;

struct RegCleanupGuard {
    reg: Arc<WinRegistryService>,
    key_path: String,
}

impl Drop for RegCleanupGuard {
    fn drop(&mut self) {
        if self.reg.key_exists(&self.key_path) {
            let _ = self.reg.delete_key(&self.key_path, true);
        }
    }
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_registry_atomic_rollback_and_zero_residue() {
    let reg = Arc::new(WinRegistryService::new());
    let fs = Arc::new(WinFileSystemService::new());
    let tmp = TempDir::new().unwrap();
    let sandbox_key = format!(r"HKCU\Software\Tooly_LiveTest_{}", Uuid::new_v4().simple());
    let _guard = RegCleanupGuard {
        reg: reg.clone(),
        key_path: sandbox_key.clone(),
    };

    reg.create_key(&sandbox_key).unwrap();
    reg.set_value(&sandbox_key, "Original", &RegistryValue::DWord(77))
        .unwrap();

    let atomic = AtomicRegistryService::new(
        reg.clone(),
        fs,
        None,
        tmp.path().to_string_lossy().into_owned(),
    );

    let res = atomic.execute_atomic_mutation(&sandbox_key, "Live Rollback Check", |r| {
        r.set_value(&sandbox_key, "Original", &RegistryValue::DWord(999))?;
        r.set_value(&sandbox_key, "Rogue", &RegistryValue::String("bad".into()))?;
        Ok(false)
    });
    assert!(!res.success);
    assert_eq!(reg.get_u32(&sandbox_key, "Original"), Some(77));
    assert!(!reg.value_exists(&sandbox_key, "Rogue"));
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_filesystem_sha256_shortcut_and_logger() {
    let fs = Arc::new(WinFileSystemService::new());
    let tmp = TempDir::new().unwrap();
    let logger = FileActivityLogger::new(Some(tmp.path()));
    logger.log(LogLevel::Info, "LiveTest", "Hello live Windows");

    let log_file = logger.current_log_file_path();
    assert!(log_file.exists());
    let log_bytes = std::fs::read(&log_file).unwrap();
    assert!(!log_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    let sample = tmp.path().join("sample.bin");
    let sample_str = sample.to_string_lossy().into_owned();
    fs.write_bytes(&sample_str, b"tooly-live-sha256").unwrap();

    let rg = ResourceGuard::new(fs.clone(), None);
    let ct = CancellationToken::new();
    let h1 = rg.compute_sha256(&sample_str, &ct).await.unwrap();
    assert_eq!(h1.len(), 64);

    // Genuine COM IShellLinkW .lnk creation
    let lnk = tmp.path().join("ToolyTest.lnk");
    fs.create_shortcut(
        &lnk.to_string_lossy(),
        r"C:\Windows\System32\notepad.exe",
        None,
    )
    .unwrap();
    assert!(lnk.exists());
    assert!(std::fs::metadata(&lnk).unwrap().len() > 64);
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_process_network_wmi_security_and_telemetry() {
    let runner = Arc::new(WinProcessRunner::new());
    let ct = CancellationToken::new();
    let res = runner
        .run_async(
            "cmd.exe",
            "/c echo tooly_ok",
            None,
            Duration::from_secs(10),
            ct.clone(),
        )
        .await
        .unwrap();
    assert_eq!(res.exit_code, 0);
    assert!(res.stdout.contains("tooly_ok"));

    let net = Arc::new(WinNetworkService::new(runner));
    assert!(net.ping_host("127.0.0.1", Duration::from_secs(2)).await);
    let _adapters = net.get_adapters();

    let wmi = WinWmiService::new();
    let os_rows = wmi
        .query("SELECT Caption FROM Win32_OperatingSystem", r"root\cimv2")
        .unwrap();
    assert!(!os_rows.is_empty());

    let host_id = WinHostIdentityProvider::new();
    assert!(!host_id.current_username().is_empty());
    assert!(!host_id.local_administrators_members().is_empty());

    let _elevated = WinElevationService::new().is_elevated();

    let tel = WinTelemetryService::new(net);
    let snap = tel.get_snapshot_async(ct).await;
    assert!(!snap.os_description.is_empty());
    assert!(snap.memory_total_bytes > 0);
    assert!(snap.system_drive_total_bytes > 0);
}
