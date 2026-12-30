<div align="center">
  <img src="docs/assets/tooly-icon.png" width="112" height="112" alt="Tooly 3D Glassmorphism Icon" />
  <h1>Tooly</h1>
  <p><strong>Native Rust Windows 10/11 Administration, Diagnostics &amp; Clean-Room Debloat Suite</strong></p>
  <p>
    <a href="https://github.com/zonprox/tooly/actions/workflows/ci.yml"><img src="https://github.com/zonprox/tooly/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="https://github.com/zonprox/tooly/actions/workflows/release.yml"><img src="https://github.com/zonprox/tooly/actions/workflows/release.yml/badge.svg" alt="Release" /></a>
    <img src="https://img.shields.io/badge/Rust-1.101%2B%20%7C%20Edition%202024-orange?logo=rust" alt="Rust 1.101+ Edition 2024" />
    <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4?logo=windows" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-blue" alt="MIT or Apache-2.0 License" />
  </p>
</div>

Tooly is a single-binary Windows 10/11 (`x86_64`) administration, remediation, and clean-room debloat workbench written in Rust (Edition 2024) with a native GPU-accelerated UI (`gpui` + `gpui-kit`) and Microsoft `windows-rs` bindings.

<div align="center">
  <img src="docs/assets/workbench-preview.png" alt="Tooly 6-Tab Windows 11 Mica Workbench Preview" width="100%" />
</div>

## Highlights

- **Single Portable Executable (`tooly.exe`) with Built-In Auto-Update**: Zero external runtime dependencies, native Windows 11 Mica backdrop, 7-resolution 3D glassmorphism icon, Per-Monitor V2 DPI awareness, long-path awareness, UAC `requireAdministrator` manifest, and built-in GitHub Releases auto-check & SHA-256 verified automatic self-update (atomic in-place swap + relaunch, configurable in the `Updates` sheet).
- **Visual-First 6-Tab Guided Workbench**:
  - **Care**: Live 10-step endpoint diagnostics scanner with real-time progress bar, health score ring, hardware gauges (CPU, RAM, C: free space), and 1-click batch remediation.
  - **Fix**: Dedicated remediation ladders for **Windows** (DISM + SFC, Windows Update reset/policy, WMI, NTP, unified storage cleanup), **Network** (stack reset, SMB sharing, per-adapter IPv4/DNS/MTU), **Printers** (Server/Client/Both fixes, PrintNightmare CVE-2021-1678 posture, spooler repair, port probe), and **Office & Mail** (Word/Excel/PowerPoint quick repairs, M365 WAM reset, Outlook 100 GB expansion, 3-step PST relocation/new-default wizard).
  - **Apps**:
    - **Bundle Wizard**: 3-step new-PC deployment (`Apps` -> `Defaults` -> `Deploy`) sequencing `VCRedistAIO` first with live version detection.
    - **Winget Catalog**: Installed package management, updates, search, and source repair with automatic `--accept-source-agreements` handling.
    - **Office C2R**: Guided 3-step Microsoft Office Click-to-Run installer (`Edition` -> `Apps & Lang` -> `Install`) powered by official Microsoft ODT, plus 2-stage **Clean Uninstall** preserving Outlook `.pst`/`.ost`, user documents, and Windows OS activation.
  - **Tweak (100% Clean-Room Offline)**:
    - **Windows Debloat Wizard (`Tweaks` -> `Bloat Apps` -> `Services` -> `Start`)**: OS-build-aware Windows 10/11 tweaks, 151-app Win11Debloat-aligned bloatware checklist (`Microsoft`, `AI`, `3rd-Party`, `Xbox`, `OEM`) with multi-engine `Appx` / `Copilot` / `OneDrive` removal and hardcoded `PROTECTED_APPX_DENYLIST`, 8 safe non-critical bloat services, automatic UTF-16LE `.reg` snapshots, 1-click Revert/Undo, and optional WMI Restore Point.
    - **Browser Debloat Wizard (`Options` -> `Start`)**: Native `HKLM` managed policy hardening for **Google Chrome** and **Microsoft Edge** (Telemetry, AI/Copilot, Ads/Sidebar/NTP, Background/Startup Boost, non-destructive `uBlock Origin Lite` merge, standalone UTF-16LE `.reg` export, and 1-click Clear) while strictly preserving Sign-In, Sync, Cookies, Passwords, Site Permissions, SmartScreen, and external corporate policies.
  - **Backup**: Robocopy profile sync, browser bookmarks, certificate export, and SHA-256 manifest verified restore.
  - **Admin**: Local SAM account management, built-in `-500` Administrator activation, Active Directory domain join/disjoin with lockout defense, and enterprise defaults (Chrome, Foxit PDF, uBlock Origin Lite).
- **Productivity & Observability**: Global Command Palette (`Ctrl+K`), slide-over Updates / Activity Log / 1-Click Registry Rollbacks / Hardware Specs sheets, and a pop-out live log window.

## Enterprise Safety Architecture

- **`AtomicRegistryService`**: Exports single-batch UTF-16LE `.reg` snapshots supporting both full-key `[-KeyPath]` sentinels and value-level `"Value"=-` restoration (preserving unrelated values and ACLs on shared Windows keys and `Services\*`), with 1-click Undo rollback.
- **`PROTECTED_APPX_DENYLIST`**: Hard-blocks uninstall of Windows Store, Winget (`DesktopAppInstaller`), VCLibs/UI.Xaml/.NET runtimes, Defender (`SecHealthUI`), Terminal, Calculator, Notepad, Paint, Snipping Tool, Photos, Media Codecs, Get Help, Edge, and core Xbox identity packages.
- **`ProcessLockGuard`**: Gracefully closes target processes (`WM_CLOSE`), escalates to `Toolhelp32` / `JobObject` tree termination on timeout, and restores non-daemon processes via RAII guards.
- **`ResourceGuard`**: Enforces mandatory `1.2x` free disk headroom and streaming SHA-256 verification before destructive migrations, cleanups, or Office C2R installs.
- **`ElevationGuard`**: Verifies Administrator membership via Win32 `CheckTokenMembership` and prevents domain disjoin lockout by verifying an enabled local `Administrators` (`S-1-5-32-544`) member.
- **Memory & Thread Hygiene**: Scrubs all passwords in memory with `zeroize::Zeroizing<String>`, runs native file/folder pickers strictly on off-thread STA threads (`pick_path_async` / `pick_save_file_async`), terminates child trees via `JobObject`, and guarantees RAII `%TEMP%` cleanup.

## Workspace Layout

```text
crates/
  tooly-core/   Zero-UI domain services, models, traits, safety engines, and diagnostics
  tooly-win/    Isolated unsafe Win32/COM/WMI/Crypt32/JobObject implementations behind RAII guards
  tooly-app/    Native GPUI workbench binary (tooly.exe) + 3D glassmorphism icon & manifest
  tooly-tests/  In-memory test doubles, domain/safety/E2E tests, live sandbox tests, static analysis
docs/
  assets/       README icon and workbench showcase visuals
scripts/
  package-and-upload.ps1  Manifest stamping, portable ZIP, standalone EXE, and SHA-256 checksums
```

## Requirements

- Windows 10 22H2+ or Windows 11 (`x86_64`)
- Rust `1.101.0+` (`x86_64-pc-windows-msvc`, Edition 2024)
- Visual Studio Build Tools (MSVC + Windows 10/11 SDK with `mt.exe` for manifest stamping)

## Build & Verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1
cargo build --release --locked --target x86_64-pc-windows-msvc -p tooly-app
```

## Packaging & Automated Releases

Build a local portable archive or full portable release bundle (standalone EXE, 4-entry portable ZIP, and `SHA256SUMS.txt`):

```powershell
# Portable 4-entry zip only
.\scripts\package-and-upload.ps1 -SkipUpload

# Full portable release bundle into dist/
.\scripts\package-and-upload.ps1 -SkipUpload -ReleaseLayout -GenerateChecksums -OutputDir dist
```

Pushing a semantic version tag matching `Cargo.toml` triggers [release.yml](.github/workflows/release.yml), which runs the full verification gate, builds all x64 portable distribution artifacts, generates SLSA build provenance attestations, and publishes the GitHub Release (automatically picked up by Tooly's built-in updater):

```powershell
git tag v0.2.0
git push origin v0.2.0
```

## Documentation & Community

- [Changelog](CHANGELOG.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Engineering Guidelines](AGENTS.md)

## License

Dual-licensed under [MIT](https://opensource.org/licenses/MIT) or [Apache-2.0](https://opensource.org/licenses/Apache-2.0).
