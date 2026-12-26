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

2. **Strictly 7-Bit ASCII & 100% English Codebase**:
   - All source files, UI labels, console logs, error messages, manifests, scripts, comments, and documentation must be strictly English and 7-bit ASCII without UTF-8 BOMs.

3. **Safety Boundaries (Non-Negotiable)**:
   - Isolate all `unsafe` Win32/COM/WMI/Crypt32 FFI inside `crates/tooly-win` behind RAII guards.
   - Wrap all registry mutations in `AtomicRegistryService` with UTF-16LE `.reg` backups and `[-KeyPath]` rollback sentinels.
   - Enforce `1.2x` free disk headroom and SHA-256 verification before destructive file migration, cleanup, or Office C2R installs.
   - Scrub all user/certificate/domain passwords in memory with `zeroize::Zeroizing<String>`.
   - Enforce `JobObject` child-tree termination on timeout or `CancellationToken` cancellation.
   - Route all native file/folder pickers through off-thread `ToolyWorkbench::pick_path_async` (never synchronous `rfd::FileDialog` on the GPUI thread).
   - Fail loud: never fabricate stub successes or swallow silent errors.

4. **Apps, Winget & Office C2R Standards (`PackageService`, `OfficeC2rService`)**:
   - Use canonical, concise `display_name` and `shortcut_name` values.
   - Winget-supported apps use official `winget_id` with direct download fallback and `--accept-source-agreements`.
   - Non-Winget apps (`VCRedistAIO`, `UniKey`, `UltraVNC`, `Zalo`) set `winget_id = None`, download/extract directly in `%TEMP%`, and guarantee RAII temporary file deletion.
   - Batch installation always sequences `VCRedistAIO` first.
   - Office C2R deployment uses official Microsoft ODT `setup.exe` with RAII `%TEMP%` cleanup, coexistence/channel/bitness validation, and 2-stage Clean Uninstall that strictly preserves Outlook `.pst`/`.ost` files, user documents, and Windows OS activation.

5. **Pre-Commit & Finish-of-Task Verification Gate**:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo test --workspace --locked`
   - `cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1`
   - Zero scratch files, temp archives, `.reg` dumps, or orphaned registry keys left on host.
