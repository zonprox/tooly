## Summary

<!-- Concise description of what changed and why. -->

## Related Issue

<!-- Fixes #123 (if applicable) -->

## Type of Change

- [ ] Bug fix
- [ ] New feature / enhancement
- [ ] Safety / security hardening
- [ ] Documentation / CI / packaging

## Verification Gate

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets --locked -- -D warnings`
- [ ] `cargo test --workspace --locked`
- [ ] `cargo test -p tooly-tests --test live_windows_sandbox --locked -- --ignored --test-threads=1`
- [ ] Verified strictly 7-bit ASCII (no UTF-8 BOMs), zero `#[allow(dead_code)]`, and zero host residue
- [ ] Updated `CHANGELOG.md` under `[Unreleased]` (if user-facing)
