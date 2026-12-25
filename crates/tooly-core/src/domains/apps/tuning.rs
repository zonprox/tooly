use crate::models::{DebloatExecutionResult, OperationResult};
use crate::safety::{AtomicRegistryService, ProcessLockGuard};
use crate::traits::{
    ActivityLogger, FileSystemService, NetworkService, ProcessRunner, RegistryValue,
};
use crate::{Result, ToolyError};
use chrono::Utc;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub const DEFAULT_WIN11_DEBLOAT_URL: &str = "https://debloat.raphi.re/";
pub const DEFAULT_BROWSER_DEBLOAT_URL: &str = "https://debloat.yashg.dev/install.ps1";
pub const DEFAULT_WINUTIL_URL: &str =
    "https://raw.githubusercontent.com/ChrisTitusTech/winutil/main/winutil.ps1";
pub const DEFAULT_SOPHIA_URL: &str =
    "https://raw.githubusercontent.com/farag2/Sophia-Script-for-Windows/master/Install.ps1";

const ALLOWED_DIRECT_HOSTS: &[&str] = &["debloat.raphi.re", "debloat.yashg.dev"];
const ALLOWED_GITHUB_HOSTS: &[&str] = &["github.com", "raw.githubusercontent.com"];
const ALLOWED_GITHUB_PREFIXES: &[&str] = &[
    "/christitustech/winutil/",
    "/farag2/sophia-script-for-windows/",
    "/raphire/win11debloat/",
];

const UBLOCK_ORIGIN_LITE_POLICY: &str =
    "ddkjiahejlhfcafbddmgiahcphecmpfh;https://clients2.google.com/service/update2/crx";

const STD_TIMEOUT: Duration = Duration::from_secs(60);
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(600);

struct TempScriptGuard {
    fs: Arc<dyn FileSystemService>,
    path: String,
}

impl Drop for TempScriptGuard {
    fn drop(&mut self) {
        if self.fs.file_exists(&self.path) {
            let _ = self.fs.delete_file(&self.path);
        }
    }
}

/// Default application handlers, Chrome Enterprise policies, and hardened debloat script runner.
pub struct TuningService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    atomic_registry: Arc<AtomicRegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    network: Arc<dyn NetworkService>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl TuningService {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        atomic_registry: Arc<AtomicRegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        network: Arc<dyn NetworkService>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            atomic_registry,
            lock_guard,
            network,
            logger,
        }
    }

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
        let r1 = self.atomic_registry.execute_atomic_mutation(
            r"HKCU\Software\Classes\.htm",
            "Associate .htm with ChromeHTML",
            |reg| {
                reg.create_key(r"HKCU\Software\Classes\.htm")?;
                reg.set_value(
                    r"HKCU\Software\Classes\.htm",
                    "",
                    &RegistryValue::String("ChromeHTML".into()),
                )?;
                Ok(true)
            },
        );
        let r2 = self.atomic_registry.execute_atomic_mutation(
            r"HKCU\Software\Classes\.html",
            "Associate .html with ChromeHTML",
            |reg| {
                reg.create_key(r"HKCU\Software\Classes\.html")?;
                reg.set_value(
                    r"HKCU\Software\Classes\.html",
                    "",
                    &RegistryValue::String("ChromeHTML".into()),
                )?;
                Ok(true)
            },
        );
        if r1.success && r2.success {
            OperationResult::ok_with_backup("Default browser policy applied.", r2.backup_path)
        } else {
            OperationResult::fail("Failed to update default browser registry associations.")
        }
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
        let hklm = r"HKLM\SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist";
        let hkcu = r"HKCU\SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist";
        let r1 = self.atomic_registry.execute_atomic_mutation(
            hklm,
            "Enforce Chrome uBlock Origin Lite (HKLM)",
            |reg| {
                reg.create_key(hklm)?;
                reg.set_value(
                    hklm,
                    "1",
                    &RegistryValue::String(UBLOCK_ORIGIN_LITE_POLICY.into()),
                )?;
                Ok(true)
            },
        );
        let r2 = self.atomic_registry.execute_atomic_mutation(
            hkcu,
            "Enforce Chrome uBlock Origin Lite (HKCU)",
            |reg| {
                reg.create_key(hkcu)?;
                reg.set_value(
                    hkcu,
                    "1",
                    &RegistryValue::String(UBLOCK_ORIGIN_LITE_POLICY.into()),
                )?;
                Ok(true)
            },
        );
        if r1.success && r2.success {
            OperationResult::ok_with_backup(
                "Chrome Enterprise ExtensionInstallForcelist configured for uBlock Origin Lite.",
                r2.backup_path,
            )
        } else {
            OperationResult::fail("Failed to apply Chrome uBlock Origin Lite policy.")
        }
    }

    /// Validates HTTPS, exact host whitelist, and exact GitHub repository prefixes (no subdomain bypass).
    pub fn validate_debloat_url(script_url: &str) -> Result<()> {
        let trimmed = script_url.trim();
        let Some(rest) = trimmed.strip_prefix("https://") else {
            return Err(ToolyError::SecurityViolation(
                "Only HTTPS script URLs are permitted.".into(),
            ));
        };
        let (host_port, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        // Reject userinfo (`@`) and ports to prevent host confusion
        if host_port.contains('@') || host_port.contains(':') || host_port.is_empty() {
            return Err(ToolyError::SecurityViolation(format!(
                "Disallowed authority in script URL '{trimmed}'."
            )));
        }

        let host_low = host_port.to_ascii_lowercase();
        if ALLOWED_DIRECT_HOSTS.contains(&host_low.as_str()) {
            return Ok(());
        }

        if ALLOWED_GITHUB_HOSTS.contains(&host_low.as_str()) {
            let path_low = path.to_ascii_lowercase();
            if ALLOWED_GITHUB_PREFIXES
                .iter()
                .any(|prefix| path_low.starts_with(prefix))
            {
                return Ok(());
            }
            return Err(ToolyError::SecurityViolation(format!(
                "GitHub repository path '{path}' is not in the approved whitelist."
            )));
        }

        Err(ToolyError::SecurityViolation(format!(
            "Domain '{host_low}' is not in the approved debloat whitelist."
        )))
    }

    pub async fn launch_win11_debloat(
        &self,
        custom_url: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<DebloatExecutionResult> {
        self.execute_debloat_script(
            "Win11Debloat",
            custom_url.unwrap_or(DEFAULT_WIN11_DEBLOAT_URL),
            ct,
        )
        .await
    }

    pub async fn launch_browser_debloat(
        &self,
        custom_url: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<DebloatExecutionResult> {
        self.execute_debloat_script(
            "BrowserDebloat",
            custom_url.unwrap_or(DEFAULT_BROWSER_DEBLOAT_URL),
            ct,
        )
        .await
    }

    pub async fn execute_debloat_script(
        &self,
        tool_name: &str,
        script_url: &str,
        ct: &CancellationToken,
    ) -> Result<DebloatExecutionResult> {
        if tool_name.trim().is_empty() || script_url.trim().is_empty() {
            return Err(ToolyError::Validation(
                "Tool name and script URL cannot be empty.".into(),
            ));
        }

        // Strict HTTPS + exact domain/repo whitelist (throws SecurityViolation)
        Self::validate_debloat_url(script_url)?;

        // Pre-flight internet reachability
        let online = self
            .network
            .ping_host("1.1.1.1", Duration::from_secs(2))
            .await
            || self
                .network
                .ping_host("github.com", Duration::from_secs(2))
                .await;
        if !online {
            return Ok(DebloatExecutionResult {
                tool_name: tool_name.into(),
                script_url: script_url.into(),
                syntax_valid: false,
                execution_success: false,
                exit_code: -1,
                temp_cleaned_up: true,
                output: String::new(),
                message: "Pre-flight internet connectivity check failed.".into(),
            });
        }

        let payload = match self.network.download_string(script_url, ct.clone()).await {
            Ok(s) if !s.trim().is_empty() => s,
            _ => {
                return Ok(DebloatExecutionResult {
                    tool_name: tool_name.into(),
                    script_url: script_url.into(),
                    syntax_valid: false,
                    execution_success: false,
                    exit_code: -1,
                    temp_cleaned_up: true,
                    output: String::new(),
                    message: "Downloaded script payload was empty or unreachable.".into(),
                });
            }
        };

        let low = payload.to_ascii_lowercase();
        if low.contains("<!doctype html")
            || low.contains("<html")
            || low.contains("<head")
            || low.contains("<body")
        {
            return Ok(DebloatExecutionResult {
                tool_name: tool_name.into(),
                script_url: script_url.into(),
                syntax_valid: false,
                execution_success: false,
                exit_code: -2,
                temp_cleaned_up: true,
                output: String::new(),
                message: "Rejected payload: received HTML landing/error page instead of PowerShell script.".into(),
            });
        }

        let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let safe_name: String = tool_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let temp_script = format!(
            "{}\\tooly_{safe_name}_{ts}.ps1",
            self.fs.temp_dir().trim_end_matches(['\\', '/'])
        );
        self.fs.write_string(&temp_script, &payload)?;
        let _cleanup = TempScriptGuard {
            fs: Arc::clone(&self.fs),
            path: temp_script.clone(),
        };

        if let Some(l) = &self.logger {
            l.info(
                "TuningService",
                format!("Executing isolated verified script '{tool_name}' from '{script_url}'..."),
            );
        }

        let exec = self
            .runner
            .run_async(
                "powershell.exe",
                &format!(
                    "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File \"{temp_script}\""
                ),
                None,
                SCRIPT_TIMEOUT,
                ct.clone(),
            )
            .await?;

        drop(_cleanup);
        let cleaned = !self.fs.file_exists(&temp_script);

        Ok(DebloatExecutionResult {
            tool_name: tool_name.into(),
            script_url: script_url.into(),
            syntax_valid: true,
            execution_success: exec.exit_code == 0,
            exit_code: exec.exit_code,
            temp_cleaned_up: cleaned,
            output: exec.stdout,
            message: if exec.exit_code == 0 {
                format!("{tool_name} completed successfully.")
            } else {
                format!("{tool_name} exited with code {}.", exec.exit_code)
            },
        })
    }
}
