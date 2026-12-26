# Changelog

All notable changes to Tooly are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-26

### Added
- **Visual-First Guided Care Workbench**: 5 streamlined tabs (`Care`, `Fix`, `Apps`, `Backup`, `Admin`), live 9-step startup triage progress bar, global Command Palette (`Ctrl+K`), slide-over Activity / Rollbacks / Specs sheets, and pop-out log window.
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
