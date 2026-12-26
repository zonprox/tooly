use crate::models::{WingetExitCodeResult, WingetInstalledApp, WingetPackage, WingetUpdateItem};
use crate::utilities::formatters::sanitize_ascii;
use regex::Regex;
use std::sync::LazyLock;

// Well-known Winget CLI and Windows Installer exit codes
pub const EXIT_SUCCESS: i32 = 0;
pub const EXIT_MSI_FATAL_ERROR: i32 = 1603;
pub const EXIT_MSI_IN_PROGRESS: i32 = 1618;
pub const EXIT_REBOOT_REQUIRED: i32 = 3010;
pub const EXIT_CANCELLED: i32 = 1223;
pub const EXIT_INVALID_ARGUMENTS: i32 = -1_978_335_230; // 0x8A150002
pub const EXIT_INSTALLER_HASH_MISMATCH: i32 = -1_978_335_216; // 0x8A150010
pub const EXIT_NO_APPLICATIONS_FOUND: i32 = -1_978_335_212; // 0x8A150014
pub const EXIT_MULTIPLE_APPLICATIONS_FOUND: i32 = -1_978_335_210; // 0x8A150016
pub const EXIT_REQUIRES_ADMIN: i32 = -1_978_335_207; // 0x8A150019
pub const EXIT_UPDATE_NOT_APPLICABLE: i32 = -1_978_335_189; // 0x8A15002B
pub const EXIT_UPDATE_ALL_HAS_FAILURE: i32 = -1_978_335_188; // 0x8A15002C
pub const EXIT_PACKAGE_AGREEMENTS_NOT_ACCEPTED: i32 = -1_978_335_167; // 0x8A150041
pub const EXIT_SOURCE_AGREEMENTS_NOT_ACCEPTED: i32 = -1_978_335_162; // 0x8A150046
pub const EXIT_ALREADY_INSTALLED: i32 = -1_978_335_135; // 0x8A150061
pub const EXIT_INSTALL_TECHNOLOGY_MISMATCH: i32 = -1_978_335_090; // 0x8A15008E
pub const EXIT_PACKAGE_IN_USE: i32 = -1_978_335_070; // 0x8A1500A2
pub const EXIT_REQUIRES_ADMIN_ALT: i32 = -1_978_335_068; // 0x8A1500A4
pub const EXIT_WININET_INVALID_CA: i32 = -2_147_012_851; // 0x80072F0D

static COL_HEADER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(Name|Id|Version|Available|Source|Match)\b").expect("valid header regex")
});

static UPGRADES_SUMMARY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*\d+\s+upgrades?\s+available\b").expect("valid summary regex")
});

pub struct WingetCliParser;

impl WingetCliParser {
    pub fn parse_packages(output: &str) -> Vec<WingetPackage> {
        Self::parse_table_rows(output)
            .into_iter()
            .filter_map(|row| {
                let name = row.get("Name")?.trim().to_string();
                let id = row.get("Id")?.trim().to_string();
                if name.is_empty() || id.is_empty() {
                    return None;
                }
                let version = row
                    .get("Version")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let match_info = row
                    .get("Match")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let source = row
                    .get("Source")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "winget".to_string());

                Some(WingetPackage {
                    name,
                    id,
                    version,
                    match_info,
                    source,
                })
            })
            .collect()
    }

    pub fn parse_installed_apps(output: &str) -> Vec<WingetInstalledApp> {
        Self::parse_table_rows(output)
            .into_iter()
            .filter_map(|row| {
                let name = row.get("Name")?.trim().to_string();
                let id = row.get("Id")?.trim().to_string();
                if name.is_empty() || id.is_empty() {
                    return None;
                }
                let version = row
                    .get("Version")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let available = row
                    .get("Available")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                let source = row
                    .get("Source")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();

                Some(WingetInstalledApp {
                    name,
                    id,
                    version,
                    available_version: available,
                    source,
                })
            })
            .collect()
    }

    pub fn parse_updates(output: &str) -> Vec<WingetUpdateItem> {
        Self::parse_table_rows(output)
            .into_iter()
            .filter_map(|row| {
                let name = row.get("Name")?.trim().to_string();
                let id = row.get("Id")?.trim().to_string();
                if name.is_empty() || id.is_empty() {
                    return None;
                }
                let installed_version = row
                    .get("Version")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let available_version = row
                    .get("Available")
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default();
                let source = row
                    .get("Source")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "winget".to_string());

                Some(WingetUpdateItem {
                    name,
                    id,
                    installed_version,
                    available_version,
                    source,
                })
            })
            .collect()
    }

    pub fn parse_exit_code(
        exit_code: i32,
        operation: &str,
        target: &str,
        stderr: Option<&str>,
    ) -> WingetExitCodeResult {
        match exit_code {
            EXIT_SUCCESS => WingetExitCodeResult {
                success: true,
                message: format!("{target} {operation} completed successfully."),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_REBOOT_REQUIRED => WingetExitCodeResult {
                success: true,
                message: format!(
                    "{target} {operation} completed. Reboot required to complete changes."
                ),
                reboot_required: true,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_UPDATE_NOT_APPLICABLE => WingetExitCodeResult {
                success: true,
                message: format!("{target} is already up-to-date (0x8A15002B)."),
                reboot_required: false,
                already_up_to_date: true,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_ALREADY_INSTALLED => WingetExitCodeResult {
                success: true,
                message: format!("{target} is already installed (0x8A150061)."),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_NO_APPLICATIONS_FOUND => WingetExitCodeResult {
                success: false,
                message: format!("No package found matching '{target}' (0x8A150014)."),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_CANCELLED => WingetExitCodeResult {
                success: false,
                message: format!("{operation} was cancelled by the user (UAC declined)."),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: true,
            },
            EXIT_REQUIRES_ADMIN | EXIT_REQUIRES_ADMIN_ALT => WingetExitCodeResult {
                success: false,
                message: format!(
                    "{operation} for '{target}' requires administrator privileges (0x{:08X}).",
                    exit_code as u32
                ),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: true,
                cancelled_by_user: false,
            },
            EXIT_MULTIPLE_APPLICATIONS_FOUND => WingetExitCodeResult {
                success: false,
                message: format!("Multiple packages matched '{target}' (0x8A150016)."),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_PACKAGE_AGREEMENTS_NOT_ACCEPTED => WingetExitCodeResult {
                success: false,
                message: "Package license agreements were not accepted (0x8A150041).".into(),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_SOURCE_AGREEMENTS_NOT_ACCEPTED => WingetExitCodeResult {
                success: false,
                message: "Source agreements were not accepted (0x8A150046).".into(),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_UPDATE_ALL_HAS_FAILURE => {
                let mut msg =
                    "One or more package updates failed during batch upgrade (0x8A15002C)."
                        .to_string();
                if let Some(err) = stderr.map(str::trim).filter(|s| !s.is_empty()) {
                    msg.push_str(&format!(" Detail: {err}"));
                }
                WingetExitCodeResult {
                    success: false,
                    message: msg,
                    reboot_required: false,
                    already_up_to_date: false,
                    requires_admin: false,
                    cancelled_by_user: false,
                }
            }
            EXIT_INSTALLER_HASH_MISMATCH => WingetExitCodeResult {
                success: false,
                message: format!(
                    "{operation} for '{target}' failed: installer SHA-256 hash mismatch (0x8A150010)."
                ),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_INSTALL_TECHNOLOGY_MISMATCH => {
                let guidance = if target.eq_ignore_ascii_case("Microsoft.Edge") {
                    "Update Edge via Edge -> Help and feedback -> About Microsoft Edge."
                } else {
                    "Uninstall the existing version first, then reinstall via Winget."
                };
                WingetExitCodeResult {
                    success: false,
                    message: format!(
                        "{operation} for '{target}' blocked by installer technology mismatch (0x8A15008E). {guidance}"
                    ),
                    reboot_required: false,
                    already_up_to_date: false,
                    requires_admin: false,
                    cancelled_by_user: false,
                }
            }
            EXIT_WININET_INVALID_CA => WingetExitCodeResult {
                success: false,
                message: format!(
                    "{operation} for '{target}' failed: untrusted TLS certificate authority (0x80072F0D). Install the corporate firewall/SSL inspection Root CA or check system clock."
                ),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_PACKAGE_IN_USE => WingetExitCodeResult {
                success: false,
                message: format!(
                    "{operation} for '{target}' blocked because the application is currently running (0x8A1500A2)."
                ),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_MSI_IN_PROGRESS => WingetExitCodeResult {
                success: false,
                message: format!(
                    "{operation} for '{target}' failed: another Windows Installer session is already in progress (exit 1618)."
                ),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            EXIT_MSI_FATAL_ERROR => {
                let mut msg = format!(
                    "{operation} for '{target}' failed with Windows Installer fatal error (exit 1603)."
                );
                if let Some(err) = stderr.map(str::trim).filter(|s| !s.is_empty()) {
                    msg.push_str(&format!(" Detail: {err}"));
                }
                WingetExitCodeResult {
                    success: false,
                    message: msg,
                    reboot_required: false,
                    already_up_to_date: false,
                    requires_admin: false,
                    cancelled_by_user: false,
                }
            }
            EXIT_INVALID_ARGUMENTS => WingetExitCodeResult {
                success: false,
                message: "Invalid command-line arguments provided to winget (0x8A150002).".into(),
                reboot_required: false,
                already_up_to_date: false,
                requires_admin: false,
                cancelled_by_user: false,
            },
            _ => {
                let mut msg = format!(
                    "{operation} for '{target}' failed with exit code {exit_code} (0x{:08X}).",
                    exit_code as u32
                );
                if let Some(err) = stderr.map(str::trim).filter(|s| !s.is_empty()) {
                    msg.push_str(&format!(" Detail: {err}"));
                }
                WingetExitCodeResult {
                    success: false,
                    message: msg,
                    reboot_required: false,
                    already_up_to_date: false,
                    requires_admin: false,
                    cancelled_by_user: false,
                }
            }
        }
    }

    pub fn is_no_applications_found(exit_code: i32) -> bool {
        exit_code == EXIT_NO_APPLICATIONS_FOUND
    }

    /// Extracts concise ASCII diagnostic text from Winget output.
    /// Winget writes most installer and matching errors to `stdout` rather than `stderr`,
    /// mixed with carriage-return spinner and download progress lines.
    pub fn extract_diagnostic_detail(stderr: &str, stdout: &str) -> Option<String> {
        let mut lines: Vec<String> = Vec::new();
        for src in [stderr, stdout] {
            for raw in src.split(['\r', '\n']) {
                let cleaned = sanitize_ascii(raw);
                if cleaned.is_empty() || is_progress_or_spinner_line(&cleaned) {
                    continue;
                }
                if lines.last().is_none_or(|prev| prev != &cleaned) {
                    lines.push(cleaned);
                }
            }
            if !lines.is_empty() && std::ptr::eq(src, stderr) {
                break;
            }
        }
        if lines.is_empty() {
            return None;
        }
        let start = lines.len().saturating_sub(2);
        let joined = lines[start..].join(" | ");
        let capped = if joined.len() > 260 {
            format!("{}...", &joined[..257])
        } else {
            joined
        };
        Some(capped)
    }

    /// Parses the full untruncated package ID from `winget show` output (`Found <Name> [<Id>]`).
    pub fn parse_show_package_id(stdout: &str) -> Option<String> {
        for raw in stdout.split(['\r', '\n']) {
            let trimmed = raw.trim();
            if let Some(rest) = trimmed.strip_prefix("Found ")
                && let Some(open) = rest.rfind('[')
                && let Some(close) = rest[open + 1..].find(']')
            {
                let id = rest[open + 1..open + 1 + close].trim();
                if !id.is_empty() && !id.ends_with('\u{2026}') {
                    return Some(id.to_string());
                }
            }
        }
        None
    }

    fn parse_table_rows(output: &str) -> Vec<std::collections::HashMap<String, String>> {
        let lines: Vec<&str> = output
            .split(['\n', '\r'])
            .filter(|s| !s.is_empty())
            .collect();

        let Some(header_idx) = (0..lines.len().saturating_sub(1))
            .find(|&i| is_header_line(lines[i]) && is_separator_line(lines[i + 1]))
        else {
            return Vec::new();
        };

        let header_line = lines[header_idx];
        let mut columns: Vec<(&str, usize)> = COL_HEADER_RE
            .find_iter(header_line)
            .map(|m| {
                // Use char-index offsets so Unicode characters in row names don't panic slicing
                let char_start = header_line[..m.start()].chars().count();
                (m.as_str(), char_start)
            })
            .collect();
        columns.sort_by_key(|&(_, start)| start);
        if columns.is_empty() {
            return Vec::new();
        }

        let mut rows = Vec::new();
        for &line in &lines[header_idx + 2..] {
            if is_noise_line(line) {
                continue;
            }
            let chars: Vec<char> = line.chars().collect();
            let mut row = std::collections::HashMap::with_capacity(columns.len());
            for (idx, &(col_name, start)) in columns.iter().enumerate() {
                let end = columns
                    .get(idx + 1)
                    .map(|&(_, next_start)| next_start)
                    .unwrap_or(chars.len());
                let value = if start >= chars.len() {
                    String::new()
                } else {
                    let clamped_end = end.min(chars.len());
                    chars[start..clamped_end]
                        .iter()
                        .collect::<String>()
                        .trim()
                        .to_string()
                };
                row.insert(col_name.to_string(), value);
            }
            rows.push(row);
        }
        rows
    }
}

fn is_header_line(line: &str) -> bool {
    line.contains("Name") && line.contains("Id") && line.contains("Version")
}

fn is_separator_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= 3 && trimmed.chars().all(|c| c == '-' || c == ' ')
}

fn is_noise_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.starts_with('<') && trimmed.ends_with('>') {
        return true;
    }
    if UPGRADES_SUMMARY_RE.is_match(trimmed) {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    low.contains("pins that prevent upgrade")
        || low.starts_with("no package found")
        || low.starts_with("no installed package found")
        || low.starts_with("no available upgrade found")
}

fn is_progress_or_spinner_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return true;
    }
    if matches!(trimmed, "-" | "\\" | "|" | "/") {
        return true;
    }
    if trimmed
        .chars()
        .all(|c| matches!(c, '?' | '#' | '-' | '=' | ' ' | '.' | '|' | '/' | '\\'))
    {
        return true;
    }
    let low = trimmed.to_ascii_lowercase();
    (low.contains(" mb / ") || low.contains(" kb / ") || low.contains(" b / "))
        && trimmed.contains('%')
}
