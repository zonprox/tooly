use crate::domains::apps::tuning::TuningService;
use crate::domains::apps::winget_parser::{
    EXIT_ALREADY_INSTALLED, EXIT_MULTIPLE_APPLICATIONS_FOUND, EXIT_REBOOT_REQUIRED, EXIT_SUCCESS,
    WingetCliParser,
};
use crate::models::{
    AppCatalogItem, AppInstallMode, AppInstallResult, AppVersionState, CatalogAppStatus,
    ProcessExecutionResult, WingetInstalledApp, WingetPackage, WingetStatus, WingetUpdateItem,
};
use crate::safety::{ProcessLockGuard, ProcessRestartGuard};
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

    /// Resolves direct `.exe` / `.msi` / `.zip` download URLs, scraping official download pages when needed.
    /// Returns `None` instead of a webpage URL if scraping fails on an HTML landing page.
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
        if path_part.ends_with(".exe") || path_part.ends_with(".msi") || path_part.ends_with(".zip")
        {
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

        match self.network.download_string(url, ct.clone()).await {
            Ok(html) => {
                if let Ok(re) = Regex::new(pattern)
                    && let Some(caps) = re.captures(&html)
                    && let Some(href) = caps.get(1).map(|m| m.as_str())
                {
                    return Some(resolve_relative_url(url, href));
                }
                if app.app_id.eq_ignore_ascii_case("ultravnc")
                    && let Some(uvnc_url) = resolve_ultravnc_release_url(&html)
                {
                    return Some(uvnc_url);
                }
                if let Some(l) = &self.logger {
                    l.error(
                        "PackageService",
                        format!(
                            "Failed to extract installer download link for '{}' from '{url}'.",
                            app.display_name
                        ),
                    );
                }
                None
            }
            Err(err) => {
                if let Some(l) = &self.logger {
                    l.error(
                        "PackageService",
                        format!(
                            "Failed fetching download page '{url}' for '{}': {err}",
                            app.display_name
                        ),
                    );
                }
                None
            }
        }
    }

    pub async fn install_application(
        &self,
        app_id: &str,
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) -> AppInstallResult {
        let Some(app) = self.get_app(app_id).cloned() else {
            let msg = format!("Application '{app_id}' not found in enterprise catalog.");
            if let Some(l) = &self.logger {
                l.error("PackageService", &msg);
            }
            return AppInstallResult {
                app_id: app_id.to_string(),
                display_name: app_id.to_string(),
                method_used: "None".into(),
                success: false,
                message: msg,
                temp_cleaned_up: false,
            };
        };

        if let Some(l) = &self.logger {
            l.info(
                "PackageService",
                format!("Installing '{}'...", app.display_name),
            );
        }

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
            match self
                .runner
                .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
                .await
            {
                Ok(res)
                    if res.exit_code == EXIT_SUCCESS
                        || res.exit_code == EXIT_REBOOT_REQUIRED
                        || res.exit_code == EXIT_ALREADY_INSTALLED =>
                {
                    let detail =
                        WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
                    let parsed = WingetCliParser::parse_exit_code(
                        res.exit_code,
                        "Install",
                        &app.display_name,
                        detail.as_deref(),
                    );
                    self.apply_post_install(&app, None, create_shortcuts, ct)
                        .await;
                    if let Some(l) = &self.logger {
                        l.success("PackageService", &parsed.message);
                    }
                    return AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "Winget".into(),
                        success: true,
                        message: parsed.message,
                        temp_cleaned_up: true,
                    };
                }
                Ok(res) => {
                    let detail =
                        WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
                    if let Some(l) = &self.logger {
                        l.warn(
                            "PackageService",
                            format!(
                                "Winget install failed for '{}' (exit 0x{:08X}{}); falling back to direct download.",
                                app.display_name,
                                res.exit_code as u32,
                                detail
                                    .as_deref()
                                    .map(|d| format!(": {d}"))
                                    .unwrap_or_default()
                            ),
                        );
                    }
                }
                Err(err) => {
                    if let Some(l) = &self.logger {
                        l.warn(
                            "PackageService",
                            format!(
                                "Winget install errored for '{}' ({err}); falling back to direct download.",
                                app.display_name
                            ),
                        );
                    }
                }
            }
        }

        self.install_via_direct_download(&app, create_shortcuts, &mut restart_guard, ct)
            .await
    }

    async fn install_via_direct_download(
        &self,
        app: &AppCatalogItem,
        create_shortcuts: bool,
        restart_guard: &mut ProcessRestartGuard<'_>,
        ct: &CancellationToken,
    ) -> AppInstallResult {
        let Some(download_url) = self.resolve_download_url(app, ct).await else {
            restart_guard.disarm();
            let msg = format!(
                "Could not resolve a direct installer download URL for '{}'.",
                app.display_name
            );
            if let Some(l) = &self.logger {
                l.error("PackageService", &msg);
            }
            return AppInstallResult {
                app_id: app.app_id.clone(),
                display_name: app.display_name.clone(),
                method_used: "DirectDownload".into(),
                success: false,
                message: msg,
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
                let msg = format!("Download failed from '{download_url}': {err}");
                if let Some(l) = &self.logger {
                    l.error("PackageService", format!("{}: {msg}", app.display_name));
                }
                return AppInstallResult {
                    app_id: app.app_id.clone(),
                    display_name: app.display_name.clone(),
                    method_used: "ArchiveExtract".into(),
                    success: false,
                    message: msg,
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
                    self.apply_post_install(app, Some(&exe_path), create_shortcuts, ct)
                        .await;
                    let msg = format!("Extracted archive to '{target_dir}'.");
                    if let Some(l) = &self.logger {
                        l.success("PackageService", format!("{}: {msg}", app.display_name));
                    }
                    AppInstallResult {
                        app_id: app.app_id.clone(),
                        display_name: app.display_name.clone(),
                        method_used: "ArchiveExtract".into(),
                        success: true,
                        message: msg,
                        temp_cleaned_up: cleaned,
                    }
                }
                Err(err) => {
                    restart_guard.disarm();
                    let msg = format!("Archive extraction failed: {err}");
                    if let Some(l) = &self.logger {
                        l.error("PackageService", format!("{}: {msg}", app.display_name));
                    }
                    AppInstallResult {
                        app_id: app.app_id.clone(),
                        display_name: app.display_name.clone(),
                        method_used: "ArchiveExtract".into(),
                        success: false,
                        message: msg,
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
                let msg = format!("Download failed from '{download_url}': {err}");
                if let Some(l) = &self.logger {
                    l.error("PackageService", format!("{}: {msg}", app.display_name));
                }
                return AppInstallResult {
                    app_id: app.app_id.clone(),
                    display_name: app.display_name.clone(),
                    method_used: "DirectDownload".into(),
                    success: false,
                    message: msg,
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
                Ok(res)
                    if res.exit_code == EXIT_SUCCESS || res.exit_code == EXIT_REBOOT_REQUIRED =>
                {
                    self.apply_post_install(app, None, create_shortcuts, ct)
                        .await;
                    let msg = if res.exit_code == EXIT_REBOOT_REQUIRED {
                        "Installed silently via direct download (reboot required).".to_string()
                    } else {
                        "Installed silently via direct download.".to_string()
                    };
                    if let Some(l) = &self.logger {
                        l.success("PackageService", format!("{}: {msg}", app.display_name));
                    }
                    AppInstallResult {
                        app_id: app.app_id.clone(),
                        display_name: app.display_name.clone(),
                        method_used: "DirectDownload".into(),
                        success: true,
                        message: msg,
                        temp_cleaned_up: cleaned,
                    }
                }
                Ok(res) => {
                    restart_guard.disarm();
                    let detail =
                        WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
                    let msg = match detail {
                        Some(d) => {
                            format!("Installer failed with exit code {}: {d}", res.exit_code)
                        }
                        None => format!("Installer failed with exit code {}.", res.exit_code),
                    };
                    if let Some(l) = &self.logger {
                        l.error("PackageService", format!("{}: {msg}", app.display_name));
                    }
                    AppInstallResult {
                        app_id: app.app_id.clone(),
                        display_name: app.display_name.clone(),
                        method_used: "DirectDownload".into(),
                        success: false,
                        message: msg,
                        temp_cleaned_up: cleaned,
                    }
                }
                Err(err) => {
                    restart_guard.disarm();
                    let msg = format!("Installer error: {err}");
                    if let Some(l) = &self.logger {
                        l.error("PackageService", format!("{}: {msg}", app.display_name));
                    }
                    AppInstallResult {
                        app_id: app.app_id.clone(),
                        display_name: app.display_name.clone(),
                        method_used: "DirectDownload".into(),
                        success: false,
                        message: msg,
                        temp_cleaned_up: cleaned,
                    }
                }
            }
        }
    }

    /// Upgrades an enterprise catalog app:
    /// 1. Closes conflicting processes via `ProcessLockGuard` with RAII auto-restart.
    /// 2. Runs `winget upgrade` when supported.
    /// 3. On Winget upgrade failure, falls back directly to direct download (bypassing
    ///    `winget install`, which would return false-success `EXIT_ALREADY_INSTALLED`).
    pub async fn upgrade_catalog_app(
        &self,
        app_id: &str,
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) -> AppInstallResult {
        let Some(app) = self.get_app(app_id).cloned() else {
            let msg = format!("Application '{app_id}' not found in enterprise catalog.");
            if let Some(l) = &self.logger {
                l.error("PackageService", &msg);
            }
            return AppInstallResult {
                app_id: app_id.to_string(),
                display_name: app_id.to_string(),
                method_used: "None".into(),
                success: false,
                message: msg,
                temp_cleaned_up: false,
            };
        };

        if let Some(l) = &self.logger {
            l.info(
                "PackageService",
                format!("Upgrading '{}'...", app.display_name),
            );
        }

        let proc_refs: Vec<&str> = app
            .conflicting_processes
            .iter()
            .map(String::as_str)
            .collect();
        let (_closed, mut restart_guard) = self
            .lock_guard
            .acquire_restart_guard(&proc_refs, Some(Duration::from_secs(3)), true, ct)
            .await;

        if let Some(winget_id) = &app.winget_id {
            match self.upgrade_winget_package_raw(winget_id, ct).await {
                Ok(res) if res.success => {
                    self.apply_post_install(&app, None, create_shortcuts, ct)
                        .await;
                    return AppInstallResult {
                        app_id: app.app_id,
                        display_name: app.display_name,
                        method_used: "WingetUpgrade".into(),
                        success: true,
                        message: res.message,
                        temp_cleaned_up: true,
                    };
                }
                Ok(res) => {
                    if let Some(l) = &self.logger {
                        l.warn(
                            "PackageService",
                            format!(
                                "Winget upgrade failed for '{}' ({}); falling back to direct download.",
                                app.display_name, res.message
                            ),
                        );
                    }
                }
                Err(err) => {
                    if let Some(l) = &self.logger {
                        l.warn(
                            "PackageService",
                            format!(
                                "Winget upgrade errored for '{}' ({err}); falling back to direct download.",
                                app.display_name
                            ),
                        );
                    }
                }
            }
        }

        self.install_via_direct_download(&app, create_shortcuts, &mut restart_guard, ct)
            .await
    }

    /// Detects the currently installed version of a catalog app from Winget, Uninstall Registry,
    /// or canonical installation executable fallback.
    pub fn detect_installed_version(
        &self,
        app: &AppCatalogItem,
        winget_installed: &[WingetInstalledApp],
        winget_updates: &[WingetUpdateItem],
    ) -> Option<String> {
        if let Some(wid) = &app.winget_id {
            if let Some(found) = winget_installed
                .iter()
                .find(|w| w.id.eq_ignore_ascii_case(wid))
            {
                let v = found.version.trim();
                if !v.is_empty() && !v.eq_ignore_ascii_case("unknown") {
                    return Some(v.to_string());
                }
            }
            if let Some(upd) = winget_updates
                .iter()
                .find(|u| u.id.eq_ignore_ascii_case(wid))
            {
                let v = upd.installed_version.trim();
                if !v.is_empty() && !v.eq_ignore_ascii_case("unknown") {
                    return Some(v.to_string());
                }
            }
        }

        if let Some(reg_ver) = self.find_uninstall_registry_version(&app.app_id) {
            return Some(reg_ver);
        }

        self.resolve_installed_executable(app)
            .map(|_| "Installed".to_string())
    }

    /// Resolves current version, latest version, and 3-state action status for all 10 catalog apps.
    pub async fn resolve_catalog_statuses(
        &self,
        winget_installed: &[WingetInstalledApp],
        winget_updates: &[WingetUpdateItem],
        fetch_online_latest: bool,
        ct: &CancellationToken,
    ) -> Vec<CatalogAppStatus> {
        let mut out = Vec::with_capacity(self.catalog.len());

        for app in &self.catalog {
            if ct.is_cancelled() {
                break;
            }
            let installed_version =
                self.detect_installed_version(app, winget_installed, winget_updates);

            let mut matched_upgrade = false;
            let mut latest_version: Option<String> = None;

            if let Some(wid) = &app.winget_id {
                if let Some(upd) = winget_updates
                    .iter()
                    .find(|u| u.id.eq_ignore_ascii_case(wid))
                    && !upd.available_version.trim().is_empty()
                {
                    latest_version = Some(upd.available_version.trim().to_string());
                    matched_upgrade = true;
                } else if let Some(inst) = winget_installed
                    .iter()
                    .find(|w| w.id.eq_ignore_ascii_case(wid))
                {
                    if let Some(av) = inst
                        .available_version
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        latest_version = Some(av.to_string());
                        matched_upgrade = true;
                    } else if let Some(cur) = installed_version.as_ref() {
                        latest_version = Some(cur.clone());
                    }
                }
            }

            if latest_version.is_none() && fetch_online_latest && !ct.is_cancelled() {
                if let Some(wid) = &app.winget_id {
                    latest_version = self.query_winget_latest_version(wid, ct).await;
                } else if let Some(resolved_url) = self.resolve_download_url(app, ct).await {
                    latest_version = extract_version_from_url(&app.app_id, &resolved_url);
                }
            }

            let state = match (&installed_version, &latest_version) {
                (None, _) => AppVersionState::NotInstalled,
                (Some(_), _) if matched_upgrade => AppVersionState::UpdateAvailable,
                (Some(cur), Some(lat))
                    if !cur.eq_ignore_ascii_case("installed")
                        && compare_versions(lat, cur).is_gt() =>
                {
                    AppVersionState::UpdateAvailable
                }
                (Some(_), _) => AppVersionState::UpToDate,
            };

            out.push(CatalogAppStatus {
                app_id: app.app_id.clone(),
                installed_version,
                latest_version,
                state,
            });
        }

        out
    }

    async fn query_winget_latest_version(
        &self,
        winget_id: &str,
        ct: &CancellationToken,
    ) -> Option<String> {
        let args = format!(
            "show --id {} --exact --source winget --accept-source-agreements --disable-interactivity",
            format_package_id_arg(winget_id)
        );
        let res = self
            .runner
            .run_async(
                "winget.exe",
                &args,
                None,
                Duration::from_secs(12),
                ct.clone(),
            )
            .await
            .ok()?;
        if res.exit_code != 0 {
            return None;
        }
        parse_winget_show_version(&res.stdout)
    }

    fn find_uninstall_registry_version(&self, app_id: &str) -> Option<String> {
        let roots = [
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ];
        let mut best: Option<String> = None;

        for root in roots {
            for sub in self.registry.sub_key_names(root) {
                let key = format!("{root}\\{sub}");
                let Some(display) = self.registry.get_string(&key, "DisplayName") else {
                    continue;
                };
                if !matches_catalog_display_name(app_id, &display) {
                    continue;
                }
                if let Some(ver) = self
                    .registry
                    .get_string(&key, "DisplayVersion")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                {
                    let replace = match &best {
                        None => true,
                        Some(cur) => compare_versions(&ver, cur).is_gt(),
                    };
                    if replace {
                        best = Some(ver);
                    }
                }
            }
        }
        best
    }

    /// Always sequences `VCRedistAIO` first (deduplicated) when present in the batch.
    pub async fn install_batch(
        &self,
        app_ids: &[String],
        create_shortcuts: bool,
        ct: &CancellationToken,
    ) -> Vec<AppInstallResult> {
        self.deploy_batch(app_ids, &[], create_shortcuts, ct).await
    }

    /// Installs or upgrades a selected batch of catalog apps, sequencing `VCRedistAIO` first.
    /// Any app ID present in `upgrade_ids` uses `upgrade_catalog_app` instead of `install_application`.
    pub async fn deploy_batch(
        &self,
        app_ids: &[String],
        upgrade_ids: &[String],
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
            let is_upgrade = upgrade_ids.iter().any(|u| u.eq_ignore_ascii_case(&id));
            let res = if is_upgrade {
                self.upgrade_catalog_app(&id, create_shortcuts, ct).await
            } else {
                self.install_application(&id, create_shortcuts, ct).await
            };
            results.push(res);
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
        if res.exit_code == 0 {
            let _ = self
                .runner
                .run_async(
                    "winget.exe",
                    "source update --accept-source-agreements --disable-interactivity",
                    None,
                    QUERY_TIMEOUT,
                    ct.clone(),
                )
                .await;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub async fn update_all_packages(
        &self,
        ct: &CancellationToken,
    ) -> Result<ProcessExecutionResult> {
        if let Some(l) = &self.logger {
            l.info("PackageService", "Running silent Winget upgrade --all...");
        }
        let res = self
            .runner
            .run_async(
                "winget.exe",
                "upgrade --all --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
                None,
                INSTALL_TIMEOUT,
                ct.clone(),
            )
            .await?;
        let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
        let parsed = WingetCliParser::parse_exit_code(
            res.exit_code,
            "Upgrade All",
            "all packages",
            detail.as_deref(),
        );
        if let Some(l) = &self.logger {
            if parsed.success {
                l.success("PackageService", &parsed.message);
            } else {
                l.error("PackageService", &parsed.message);
            }
        }
        Ok(res)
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
            if !WingetCliParser::is_no_applications_found(res.exit_code)
                && let Some(l) = &self.logger
            {
                let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout)
                    .unwrap_or_else(|| format!("exit 0x{:08X}", res.exit_code as u32));
                l.warn(
                    "PackageService",
                    format!("Winget search '{trimmed}' returned no results ({detail})."),
                );
            }
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_packages(&res.stdout))
    }

    pub async fn get_installed_applications(
        &self,
        ct: &CancellationToken,
    ) -> Result<Vec<WingetInstalledApp>> {
        let mut res = self
            .runner
            .run_async(
                "winget.exe",
                "list --accept-source-agreements --disable-interactivity --nowarn",
                None,
                QUERY_TIMEOUT,
                ct.clone(),
            )
            .await?;
        if !res.timed_out && res.exit_code != 0 && looks_like_source_agreement_error(&res) {
            res = self
                .runner
                .run_async(
                    "winget.exe",
                    "list --source winget --accept-source-agreements --disable-interactivity --nowarn",
                    None,
                    QUERY_TIMEOUT,
                    ct.clone(),
                )
                .await?;
        }
        if res.timed_out
            || WingetCliParser::is_no_applications_found(res.exit_code)
            || res.exit_code != 0
        {
            if !WingetCliParser::is_no_applications_found(res.exit_code)
                && let Some(l) = &self.logger
            {
                let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout)
                    .unwrap_or_else(|| format!("exit 0x{:08X}", res.exit_code as u32));
                l.warn("PackageService", format!("Winget list failed ({detail})."));
            }
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_installed_apps(&res.stdout))
    }

    pub async fn get_available_updates(
        &self,
        ct: &CancellationToken,
    ) -> Result<Vec<WingetUpdateItem>> {
        let mut res = self
            .runner
            .run_async(
                "winget.exe",
                "list --upgrade-available --accept-source-agreements --disable-interactivity --nowarn",
                None,
                QUERY_TIMEOUT,
                ct.clone(),
            )
            .await?;
        if !res.timed_out && res.exit_code != 0 && looks_like_source_agreement_error(&res) {
            res = self
                .runner
                .run_async(
                    "winget.exe",
                    "list --upgrade-available --source winget --accept-source-agreements --disable-interactivity --nowarn",
                    None,
                    QUERY_TIMEOUT,
                    ct.clone(),
                )
                .await?;
        }
        if res.timed_out
            || WingetCliParser::is_no_applications_found(res.exit_code)
            || res.exit_code != 0
        {
            if !WingetCliParser::is_no_applications_found(res.exit_code)
                && let Some(l) = &self.logger
            {
                let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout)
                    .unwrap_or_else(|| format!("exit 0x{:08X}", res.exit_code as u32));
                l.warn(
                    "PackageService",
                    format!("Winget upgrade check failed ({detail})."),
                );
            }
            return Ok(Vec::new());
        }
        Ok(WingetCliParser::parse_updates(&res.stdout))
    }

    async fn resolve_truncated_winget_id(
        &self,
        raw_id: &str,
        ct: &CancellationToken,
    ) -> Result<String> {
        let trimmed = raw_id.trim();
        let Some(prefix) = trimmed.strip_suffix('\u{2026}') else {
            return Ok(trimmed.to_string());
        };
        let prefix = prefix.trim();
        if prefix.is_empty() {
            return Err(ToolyError::Validation(
                "Winget package ID was truncated to empty prefix.".into(),
            ));
        }

        // 1. Check canonical enterprise catalog first
        if let Some(full) = self.catalog.iter().find_map(|item| {
            item.winget_id
                .as_deref()
                .filter(|wid| {
                    wid.len() >= prefix.len() && wid[..prefix.len()].eq_ignore_ascii_case(prefix)
                })
                .map(str::to_string)
        }) {
            return Ok(full);
        }

        // 2. Ask `winget show` for the exact untruncated ID (`Found <Name> [<Id>]`)
        let args = format!(
            "show --id {} --accept-source-agreements --disable-interactivity",
            format_package_id_arg(prefix)
        );
        if let Ok(res) = self
            .runner
            .run_async("winget.exe", &args, None, QUERY_TIMEOUT, ct.clone())
            .await
            && res.exit_code == EXIT_SUCCESS
            && let Some(resolved) = WingetCliParser::parse_show_package_id(&res.stdout)
        {
            if let Some(l) = &self.logger {
                l.info(
                    "PackageService",
                    format!("Resolved truncated Winget ID '{prefix}...' -> '{resolved}'."),
                );
            }
            return Ok(resolved);
        }

        Err(ToolyError::Validation(format!(
            "Winget package ID '{prefix}...' was truncated by console output and could not be resolved to an exact ID."
        )))
    }

    pub async fn install_winget_package(
        &self,
        package_id: &str,
        ct: &CancellationToken,
    ) -> Result<AppInstallResult> {
        let raw_id = package_id.trim();
        if raw_id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let id = self.resolve_truncated_winget_id(raw_id, ct).await?;
        if let Some(l) = &self.logger {
            l.info(
                "PackageService",
                format!("Running winget install for '{id}'..."),
            );
        }
        let args = format!(
            "install --id {} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
            format_package_id_arg(&id)
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;
        let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Install", &id, detail.as_deref());
        if let Some(l) = &self.logger {
            if parsed.success {
                l.success("PackageService", &parsed.message);
            } else {
                l.error("PackageService", &parsed.message);
            }
        }
        Ok(AppInstallResult {
            app_id: id.clone(),
            display_name: id,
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
        let raw_id = package_id.trim();
        if raw_id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let id = self.resolve_truncated_winget_id(raw_id, ct).await?;

        // Close conflicting processes when upgrading a known catalog app from the Winget tab.
        let matching_procs: Vec<String> = self
            .catalog
            .iter()
            .find(|a| {
                a.winget_id
                    .as_deref()
                    .is_some_and(|w| w.eq_ignore_ascii_case(&id))
            })
            .map(|a| a.conflicting_processes.clone())
            .unwrap_or_default();

        if matching_procs.is_empty() {
            return self.upgrade_winget_package_raw(&id, ct).await;
        }

        let proc_refs: Vec<&str> = matching_procs.iter().map(String::as_str).collect();
        let (_closed, mut restart_guard) = self
            .lock_guard
            .acquire_restart_guard(&proc_refs, Some(Duration::from_secs(3)), true, ct)
            .await;
        let result = self.upgrade_winget_package_raw(&id, ct).await;
        if !result.as_ref().is_ok_and(|r| r.success) {
            restart_guard.disarm();
        }
        result
    }

    async fn upgrade_winget_package_raw(
        &self,
        id: &str,
        ct: &CancellationToken,
    ) -> Result<AppInstallResult> {
        if let Some(l) = &self.logger {
            l.info(
                "PackageService",
                format!("Running winget upgrade for '{id}'..."),
            );
        }
        // Omit `--source winget` first so packages installed from `msstore` or other sources
        // upgrade cleanly; only scope to `--source winget` if multiple matches are reported.
        let base_args = format!(
            "upgrade --id {} --exact --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
            format_package_id_arg(id)
        );
        let mut res = self
            .runner
            .run_async("winget.exe", &base_args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;

        if res.exit_code == EXIT_MULTIPLE_APPLICATIONS_FOUND {
            let scoped_args = format!(
                "upgrade --id {} --exact --source winget --silent --accept-package-agreements --accept-source-agreements --disable-interactivity",
                format_package_id_arg(id)
            );
            res = self
                .runner
                .run_async(
                    "winget.exe",
                    &scoped_args,
                    None,
                    INSTALL_TIMEOUT,
                    ct.clone(),
                )
                .await?;
        }

        let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Upgrade", id, detail.as_deref());
        if let Some(l) = &self.logger {
            if parsed.success {
                l.success("PackageService", &parsed.message);
            } else {
                l.error("PackageService", &parsed.message);
            }
        }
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
        let raw_id = package_id.trim();
        if raw_id.is_empty() {
            return Err(ToolyError::Validation("Package ID cannot be empty.".into()));
        }
        let id = self.resolve_truncated_winget_id(raw_id, ct).await?;
        if let Some(l) = &self.logger {
            l.info(
                "PackageService",
                format!("Running winget uninstall for '{id}'..."),
            );
        }
        let args = format!(
            "uninstall --id {} --exact --silent --accept-source-agreements --disable-interactivity",
            format_package_id_arg(&id)
        );
        let res = self
            .runner
            .run_async("winget.exe", &args, None, INSTALL_TIMEOUT, ct.clone())
            .await?;
        let detail = WingetCliParser::extract_diagnostic_detail(&res.stderr, &res.stdout);
        let parsed =
            WingetCliParser::parse_exit_code(res.exit_code, "Uninstall", &id, detail.as_deref());
        if let Some(l) = &self.logger {
            if parsed.success {
                l.success("PackageService", &parsed.message);
            } else {
                l.error("PackageService", &parsed.message);
            }
        }
        Ok(AppInstallResult {
            app_id: id.clone(),
            display_name: id,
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

/// Deterministic numeric-segment version comparator (strips optional leading `v`/`V`).
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let na = a.trim().trim_start_matches(['v', 'V']);
    let nb = b.trim().trim_start_matches(['v', 'V']);
    if na.eq_ignore_ascii_case(nb) {
        return std::cmp::Ordering::Equal;
    }

    let segs_a: Vec<&str> = na
        .split(['.', '-', '_', ' '])
        .filter(|s| !s.is_empty())
        .collect();
    let segs_b: Vec<&str> = nb
        .split(['.', '-', '_', ' '])
        .filter(|s| !s.is_empty())
        .collect();
    let max_len = segs_a.len().max(segs_b.len());

    for i in 0..max_len {
        let sa = segs_a.get(i).copied().unwrap_or("0");
        let sb = segs_b.get(i).copied().unwrap_or("0");
        let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
            (Ok(pa), Ok(pb)) => pa.cmp(&pb),
            _ => sa.to_ascii_lowercase().cmp(&sb.to_ascii_lowercase()),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
    }
    std::cmp::Ordering::Equal
}

fn parse_winget_show_version(stdout: &str) -> Option<String> {
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Version:") {
            let v = rest.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn matches_catalog_display_name(app_id: &str, display_name: &str) -> bool {
    let low = display_name.to_ascii_lowercase();
    match app_id.to_ascii_lowercase().as_str() {
        "vcredistaio" => low.contains("visual c++") && low.contains("redistributable"),
        "unikey" => low.contains("unikey"),
        "ultravnc" => low.contains("ultravnc"),
        "ultraviewer" => low.contains("ultraviewer"),
        "klitecodec" => low.contains("k-lite"),
        "chrome" => low.contains("google chrome"),
        "foxitreader" => low.contains("foxit pdf reader") || low.contains("foxit reader"),
        "zalo" => low == "zalo" || low.starts_with("zalo "),
        "winrar" => low.contains("winrar"),
        "zoom" => low == "zoom" || low.starts_with("zoom ") || low.contains("zoom workplace"),
        _ => false,
    }
}

fn extract_version_from_url(app_id: &str, url: &str) -> Option<String> {
    let fname = url.split('?').next().unwrap_or(url).rsplit('/').next()?;
    match app_id.to_ascii_lowercase().as_str() {
        "unikey" => {
            // e.g. unikey46RC2-230919-win64.zip -> 4.6 RC2
            let re = Regex::new(r"(?i)unikey(\d)(\d+)([a-z0-9]*)").ok()?;
            let caps = re.captures(fname)?;
            let maj = caps.get(1)?.as_str();
            let min = caps.get(2)?.as_str();
            let suf = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            if suf.is_empty() {
                Some(format!("{maj}.{min}"))
            } else {
                Some(format!("{maj}.{min} {}", suf.to_ascii_uppercase()))
            }
        }
        "ultravnc" => {
            if let Ok(re_dotted) = Regex::new(r"(?i)(\d+[_.]\d+[_.]\d+(?:[_.]\d+)?)")
                && let Some(caps) = re_dotted.captures(fname)
                && let Some(m) = caps.get(1)
            {
                return Some(m.as_str().replace('_', "."));
            }
            let re_compact = Regex::new(r"(?i)ultravnc_(\d)(\d)(\d)(\d)_").ok()?;
            let caps = re_compact.captures(fname)?;
            Some(format!(
                "{}.{}.{}.{}",
                caps.get(1)?.as_str(),
                caps.get(2)?.as_str(),
                caps.get(3)?.as_str(),
                caps.get(4)?.as_str()
            ))
        }
        _ => {
            let re = Regex::new(r"(\d+\.\d+(?:\.\d+)*)").ok()?;
            let caps = re.captures(fname)?;
            Some(caps.get(1)?.as_str().to_string())
        }
    }
}

fn looks_like_source_agreement_error(res: &ProcessExecutionResult) -> bool {
    let combined = format!("{} {}", res.stdout, res.stderr).to_ascii_lowercase();
    combined.contains("source agreement")
        || combined.contains("geographic region")
        || combined.contains("msstore")
}

/// Resolves the official `uvnc.eu` direct x64 setup URL from `https://uvnc.com/downloads/ultravnc.html`,
/// which lists `Latest release version: UltraVNC X.Y.Z.W` rather than embedding direct `.exe` hrefs.
fn resolve_ultravnc_release_url(html: &str) -> Option<String> {
    let patterns = [
        r"(?i)Latest\s+release\s+version:\s*UltraVNC\s+(\d+)\.(\d+)\.(\d+)\.(\d+)",
        r"(?i)UltraVNC\s+(\d+)\.(\d+)\.(\d+)\.(\d+)\s*</a>",
    ];
    for pat in patterns {
        if let Ok(re) = Regex::new(pat)
            && let Some(caps) = re.captures(html)
            && let (Some(maj), Some(min), Some(patch), Some(build)) =
                (caps.get(1), caps.get(2), caps.get(3), caps.get(4))
        {
            let bucket = format!("{}{}00", maj.as_str(), min.as_str());
            let compact = format!(
                "{}{}{}{}",
                maj.as_str(),
                min.as_str(),
                patch.as_str(),
                build.as_str()
            );
            return Some(format!(
                "https://www.uvnc.eu/download/{bucket}/UltraVNC_{compact}_x64_Setup.exe"
            ));
        }
    }
    None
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
