use crate::domains::apps::tuning::TuningService;
use crate::domains::apps::winget_parser::WingetCliParser;
use crate::models::{
    AppCatalogItem, AppInstallMode, AppInstallResult, ProcessExecutionResult, WingetInstalledApp,
    WingetPackage, WingetStatus, WingetUpdateItem,
};
use crate::safety::ProcessLockGuard;
use crate::traits::{
    ActivityLogger, FileSystemService, NetworkService, ProcessRunner, RegistryService,
};
use crate::{Result, ToolyError};
use chrono::Utc;
use regex::Regex;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const QUERY_TIMEOUT: Duration = Duration::from_secs(60);
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);

struct TempFileGuard {
    fs: Arc<dyn FileSystemService>,
    path: String,
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if self.fs.file_exists(&self.path) {
            let _ = self.fs.delete_file(&self.path);
        }
    }
}

/// Unified Software & Winget Management Engine consolidating the 10-app enterprise bundle
/// and full async Winget package lifecycle.
pub struct PackageService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    network: Arc<dyn NetworkService>,
    tuning: Option<Arc<TuningService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
    catalog: Vec<AppCatalogItem>,
}

impl PackageService {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        network: Arc<dyn NetworkService>,
        tuning: Option<Arc<TuningService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            lock_guard,
            network,
            tuning,
            logger,
            catalog: build_enterprise_catalog(),
        }
    }

    pub fn get_catalog(&self) -> &[AppCatalogItem] {
        &self.catalog
    }

    pub fn get_app(&self, app_id: &str) -> Option<&AppCatalogItem> {
        self.catalog
            .iter()
            .find(|a| a.app_id.eq_ignore_ascii_case(app_id.trim()))
    }

    /// Resolves direct `.exe` / `.zip` download URLs, scraping official download pages when needed.
    pub async fn resolve_download_url(
        &self,
        app: &AppCatalogItem,
        ct: &CancellationToken,
    ) -> Option<String> {
        let url = app.direct_download_url.trim();
        if url.is_empty() {
            return None;
        }
        let path_part = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
        if path_part.ends_with(".exe") || path_part.ends_with(".zip") {
            return Some(url.to_string());
        }

        let pattern = match app.app_id.to_ascii_lowercase().as_str() {
            "unikey" => r#"(?i)href=["']([^"']*unikey[^"']*win64\.zip)["']"#,
            "ultraviewer" => r#"(?i)href=["']([^"']*UltraViewer_setup_[^"']*\.exe)["']"#,
            "klitecodec" => r#"(?i)href=["']([^"']*K-Lite_Codec_Pack_\d+_Standard\.exe)["']"#,
            "winrar" => r#"(?i)href=["']([^"']*winrar-x64-\d+\.exe)["']"#,
            "ultravnc" => r#"(?i)href=["']([^"']*UltraVNC[^"']*x64[^"']*Setup\.exe)["']"#,
            _ => return Some(url.to_string()),
        };

        if let Ok(html) = self.network.download_string(url, ct.clone()).await
            && let Ok(re) = Regex::new(pattern)
            && let Some(caps) = re.captures(&html)
            && let Some(href) = caps.get(1).map(|m| m.as_str())
        {
            return Some(resolve_relative_url(url, href));
        }

        Some(url.to_string())
    }

    pub async fn install_application(
        &self,
        app_id: &str,
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) -> AppInstallResult {
        let Some(app) = self.get_app(app_id).cloned() else {
            return AppInstallResult {
                app_id: app_id.to_string(),
                display_name: app_id.to_string(),
                method_used: "None".into(),
                success: false,
                message: format!("Application '{app_id}' not found in enterprise catalog."),
                temp_cleaned_up: false,
            };
        };

        let proc_refs: Vec<&str> = app
            .conflicting_processes
            .iter()
            .map(String::as_str)
            .collect();
        let (_closed, mut restart_guard) = self
            .lock_guard
            .acquire_restart_guard(&proc_refs, Some(Duration::from_secs(3)), true, ct)
            .await;

        // Winget-first strategy when configured
        if let Some(winget_id) = &app.winget_id {
            let args = format!(
                "install --id {} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
                format_package_id_arg(winget_id)
            );
            if let Ok(res) = self
                .runner
                .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
                .await
                && (res.exit_code == 0 || res.exit_code == 3010 || res.exit_code == -1_978_335_135)
            {
                self.apply_post_install(&app, None, create_shortcuts, ct)
                    .await;
                return AppInstallResult {
                    app_id: app.app_id,
                    display_name: app.display_name,
                    method_used: "Winget".into(),
                    success: true,
                    message: "Installed via Winget.".into(),
                    temp_cleaned_up: true,
                };
            }
            if let Some(l) = &self.logger {
                l.warn(
                    "PackageService",
                    format!(
                        "Winget failed for '{}'; falling back to direct download.",
                        app.display_name
                    ),
                );
            }
        }

        let Some(download_url) = self.resolve_download_url(&app, ct).await else {
            restart_guard.disarm();
            return AppInstallResult {
                app_id: app.app_id,
                display_name: app.display_name,
                method_used: "DirectDownload".into(),
                success: false,
                message: "Could not resolve download URL.".into(),
                temp_cleaned_up: true,
            };
        };

        let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let temp_root = self.fs.temp_dir();

        if app.install_mode == AppInstallMode::ArchiveExtract {
            let temp_zip = format!(
                "{}\\{}_{ts}.zip",
                temp_root.trim_end_matches(['\\', '/']),
                app.app_id
            );
            let _cleanup = TempFileGuard {
                fs: Arc::clone(&self.fs),
                path: temp_zip.clone(),
            };

            if let Err(err) = self
                .network
                .download_file(&download_url, &temp_zip, ct.clone())
                .await
            {
                restart_guard.disarm();
                drop(_cleanup);
                return AppInstallResult {
                    app_id: app.app_id,
                    display_name: app.display_name,
                    method_used: "ArchiveExtract".into(),
                    success: false,
                    message: format!("Download failed: {err}"),
                    temp_cleaned_up: !self.fs.file_exists(&temp_zip),
                };
            }

            let target_dir = format!("C:\\Program Files\\{}", app.app_id);
            let extract_res = self.fs.extract_zip(&temp_zip, &target_dir, true);
            drop(_cleanup);
            let cleaned = !self.fs.file_exists(&temp_zip);

            match extract_res {
                Ok(()) => {
                    let exe_path = format!("{target_dir}\\UniKeyNT.exe");
                    self.apply_post_install(&app, Some(&exe_path), create_shortcuts, ct)
                        .await;
                    AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "ArchiveExtract".into(),
                        success: true,
                        message: format!("Extracted archive to '{target_dir}'."),
                        temp_cleaned_up: cleaned,
                    }
                }
                Err(err) => {
                    restart_guard.disarm();
                    AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "ArchiveExtract".into(),
                        success: false,
                        message: format!("Archive extraction failed: {err}"),
                        temp_cleaned_up: cleaned,
                    }
                }
            }
        } else {
            let temp_exe = format!(
                "{}\\{}_Setup_{ts}.exe",
                temp_root.trim_end_matches(['\\', '/']),
                app.app_id
            );
            let _cleanup = TempFileGuard {
                fs: Arc::clone(&self.fs),
                path: temp_exe.clone(),
            };

            if let Err(err) = self
                .network
                .download_file(&download_url, &temp_exe, ct.clone())
                .await
            {
                restart_guard.disarm();
                drop(_cleanup);
                return AppInstallResult {
                    app_id: app.app_id,
                    display_name: app.display_name,
                    method_used: "DirectDownload".into(),
                    success: false,
                    message: format!("Download failed: {err}"),
                    temp_cleaned_up: !self.fs.file_exists(&temp_exe),
                };
            }

            let exec = self
                .runner
                .run_async(
                    &temp_exe,
                    &app.silent_arguments,
                    None,
                    INSTALL_TIMEOUT,
                    ct.clone(),
                )
                .await;
            drop(_cleanup);
            let cleaned = !self.fs.file_exists(&temp_exe);

            match exec {
                Ok(res) if res.exit_code == 0 || res.exit_code == 3010 => {
                    self.apply_post_install(&app, None, create_shortcuts, ct)
                        .await;
                    AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "DirectDownload".into(),
                        success: true,
                        message: "Installed silently via direct download.".into(),
                        temp_cleaned_up: cleaned,
                    }
                }
                Ok(res) => {
                    restart_guard.disarm();
                    AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "DirectDownload".into(),
                        success: false,
                        message: format!("Installer failed with exit code {}.", res.exit_code),
                        temp_cleaned_up: cleaned,
                    }
                }
                Err(err) => {
                    restart_guard.disarm();
                    AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "DirectDownload".into(),
                        success: false,
                        message: format!("Installer error: {err}"),
                        temp_cleaned_up: cleaned,
                    }
                }
            }
        }
    }

    /// Always sequences `VCRedistAIO` first (deduplicated) when present in the batch.
    pub async fn install_batch(
        &self,
        app_ids: &[String],
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) -> Vec<AppInstallResult> {
        let mut ordered = Vec::with_capacity(app_ids.len());
        let has_vcredist = app_ids
            .iter()
            .any(|id| id.eq_ignore_ascii_case("VCRedistAIO"));
        if has_vcredist {
            ordered.push("VCRedistAIO".to_string());
        }
        for id in app_ids {
            if !id.eq_ignore_ascii_case("VCRedistAIO")
                && !ordered.iter().any(|x| x.eq_ignore_ascii_case(id))
            {
                ordered.push(id.clone());
            }
        }

        let mut results = Vec::with_capacity(ordered.len());
        for id in ordered {
            if ct.is_cancelled() {
                break;
            }
            results.push(self.install_application(&id, create_shortcuts, ct).await);
        }
        results
    }

    pub fn create_desktop_shortcut(
        &self,
        shortcut_name: &str,
        target_path: &str,
        arguments: Option<&str>,
    ) -> Result<()> {
        let desktop = self
            .fs
            .env_var("USERPROFILE")
            .map(|p| format!("{p}\\Desktop"))
            .unwrap_or_else(|| r"C:\Users\Default\Desktop".into());
        let name = if shortcut_name.to_ascii_lowercase().ends_with(".lnk") {
            shortcut_name.to_string()
        } else {
            format!("{shortcut_name}.lnk")
        };
        let full = format!("{desktop}\\{name}");
        self.fs.create_shortcut(&full, target_path, arguments)
    }

    /// Resolves real vendor install executable via Registry `App Paths` and canonical directories.
    pub fn resolve_installed_executable(&self, app: &AppCatalogItem) -> Option<String> {
        let candidates: &[&str] = match app.app_id.to_ascii_lowercase().as_str() {
            "chrome" => &[
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            ],
            "foxitreader" => &[
                r"C:\Program Files (x86)\Foxit Software\Foxit PDF Reader\FoxitPDFReader.exe",
                r"C:\Program Files\Foxit Software\Foxit PDF Reader\FoxitPDFReader.exe",
            ],
            "unikey" => &[r"C:\Program Files\UniKey\UniKeyNT.exe"],
            "winrar" => &[r"C:\Program Files\WinRAR\WinRAR.exe"],
            "ultravnc" => &[r"C:\Program Files\uvnc bvba\UltraVNC\vncviewer.exe"],
            "ultraviewer" => &[r"C:\Program Files (x86)\UltraViewer\UltraViewer_Desktop.exe"],
            "klitecodec" => &[r"C:\Program Files (x86)\K-Lite Codec Pack\MPC-HC64\mpc-hc64.exe"],
            "zoom" => &[r"C:\Program Files\Zoom\bin\Zoom.exe"],
            _ => &[],
        };

        for &c in candidates {
            if self.fs.file_exists(c) {
                return Some(c.to_string());
            }
        }

        // Check Registry App Paths for primary process name
        if let Some(first_proc) = app.conflicting_processes.first() {
            let exe_name = format!("{first_proc}.exe");
            for base in [
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths",
            ] {
                let k = format!("{base}\\{exe_name}");
                if let Some(p) = self.registry.get_string(&k, "")
                    && !p.trim().is_empty()
                {
                    return Some(p.trim_matches('"').to_string());
                }
            }
        }

        // Zalo installs under LocalAppData
        if app.app_id.eq_ignore_ascii_case("Zalo")
            && let Some(local) = self.fs.env_var("LOCALAPPDATA")
        {
            let p = format!("{local}\\Programs\\Zalo\\Zalo.exe");
            if self.fs.file_exists(&p) {
                return Some(p);
            }
        }

        None
    }

    async fn apply_post_install(
        &self,
        app: &AppCatalogItem,
        explicit_exe: Option<&str>,
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) {
        if create_shortcuts && let Some(shortcut_name) = &app.shortcut_name {
            let target = explicit_exe
                .map(str::to_string)
                .or_else(|| self.resolve_installed_executable(app))
                .unwrap_or_else(|| {
                    format!("C:\\Program Files\\{}\\{}.exe", app.app_id, app.app_id)
                });
            let _ = self.create_desktop_shortcut(shortcut_name, &target, None);
        }

        if let Some(tuning) = &self.tuning {
            match app.default_app_type.as_deref() {
                Some("Browser") => {
                    let _ = tuning.set_default_browser_core("chrome.exe", ct).await;
                    let _ = tuning.configure_ublock_origin_lite_core();
                }
                Some("PDF") => {
                    let _ = tuning
                        .set_default_pdf_viewer_core("FoxitPDFReader.exe", ct)
                        .await;
                }
                _ => {}
            }
        }
    }

    // ---- Async Winget Subsystem ----
    pub async fn get_winget_status(&self, ct: &CancellationToken) -> WingetStatus {
        let (ver_res, src_res) = tokio::join!(
            self.runner
                .run_async("winget.exe", "--version", None, QUERY_TIMEOUT, ct.clone()),
            self.runner
                .run_async("winget.exe", "source list", None, QUERY_TIMEOUT, ct.clone()),
        );

        let Ok(ver) = ver_res else {
            return WingetStatus {
                is_installed: false,
                version: String::new(),
                source_list_valid: false,
                healthy: false,
                message: "winget.exe is not installed or unavailable.".into(),
            };
        };
        if ver.exit_code != 0 {
            return WingetStatus {
                is_installed: false,
                version: String::new(),
                source_list_valid: false,
                healthy: false,
                message: format!("winget --version failed (exit {}).", ver.exit_code),
            };
        }

        let version = ver.stdout.trim().to_string();
        let source_valid = src_res
            .map(|r| r.exit_code == 0 && r.stdout.to_ascii_lowercase().contains("winget"))
            .unwrap_or(false);
        let healthy = source_valid && !version.is_empty();
        let message = if healthy {
            format!("Winget {version} is healthy.")
        } else {
            format!("Winget {version} installed, but source list needs repair.")
        };

        WingetStatus {
            is_installed: true,
            version,
            source_list_valid: source_valid,
            healthy,
            message,
        }
    }

    pub async fn repair_winget(&self, ct: &CancellationToken) -> Result<bool> {
        let res = self
            .runner
            .run_async(
                "winget.exe",
                "source reset --force",
                None,
                QUERY_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn update_all_packages(
        &self,
        ct: &CancellationToken,
    ) -> Result<ProcessExecutionResult> {
        self.runner
            .run_async(
                "winget.exe",
                "upgrade --all --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
                None,
                INSTALL_TIMEOUT,
                ct.clone(),
            )
            .await
    }

    pub async fn search_packages(
        &self,
        query: &str,
        ct: &CancellationToken,
    ) -> Result<Vec<WingetPackage>> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let sanitized = trimmed.replace('"', "\\\"");
        let args = format!(
            "search \"{sanitized}\" --source winget --accept-source-agreements --disable-interactivity"
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, QUERY_TIMEOUT, ct.clone())
            .await?;
        if res.timed_out
            || WingetCliParser::is_no_applications_found(res.exit_code)
            || res.exit_code != 0
        {
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_packages(&res.stdout))
    }

    pub async fn get_installed_applications(
        &self,
        ct: &CancellationToken,
    ) -> Result<Vec<WingetInstalledApp>> {
        let res = self
            .runner
            .run_async(
                "winget.exe",
                "list --disable-interactivity --nowarn",
                None,
                QUERY_TIMEOUT,
                ct.clone(),
            )
            .await?;
        if res.timed_out
            || WingetCliParser::is_no_applications_found(res.exit_code)
            || res.exit_code != 0
        {
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_installed_apps(&res.stdout))
    }

    pub async fn get_available_updates(
        &self,
        ct: &CancellationToken,
    ) -> Result<Vec<WingetUpdateItem>> {
        let res = self
            .runner
            .run_async(
                "winget.exe",
                "list --upgrade-available --disable-interactivity --nowarn",
                None,
                QUERY_TIMEOUT,
                ct.clone(),
            )
            .await?;
        if res.timed_out
            || WingetCliParser::is_no_applications_found(res.exit_code)
            || res.exit_code != 0
        {
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_updates(&res.stdout))
    }

    pub async fn install_winget_package(
        &self,
        package_id: &str,
        ct: &CancellationToken,
    ) -> Result<AppInstallResult> {
        let id = package_id.trim();
        if id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let args = format!(
            "install --id {} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
            format_package_id_arg(id)
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Install", id, Some(&res.stderr));
        Ok(AppInstallResult {
            app_id: id.to_string(),
            display_name: id.to_string(),
            method_used: "Winget".into(),
            success: parsed.success,
            message: parsed.message,
            temp_cleaned_up: true,
        })
    }

    pub async fn upgrade_winget_package(
        &self,
        package_id: &str,
        ct: &CancellationToken,
    ) -> Result<AppInstallResult> {
        let id = package_id.trim();
        if id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let args = format!(
            "upgrade --id {} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
            format_package_id_arg(id)
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Upgrade", id, Some(&res.stderr));
        Ok(AppInstallResult {
            app_id: id.to_string(),
            display_name: id.to_string(),
            method_used: "Winget".into(),
            success: parsed.success,
            message: parsed.message,
            temp_cleaned_up: true,
        })
    }

    pub async fn uninstall_winget_package(
        &self,
        package_id: &str,
        ct: &CancellationToken,
    ) -> Result<AppInstallResult> {
        let id = package_id.trim();
        if id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let args = format!(
            "uninstall --id {} --exact --silent --disable-interactivity",
            format_package_id_arg(id)
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Uninstall", id, Some(&res.stderr));
        Ok(AppInstallResult {
            app_id: id.to_string(),
            display_name: id.to_string(),
            method_used: "Winget".into(),
            success: parsed.success,
            message: parsed.message,
            temp_cleaned_up: true,
        })
    }
}

fn format_package_id_arg(id: &str) -> String {
    if id.contains(' ') {
        format!("\"{id}\"")
    } else {
        id.to_string()
    }
}

fn resolve_relative_url(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    if let Some(scheme_end) = base.find("://") {
        let after_scheme = &base[scheme_end + 3..];
        let origin = match after_scheme.find('/') {
            Some(pos) => &base[..scheme_end + 3 + pos],
            None => base,
        };
        if href.starts_with('/') {
            return format!("{origin}{href}");
        }
        let dir = match base.rfind('/') {
            Some(pos) if pos > scheme_end + 2 => &base[..=pos],
            _ => origin,
        };
        return format!("{dir}{href}");
    }
    href.to_string()
}

fn build_enterprise_catalog() -> Vec<AppCatalogItem> {
    vec![
        AppCatalogItem {
            app_id: "VCRedistAIO".into(),
            display_name: "Visual C++ Redistributable AIO".into(),
            winget_id: None,
            install_mode: AppInstallMode::DirectOnly,
            direct_download_url: "https://github.com/abbodi1406/vcredist/releases/latest/download/VisualCppRedist_AIO_x86_x64.exe".into(),
            silent_arguments: "/ai /y".into(),
            shortcut_name: None,
            default_app_type: None,
            conflicting_processes: Vec::new(),
        },
        AppCatalogItem {
            app_id: "UniKey".into(),
            display_name: "UniKey".into(),
            winget_id: None,
            install_mode: AppInstallMode::ArchiveExtract,
            direct_download_url: "https://www.unikey.org/download.html".into(),
            silent_arguments: String::new(),
            shortcut_name: Some("UniKey.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["UniKeyNT".into(), "UniKey".into()],
        },
        AppCatalogItem {
            app_id: "UltraVNC".into(),
            display_name: "UltraVNC".into(),
            winget_id: None,
            install_mode: AppInstallMode::DirectOnly,
            direct_download_url: "https://uvnc.com/downloads/ultravnc.html".into(),
            silent_arguments: "/VERYSILENT /NORESTART".into(),
            shortcut_name: Some("UltraVNC.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["vncviewer".into(), "winvnc".into()],
        },
        AppCatalogItem {
            app_id: "UltraViewer".into(),
            display_name: "UltraViewer".into(),
            winget_id: Some("DucFabulous.UltraViewer".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://www.ultraviewer.net/en/download.html".into(),
            silent_arguments: "/VERYSILENT /NORESTART".into(),
            shortcut_name: Some("UltraViewer.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["UltraViewer_Desktop".into(), "UltraViewer_Service".into()],
        },
        AppCatalogItem {
            app_id: "KLiteCodec".into(),
            display_name: "K-Lite Codec Pack".into(),
            winget_id: Some("CodecGuide.K-LiteCodecPack.Standard".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://codecguide.com/download_k-lite_codec_pack_standard.htm".into(),
            silent_arguments: "/verysilent /norestart".into(),
            shortcut_name: Some("Media Player Classic.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["mpc-hc64".into(), "mpc-hc".into(), "mpc-be64".into()],
        },
        AppCatalogItem {
            app_id: "Chrome".into(),
            display_name: "Google Chrome".into(),
            winget_id: Some("Google.Chrome".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://dl.google.com/chrome/install/latest/chrome_installer.exe".into(),
            silent_arguments: "/silent /install".into(),
            shortcut_name: Some("Google Chrome.lnk".into()),
            default_app_type: Some("Browser".into()),
            conflicting_processes: vec!["chrome".into()],
        },
        AppCatalogItem {
            app_id: "FoxitReader".into(),
            display_name: "Foxit PDF Reader".into(),
            winget_id: Some("Foxit.FoxitReader".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://cdn01.foxitsoftware.com/product/reader/desktop/win/FoxitPDFReader_Setup.exe".into(),
            silent_arguments: "/quiet /norestart".into(),
            shortcut_name: Some("Foxit PDF Reader.lnk".into()),
            default_app_type: Some("PDF".into()),
            conflicting_processes: vec!["FoxitPDFReader".into(), "FoxitReader".into()],
        },
        AppCatalogItem {
            app_id: "Zalo".into(),
            display_name: "Zalo".into(),
            winget_id: None,
            install_mode: AppInstallMode::DirectOnly,
            direct_download_url: "https://res-zalo.zadn.vn/download/ZaloSetup.exe".into(),
            silent_arguments: "/VERYSILENT /NORESTART /S".into(),
            shortcut_name: Some("Zalo.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["Zalo".into()],
        },
        AppCatalogItem {
            app_id: "WinRAR".into(),
            display_name: "WinRAR".into(),
            winget_id: Some("RARLab.WinRAR".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://www.rarlab.com/download.htm".into(),
            silent_arguments: "/s".into(),
            shortcut_name: Some("WinRAR.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["WinRAR".into()],
        },
        AppCatalogItem {
            app_id: "Zoom".into(),
            display_name: "Zoom".into(),
            winget_id: Some("Zoom.Zoom".into()),
            install_mode: AppInstallMode::WingetWithFallback,
            direct_download_url: "https://zoom.us/client/latest/ZoomInstallerFull.exe?archType=x64".into(),
            silent_arguments: "/silent".into(),
            shortcut_name: Some("Zoom.lnk".into()),
            default_app_type: None,
            conflicting_processes: vec!["Zoom".into(), "CptHost".into()],
        },
    ]
}
