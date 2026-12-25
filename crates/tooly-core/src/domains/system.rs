use crate::models::{
    ComponentCleanupResult, DismScanResult, SfcScanResult, StorageCleanupEstimate,
    StorageCleanupResult, TimeSyncResult, WindowsUpdateBlockResult, WindowsUpdateResetResult,
    WmiRepairResult,
};
use crate::safety::{AtomicRegistryService, ResourceGuard};
use crate::traits::{
    ActivityLogger, FileSystemService, ProcessRunner, RegistryService, RegistryValue,
};
use crate::{Result, ToolyError};
use chrono::{Duration as ChronoDuration, Utc};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_NTP_SERVERS: &str =
    "time.windows.com,0x9 time.cloudflare.com,0x9 pool.ntp.org,0x9";

const WU_POLICY_KEY: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";
const WU_AU_POLICY_KEY: &str = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
const WAAS_MEDIC_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\WaaSMedicSvc";

const WU_SERVICES: &[&str] = &["wuauserv", "cryptsvc", "bits", "msiserver"];
const WU_BLOCKER_SERVICES: &[&str] = &["wuauserv", "dosvc", "UsoSvc"];

const WU_DLLS: &[&str] = &[
    "atl.dll",
    "urlmon.dll",
    "mshtml.dll",
    "shdocvw.dll",
    "browseui.dll",
    "jscript.dll",
    "vbscript.dll",
    "scrrun.dll",
    "msxml.dll",
    "msxml3.dll",
    "msxml6.dll",
    "actxprxy.dll",
    "softpub.dll",
    "wintrust.dll",
    "dssenh.dll",
    "rsaenh.dll",
    "gpkcsp.dll",
    "sccbase.dll",
    "slbcsp.dll",
    "cryptdlg.dll",
    "oleaut32.dll",
    "ole32.dll",
    "shell32.dll",
    "initpki.dll",
    "wuapi.dll",
    "wuaueng.dll",
    "wuaueng1.dll",
    "wucltui.dll",
    "wups.dll",
    "wups2.dll",
    "wuweb.dll",
    "qmgr.dll",
    "qmgrprxy.dll",
    "wucltux.dll",
    "muweb.dll",
];

const LONG_CMD_TIMEOUT: Duration = Duration::from_secs(1800);
const STD_CMD_TIMEOUT: Duration = Duration::from_secs(60);

pub struct SystemHealthService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    resource_guard: Arc<ResourceGuard>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl SystemHealthService {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        resource_guard: Arc<ResourceGuard>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            resource_guard,
            logger,
        }
    }

    fn system_root(&self) -> String {
        self.fs
            .env_var("SystemRoot")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| r"C:\Windows".to_string())
    }

    fn log_info(&self, msg: impl AsRef<str>) {
        if let Some(l) = &self.logger {
            l.info("SystemHealth", msg);
        }
    }

    fn log_success(&self, msg: impl AsRef<str>) {
        if let Some(l) = &self.logger {
            l.success("SystemHealth", msg);
        }
    }

    fn log_warn(&self, msg: impl AsRef<str>) {
        if let Some(l) = &self.logger {
            l.warn("SystemHealth", msg);
        }
    }

    pub async fn run_dism_check_health(&self, ct: &CancellationToken) -> Result<DismScanResult> {
        self.log_info("Running DISM /CheckHealth...");
        let res = self
            .runner
            .run_async(
                "dism.exe",
                "/Online /Cleanup-Image /CheckHealth",
                None,
                LONG_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(DismScanResult {
            success: res.exit_code == 0,
            exit_code: res.exit_code,
            needs_reboot: false,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    pub async fn run_dism_scan_health(&self, ct: &CancellationToken) -> Result<DismScanResult> {
        self.log_info("Running DISM /ScanHealth...");
        let res = self
            .runner
            .run_async(
                "dism.exe",
                "/Online /Cleanup-Image /ScanHealth",
                None,
                LONG_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(DismScanResult {
            success: res.exit_code == 0,
            exit_code: res.exit_code,
            needs_reboot: false,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    pub async fn run_dism_restore_health(
        &self,
        source: Option<&str>,
        limit_access: bool,
        ct: &CancellationToken,
    ) -> Result<DismScanResult> {
        let mut args = String::from("/Online /Cleanup-Image /RestoreHealth");
        if let Some(src) = source.map(str::trim).filter(|s| !s.is_empty()) {
            args.push_str(&format!(" /Source:\"{src}\""));
        }
        if limit_access {
            args.push_str(" /LimitAccess");
        }
        self.log_info(format!("Running DISM {args}..."));

        let res = self
            .runner
            .run_async("dism.exe", &args, None, LONG_CMD_TIMEOUT, ct.clone())
            .await?;
        let needs_reboot = res.exit_code == 3010;
        let success = res.exit_code == 0 || needs_reboot;
        if success {
            self.log_success(format!(
                "DISM RestoreHealth finished (exit {}, reboot_required={needs_reboot}).",
                res.exit_code
            ));
        } else {
            self.log_warn(format!(
                "DISM RestoreHealth failed with exit code {}.",
                res.exit_code
            ));
        }

        Ok(DismScanResult {
            success,
            exit_code: res.exit_code,
            needs_reboot,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    pub async fn run_sfc_scan(&self, ct: &CancellationToken) -> Result<SfcScanResult> {
        self.log_info("Running SFC /scannow...");
        let res = self
            .runner
            .run_async("sfc.exe", "/scannow", None, LONG_CMD_TIMEOUT, ct.clone())
            .await?;

        let out_low = res.stdout.to_ascii_lowercase();
        let (success, violations, repaired) = if res.exit_code == 0 {
            if out_low.contains("repaired") {
                (true, true, true)
            } else {
                (true, false, false)
            }
        } else if res.exit_code == 1 || out_low.contains("repaired") {
            (true, true, true)
        } else {
            (false, true, false)
        };

        if success {
            self.log_success(format!(
                "SFC scan completed (violations={violations}, repaired={repaired})."
            ));
        } else {
            self.log_warn(format!("SFC scan failed with exit code {}.", res.exit_code));
        }

        Ok(SfcScanResult {
            success,
            exit_code: res.exit_code,
            integrity_violations_found: violations,
            successfully_repaired: repaired,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    pub async fn run_dism_sfc_pipeline(
        &self,
        source: Option<&str>,
        limit_access: bool,
        ct: &CancellationToken,
    ) -> Result<(DismScanResult, SfcScanResult)> {
        let dism = self
            .run_dism_restore_health(source, limit_access, ct)
            .await?;
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }
        let sfc = self.run_sfc_scan(ct).await?;
        Ok((dism, sfc))
    }

    pub async fn reset_windows_update_components(
        &self,
        ct: &CancellationToken,
    ) -> Result<WindowsUpdateResetResult> {
        self.log_info("Resetting Windows Update components...");
        let mut stopped = Vec::new();
        for &svc in WU_SERVICES {
            let res = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("stop {svc} /y"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            if res.exit_code == 0 || res.exit_code == 2 {
                stopped.push(svc.to_string());
            }
        }

        let sys_root = self.system_root();
        let stamp = Utc::now().format("%Y%m%d_%H%M%S");
        let mut renamed = Vec::new();

        let sd_dir = format!("{sys_root}\\SoftwareDistribution");
        if self.fs.dir_exists(&sd_dir) {
            let bak = format!("{sd_dir}.bak_{stamp}");
            if self.fs.move_dir(&sd_dir, &bak).is_ok() {
                renamed.push(bak);
            } else {
                let dl = format!("{sd_dir}\\Download");
                if self.fs.dir_exists(&dl) {
                    let _ = self.fs.delete_dir(&dl, true);
                    let _ = self.fs.create_dir_all(&dl);
                    renamed.push(format!("{dl} (Purged)"));
                }
            }
        }

        let cat_dir = format!("{sys_root}\\System32\\catroot2");
        if self.fs.dir_exists(&cat_dir) {
            let bak = format!("{cat_dir}.bak_{stamp}");
            if self.fs.move_dir(&cat_dir, &bak).is_ok() {
                renamed.push(bak);
            } else {
                renamed.push(format!("{cat_dir} (InUse)"));
            }
        }

        // Re-register all 35 Windows Update DLLs with bounded concurrency (4)
        let sem = Arc::new(Semaphore::new(4));
        let mut handles = Vec::with_capacity(WU_DLLS.len());
        for &dll in WU_DLLS {
            let permit = sem
                .clone()
                .acquire_owned()
                .await
                .map_err(|e| ToolyError::Process(e.to_string()))?;
            let runner = Arc::clone(&self.runner);
            let token = ct.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                runner
                    .run_async(
                        "regsvr32.exe",
                        &format!("/s {dll}"),
                        None,
                        STD_CMD_TIMEOUT,
                        token,
                    )
                    .await
                    .map(|r| r.exit_code == 0)
                    .unwrap_or(false)
            }));
        }

        let mut reregistered = 0usize;
        for h in handles {
            if h.await.unwrap_or(false) {
                reregistered += 1;
            }
        }

        let _ = self
            .runner
            .run_async(
                "netsh.exe",
                "winsock reset",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await;
        let _ = self
            .runner
            .run_async(
                "netsh.exe",
                "winhttp reset proxy",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await;

        let mut restarted = Vec::new();
        let mut failed_restarts = Vec::new();
        for &svc in WU_SERVICES {
            let start_mode = if svc == "msiserver" { "demand" } else { "auto" };
            let _ = self
                .runner
                .run_async(
                    "sc.exe",
                    &format!("config {svc} start= {start_mode}"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await;
            let res = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("start {svc}"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            if res.exit_code == 0 || res.exit_code == 2 {
                restarted.push(svc.to_string());
            } else {
                failed_restarts.push(svc.to_string());
            }
        }

        let success = failed_restarts.is_empty();
        let msg = if success {
            format!(
                "Windows Update reset completed ({reregistered}/{} DLLs registered, {} services restarted).",
                WU_DLLS.len(),
                restarted.len()
            )
        } else {
            format!(
                "Windows Update reset finished with warnings; failed to restart: {}",
                failed_restarts.join(", ")
            )
        };
        if success {
            self.log_success(&msg);
        } else {
            self.log_warn(&msg);
        }

        Ok(WindowsUpdateResetResult {
            success,
            stopped_services: stopped,
            renamed_directories: renamed,
            reregistered_dll_count: reregistered,
            restarted_services: restarted,
            message: msg,
        })
    }

    pub fn is_windows_updates_blocked(&self) -> bool {
        let no_auto = self
            .registry
            .get_u32(WU_AU_POLICY_KEY, "NoAutoUpdate")
            .unwrap_or(0);
        let disable_access = self
            .registry
            .get_u32(WU_POLICY_KEY, "DisableWindowsUpdateAccess")
            .unwrap_or(0);
        no_auto == 1 || disable_access == 1
    }

    pub async fn block_windows_updates(
        &self,
        ct: &CancellationToken,
    ) -> Result<WindowsUpdateBlockResult> {
        self.log_info("Blocking Windows Updates (services + atomic policy registry)...");
        let mut configured = Vec::new();
        for &svc in WU_BLOCKER_SERVICES {
            let _ = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("stop {svc} /y"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            let cfg = self
                .runner
                .run_async(
                    "sc.exe",
                    &format!("config {svc} start= disabled"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            if cfg.exit_code == 0 {
                configured.push(svc.to_string());
            }
        }
        let _ = self
            .runner
            .run_async("net.exe", "stop bits /y", None, STD_CMD_TIMEOUT, ct.clone())
            .await?;

        let mut backup_paths = Vec::new();
        let pol_res = self.atomic_registry.execute_atomic_mutation(
            WU_POLICY_KEY,
            "Block Windows Update Policies",
            |reg| {
                reg.create_key(WU_POLICY_KEY)?;
                reg.set_value(
                    WU_POLICY_KEY,
                    "DisableWindowsUpdateAccess",
                    &RegistryValue::DWord(1),
                )?;
                reg.set_value(
                    WU_POLICY_KEY,
                    "DoNotConnectToWindowsUpdateInternetLocations",
                    &RegistryValue::DWord(1),
                )?;
                reg.set_value(
                    WU_POLICY_KEY,
                    "SetDisableUXWUAccess",
                    &RegistryValue::DWord(1),
                )?;
                reg.set_value(
                    WU_POLICY_KEY,
                    "ExcludeWUDriversInQualityUpdate",
                    &RegistryValue::DWord(1),
                )?;
                reg.create_key(WU_AU_POLICY_KEY)?;
                reg.set_value(WU_AU_POLICY_KEY, "NoAutoUpdate", &RegistryValue::DWord(1))?;
                reg.set_value(WU_AU_POLICY_KEY, "AUOptions", &RegistryValue::DWord(1))?;
                Ok(true)
            },
        );
        if let Some(bp) = pol_res.backup_path.clone() {
            backup_paths.push(bp);
        }

        let medic_res = self.atomic_registry.execute_atomic_mutation(
            WAAS_MEDIC_KEY,
            "Disable WaaSMedicSvc Start Type",
            |reg| {
                reg.create_key(WAAS_MEDIC_KEY)?;
                reg.set_value(WAAS_MEDIC_KEY, "Start", &RegistryValue::DWord(4))?;
                Ok(true)
            },
        );
        if let Some(bp) = medic_res.backup_path.clone() {
            backup_paths.push(bp);
        }

        let policy_applied = pol_res.success && medic_res.success;
        let msg = if policy_applied {
            "Windows Updates blocked successfully.".to_string()
        } else {
            format!(
                "Windows Update block failed: {} / {}",
                pol_res.message, medic_res.message
            )
        };
        if policy_applied {
            self.log_success(&msg);
        } else {
            self.log_warn(&msg);
        }

        Ok(WindowsUpdateBlockResult {
            success: policy_applied,
            is_blocked: policy_applied,
            configured_services: configured,
            policy_applied,
            backup_paths,
            message: msg,
        })
    }

    pub async fn unblock_windows_updates(
        &self,
        ct: &CancellationToken,
    ) -> Result<WindowsUpdateBlockResult> {
        self.log_info("Unblocking Windows Updates and restoring servicing daemons...");
        let mut backup_paths = Vec::new();

        let pol_res = self.atomic_registry.execute_atomic_mutation(
            WU_POLICY_KEY,
            "Unblock Windows Update Policies",
            |reg| {
                if reg.key_exists(WU_POLICY_KEY) {
                    for val in [
                        "DisableWindowsUpdateAccess",
                        "DoNotConnectToWindowsUpdateInternetLocations",
                        "SetDisableUXWUAccess",
                        "ExcludeWUDriversInQualityUpdate",
                    ] {
                        let _ = reg.delete_value(WU_POLICY_KEY, val);
                    }
                }
                if reg.key_exists(WU_AU_POLICY_KEY) {
                    reg.set_value(WU_AU_POLICY_KEY, "NoAutoUpdate", &RegistryValue::DWord(0))?;
                    let _ = reg.delete_value(WU_AU_POLICY_KEY, "AUOptions");
                }
                Ok(true)
            },
        );
        if let Some(bp) = pol_res.backup_path.clone() {
            backup_paths.push(bp);
        }

        let medic_res = self.atomic_registry.execute_atomic_mutation(
            WAAS_MEDIC_KEY,
            "Restore WaaSMedicSvc Start Type",
            |reg| {
                reg.create_key(WAAS_MEDIC_KEY)?;
                reg.set_value(WAAS_MEDIC_KEY, "Start", &RegistryValue::DWord(3))?;
                Ok(true)
            },
        );
        if let Some(bp) = medic_res.backup_path.clone() {
            backup_paths.push(bp);
        }

        let mut configured = Vec::new();
        for &svc in WU_BLOCKER_SERVICES {
            let _ = self
                .runner
                .run_async(
                    "sc.exe",
                    &format!("config {svc} start= demand"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            let _ = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("start {svc}"),
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            configured.push(svc.to_string());
        }
        let _ = self
            .runner
            .run_async(
                "sc.exe",
                "config bits start= delayed-auto",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let _ = self
            .runner
            .run_async("net.exe", "start bits", None, STD_CMD_TIMEOUT, ct.clone())
            .await?;
        configured.push("bits".to_string());

        let ok = pol_res.success && medic_res.success;
        let msg = if ok {
            "Windows Updates unblocked and servicing daemons restored.".to_string()
        } else {
            "Failed to restore Windows Update policies cleanly.".to_string()
        };
        if ok {
            self.log_success(&msg);
        } else {
            self.log_warn(&msg);
        }

        Ok(WindowsUpdateBlockResult {
            success: ok,
            is_blocked: !ok,
            configured_services: configured,
            policy_applied: ok,
            backup_paths,
            message: msg,
        })
    }

    pub async fn sync_system_time(
        &self,
        ntp_servers: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<TimeSyncResult> {
        let peers = ntp_servers
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_NTP_SERVERS)
            .to_string();
        self.log_info(format!("Syncing W32Time with NTP peers: {peers}"));

        let _ = self
            .runner
            .run_async(
                "net.exe",
                "stop w32time /y",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let _ = self
            .runner
            .run_async(
                "w32tm.exe",
                "/unregister",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let reg_res = self
            .runner
            .run_async("w32tm.exe", "/register", None, STD_CMD_TIMEOUT, ct.clone())
            .await?;
        let registered = reg_res.exit_code == 0;

        let _ = self
            .runner
            .run_async(
                "sc.exe",
                "config w32time start= auto",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let start_res = self
            .runner
            .run_async(
                "net.exe",
                "start w32time",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let started = start_res.exit_code == 0 || start_res.exit_code == 2;

        let _ = self
            .runner
            .run_async(
                "w32tm.exe",
                &format!("/config /manualpeerlist:\"{peers}\" /syncfromflags:manual,domhier /reliable:YES /update"),
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let sync_res = self
            .runner
            .run_async(
                "w32tm.exe",
                "/resync /force",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let resynced = sync_res.exit_code == 0;
        let success = registered && started && resynced;

        let msg = if success {
            format!("System clock synchronized against {peers}.")
        } else {
            format!(
                "Time sync incomplete (registered={registered}, started={started}, resynced={resynced})."
            )
        };
        if success {
            self.log_success(&msg);
        } else {
            self.log_warn(&msg);
        }

        Ok(TimeSyncResult {
            success,
            ntp_servers: peers,
            service_registered: registered,
            service_started: started,
            resynced,
            output: sync_res.stdout,
            message: msg,
        })
    }

    pub async fn repair_wmi_repository(&self, ct: &CancellationToken) -> Result<WmiRepairResult> {
        self.log_info("Verifying and salvaging WMI repository...");
        let verify = self
            .runner
            .run_async(
                "winmgmt.exe",
                "/verifyrepository",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let is_consistent =
            verify.exit_code == 0 || verify.stdout.to_ascii_lowercase().contains("consistent");

        let salvage = self
            .runner
            .run_async(
                "winmgmt.exe",
                "/salvagerepository",
                None,
                STD_CMD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let salvaged =
            salvage.exit_code == 0 || salvage.stdout.to_ascii_lowercase().contains("salvaged");

        let mut reset = false;
        let mut combined_out = format!("{}\n{}", verify.stdout.trim(), salvage.stdout.trim());

        if !is_consistent && !salvaged {
            let reset_res = self
                .runner
                .run_async(
                    "winmgmt.exe",
                    "/resetrepository",
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            reset = reset_res.exit_code == 0;
            combined_out.push('\n');
            combined_out.push_str(reset_res.stdout.trim());
        }

        let success = is_consistent || salvaged || reset;
        Ok(WmiRepairResult {
            success,
            is_consistent,
            salvaged,
            reset,
            output: combined_out.trim().to_string(),
        })
    }

    pub async fn clean_win_sxs(
        &self,
        reset_base: bool,
        ct: &CancellationToken,
    ) -> Result<ComponentCleanupResult> {
        let args = if reset_base {
            "/Online /Cleanup-Image /StartComponentCleanup /ResetBase"
        } else {
            "/Online /Cleanup-Image /StartComponentCleanup"
        };
        self.log_info(format!("Running WinSxS cleanup: dism.exe {args}"));
        let res = self
            .runner
            .run_async("dism.exe", args, None, LONG_CMD_TIMEOUT, ct.clone())
            .await?;
        Ok(ComponentCleanupResult {
            success: res.exit_code == 0,
            exit_code: res.exit_code,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    /// Read-only pre-scan estimating reclaimable storage before deleting any files.
    pub fn estimate_storage_cleanup(&self, temp_age_hours: i64) -> StorageCleanupEstimate {
        let sys_root = self.system_root();
        let cutoff = Utc::now() - ChronoDuration::hours(temp_age_hours.max(0));
        let mut est = StorageCleanupEstimate::default();

        // 1. WU Downloads
        let wu_dl = format!("{sys_root}\\SoftwareDistribution\\Download");
        for f in self.fs.enumerate_files(&wu_dl, true) {
            if let Ok(sz) = self.fs.file_size(&f) {
                est.wu_download_bytes = est.wu_download_bytes.saturating_add(sz);
                est.file_count += 1;
            }
        }

        // 2. Delivery Optimization
        for dir in [
            format!(
                "{sys_root}\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"
            ),
            format!("{sys_root}\\SoftwareDistribution\\DeliveryOptimization"),
        ] {
            for f in self.fs.enumerate_files(&dir, true) {
                if let Ok(sz) = self.fs.file_size(&f) {
                    est.delivery_opt_bytes = est.delivery_opt_bytes.saturating_add(sz);
                    est.file_count += 1;
                }
            }
        }

        // 3. Crash Dumps & Archived Logs
        for f in self.collect_dump_and_archived_logs(&sys_root) {
            if let Ok(sz) = self.fs.file_size(&f) {
                est.crash_dump_and_archive_bytes =
                    est.crash_dump_and_archive_bytes.saturating_add(sz);
                est.file_count += 1;
            }
        }

        // 4. Temp (> age threshold)
        for dir in [format!("{sys_root}\\Temp"), self.fs.temp_dir()] {
            for f in self.fs.enumerate_files(&dir, true) {
                if let Ok(mtime) = self.fs.last_write_time_utc(&f)
                    && mtime <= cutoff
                    && let Ok(sz) = self.fs.file_size(&f)
                {
                    est.temp_bytes = est.temp_bytes.saturating_add(sz);
                    est.file_count += 1;
                }
            }
        }

        est
    }

    pub async fn run_unified_disk_cleanup(
        &self,
        temp_age_hours: i64,
        reset_base: bool,
        save_manifest_path: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<StorageCleanupResult> {
        self.log_info(format!(
            "Starting Unified Storage Cleanup (temp_age>{temp_age_hours}h, reset_base={reset_base})..."
        ));
        let sys_root = self.system_root();
        let cutoff = Utc::now() - ChronoDuration::hours(temp_age_hours.max(0));

        let mut bytes_reclaimed = 0u64;
        let mut files_deleted = 0usize;
        let mut files_skipped = 0usize;
        let mut cleaned_targets = Vec::new();
        let mut errors = Vec::new();
        let mut manifest_candidates = Vec::new();

        // Target 1: WinSxS Component Store
        let sxs = self.clean_win_sxs(reset_base, ct).await?;
        if sxs.success {
            cleaned_targets.push("WinSxS Component Store".to_string());
        } else {
            errors.push(format!(
                "WinSxS cleanup returned exit code {}",
                sxs.exit_code
            ));
        }

        // Target 2: Windows Update Download Cache
        let wu_dl = format!("{sys_root}\\SoftwareDistribution\\Download");
        if self.fs.dir_exists(&wu_dl) {
            let _ = self
                .runner
                .run_async(
                    "net.exe",
                    "stop wuauserv /y",
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await;
            let wu_files = self.fs.enumerate_files(&wu_dl, true);
            manifest_candidates.extend(wu_files.iter().cloned());
            self.purge_file_list(
                &wu_files,
                None,
                &mut bytes_reclaimed,
                &mut files_deleted,
                &mut files_skipped,
                &mut errors,
            );
            let _ = self
                .runner
                .run_async(
                    "net.exe",
                    "start wuauserv",
                    None,
                    STD_CMD_TIMEOUT,
                    ct.clone(),
                )
                .await;
            cleaned_targets.push("Windows Update Download Cache".to_string());
        }

        // Target 3: Delivery Optimization Cache
        let do_dirs = [
            format!(
                "{sys_root}\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization\\Cache"
            ),
            format!("{sys_root}\\SoftwareDistribution\\DeliveryOptimization"),
        ];
        let mut do_cleaned = false;
        for dir in &do_dirs {
            if self.fs.dir_exists(dir) {
                let files = self.fs.enumerate_files(dir, true);
                manifest_candidates.extend(files.iter().cloned());
                self.purge_file_list(
                    &files,
                    None,
                    &mut bytes_reclaimed,
                    &mut files_deleted,
                    &mut files_skipped,
                    &mut errors,
                );
                do_cleaned = true;
            }
        }
        if do_cleaned {
            cleaned_targets.push("Delivery Optimization Cache".to_string());
        }

        // Target 4: Crash Dumps & Archived CBS/DISM Logs (strictly preserving CBS.log & dism.log)
        let dump_files = self.collect_dump_and_archived_logs(&sys_root);
        if !dump_files.is_empty() {
            manifest_candidates.extend(dump_files.iter().cloned());
            self.purge_file_list(
                &dump_files,
                None,
                &mut bytes_reclaimed,
                &mut files_deleted,
                &mut files_skipped,
                &mut errors,
            );
            cleaned_targets.push("System Crash Dumps & Archived Logs".to_string());
        }

        // Target 5: Temporary File Caches (> temp_age_hours)
        let temp_dirs = [format!("{sys_root}\\Temp"), self.fs.temp_dir()];
        let mut temp_candidates = Vec::new();
        for dir in &temp_dirs {
            if self.fs.dir_exists(dir) {
                temp_candidates.extend(self.fs.enumerate_files(dir, true));
            }
        }

        // Optional CleanupManifest saved BEFORE purging temp candidates if requested
        let mut saved_manifest_path = None;
        if let Some(mpath) = save_manifest_path {
            manifest_candidates.extend(temp_candidates.iter().cloned());
            if let Ok(manifest) = self
                .resource_guard
                .generate_cleanup_manifest(&sys_root, &manifest_candidates, ct)
                .await
                && self.resource_guard.save_manifest(&manifest, mpath).is_ok()
            {
                saved_manifest_path = Some(mpath.to_string());
            }
        }

        if !temp_candidates.is_empty() {
            self.purge_file_list(
                &temp_candidates,
                Some(cutoff),
                &mut bytes_reclaimed,
                &mut files_deleted,
                &mut files_skipped,
                &mut errors,
            );
            cleaned_targets.push(format!("Temporary Caches (>{temp_age_hours}h)"));
        }

        self.log_success(format!(
            "Unified Storage Cleanup finished: reclaimed {} ({files_deleted} deleted, {files_skipped} skipped).",
            crate::utilities::formatters::format_bytes(bytes_reclaimed)
        ));

        Ok(StorageCleanupResult {
            success: errors.is_empty(),
            bytes_reclaimed,
            files_deleted,
            files_skipped,
            cleaned_targets,
            errors,
            manifest_path: saved_manifest_path,
        })
    }

    fn collect_dump_and_archived_logs(&self, sys_root: &str) -> Vec<String> {
        let mut targets = Vec::new();
        let mem_dmp = format!("{sys_root}\\MEMORY.DMP");
        if self.fs.file_exists(&mem_dmp) {
            targets.push(mem_dmp);
        }

        let minidump_dir = format!("{sys_root}\\Minidump");
        for f in self.fs.enumerate_files(&minidump_dir, false) {
            if f.to_ascii_lowercase().ends_with(".dmp") {
                targets.push(f);
            }
        }

        let cbs_dir = format!("{sys_root}\\Logs\\CBS");
        for f in self.fs.enumerate_files(&cbs_dir, false) {
            if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                let low = name.to_ascii_lowercase();
                if low != "cbs.log" && low.starts_with("cbspersist_") {
                    targets.push(f);
                }
            }
        }

        let dism_dir = format!("{sys_root}\\Logs\\DISM");
        for f in self.fs.enumerate_files(&dism_dir, false) {
            if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                let low = name.to_ascii_lowercase();
                if low != "dism.log" && low.starts_with("dism.log.") {
                    targets.push(f);
                }
            }
        }

        targets
    }

    fn purge_file_list(
        &self,
        files: &[String],
        cutoff_utc: Option<chrono::DateTime<Utc>>,
        bytes_reclaimed: &mut u64,
        files_deleted: &mut usize,
        files_skipped: &mut usize,
        errors: &mut Vec<String>,
    ) {
        for file in files {
            if let Some(cutoff) = cutoff_utc {
                match self.fs.last_write_time_utc(file) {
                    Ok(mtime) if mtime > cutoff => {
                        *files_skipped += 1;
                        continue;
                    }
                    Err(_) => {
                        *files_skipped += 1;
                        continue;
                    }
                    _ => {}
                }
            }

            if self.fs.is_file_locked(file) {
                *files_skipped += 1;
                continue;
            }

            let size = self.fs.file_size(file).unwrap_or(0);
            match self.fs.delete_file(file) {
                Ok(()) => {
                    *bytes_reclaimed = bytes_reclaimed.saturating_add(size);
                    *files_deleted += 1;
                }
                Err(err) => {
                    *files_skipped += 1;
                    errors.push(format!("Failed to delete '{file}': {err}"));
                }
            }
        }
    }
}
