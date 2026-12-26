# Tooly - Native Rust Windows Administration Suite

[![CI](https://github.com/zonprox/tooly/actions/workflows/ci.yml/badge.svg)](https://github.com/zonprox/tooly/actions/workflows/ci.yml)
[![Release](https://github.com/zonprox/tooly/actions/workflows/release.yml/badge.svg)](https://github.com/zonprox/tooly/actions/workflows/release.yml)

Tooly is a clean-room, single-binary Windows 10/11 (x64) administration workbench written in Rust (Edition 2024) with a native GPU-accelerated UI (`gpui` + `gpui-kit`) and Microsoft `windows-rs` bindings.

## Highlights

- **Single Portable Executable (`tooly.exe`)**: Zero runtime dependencies, native Windows 11 Mica backdrop, Per-Monitor V2 DPI awareness, and embedded UAC `requireAdministrator` manifest.
- **Diagnosis-First UX**: Parallel startup triage (`DiagnosticsEngine`) surfaces actionable endpoint findings with 1-click fixes across 4 streamlined workspaces (`Overview`, `System`, `Apps`, `Identity`), paired with a global Command Palette (`Ctrl+K`), contextual Right Slide-Over Inspectors, and a collapsible Activity & 1-Click Registry Rollback Drawer (`Ctrl+J`).
- **Enterprise Safety Engines**:
  - `AtomicRegistryService`: Automatic UTF-16LE `.reg` snapshots with `[-KeyPath]` deletion sentinels and 1-click rollback.
  - `ProcessLockGuard`: 4-phase graceful close (`WM_CLOSE`) to force tree kill (`Toolhelp32` / `JobObject`) with RAII process auto-restart.
  - `ResourceGuard`: Mandatory `1.2x` disk headroom validation and streaming SHA-256 manifest verification.
  - `ElevationGuard`: Runtime Administrator token check (`CheckTokenMembership`) + language-agnostic `Administrators` (`S-1-5-32-544`) lockout defense before domain disjoin.

## Workspace Layout

- `crates/tooly-core` - Zero-UI domain services, traits, safety engines, and smart diagnostics.
- `crates/tooly-win` - Native Win32/COM/WMI/Crypt32/JobObject platform implementations.
- `crates/tooly-app` - Native GPUI workbench executable (`tooly.exe`).
- `crates/tooly-tests` - In-memory doubles, safety/domain/E2E/workflow-separation tests, live sandboxed Windows tests, and static analysis gates.

## Build & Verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --target x86_64-pc-windows-msvc -p tooly-app
```

## Portable Packaging & Automated Releases

Build a local portable archive or full release bundle (portable ZIP, standalone EXE, Inno Setup installer, and `SHA256SUMS.txt`):

```powershell
# Portable 4-entry zip only
.\scripts\package-and-upload.ps1 -SkipUpload

# Full release bundle into dist/ (requires Inno Setup 6 ISCC.exe for -BuildInstaller)
.\scripts\package-and-upload.ps1 -SkipUpload -ReleaseLayout -BuildInstaller -GenerateChecksums -OutputDir dist
```

Pushing a semantic version tag matching `Cargo.toml` triggers `.github/workflows/release.yml`, which runs the full verification gate, builds the installer + portable archive + standalone binary, generates SLSA build provenance attestations, and publishes a GitHub Release automatically:

```powershell
git tag v1.0.0
git push origin v1.0.0
```
