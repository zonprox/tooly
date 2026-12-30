use crate::models::{
    POST_UPDATE_FLAG, ReleaseAssetKind, SelfUpdateApplyResult, TOOLY_LATEST_RELEASE_API_URL,
    UpdateCheckResult, UpdateReleaseInfo, UpdateSettings,
};
use crate::safety::{DEFAULT_HEADROOM_MULTIPLIER, ResourceGuard};
use crate::traits::{ActivityLogger, FileSystemService, NetworkService, ProcessRunner};
use crate::{Result, ToolyError};
use chrono::Utc;
use serde::Deserialize;
use std::cmp::Ordering;
use std::path::Path;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const TRUSTED_RELEASE_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

const FALLBACK_REQUIRED_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct GitHubReleaseDto {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GitHubAssetDto>,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetDto {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

struct StagingDirGuard {
    fs: Arc<dyn FileSystemService>,
    path: String,
}

impl Drop for StagingDirGuard {
    fn drop(&mut self) {
        let _ = self.fs.delete_dir(&self.path, true);
    }
}

/// Clean-room self-updater for Tooly.
///
/// Queries GitHub Releases, enforces trusted HTTPS GitHub hosts, validates `1.2x` disk headroom,
/// verifies SHA-256 against `SHA256SUMS.txt` (or GitHub asset digest), validates PE header bytes,
/// atomically swaps the running executable via Windows rename-and-replace with rollback protection,
/// and guarantees RAII `%TEMP%` staging cleanup.
pub struct SelfUpdateService {
    network: Arc<dyn NetworkService>,
    fs: Arc<dyn FileSystemService>,
    runner: Arc<dyn ProcessRunner>,
    resource_guard: Arc<ResourceGuard>,
    logger: Option<Arc<dyn ActivityLogger>>,
    current_version: String,
    release_api_url: String,
    current_exe_override: Option<String>,
    settings_path_override: Option<String>,
}

impl SelfUpdateService {
    pub fn new(
        network: Arc<dyn NetworkService>,
        fs: Arc<dyn FileSystemService>,
        runner: Arc<dyn ProcessRunner>,
        resource_guard: Arc<ResourceGuard>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            network,
            fs,
            runner,
            resource_guard,
            logger,
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            release_api_url: TOOLY_LATEST_RELEASE_API_URL.to_string(),
            current_exe_override: None,
            settings_path_override: None,
        }
    }

    pub fn with_overrides(
        mut self,
        current_version: impl Into<String>,
        release_api_url: impl Into<String>,
        current_exe_path: Option<String>,
        settings_path: Option<String>,
    ) -> Self {
        self.current_version = current_version.into();
        self.release_api_url = release_api_url.into();
        self.current_exe_override = current_exe_path;
        self.settings_path_override = settings_path;
        self
    }

    pub fn current_version(&self) -> &str {
        &self.current_version
    }

    pub fn settings_path(&self) -> String {
        if let Some(ref custom) = self.settings_path_override {
            return custom.clone();
        }
        let base = self
            .fs
            .env_var("LOCALAPPDATA")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.fs.temp_dir());
        format!(
            "{}\\Tooly\\updater.json",
            base.trim_end_matches(['\\', '/'])
        )
    }

    pub fn is_env_auto_update_disabled(&self) -> bool {
        self.fs
            .env_var("TOOLY_DISABLE_AUTO_UPDATE")
            .is_some_and(|v| {
                let t = v.trim();
                t == "1" || t.eq_ignore_ascii_case("true")
            })
    }

    pub fn load_settings(&self) -> UpdateSettings {
        let path = self.settings_path();
        if !self.fs.file_exists(&path) {
            return UpdateSettings::default();
        }
        match self.fs.read_to_string(&path) {
            Ok(raw) => serde_json::from_str::<UpdateSettings>(&raw)
                .map(UpdateSettings::normalized)
                .unwrap_or_default(),
            Err(_) => UpdateSettings::default(),
        }
    }

    pub fn save_settings(&self, settings: &UpdateSettings) -> Result<UpdateSettings> {
        let normalized = settings.clone().normalized();
        let path = self.settings_path();
        let json = serde_json::to_string_pretty(&normalized)?;
        self.fs.write_string(&path, &json)?;
        if let Some(logger) = &self.logger {
            logger.info(
                "Updater",
                format!(
                    "Saved update settings: auto_check={}, auto_update={}",
                    normalized.auto_check_updates, normalized.auto_update
                ),
            );
        }
        Ok(normalized)
    }

    pub async fn check_for_updates(&self, ct: &CancellationToken) -> Result<UpdateCheckResult> {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }
        if !is_trusted_release_url(&self.release_api_url) {
            return Err(ToolyError::SecurityViolation(format!(
                "Untrusted update API URL rejected: '{}'",
                self.release_api_url
            )));
        }

        let body = self
            .network
            .download_string(&self.release_api_url, ct.clone())
            .await?;
        let dto: GitHubReleaseDto = serde_json::from_str(&body).map_err(|e| {
            ToolyError::Network(format!("Invalid GitHub release metadata JSON: {e}"))
        })?;

        let checked_at = Utc::now();
        if dto.draft || dto.prerelease {
            return Ok(UpdateCheckResult {
                current_version: self.current_version.clone(),
                update_available: false,
                release: None,
                checked_at,
                summary: format!("Up to date (v{})", self.current_version),
            });
        }

        let normalized_ver = normalize_version_tag(&dto.tag_name).ok_or_else(|| {
            ToolyError::Validation(format!("Invalid release version tag '{}'", dto.tag_name))
        })?;
        let update_available = is_newer_version(&self.current_version, &normalized_ver);

        let selected_asset = select_release_asset(&dto.assets);
        let checksums_url = dto
            .assets
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
            .map(|a| a.browser_download_url.clone());

        if let Some(ref url) = checksums_url
            && !is_trusted_release_url(url)
        {
            return Err(ToolyError::SecurityViolation(format!(
                "Untrusted SHA256SUMS URL rejected: '{url}'"
            )));
        }

        let release = match selected_asset {
            Some((asset, kind)) => {
                if !is_trusted_release_url(&asset.browser_download_url) {
                    return Err(ToolyError::SecurityViolation(format!(
                        "Untrusted release asset URL rejected: '{}'",
                        asset.browser_download_url
                    )));
                }
                if !dto.html_url.is_empty() && !is_trusted_release_url(&dto.html_url) {
                    return Err(ToolyError::SecurityViolation(format!(
                        "Untrusted release page URL rejected: '{}'",
                        dto.html_url
                    )));
                }
                let title = dto
                    .name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("Tooly v{normalized_ver}"));
                let expected_sha256 = extract_asset_digest(asset.digest.as_deref());
                Some(UpdateReleaseInfo {
                    version: normalized_ver.clone(),
                    tag_name: dto.tag_name,
                    title,
                    html_url: dto.html_url,
                    published_at: dto.published_at,
                    release_notes: dto.body.unwrap_or_default().trim().to_string(),
                    asset_name: asset.name.clone(),
                    asset_url: asset.browser_download_url.clone(),
                    asset_size_bytes: asset.size,
                    asset_kind: kind,
                    checksums_url,
                    expected_sha256,
                })
            }
            None => {
                if update_available {
                    return Err(ToolyError::NotFound(format!(
                        "Release v{normalized_ver} has no compatible Windows x86_64 release asset."
                    )));
                }
                None
            }
        };

        let summary = if update_available {
            format!(
                "Update available: v{} -> v{}",
                self.current_version, normalized_ver
            )
        } else {
            format!("Up to date (v{})", self.current_version)
        };

        if let Some(logger) = &self.logger {
            logger.info("Updater", &summary);
        }

        Ok(UpdateCheckResult {
            current_version: self.current_version.clone(),
            update_available,
            release,
            checked_at,
            summary,
        })
    }

    pub async fn apply_update(
        &self,
        release: &UpdateReleaseInfo,
        relaunch: bool,
        ct: &CancellationToken,
    ) -> Result<SelfUpdateApplyResult> {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }
        if !is_newer_version(&self.current_version, &release.version) {
            return Err(ToolyError::Validation(format!(
                "Release v{} is not newer than current v{}.",
                release.version, self.current_version
            )));
        }
        if !is_trusted_release_url(&release.asset_url) {
            return Err(ToolyError::SecurityViolation(format!(
                "Untrusted release asset URL rejected: '{}'",
                release.asset_url
            )));
        }
        if let Some(ref sums_url) = release.checksums_url
            && !is_trusted_release_url(sums_url)
        {
            return Err(ToolyError::SecurityViolation(format!(
                "Untrusted SHA256SUMS URL rejected: '{sums_url}'"
            )));
        }

        let target_exe = self.resolve_current_exe_path()?;
        let target_dir = Path::new(&target_exe)
            .parent()
            .and_then(|p| p.to_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                ToolyError::Validation(format!(
                    "Unable to resolve parent directory of executable '{target_exe}'."
                ))
            })?
            .to_string();

        // 1. Resolve mandatory SHA-256 checksum before downloading binary payload
        let expected_asset_sha = self.resolve_expected_sha256(release, ct).await?;

        // 2. Enforce mandatory 1.2x disk headroom on %TEMP% and target directory
        let required_bytes = release.asset_size_bytes.max(FALLBACK_REQUIRED_BYTES);
        let temp_root = self.fs.temp_dir();
        self.resource_guard.validate_disk_space(
            &temp_root,
            required_bytes,
            DEFAULT_HEADROOM_MULTIPLIER,
        )?;
        self.resource_guard.validate_disk_space(
            &target_dir,
            required_bytes,
            DEFAULT_HEADROOM_MULTIPLIER,
        )?;

        // 3. Create RAII-guarded %TEMP% staging directory
        let staging_dir = format!(
            "{}\\tooly_update_{}",
            temp_root.trim_end_matches(['\\', '/']),
            Uuid::new_v4().simple()
        );
        self.fs.create_dir_all(&staging_dir)?;
        let _staging_guard = StagingDirGuard {
            fs: Arc::clone(&self.fs),
            path: staging_dir.clone(),
        };

        let safe_asset_name = Path::new(&release.asset_name)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ToolyError::Validation(format!("Invalid asset filename '{}'", release.asset_name))
            })?;
        let downloaded_path = format!("{staging_dir}\\{safe_asset_name}");

        if let Some(logger) = &self.logger {
            logger.info(
                "Updater",
                format!(
                    "Downloading Tooly v{} ({})...",
                    release.version, safe_asset_name
                ),
            );
        }
        self.network
            .download_file(&release.asset_url, &downloaded_path, ct.clone())
            .await?;

        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }

        // 4. Verify SHA-256 of downloaded release asset
        let actual_asset_sha = self
            .resource_guard
            .compute_sha256(&downloaded_path, ct)
            .await?;
        if !actual_asset_sha.eq_ignore_ascii_case(&expected_asset_sha) {
            return Err(ToolyError::IntegrityMismatch(format!(
                "SHA-256 mismatch for '{}': expected {}, got {}",
                safe_asset_name, expected_asset_sha, actual_asset_sha
            )));
        }

        // 5. Locate final executable payload (standalone exe or extracted from zip archive)
        let (candidate_exe, candidate_sha) = match release.asset_kind {
            ReleaseAssetKind::StandaloneExe => (downloaded_path, actual_asset_sha),
            ReleaseAssetKind::ZipArchive => {
                let extract_dir = format!("{staging_dir}\\extracted");
                self.fs.extract_zip(&downloaded_path, &extract_dir, true)?;
                let extracted_exe = self
                    .fs
                    .enumerate_files(&extract_dir, true)
                    .into_iter()
                    .find(|p| {
                        Path::new(p)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.eq_ignore_ascii_case("tooly.exe"))
                    })
                    .ok_or_else(|| {
                        ToolyError::NotFound(
                            "Update ZIP archive did not contain 'tooly.exe'.".into(),
                        )
                    })?;
                let exe_sha = self
                    .resource_guard
                    .compute_sha256(&extracted_exe, ct)
                    .await?;
                (extracted_exe, exe_sha)
            }
        };

        // 6. Validate Windows PE magic header ('MZ')
        let candidate_bytes = self.fs.read_bytes(&candidate_exe)?;
        if candidate_bytes.len() < 2 || &candidate_bytes[..2] != b"MZ" {
            return Err(ToolyError::IntegrityMismatch(
                "Downloaded update binary is not a valid Windows PE executable.".into(),
            ));
        }

        // 7. Stage into target directory on the same volume and re-verify hash
        let staged_new = format!("{target_exe}.new");
        let backup_old = format!("{target_exe}.old");

        if self.fs.file_exists(&staged_new) {
            let _ = self.fs.delete_file(&staged_new);
        }
        if self.fs.file_exists(&backup_old) {
            let _ = self.fs.delete_file(&backup_old);
        }

        self.fs.copy_file(&candidate_exe, &staged_new, true)?;
        let staged_sha = self.resource_guard.compute_sha256(&staged_new, ct).await?;
        if !staged_sha.eq_ignore_ascii_case(&candidate_sha) {
            let _ = self.fs.delete_file(&staged_new);
            return Err(ToolyError::IntegrityMismatch(format!(
                "Staged binary hash verification failed at '{staged_new}'."
            )));
        }

        // 8. Atomic Windows rename-and-swap with rollback protection
        let had_existing = self.fs.file_exists(&target_exe);
        if had_existing && let Err(err) = self.fs.move_file(&target_exe, &backup_old) {
            let _ = self.fs.delete_file(&staged_new);
            let _ = self.fs.delete_file(&backup_old);
            return Err(ToolyError::Io(format!(
                "Failed to move running executable to backup path: {err}"
            )));
        }

        if let Err(err) = self.fs.move_file(&staged_new, &target_exe) {
            if had_existing && self.fs.file_exists(&backup_old) {
                let _ = self.fs.move_file(&backup_old, &target_exe);
            }
            let _ = self.fs.delete_file(&staged_new);
            return Err(ToolyError::Io(format!(
                "Failed to swap staged update into place (rolled back): {err}"
            )));
        }

        // 9. Optional detached relaunch of the newly swapped executable
        let relaunched = if relaunch {
            self.runner
                .start_process(&target_exe, Some(POST_UPDATE_FLAG))
        } else {
            false
        };

        let message = if relaunch && relaunched {
            format!(
                "Updated Tooly v{} -> v{} (SHA-256 verified). Relaunching...",
                self.current_version, release.version
            )
        } else if relaunch {
            format!(
                "Updated Tooly v{} -> v{} (SHA-256 verified). Auto-relaunch failed; reopen Tooly to run the new version.",
                self.current_version, release.version
            )
        } else {
            format!(
                "Updated Tooly v{} -> v{} (SHA-256 verified).",
                self.current_version, release.version
            )
        };

        if let Some(logger) = &self.logger {
            logger.success("Updater", &message);
        }

        Ok(SelfUpdateApplyResult {
            previous_version: self.current_version.clone(),
            new_version: release.version.clone(),
            executable_path: target_exe,
            backup_exe_path: backup_old,
            verified_sha256: candidate_sha,
            relaunched,
            message,
        })
    }

    /// Removes leftover `<exe>.old` and `<exe>.new` swap artifacts next to the executable.
    pub fn cleanup_stale_update_artifacts(&self) -> usize {
        let Ok(target_exe) = self.resolve_current_exe_path() else {
            return 0;
        };
        let mut removed = 0usize;
        for suffix in [".old", ".new"] {
            let candidate = format!("{target_exe}{suffix}");
            if self.fs.file_exists(&candidate) && self.fs.delete_file(&candidate).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    /// Opens a trusted GitHub release URL in the default browser.
    pub fn open_release_page(&self, url: &str) -> Result<()> {
        if !is_trusted_release_url(url) {
            return Err(ToolyError::SecurityViolation(format!(
                "Untrusted release page URL rejected: '{url}'"
            )));
        }
        if !self.runner.start_process(url, None) {
            return Err(ToolyError::Process(format!(
                "Failed to open release page '{url}'."
            )));
        }
        Ok(())
    }

    async fn resolve_expected_sha256(
        &self,
        release: &UpdateReleaseInfo,
        ct: &CancellationToken,
    ) -> Result<String> {
        if let Some(ref sums_url) = release.checksums_url {
            let sums_text = self.network.download_string(sums_url, ct.clone()).await?;
            if let Some(hash) = parse_sha256sums_for_asset(&sums_text, &release.asset_name) {
                return Ok(hash);
            }
            return Err(ToolyError::IntegrityMismatch(format!(
                "SHA256SUMS.txt does not contain a valid checksum for '{}'.",
                release.asset_name
            )));
        }

        if let Some(ref digest) = release.expected_sha256
            && is_valid_sha256_hex(digest)
        {
            return Ok(digest.to_ascii_uppercase());
        }

        Err(ToolyError::IntegrityMismatch(format!(
            "Release v{} provides no SHA-256 checksum for '{}'; refusing unverified update.",
            release.version, release.asset_name
        )))
    }

    fn resolve_current_exe_path(&self) -> Result<String> {
        if let Some(ref custom) = self.current_exe_override {
            return Ok(custom.clone());
        }
        std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .map_err(|e| ToolyError::Io(format!("Unable to resolve current executable path: {e}")))
    }
}

fn select_release_asset(assets: &[GitHubAssetDto]) -> Option<(&GitHubAssetDto, ReleaseAssetKind)> {
    if let Some(exe) = assets.iter().find(|a| {
        let low = a.name.to_ascii_lowercase();
        low.starts_with("tooly") && low.ends_with("-x86_64.exe") && !low.contains("-setup")
    }) {
        return Some((exe, ReleaseAssetKind::StandaloneExe));
    }
    assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low.starts_with("tooly")
                && (low.ends_with("-x86_64.zip") || low.ends_with("-x86_64-portable.zip"))
        })
        .map(|zip| (zip, ReleaseAssetKind::ZipArchive))
}

/// Validates that an update URL uses HTTPS and points exclusively to trusted GitHub hosts.
pub fn is_trusted_release_url(url: &str) -> bool {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    if host.contains(':') {
        return false;
    }
    TRUSTED_RELEASE_HOSTS.contains(&host.as_str())
}

/// Strips a leading `v`/`V` prefix and returns canonical SemVer string if valid.
pub fn normalize_version_tag(raw: &str) -> Option<String> {
    let (maj, min, patch, pre) = parse_semver(raw)?;
    match pre {
        Some(p) => Some(format!("{maj}.{min}.{patch}-{p}")),
        None => Some(format!("{maj}.{min}.{patch}")),
    }
}

/// Parses a SemVer string (with optional leading `v`/`V` and ignored `+build` metadata).
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, Option<String>)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    if trimmed.is_empty() {
        return None;
    }
    let without_build = trimmed.split('+').next()?;
    let (core, pre_opt) = match without_build.split_once('-') {
        Some((c, p)) => {
            if p.is_empty()
                || p.split('.').any(|id| {
                    id.is_empty() || !id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                })
            {
                return None;
            }
            (c, Some(p.to_string()))
        }
        None => (without_build, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let major = parts[0].parse::<u64>().ok()?;
    let minor = parts[1].parse::<u64>().ok()?;
    let patch = if parts.len() == 3 {
        parts[2].parse::<u64>().ok()?
    } else {
        0
    };
    Some((major, minor, patch, pre_opt))
}

/// Returns `true` strictly when `candidate` is a higher SemVer release than `current`.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_semver(current), parse_semver(candidate)) else {
        return false;
    };
    match (cand.0, cand.1, cand.2).cmp(&(cur.0, cur.1, cur.2)) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => match (&cur.3, &cand.3) {
            (Some(_), None) => true,
            (None, Some(_)) | (None, None) => false,
            (Some(a), Some(b)) => compare_prerelease(b, a) == Ordering::Greater,
        },
    }
}

fn compare_prerelease(a: &str, b: &str) -> Ordering {
    let a_ids: Vec<&str> = a.split('.').collect();
    let b_ids: Vec<&str> = b.split('.').collect();
    for (x, y) in a_ids.iter().zip(b_ids.iter()) {
        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) => nx.cmp(&ny),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a_ids.len().cmp(&b_ids.len())
}

/// Parses standard `SHA256SUMS.txt` content (`<64-hex>  <filename>`) for `asset_name`.
pub fn parse_sha256sums_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let target_name = Path::new(asset_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(asset_name);

    for raw_line in sums_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(hash) = parts.next().map(str::trim) else {
            continue;
        };
        let Some(file_part) = parts.next().map(|s| s.trim().trim_start_matches('*')) else {
            continue;
        };
        if !is_valid_sha256_hex(hash) || file_part.is_empty() {
            continue;
        }
        let entry_name = file_part
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(file_part)
            .trim();
        if entry_name.eq_ignore_ascii_case(target_name) {
            return Some(hash.to_ascii_uppercase());
        }
    }
    None
}

fn extract_asset_digest(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex_part = raw
        .strip_prefix("sha256:")
        .or_else(|| raw.strip_prefix("SHA256:"))
        .unwrap_or(raw);
    is_valid_sha256_hex(hex_part).then(|| hex_part.to_ascii_uppercase())
}

fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
