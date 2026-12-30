pub mod appx_catalog;
pub mod browser_catalog;
pub mod browser_engine;
pub mod system_catalog;
pub mod system_engine;

use crate::Result;
use crate::domains::tuning::browser_catalog::{CHROME_UBLOCK_FORCELIST, CHROME_UBLOCK_ID};
use crate::domains::tuning::browser_engine::{
    apply_browser_plan, clear_browser_policies, export_browser_policies_reg, inspect_browsers,
    merge_ublock_forcelist,
};
use crate::domains::tuning::system_catalog::parse_os_build;
use crate::domains::tuning::system_engine::{
    inspect_services, inspect_tweaks, restart_explorer, revert_windows_debloat,
    run_windows_debloat, scan_bloat_apps,
};
use crate::models::{
    BloatAppStatus, BrowserDebloatPlan, BrowserDebloatReceipt, BrowserPolicyApplyResult,
    BrowserSelection, OperationResult, SupportedBrowser, TweakEnvironmentScan, WindowsDebloatPlan,
    WindowsDebloatReceipt,
};
use crate::safety::{AtomicRegistryService, ProcessLockGuard, RegistryBackupTarget};
use crate::traits::{
    ActivityLogger, FileSystemService, ProcessRunner, RegistryService, RegistryValue, WmiService,
};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub use appx_catalog::{
    BLOAT_APP_CATALOG, PROTECTED_APPX_DENYLIST, find_bloat_app_spec, is_protected_appx,
};
pub use browser_catalog::{policies_for, ublock_forcelist_spec};
pub use system_catalog::{
    BLOAT_SERVICE_CATALOG, SYSTEM_TWEAK_CATALOG, parse_os_build as parse_windows_build,
};

const STD_TIMEOUT: Duration = Duration::from_secs(60);

/// Clean-room native Windows Tweak, AppX Bloatware, Browser Policy (Chrome/Edge),
/// and default application handler service. Zero remote script downloads or execution.
pub struct TuningService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    wmi: Option<Arc<dyn WmiService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl TuningService {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        wmi: Option<Arc<dyn WmiService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            lock_guard,
            wmi,
            logger,
        }
    }

    fn resolve_os_build(&self, os_build_str: &str) -> Option<u32> {
        parse_os_build(os_build_str).or_else(|| {
            self.registry
                .get_string(
                    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                    "CurrentBuildNumber",
                )
                .and_then(|s| parse_os_build(&s))
        })
    }

    // ==================== Live System & Browser Discovery ====================

    /// Fast read-only Registry & filesystem probe (no PowerShell spawn).
    pub fn scan_fast(&self, os_build_str: &str) -> TweakEnvironmentScan {
        let os_build = self.resolve_os_build(os_build_str);
        let is_windows_11 = os_build.is_none_or(|b| b >= 22_000);
        let tweaks = inspect_tweaks(self.registry.as_ref(), os_build);
        let services = inspect_services(self.registry.as_ref(), os_build);
        let browsers = inspect_browsers(self.registry.as_ref(), self.fs.as_ref());
        TweakEnvironmentScan {
            os_build,
            is_windows_11,
            tweaks,
            services,
            bloat_apps: Vec::new(),
            bloat_scanned: false,
            browsers,
        }
    }

    /// Full system scan including live installed/provisioned AppX bloatware discovery.
    pub async fn scan_full(
        &self,
        os_build_str: &str,
        ct: &CancellationToken,
    ) -> Result<TweakEnvironmentScan> {
        let mut scan = self.scan_fast(os_build_str);
        scan.bloat_apps = self.scan_bloat_apps(ct).await?;
        scan.bloat_scanned = true;
        Ok(scan)
    }

    pub async fn scan_bloat_apps(&self, ct: &CancellationToken) -> Result<Vec<BloatAppStatus>> {
        scan_bloat_apps(
            self.runner.as_ref(),
            self.fs.as_ref(),
            self.registry.as_ref(),
            self.logger.as_deref(),
            ct,
        )
        .await
    }

    // ==================== Windows Debloat Execution ====================

    pub async fn run_windows_debloat(
        &self,
        plan: &WindowsDebloatPlan,
        os_build_str: &str,
        ct: &CancellationToken,
    ) -> Result<WindowsDebloatReceipt> {
        let os_build = self.resolve_os_build(os_build_str);
        run_windows_debloat(
            self.registry.as_ref(),
            self.fs.as_ref(),
            &self.atomic_registry,
            self.runner.as_ref(),
            self.wmi.as_deref(),
            self.logger.as_deref(),
            plan,
            os_build,
            ct,
        )
        .await
    }

    pub async fn revert_windows_debloat(
        &self,
        tweak_ids: &[String],
        service_ids: &[String],
        restart_exp: bool,
        ct: &CancellationToken,
    ) -> Result<WindowsDebloatReceipt> {
        revert_windows_debloat(
            self.registry.as_ref(),
            &self.atomic_registry,
            self.runner.as_ref(),
            self.logger.as_deref(),
            tweak_ids,
            service_ids,
            restart_exp,
            ct,
        )
        .await
    }

    pub async fn restart_explorer(&self, ct: &CancellationToken) -> bool {
        restart_explorer(self.runner.as_ref(), ct).await
    }

    // ==================== Browser Debloat (Chrome & Edge) ====================

    pub fn run_browser_debloat(&self, plan: &BrowserDebloatPlan) -> BrowserDebloatReceipt {
        apply_browser_plan(&self.atomic_registry, self.logger.as_deref(), plan)
    }

    pub fn clear_browser_policies(&self, browser: SupportedBrowser) -> BrowserPolicyApplyResult {
        clear_browser_policies(&self.atomic_registry, self.logger.as_deref(), browser)
    }

    pub fn export_browser_policies_reg(
        &self,
        selection: &BrowserSelection,
        dest_path: &str,
    ) -> Result<usize> {
        export_browser_policies_reg(self.fs.as_ref(), selection, dest_path)
    }

    // ==================== Default Application Handlers ====================

    pub async fn set_default_browser(
        &self,
        browser_exe: &str,
        open_settings: bool,
        ct: &CancellationToken,
    ) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(&["chrome"], Some(Duration::from_secs(3)), true, ct)
            .await;
        let res = self.set_default_browser_core(browser_exe, ct).await;
        if open_settings {
            let _ = self
                .runner
                .run_async(
                    "explorer.exe",
                    "ms-settings:defaultapps",
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await;
        }
        res
    }

    pub(crate) async fn set_default_browser_core(
        &self,
        browser_exe: &str,
        ct: &CancellationToken,
    ) -> OperationResult {
        let _ = self
            .runner
            .run_async(
                browser_exe,
                "--make-default-browser",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await;
        let targets = [
            RegistryBackupTarget::Values {
                key_path: r"HKCU\Software\Classes\.htm".into(),
                value_names: vec![String::new()],
            },
            RegistryBackupTarget::Values {
                key_path: r"HKCU\Software\Classes\.html".into(),
                value_names: vec![String::new()],
            },
        ];
        self.atomic_registry.execute_atomic_batch_mutation(
            &targets,
            "Associate .htm/.html with ChromeHTML",
            |reg| {
                reg.create_key(r"HKCU\Software\Classes\.htm")?;
                reg.set_value(
                    r"HKCU\Software\Classes\.htm",
                    "",
                    &RegistryValue::String("ChromeHTML".into()),
                )?;
                reg.create_key(r"HKCU\Software\Classes\.html")?;
                reg.set_value(
                    r"HKCU\Software\Classes\.html",
                    "",
                    &RegistryValue::String("ChromeHTML".into()),
                )?;
                Ok(true)
            },
        )
    }

    pub async fn set_default_pdf_viewer(
        &self,
        pdf_exe: &str,
        open_settings: bool,
        ct: &CancellationToken,
    ) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(
                &["FoxitPDFReader", "FoxitReader"],
                Some(Duration::from_secs(3)),
                true,
                ct,
            )
            .await;
        let res = self.set_default_pdf_viewer_core(pdf_exe, ct).await;
        if open_settings {
            let _ = self
                .runner
                .run_async(
                    "explorer.exe",
                    "ms-settings:defaultapps",
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await;
        }
        res
    }

    pub(crate) async fn set_default_pdf_viewer_core(
        &self,
        pdf_exe: &str,
        ct: &CancellationToken,
    ) -> OperationResult {
        let _ = self
            .runner
            .run_async(pdf_exe, "/register", None, STD_TIMEOUT, ct.clone())
            .await;
        self.atomic_registry.execute_atomic_mutation(
            r"HKCU\Software\Classes\.pdf",
            "Associate .pdf with FoxitPDFReader.Document",
            |reg| {
                reg.create_key(r"HKCU\Software\Classes\.pdf")?;
                reg.set_value(
                    r"HKCU\Software\Classes\.pdf",
                    "",
                    &RegistryValue::String("FoxitPDFReader.Document".into()),
                )?;
                Ok(true)
            },
        )
    }

    pub async fn configure_ublock_origin_lite_policy(
        &self,
        ct: &CancellationToken,
    ) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(&["chrome"], Some(Duration::from_secs(3)), true, ct)
            .await;
        self.configure_ublock_origin_lite_core()
    }

    pub(crate) fn configure_ublock_origin_lite_core(&self) -> OperationResult {
        let chrome_root = SupportedBrowser::Chrome.policy_root();
        let targets = [RegistryBackupTarget::FullKey(format!(
            r"{chrome_root}\ExtensionInstallForcelist"
        ))];
        self.atomic_registry.execute_atomic_batch_mutation(
            &targets,
            "Enforce Chrome uBlock Origin Lite",
            |reg| {
                merge_ublock_forcelist(
                    reg,
                    chrome_root,
                    true,
                    CHROME_UBLOCK_ID,
                    CHROME_UBLOCK_FORCELIST,
                )?;
                Ok(true)
            },
        )
    }
}
