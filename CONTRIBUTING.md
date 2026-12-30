# Contributing to Tooly

Thank you for contributing to Tooly. Please review [AGENTS.md](AGENTS.md) for the complete engineering specification before submitting a pull request.

## Prerequisites

- 64-bit Windows 10 (22H2+) or Windows 11
- Rust `1.101.0+` (`x86_64-pc-windows-msvc`, Edition 2024) with `rustfmt` and `clippy`
- Visual Studio 2022 Build Tools (C++ workload + Windows 10/11 SDK)

## Engineering Standards

1. **Zero Warnings & Zero Dead-Code Suppressions**:
   - Workspace enforces `warnings = "deny"`, `clippy::all = "deny"`, and `unsafe_op_in_unsafe_fn = "deny"`.
   - Do not add `#[allow(dead_code)]` in `tooly-core`, `tooly-win`, or `tooly-app` (blocked by `static_analysis.rs`).
2. **Strictly 7-Bit ASCII & English Artifacts**:
   - All `.rs`, `.toml`, `.md`, `.yml`, `.yaml`, `.ps1`, `.iss`, and `.manifest` files must be 100% English and strictly 7-bit ASCII without UTF-8 BOMs.
3. **Safety Boundaries**:
   - Keep `tooly-core` free of `unsafe` Win32 calls; implement OS primitives in `tooly-win` behind traits and RAII guards.
   - Wrap all registry mutations in `AtomicRegistryService` (`RegistryBackupTarget::Values` for shared keys and `Services\*`).
   - Never invoke synchronous `rfd::FileDialog` outside `crates/tooly-app/src/ui/shell.rs`.
   - Keep UI copy concise and visual-first (essential labels, live counts, status pills, technical identifiers).

## Mandatory Pre-PR Verification

Run all four checks locally and ensure zero leftover scratch files, `.reg` dumps, or orphaned registry keys:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1
```

## Pull Request Checklist

- Trace changes to a concrete bug, requirement, or issue.
- Include unit/integration tests in `crates/tooly-tests` using in-memory test doubles.
- Update `CHANGELOG.md` under `[Unreleased]` for user-visible changes.
