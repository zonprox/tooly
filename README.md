# Tooly - Native Rust Windows Administration Suite

[![CI](https://github.com/zonprox/tooly/actions/workflows/ci.yml/badge.svg)](https://github.com/zonprox/tooly/actions/workflows/ci.yml)
[![Release](https://github.com/zonprox/tooly/actions/workflows/release.yml/badge.svg)](https://github.com/zonprox/tooly/actions/workflows/release.yml)

Tooly is a single-binary Windows 10/11 (x64) administration and IT support workbench built in Rust (Edition 2024) with a native GPU-accelerated UI (`gpui` + `gpui-kit`) and Microsoft `windows-rs` bindings.

## Highlights

- **Single Portable Executable (`tooly.exe`)**: Zero external runtime dependencies, native Windows 11 Mica backdrop, Per-Monitor V2 DPI awareness, long-path awareness, and UAC `requireAdministrator` manifest.
- **Visual-First Guided Care Workbench**:
  - **Care**: Live 9-step endpoint diagnostics scanner with real-time progress bar, health score ring, hardware gauges (CPU, RAM, C: free space), and 1-click batch remediation.
  - **Fix**: Dedicated remediation ladders for **Windows** (DISM + SFC, Windows Update reset/policy, WMI, NTP, unified storage cleanup), **Network** (stack reset, SMB sharing, per-adapter IPv4/DNS/MTU), **Printers** (Server/Client/Both fixes, PrintNightmare CVE-2021-1678 posture, spooler repair, port probe), and **Office & Mail** (Word/Excel/PowerPoint quick repairs, M365 WAM reset, Outlook 100 GB expansion, 3-step PST relocation/new-default wizard).
  - **Apps**:
    - **Bundle Wizard**: 3-step new-PC deployment (`Apps` -> `Defaults` -> `Deploy`) sequencing `VCRedistAIO` first with live version detection.
    - **Winget Catalog**: Installed package management, updates, search, and source repair with automatic `--accept-source-agreements` handling and clear diagnostics.
    - **Office C2R**: Guided 3-step Microsoft Office Click-to-Run installer (`Edition` -> `Apps & Lang` -> `Install`) powered by the official Microsoft Office Deployment Tool (ODT), plus a 2-stage **Clean Uninstall** (graceful ODT removal + deep residual scrubber).
  - **Backup**: Robocopy profile sync, browser bookmarks, certificate export, and SHA-256 manifest verified restore.
  - **Admin**: Local SAM account management, built-in `-500` Administrator activation, Active Directory domain join/disjoin with lockout defense, and enterprise defaults (Chrome, Foxit PDF, uBlock Origin Lite).
- **Productivity & Observability**: Global Command Palette (`Ctrl+K`), slide-over Activity Log / 1-Click Registry Rollbacks / Hardware Specs sheets, and a pop-out live log window.

## Enterprise Safety Architecture

- **`AtomicRegistryService`**: Exports UTF-16LE `.reg` snapshots with `[-KeyPath]` creation sentinels before every mutation and supports 1-click rollback.
- **`ProcessLockGuard`**: Gracefully closes target processes (`WM_CLOSE`), escalates to `Toolhelp32` / `JobObject` tree termination on timeout, and restores non-daemon processes via RAII guards.
- **`ResourceGuard`**: Enforces mandatory `1.2x` free disk headroom and streaming SHA-256 verification before destructive migrations, cleanups, or Office C2R installs.
- **`ElevationGuard`**: Verifies Administrator membership via Win32 `CheckTokenMembership` and prevents domain disjoin lockout by verifying an enabled local `Administrators` (`S-1-5-32-544`) member.
- **Memory & Process Hygiene**: Scrubs all passwords in memory with `zeroize::Zeroizing<String>`, terminates child process trees via `JobObject` on cancel/timeout, and guarantees RAII `%TEMP%` cleanup.

## Workspace Layout

```text
crates/
  tooly-core/   Zero-UI domain services, models, traits, safety engines, and diagnostics
  tooly-win/    Isolated unsafe Win32/COM/WMI/Crypt32/JobObject implementations behind RAII guards
  tooly-app/    Native GPUI workbench binary (tooly.exe)
  tooly-tests/  In-memory test doubles, domain/safety/E2E tests, live sandbox tests, static analysis
installer/
  tooly.iss     Inno Setup 6 x64 installer definition
scripts/
  package-and-upload.ps1  Manifest stamping, portable ZIP, installer build, and SHA-256 checksums
```

## Requirements

- Windows 10 22H2+ or Windows 11 (x64)
- Rust `1.101.0+` (`x86_64-pc-windows-msvc`, Edition 2024)
- Visual Studio Build Tools (MSVC + Windows 10/11 SDK with `mt.exe` for manifest stamping)
- Optional: Inno Setup 6 (`ISCC.exe`) for building the Windows Setup installer

## Build & Verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1
cargo build --release --locked --target x86_64-pc-windows-msvc -p tooly-app
```

## Packaging & Automated Releases

Build a local portable archive or full release bundle (portable ZIP, standalone EXE, Inno Setup installer, and `SHA256SUMS.txt`):

```powershell
# Portable 4-entry zip only
.\scripts\package-and-upload.ps1 -SkipUpload

# Full release bundle into dist/
.\scripts\package-and-upload.ps1 -SkipUpload -ReleaseLayout -BuildInstaller -GenerateChecksums -OutputDir dist
```

Pushing a semantic version tag matching `Cargo.toml` triggers `.github/workflows/release.yml`, which runs the verification gate, builds all x64 distribution artifacts, generates SLSA build provenance attestations, and publishes the GitHub Release:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

## License

Dual-licensed under [MIT](https://opensource.org/licenses/MIT) or [Apache-2.0](https://www.apache.org/licenses/LICENSE-2.0).
