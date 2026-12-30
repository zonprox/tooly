use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Canonical GitHub Releases API endpoint for Tooly stable releases.
pub const TOOLY_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/zonprox/tooly/releases/latest";

/// CLI sentinel flag passed when relaunching Tooly after an in-place self-update.
pub const POST_UPDATE_FLAG: &str = "--tooly-post-update";

/// Periodic background check interval while Tooly remains open (6 hours).
pub const DEFAULT_AUTO_CHECK_INTERVAL_SECS: u64 = 6 * 3600;

/// Persistent user preferences controlling automatic update checks and self-updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateSettings {
    pub auto_check_updates: bool,
    pub auto_update: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto_check_updates: true,
            auto_update: true,
        }
    }
}

impl UpdateSettings {
    /// Normalizes settings so `auto_update` is never enabled while `auto_check_updates` is disabled.
    pub fn normalized(mut self) -> Self {
        if !self.auto_check_updates {
            self.auto_update = false;
        }
        self
    }
}

/// Supported release asset layouts published by Tooly's portable release workflow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReleaseAssetKind {
    StandaloneExe,
    PortableZip,
}

/// Verified metadata for a GitHub Release candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub title: String,
    pub html_url: String,
    pub published_at: Option<String>,
    pub release_notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size_bytes: u64,
    pub asset_kind: ReleaseAssetKind,
    pub checksums_url: Option<String>,
    pub expected_sha256: Option<String>,
}

/// Result of querying GitHub Releases for a newer Tooly version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub update_available: bool,
    pub release: Option<UpdateReleaseInfo>,
    pub checked_at: DateTime<Utc>,
    pub summary: String,
}

/// Receipt emitted after verifying, swapping, and optionally relaunching an updated binary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfUpdateApplyResult {
    pub previous_version: String,
    pub new_version: String,
    pub executable_path: String,
    pub backup_exe_path: String,
    pub verified_sha256: String,
    pub relaunched: bool,
    pub message: String,
}
