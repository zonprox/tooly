# AGENTS.md - Tooly Engineering Guidelines (Rust 1.101 / Edition 2024)

## Philosophy
Pragmatic senior systems engineering: deletion over addition, boring over clever, fewest moving parts possible.
Every non-trivial change must trace directly to a verified requirement and leave behind deterministic verification.

## Mandatory Standards

1. **Rust Toolchain Baseline (1.101.0+, Edition 2024)**:
   - Target `x86_64-pc-windows-msvc` exclusively (64-bit Windows 10 22H2+ / Windows 11 21H2-24H2+).
   - Zero compiler warnings (`warnings = "deny"`, `clippy::all = "deny"`, `unsafe_op_in_unsafe_fn = "deny"`).
   - Zero `#[allow(dead_code)]` suppressions in production crates (enforced by `static_analysis.rs`).
   - Never downgrade Rust edition, toolchain channel, or crate major versions.

2. **Strictly 7-Bit ASCII & 100% English Engineering Artifacts**:
   - All source files, UI labels, console logs, error messages, manifests, scripts, comments, documentation, implementation plans, walkthroughs, and backend/engineering processing must be 100% English and strictly 7-bit ASCII without UTF-8 BOMs.
   - Use Vietnamese only when replying directly to the user in chat.

3. **Safety Boundaries (Non-Negotiable)**:
   - Isolate all `unsafe` Win32/COM/WMI/Crypt32 FFI inside `crates/tooly-win` behind RAII guards.
   - Wrap all registry mutations in `AtomicRegistryService` with UTF-16LE `.reg` backups (`RegistryBackupTarget::FullKey` with `[-KeyPath]` sentinels for owned keys, and `RegistryBackupTarget::Values` with `"Value"=-` sentinels for shared keys and `Services\*`).
   - Enforce `1.2x` free disk headroom and SHA-256 verification before destructive file migration, cleanup, or Office C2R installs.
   - Scrub all user/certificate/domain passwords in memory with `zeroize::Zeroizing<String>`.
   - Enforce `JobObject` child-tree termination on timeout or `CancellationToken` cancellation.
   - Route all native file/folder pickers through off-thread `ToolyWorkbench::pick_path_async` / `pick_save_file_async` (never synchronous `rfd::FileDialog` on the GPUI thread).
   - Fail loud: never fabricate stub successes or swallow silent errors.

4. **Apps, Office C2R & Clean-Room Tweak Standards (`PackageService`, `OfficeC2rService`, `TuningService`)**:
   - Use canonical, concise `display_name` and `shortcut_name` values.
   - Winget-supported apps use official `winget_id` with direct download fallback and `--accept-source-agreements`.
   - Non-Winget apps (`VCRedistAIO`, `UniKey`, `UltraVNC`, `Zalo`) set `winget_id = None`, download/extract directly in `%TEMP%`, and guarantee RAII temporary file deletion.
   - Batch installation always sequences `VCRedistAIO` first.
   - Office C2R deployment uses official Microsoft ODT `setup.exe` with RAII `%TEMP%` cleanup, coexistence/channel/bitness validation, and 2-stage Clean Uninstall that strictly preserves Outlook `.pst`/`.ost` files, user documents, and Windows OS activation.
   - `TuningService` is 100% clean-room offline (zero remote PowerShell script downloading or execution): Windows tweaks filter by live OS build (`min_build`/`max_build`), AppX removal strictly enforces `PROTECTED_APPX_DENYLIST` and identifier sanitization, bloat services only mutate `"Start"` with value-level `.reg` backup, and Browser Debloat supports Google Chrome and Microsoft Edge only while preserving Sign-In, Sync, Cookies, Passwords, Site Permissions, SmartScreen, and external corporate policies.

5. **Concise Visual-First UI & Copy Discipline**:
   - Keep UI copy minimal, scannable, and professional: display only essential labels, live counts, status pills, and technical identifiers.
   - Avoid verbose descriptions, redundant explanatory prose, filler banners, or multi-sentence subtitles in cards, rows, headers, and dialogs.

6. **Pre-Commit & Finish-of-Task Verification Gate**:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo test --workspace --locked`
   - `cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1`
   - Zero scratch files, temp archives, `.reg` dumps, or orphaned registry keys left on host.

## Feature Reference Repositories

Use these upstream repositories as behavioral references when implementing, auditing, or extending the corresponding Tooly features (adapt cleanly to Tooly's native Rust safety boundaries rather than blindly porting scripts):

- **Office C2R Deployment & Clean Uninstall (`OfficeC2rService`)**: https://github.com/YerongAI/Office-Tool (active reference for Microsoft Office C2R catalogs, ODT XML generation, validation rules, and clean removal workflows).
- **Windows 10/11 Debloat (`TuningService`)**: https://github.com/Raphire/Win11Debloat (active reference for Windows 10/11 tweaks, privacy/telemetry hardening, bloatware app catalog, and multi-engine removal workflows).
- **Browser Debloat (`TuningService`)**: https://github.com/NVFP4/chrome-debloat (active reference for Google Chrome and Microsoft Edge enterprise policy debloat and extension forcelist encoding).
