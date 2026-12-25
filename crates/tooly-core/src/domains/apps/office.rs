use crate::Result;
use crate::models::{GdiAuditResult, OfficeAppRepairResult, OfficeScrubResult, OperationResult};
use crate::safety::{AtomicRegistryService, ProcessLockGuard};
use crate::traits::{
    ActivityLogger, FileSystemService, ProcessRunner, RegistryService, RegistryValue,
};
use chrono::Utc;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Expanded 24-entry Microsoft Office / M365 process signatures.
pub const OFFICE_PROCESS_NAMES: &[&str] = &[
    "WINWORD",
    "EXCEL",
    "POWERPNT",
    "OUTLOOK",
    "ONENOTE",
    "MSACCESS",
    "MSPUB",
    "VISIO",
    "WINPROJ",
    "OFFICECLICKTORUN",
    "MSOIA",
    "MSOSYNC",
    "LYNC",
    "COMMUNICATOR",
    "TEAMS",
    "MS-TEAMS",
    "ONEDRIVE",
    "GROOVE",
    "INFOPATH",
    "SDXHELPER",
    "SDXHELPERBGT",
    "AI",
    "WEBVIEWHOST",
    "OSPPSVC",
];

const OFFICE_SERVICES: &[&str] = &["ClickToRunSvc", "OfficeSvc", "ose"];
const STD_TIMEOUT: Duration = Duration::from_secs(60);
const REPAIR_TIMEOUT: Duration = Duration::from_secs(1800);

const FORBIDDEN_ROOTS: &[&str] = &[
    "c:\\",
    "c:\\windows",
    "c:\\program files",
    "c:\\program files (x86)",
    "c:\\programdata",
    "c:\\users",
];

pub struct OfficeService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl OfficeService {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            lock_guard,
            logger,
        }
    }

    fn app_data(&self) -> String {
        self.fs
            .env_var("APPDATA")
            .unwrap_or_else(|| r"C:\Users\Default\AppData\Roaming".into())
    }

    fn local_app_data(&self) -> String {
        self.fs
            .env_var("LOCALAPPDATA")
            .unwrap_or_else(|| r"C:\Users\Default\AppData\Local".into())
    }

    fn program_data(&self) -> String {
        self.fs
            .env_var("PROGRAMDATA")
            .unwrap_or_else(|| r"C:\ProgramData".into())
    }

    fn program_files(&self) -> String {
        self.fs
            .env_var("PROGRAMFILES")
            .unwrap_or_else(|| r"C:\Program Files".into())
    }

    pub async fn terminate_office_processes(
        &self,
        timeout: Option<Duration>,
        ct: &CancellationToken,
    ) -> bool {
        self.lock_guard
            .ensure_processes_closed(OFFICE_PROCESS_NAMES, timeout, true, ct)
            .await
    }

    pub async fn repair_click_to_run_service(&self, ct: &CancellationToken) -> Result<bool> {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
            .await;

        let _ = self
            .runner
            .run_async(
                "sc.exe",
                "config ClickToRunSvc start= auto",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let start = self
            .runner
            .run_async(
                "net.exe",
                "start ClickToRunSvc",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;

        let releases_dir = format!(
            "{}\\Microsoft\\ClickToRun\\ProductReleases",
            self.program_data()
        );
        if self.fs.dir_exists(&releases_dir) {
            for f in self.fs.enumerate_files(&releases_dir, true) {
                if f.to_ascii_lowercase().ends_with(".xml")
                    && self.fs.file_size(&f).unwrap_or(1) == 0
                {
                    let _ = self.fs.delete_file(&f);
                }
            }
        }

        Ok(start.exit_code == 0 || start.exit_code == 2)
    }

    pub async fn run_click_to_run_repair(
        &self,
        online: bool,
        ct: &CancellationToken,
    ) -> Result<crate::models::ProcessExecutionResult> {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
            .await;

        let full_exe = format!(
            "{}\\Common Files\\Microsoft Shared\\ClickToRun\\OfficeClickToRun.exe",
            self.program_files()
        );
        let exe = if self.fs.file_exists(&full_exe) {
            full_exe
        } else {
            "OfficeClickToRun.exe".into()
        };
        let repair_type = if online { "FullRepair" } else { "QuickRepair" };
        let args = format!(
            "scenario=Repair platform=x64 culture=en-us RepairType={repair_type} DisplayLevel=True forceappshutdown=True"
        );
        self.runner
            .run_async(&exe, &args, None, REPAIR_TIMEOUT, ct.clone())
            .await
    }

    pub async fn reset_office_identity_cache(&self, ct: &CancellationToken) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
            .await;

        let id_key = r"HKCU\Software\Microsoft\Office\16.0\Common\Identity";
        let reg_res = self.atomic_registry.execute_atomic_mutation(
            id_key,
            "Reset Office WAM/OneAuth Identity Registry",
            |reg| {
                let ids = format!("{id_key}\\Identities");
                if reg.key_exists(&ids) {
                    reg.delete_key(&ids, true)?;
                }
                let profs = format!("{id_key}\\Profiles");
                if reg.key_exists(&profs) {
                    reg.delete_key(&profs, true)?;
                }
                Ok(true)
            },
        );

        let local = self.local_app_data();
        for dir in [
            format!("{local}\\Microsoft\\IdentityCache"),
            format!("{local}\\Microsoft\\OneAuth"),
            format!(
                "{local}\\Packages\\Microsoft.AAD.BrokerPlugin_cw5n1h2txyewy\\AC\\TokenBroker\\Accounts"
            ),
        ] {
            if self.fs.dir_exists(&dir) {
                let _ = self.fs.delete_dir(&dir, true);
            }
        }

        reg_res
    }

    pub async fn set_hardware_acceleration(
        &self,
        disable: bool,
        ct: &CancellationToken,
    ) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
            .await;
        self.set_hardware_acceleration_core(disable)
    }

    fn set_hardware_acceleration_core(&self, disable: bool) -> OperationResult {
        let val = RegistryValue::DWord(u32::from(disable));
        let root = r"HKCU\Software\Microsoft\Office\16.0";
        let keys = [
            format!("{root}\\Common\\Graphics"),
            format!("{root}\\Word\\Options"),
            format!("{root}\\Excel\\Options"),
            format!("{root}\\PowerPoint\\Options"),
        ];
        let mut last_backup = None;
        for key in &keys {
            let is_ppt = key.ends_with("PowerPoint\\Options");
            let res = self.atomic_registry.execute_atomic_mutation(
                key,
                "Configure Office Hardware Acceleration",
                |reg| {
                    reg.create_key(key)?;
                    reg.set_value(key, "DisableHardwareAcceleration", &val)?;
                    if is_ppt {
                        reg.set_value(key, "DisableSlideShowHardwareAcceleration", &val)?;
                    }
                    Ok(true)
                },
            );
            if !res.success {
                return res;
            }
            last_backup = res.backup_path;
        }
        OperationResult::ok_with_backup(
            format!(
                "Office hardware acceleration {} across suite.",
                if disable { "disabled" } else { "enabled" }
            ),
            last_backup,
        )
    }

    // ---- Word ----
    pub fn reset_word_normal_dotm(&self) -> bool {
        let normal = format!("{}\\Microsoft\\Templates\\Normal.dotm", self.app_data());
        if self.fs.file_exists(&normal) {
            let stamp = Utc::now().format("%Y%m%d_%H%M%S");
            let bak = format!("{normal}.bak_{stamp}");
            return self.fs.move_file(&normal, &bak).is_ok();
        }
        false
    }

    pub fn disable_word_startup_addins(&self) -> usize {
        let dirs = [
            format!("{}\\Microsoft\\Word\\STARTUP", self.app_data()),
            format!(
                "{}\\Microsoft Office\\root\\Office16\\STARTUP",
                self.program_files()
            ),
        ];
        let mut disabled = 0usize;
        for dir in &dirs {
            if !self.fs.dir_exists(dir) {
                continue;
            }
            for f in self.fs.enumerate_files(dir, false) {
                let low = f.to_ascii_lowercase();
                if (low.ends_with(".dotm") || low.ends_with(".wll"))
                    && self.fs.move_file(&f, &format!("{f}.disabled")).is_ok()
                {
                    disabled += 1;
                }
            }
        }
        disabled
    }

    pub fn reset_word_registry_data(&self) -> OperationResult {
        let word_key = r"HKCU\Software\Microsoft\Office\16.0\Word";
        self.atomic_registry.execute_atomic_mutation(
            word_key,
            "Reset Word Data & Options Registry",
            |reg| {
                for sub in ["Data", "Options"] {
                    let full = format!("{word_key}\\{sub}");
                    if reg.key_exists(&full) {
                        reg.delete_key(&full, true)?;
                    }
                }
                Ok(true)
            },
        )
    }

    pub fn clean_word_lock_files(&self, directory: Option<&str>) -> usize {
        let root = directory
            .map(str::to_string)
            .unwrap_or_else(|| self.app_data());
        if !self.fs.dir_exists(&root) {
            return 0;
        }
        let mut count = 0usize;
        for f in self.fs.enumerate_files(&root, true) {
            if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                let low = name.to_ascii_lowercase();
                let is_lock =
                    (low.starts_with("~$") && low.ends_with(".docx")) || low.ends_with(".asd");
                if is_lock && !self.fs.is_file_locked(&f) && self.fs.delete_file(&f).is_ok() {
                    count += 1;
                }
            }
        }
        count
    }

    pub async fn word_quick_repair(&self, ct: &CancellationToken) -> OfficeAppRepairResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(&["WINWORD"], Some(Duration::from_secs(3)), true, ct)
            .await;

        let dotm = self.reset_word_normal_dotm();
        let addins = self.disable_word_startup_addins();
        let reg = self.reset_word_registry_data();
        let locks = self.clean_word_lock_files(None);

        OfficeAppRepairResult {
            app_name: "Microsoft Word".into(),
            normal_dotm_reset: dotm,
            addins_disabled_count: addins,
            registry_reset: reg.success,
            locks_removed_count: locks,
            success: reg.success,
            message: format!(
                "Word Quick Repair completed (Normal.dotm={dotm}, addins={addins}, locks={locks})."
            ),
        }
    }

    // ---- Excel ----
    pub fn isolate_excel_xlstart(&self) -> usize {
        let dirs = [
            format!("{}\\Microsoft\\Excel\\XLSTART", self.app_data()),
            format!(
                "{}\\Microsoft Office\\root\\Office16\\XLSTART",
                self.program_files()
            ),
        ];
        let stamp = Utc::now().format("%Y%m%d_%H%M%S");
        let mut isolated = 0usize;
        for dir in &dirs {
            if !self.fs.dir_exists(dir) {
                continue;
            }
            for f in self.fs.enumerate_files(dir, false) {
                if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                    let low = name.to_ascii_lowercase();
                    if low.starts_with("personal.xls") {
                        let _ = self.fs.copy_file(&f, &format!("{f}.bak_{stamp}"), true);
                    } else if self
                        .fs
                        .move_file(&f, &format!("{f}.isolated.{stamp}"))
                        .is_ok()
                    {
                        isolated += 1;
                    }
                }
            }
        }
        isolated
    }

    pub fn reset_excel_ui_cache(&self) -> bool {
        let app_dir = format!("{}\\Microsoft\\Excel", self.app_data());
        let mut any = false;
        for file in ["Excel16.xlb", "Excel.officeUI", "Excel.qat"] {
            let p = format!("{app_dir}\\{file}");
            if self.fs.file_exists(&p) && self.fs.delete_file(&p).is_ok() {
                any = true;
            }
        }
        let web_cache = format!(
            "{}\\Microsoft\\Office\\16.0\\WebServiceCache",
            self.local_app_data()
        );
        if self.fs.dir_exists(&web_cache) && self.fs.delete_dir(&web_cache, true).is_ok() {
            any = true;
        }
        any
    }

    pub fn repair_excel_dde_and_calculation(&self) -> OperationResult {
        let key = r"HKCU\Software\Microsoft\Office\16.0\Excel\Options";
        self.atomic_registry.execute_atomic_mutation(
            key,
            "Repair Excel DDE & Calculation Mode",
            |reg| {
                reg.create_key(key)?;
                reg.set_value(key, "IgnoreRemoteRequests", &RegistryValue::DWord(0))?;
                reg.set_value(key, "Calculation", &RegistryValue::DWord(1))?;
                Ok(true)
            },
        )
    }

    pub fn purge_excel_resiliency(&self) -> OperationResult {
        let key = r"HKCU\Software\Microsoft\Office\16.0\Excel\Resiliency\DisabledItems";
        self.atomic_registry.execute_atomic_mutation(
            key,
            "Purge Excel Resiliency DisabledItems",
            |reg| {
                if reg.key_exists(key) {
                    reg.delete_key(key, true)?;
                }
                Ok(true)
            },
        )
    }

    pub fn audit_and_mitigate_gdi_leaks(
        &self,
        warning_threshold: u32,
        kill_threshold: u32,
        allow_kill: bool,
    ) -> Vec<GdiAuditResult> {
        let mut results = Vec::new();
        for proc_info in self.runner.processes_by_name("EXCEL") {
            let gdi = self.runner.gdi_handle_count(proc_info.pid).unwrap_or(0);
            let flagged = gdi >= warning_threshold;
            let terminated = if allow_kill && gdi >= kill_threshold {
                self.runner.kill_process_tree(proc_info.pid)
            } else {
                false
            };
            let message = if terminated {
                format!(
                    "EXCEL PID {} exceeded kill threshold ({gdi} GDI handles); terminated.",
                    proc_info.pid
                )
            } else if flagged {
                format!(
                    "EXCEL PID {} flagged with {gdi} GDI handles (warning >= {warning_threshold}).",
                    proc_info.pid
                )
            } else {
                format!("EXCEL PID {} healthy ({gdi} GDI handles).", proc_info.pid)
            };
            results.push(GdiAuditResult {
                pid: proc_info.pid,
                process_name: proc_info.name,
                gdi_handle_count: gdi,
                flagged,
                terminated,
                message,
            });
        }
        results
    }

    pub async fn excel_quick_repair(&self, ct: &CancellationToken) -> OfficeAppRepairResult {
        let gdi_pre = self.audit_and_mitigate_gdi_leaks(5000, 8000, true);
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(&["EXCEL"], Some(Duration::from_secs(3)), true, ct)
            .await;

        let isolated = self.isolate_excel_xlstart();
        let ui_reset = self.reset_excel_ui_cache();
        let dde = self.repair_excel_dde_and_calculation();
        let res = self.purge_excel_resiliency();

        OfficeAppRepairResult {
            app_name: "Microsoft Excel".into(),
            normal_dotm_reset: ui_reset,
            addins_disabled_count: isolated,
            registry_reset: dde.success && res.success,
            locks_removed_count: gdi_pre.iter().filter(|g| g.terminated).count(),
            success: dde.success && res.success,
            message: format!(
                "Excel Quick Repair completed (isolated={isolated}, ui_cache={ui_reset}, dde_ok={}).",
                dde.success
            ),
        }
    }

    // ---- PowerPoint ----
    pub fn purge_powerpoint_cache(&self) -> bool {
        let cache = format!(
            "{}\\Microsoft\\Office\\16.0\\PowerPoint\\Cache",
            self.local_app_data()
        );
        if self.fs.dir_exists(&cache) {
            return self.fs.delete_dir(&cache, true).is_ok();
        }
        false
    }

    pub fn purge_powerpoint_resiliency(&self) -> OperationResult {
        let key = r"HKCU\Software\Microsoft\Office\16.0\PowerPoint\Resiliency\DisabledItems";
        self.atomic_registry
            .execute_atomic_mutation(key, "Purge PowerPoint Resiliency", |reg| {
                if reg.key_exists(key) {
                    reg.delete_key(key, true)?;
                }
                Ok(true)
            })
    }

    pub async fn powerpoint_quick_repair(&self, ct: &CancellationToken) -> OfficeAppRepairResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(&["POWERPNT"], Some(Duration::from_secs(3)), true, ct)
            .await;

        let cache = self.purge_powerpoint_cache();
        let res = self.purge_powerpoint_resiliency();
        let hw = self.set_hardware_acceleration_core(true);

        OfficeAppRepairResult {
            app_name: "Microsoft PowerPoint".into(),
            normal_dotm_reset: cache,
            addins_disabled_count: 0,
            registry_reset: res.success && hw.success,
            locks_removed_count: 0,
            success: res.success && hw.success,
            message: format!(
                "PowerPoint Quick Repair completed (cache={cache}, resiliency={}, hw_accel_off={}).",
                res.success, hw.success
            ),
        }
    }

    // ---- 6-Phase Clean Uninstaller & Scrubber ----
    pub async fn scrub_office_suite_cleanly(&self, ct: &CancellationToken) -> OfficeScrubResult {
        if let Some(l) = &self.logger {
            l.warn(
                "OfficeService",
                "Starting 6-phase Clean Office Suite Scrubber...",
            );
        }

        // Phase 1: Terminate all 24 Office processes
        let mut terminated = 0usize;
        for &name in OFFICE_PROCESS_NAMES {
            if self.runner.is_process_running(name) {
                let _ = self.runner.stop_process(name, Duration::from_secs(5), true);
                terminated += 1;
            }
        }
        let _ = self
            .lock_guard
            .ensure_processes_closed(OFFICE_PROCESS_NAMES, Some(Duration::from_secs(3)), true, ct)
            .await;

        // Phase 2: Disable & stop Office services
        let mut services_stopped = 0usize;
        for &svc in OFFICE_SERVICES {
            let _ = self
                .runner
                .run_async(
                    "sc.exe",
                    &format!("config {svc} start= disabled"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await;
            if let Ok(r) = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("stop {svc} /y"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await
                && (r.exit_code == 0 || r.exit_code == 2)
            {
                services_stopped += 1;
            }
        }

        // Phase 3: Remove scheduled tasks
        let tasks_removed = self
            .runner
            .run_async(
                "schtasks.exe",
                r#"/delete /tn "\Microsoft\Office" /f"#,
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);

        // Phase 4: Atomic-backed Office registry tree removal
        let mut backup_paths = Vec::new();
        let mut reg_ok = true;
        for key in [
            r"HKLM\SOFTWARE\Microsoft\Office",
            r"HKCU\Software\Microsoft\Office",
            r"HKLM\SOFTWARE\Microsoft\AppVISV",
        ] {
            if self.registry.key_exists(key) {
                let res = self.atomic_registry.execute_atomic_mutation(
                    key,
                    "Office Scrubber Registry Cleanup",
                    |reg| {
                        reg.delete_key(key, true)?;
                        Ok(true)
                    },
                );
                if let Some(bp) = res.backup_path {
                    backup_paths.push(bp);
                }
                reg_ok = reg_ok && res.success;
            }
        }

        // Phase 5: License token cleanup
        let mut files_deleted = 0usize;
        let tokens = format!(
            "{}\\Microsoft\\OfficeSoftwareProtectionPlatform\\tokens.dat",
            self.program_data()
        );
        if self.fs.file_exists(&tokens) && self.fs.delete_file(&tokens).is_ok() {
            files_deleted += 1;
        }

        // Phase 6: Guarded Office residual filesystem roots
        let guarded_dirs = [
            format!("{}\\Microsoft\\ClickToRun", self.program_data()),
            format!("{}\\Microsoft\\Office", self.local_app_data()),
            format!("{}\\Microsoft Office\\root", self.program_files()),
        ];
        for dir in &guarded_dirs {
            if is_safe_subpath(dir)
                && self.fs.dir_exists(dir)
                && self.fs.delete_dir(dir, true).is_ok()
            {
                files_deleted += 1;
            }
        }

        let msg = format!(
            "6-phase Office Scrubber finished (procs={terminated}, svcs={services_stopped}, reg={reg_ok}, artifacts={files_deleted})."
        );
        OfficeScrubResult {
            processes_terminated: terminated,
            services_stopped,
            tasks_removed,
            registry_cleaned: reg_ok,
            files_deleted,
            backup_paths,
            success: reg_ok,
            message: msg,
        }
    }
}

fn is_safe_subpath(path: &str) -> bool {
    let norm = path
        .trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    if norm.len() < 12 {
        return false;
    }
    !FORBIDDEN_ROOTS.contains(&norm.as_str())
}
