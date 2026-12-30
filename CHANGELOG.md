# Changelog

All notable changes to Tooly are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-30

### Added
- **Built-In Portable Self-Updater (`SelfUpdateService`)**:
  - Automatic background update checks on startup and every 6 hours against official GitHub Releases (`zonprox/tooly`), with strictly validated HTTPS GitHub hosts and SemVer comparison.
  - Optional automatic self-update mode (`Auto-check updates` and `Auto-update` toggles persisted in `%LOCALAPPDATA%\Tooly\updater.json`, suppressible via `TOOLY_DISABLE_AUTO_UPDATE=1`) that defers cleanly while operations are active.
  - Mandatory `1.2x` disk headroom validation, SHA-256 checksum verification via `SHA256SUMS.txt` (or GitHub release asset digest), PE header validation, RAII `%TEMP%` staging cleanup, atomic in-place Windows executable swap with rollback on failure, automatic elevated relaunch (`--tooly-post-update`), and background startup cleanup of stale `.old`/`.new` artifacts.
  - TitleBar version/update status pill, slide-over `Updates` sheet, and `Ctrl+K` Command Palette actions (`Updates & Auto-Update`, `Check for Tooly Updates`, `Install Tooly vX.Y.Z`).
- **Clean-Room `Tweak` Tab (6-Verb Workbench)**:
  - **Tweak Hub**: Live OS build detection (`Win10`/`Win11`), `Scan` trigger, and two live-widget cards (**Windows** and **Browsers**) synced with Tooly's visual-first layout.
  - **Windows Debloat 4-Step Guided Wizard (`Tweaks` -> `Bloat Apps` -> `Services` -> `Start`)**:
    - 18 OS-build-filtered Windows 10/11 tweaks across `Privacy`, `AI`, `Explorer`, and `Perf`, plus 8 CEIP scheduled task controls.
    - Full 151-app `Raphire/Win11Debloat`-aligned bloatware checkbox catalog (`Microsoft`, `AI`, `3rd-Party`, `Xbox`, `OEM`) with live search, `Installed` / `All Users` toggles, `Recommended` / `Xbox` / `OEM` / `Clear` presets, multi-engine removal (`Appx`, `Copilot` AppX + WinGet, `OneDrive` WinGet / `OneDriveSetup.exe` + atomic `Run` cleanup), and hardcoded `PROTECTED_APPX_DENYLIST`.
    - 8 safe non-critical bloat services (`DiagTrack`, `dmwappushservice`, `WerSvc`, `MapsBroker`, `RetailDemo`, `WSAIFabricSvc`, `Fax`, Xbox services) backed up at value granularity (`Start` DWORD only).
    - Optional WMI System Restore Point creation, Explorer restart toggle, and 1-click Revert/Undo.
  - **Browser Debloat 2-Step Guided Wizard (`Options` -> `Start`)**:
    - Native `HKLM` policy management strictly for **Google Chrome** and **Microsoft Edge** across 5 safe groups (`Telemetry & Reporting`, `AI & Copilot`, `Ads, Sidebar & NTP Bloat`, `Background Mode / Startup Boost`, `uBlock Origin Lite`).
    - Non-destructive `ExtensionInstallForcelist` merging, obsolete policy cleanup, standalone UTF-16LE `.reg` export via off-thread `pick_save_file_async`, and 1-click Clear.
    - Strictly preserves Sign-In, Sync, Cookies, Passwords, Site Permissions, SmartScreen, and external corporate policies.
- **Value-Level Atomic Batch Registry Backups**: Extended `AtomicRegistryService` with `RegistryBackupTarget::{FullKey, Values}`, `export_batch_backup`, and `execute_atomic_batch_mutation` emitting a single UTF-16LE `.reg` snapshot and single 1-click `RollbackRecord` without clobbering unrelated values or ACLs on shared Windows keys.
- **3D Glassmorphism Application Icon**: Replaced the flat 2D icon with a 7-resolution (`256px` down to `16px`) 32-bit ARGB 3D glassmorphism `tooly.ico`, plus README showcase visuals under `docs/assets/`.
- **Repository & GitHub Governance Docs**: Added `SECURITY.md`, `CONTRIBUTING.md`, `.github/PULL_REQUEST_TEMPLATE.md`, and structured YAML Issue Forms (`.github/ISSUE_TEMPLATE/`).

### Changed
- Upgraded startup endpoint triage scanner from 9 to 10 steps with integrated live `Tweak & AppX` discovery.
- Hardened `scan_bloat_apps` PowerShell probe with `try/catch` fallback for clean non-elevated execution.
- Expanded `live_windows_sandbox` with automated self-reverting live Windows Tweak and self-updater verification tests (`live_windows_tweak_scan_apply_rollback_and_zero_residue`, `live_windows_self_updater_atomic_swap_and_zero_residue`).

### Removed
- Removed the unnecessary Inno Setup Windows installer (`installer/tooly.iss`, `-BuildInstaller` packaging flag, and `*-setup.exe` release artifact) in favor of the standalone portable executable (`tooly-vX.Y.Z-x86_64.exe`), 4-entry portable ZIP (`tooly-vX.Y.Z-x86_64-portable.zip`), and built-in verified self-updater.
- Removed legacy remote PowerShell script downloader and execution pipeline (`execute_debloat_script`, `launch_win11_debloat`, `ToolyAction::RunDebloatSuite`, `custom_debloat_url`, `DebloatExecutionResult`) in favor of 100% offline native Rust engines.

## [0.1.0] - 2026-12-26

### Added
- **Visual-First Guided Care Workbench**: Streamlined tabs (`Care`, `Fix`, `Apps`, `Backup`, `Admin`), live startup triage progress bar, global Command Palette (`Ctrl+K`), slide-over Activity / Rollbacks / Specs sheets, and pop-out log window.
- **Guided Office C2R Installer & 2-Stage Clean Uninstaller**:
  - 3-step guided installer (`Edition` -> `Apps & Lang` -> `Install`) powered by official Microsoft Office Deployment Tool (ODT) supporting Microsoft 365, Office 2024/2021/2019 (Retail & Volume), auto-matched Visio/Project add-ons, `x64`/`x86` architecture selection, and per-app `ExcludeApp` customization.
  - 2-stage Clean Uninstall combining graceful ODT `<Remove All="TRUE" />` + `<RemoveMSI />` with an upgraded deep residual scrubber (64/32-bit registry + orphaned Uninstall entries with atomic `.reg` backups, child scheduled task enumeration, orphaned service removal, Microsoft Store Office AppX removal, and optional Office-only license cleanup preserving Windows OS activation and Outlook `.pst`/`.ost` data).
- **Enterprise Safety & Remediation Engines**: `AtomicRegistryService`, `ProcessLockGuard`, `ResourceGuard`, `ElevationGuard`, Windows DISM/SFC/WU/WMI/storage cleanup, Network & SMB stack remediation, Printer Server/Client/Both fixes, Outlook 100 GB & 3-step PST relocation wizard, and SHA-256 verified profile backup/restore.
- **CI/CD & Release Automation**: Automated Windows CI, RustSec dependency audit, Inno Setup x64 installer, 4-entry portable ZIP, manifest-stamped standalone binary, `SHA256SUMS.txt`, and SLSA build provenance attestations.

### Fixed
- Winget `list`, `upgrade`, and `uninstall` commands now pass `--accept-source-agreements` with automatic `--source winget` fallback when `msstore` agreements are blocked.
- Explicit Winget exit-code diagnostics for installer technology mismatch (`0x8A15008E`) and untrusted TLS certificate authority (`0x80072F0D`).
- Dynamic UltraVNC release resolver targeting official `uvnc.eu` x64 setups from `uvnc.com` release notes.
- Off-thread `rfd` native file/folder pickers and TitleBar mouse-down propagation guards in GPUI.
