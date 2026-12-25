use crate::models::{CleanupManifest, ManifestFileEntry, ManifestValidationResult};
use crate::traits::{ActivityLogger, FileSystemService};
use crate::{Result, ToolyError};
use chrono::Utc;
use std::path::Path;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub const DEFAULT_HEADROOM_MULTIPLIER: f64 = 1.2;

/// Enforces mandatory `1.2x` free disk headroom, streaming SHA-256 verification,
/// and cryptographic manifest generation/validation.
pub struct ResourceGuard {
    fs: Arc<dyn FileSystemService>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl ResourceGuard {
    pub fn new(fs: Arc<dyn FileSystemService>, logger: Option<Arc<dyn ActivityLogger>>) -> Self {
        Self { fs, logger }
    }

    /// Computes ceiling(`required_bytes * multiplier`), clamping safely to `u64::MAX`.
    pub fn calculate_required_headroom(required_bytes: u64, safety_multiplier: f64) -> u64 {
        if required_bytes == 0 {
            return 0;
        }
        let mult = if safety_multiplier.is_finite() && safety_multiplier > 0.0 {
            safety_multiplier
        } else {
            DEFAULT_HEADROOM_MULTIPLIER
        };
        let raw = (required_bytes as f64 * mult).ceil();
        if !raw.is_finite() || raw >= u64::MAX as f64 {
            u64::MAX
        } else {
            raw as u64
        }
    }

    pub fn check_disk_space(
        &self,
        destination_path: &str,
        required_bytes: u64,
        safety_multiplier: f64,
    ) -> Result<bool> {
        if required_bytes == 0 {
            return Ok(true);
        }
        let threshold = Self::calculate_required_headroom(required_bytes, safety_multiplier);
        let available = self.fs.available_free_space(destination_path)?;
        Ok(available >= threshold)
    }

    pub fn validate_disk_space(
        &self,
        destination_path: &str,
        required_bytes: u64,
        safety_multiplier: f64,
    ) -> Result<()> {
        if required_bytes == 0 {
            return Ok(());
        }
        let threshold = Self::calculate_required_headroom(required_bytes, safety_multiplier);
        let available = self.fs.available_free_space(destination_path)?;
        if available < threshold {
            return Err(ToolyError::InsufficientDiskSpace {
                path: destination_path.to_string(),
                required_bytes: threshold,
                available_bytes: available,
            });
        }
        Ok(())
    }

    pub async fn compute_sha256(&self, file_path: &str, ct: &CancellationToken) -> Result<String> {
        self.fs.compute_sha256_async(file_path, ct.clone()).await
    }

    pub async fn verify_file_hash(
        &self,
        file_path: &str,
        expected_hash: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if !self.fs.file_exists(file_path) {
            return Ok(false);
        }
        let actual = self.compute_sha256(file_path, ct).await?;
        Ok(actual.eq_ignore_ascii_case(expected_hash.trim()))
    }

    pub async fn verify_files_match(
        &self,
        source_path: &str,
        destination_path: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if !self.fs.file_exists(source_path) || !self.fs.file_exists(destination_path) {
            return Ok(false);
        }
        let src_hash = self.compute_sha256(source_path, ct).await?;
        let dst_hash = self.compute_sha256(destination_path, ct).await?;
        Ok(src_hash.eq_ignore_ascii_case(&dst_hash))
    }

    pub async fn generate_cleanup_manifest(
        &self,
        source_root: &str,
        file_paths: &[String],
        ct: &CancellationToken,
    ) -> Result<CleanupManifest> {
        let manifest_id = format!(
            "MANIFEST_{}_{}",
            Utc::now().format("%Y%m%d_%H%M%S"),
            Uuid::new_v4().simple()
        );
        let norm_root = normalize_slashes(source_root);
        let mut entries = Vec::new();
        let mut total_size = 0u64;

        for file in file_paths {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            if !self.fs.file_exists(file) {
                continue;
            }
            let size = self.fs.file_size(file)?;
            let hash = self.compute_sha256(file, ct).await?;
            let modified = self
                .fs
                .last_write_time_utc(file)
                .unwrap_or_else(|_| Utc::now());
            let rel = make_relative_forward_slash(&norm_root, &normalize_slashes(file));
            total_size = total_size.saturating_add(size);
            entries.push(ManifestFileEntry {
                relative_path: rel,
                size_bytes: size,
                sha256_hash: hash,
                last_modified_utc: modified,
            });
        }

        if let Some(logger) = &self.logger {
            logger.info(
                "ResourceGuard",
                format!(
                    "Generated cleanup manifest '{manifest_id}' ({} files, {} bytes)",
                    entries.len(),
                    total_size
                ),
            );
        }

        Ok(CleanupManifest {
            manifest_id,
            created_utc: Utc::now(),
            source_root: source_root.to_string(),
            total_size_bytes: total_size,
            files: entries,
        })
    }

    pub fn save_manifest(&self, manifest: &CleanupManifest, output_path: &str) -> Result<()> {
        if let Some(parent) = Path::new(output_path).parent().and_then(|p| p.to_str())
            && !parent.is_empty()
        {
            self.fs.create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(manifest)?;
        self.fs.write_string(output_path, &json)
    }

    pub fn load_manifest(&self, manifest_path: &str) -> Result<CleanupManifest> {
        let json = self.fs.read_to_string(manifest_path)?;
        Ok(serde_json::from_str(&json)?)
    }

    pub async fn validate_manifest(
        &self,
        manifest: &CleanupManifest,
        ct: &CancellationToken,
    ) -> Result<ManifestValidationResult> {
        let mut matched = 0usize;
        let mut missing = Vec::new();
        let mut mismatched = Vec::new();

        for entry in &manifest.files {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            let rel_win = entry.relative_path.replace('/', "\\");
            let full = format!(
                "{}\\{}",
                manifest.source_root.trim_end_matches(['\\', '/']),
                rel_win.trim_start_matches('\\')
            );

            if !self.fs.file_exists(&full) {
                missing.push(entry.relative_path.clone());
                continue;
            }
            let size = self.fs.file_size(&full).unwrap_or(u64::MAX);
            if size != entry.size_bytes {
                mismatched.push(entry.relative_path.clone());
                continue;
            }
            let hash = self.compute_sha256(&full, ct).await?;
            if hash.eq_ignore_ascii_case(&entry.sha256_hash) {
                matched += 1;
            } else {
                mismatched.push(entry.relative_path.clone());
            }
        }

        Ok(ManifestValidationResult {
            is_valid: missing.is_empty() && mismatched.is_empty(),
            total_files: manifest.files.len(),
            matched_files: matched,
            missing_files: missing,
            mismatched_files: mismatched,
        })
    }
}

fn normalize_slashes(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_string()
}

fn make_relative_forward_slash(norm_root: &str, norm_file: &str) -> String {
    let prefix = format!("{norm_root}/");
    if norm_file.len() > prefix.len() && norm_file[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        norm_file[prefix.len()..].to_string()
    } else {
        Path::new(norm_file)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(norm_file)
            .to_string()
    }
}
