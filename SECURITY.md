# Security Policy

## Supported Versions

Security updates are provided for the latest release on the `main` branch targeting 64-bit Windows 10 (22H2+) and Windows 11 (`x86_64-pc-windows-msvc`).

| Version | Supported |
| --- | --- |
| `0.2.x` / `main` | Yes |
| `< 0.2.0` | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report security concerns privately using [GitHub Security Advisories](https://github.com/zonprox/tooly/security/advisories/new) with:

- Affected component (`tooly-core`, `tooly-win`, `tooly-app`, or packaging scripts)
- Windows version/build and reproduction steps
- Potential impact (privilege escalation, registry/ACL corruption, command injection, credential exposure)

We aim to acknowledge reports within 72 hours and provide remediation guidance or a patched release promptly.

## Security Architecture Commitments

Tooly executes with Windows Administrator privileges (`requireAdministrator`) and enforces the following defense-in-depth invariants:

- **100% Clean-Room Offline Tweak & Debloat**: Zero third-party remote script downloads or piped script execution (`iex` / `irm`).
- **Isolated `unsafe` Boundary**: All Win32/COM/WMI/Crypt32 FFI is isolated inside `crates/tooly-win` behind RAII handles with `unsafe_op_in_unsafe_fn = "deny"`.
- **Atomic Registry Snapshots**: All registry mutations write pre-change UTF-16LE `.reg` backups via `AtomicRegistryService` with value-level restoration on shared keys.
- **Hardcoded AppX Denylist**: `PROTECTED_APPX_DENYLIST` and strict ASCII identifier validation prevent removal of critical OS/Store/Winget/Defender components and reject PowerShell command injection.
- **Credential Scrubbing**: Passwords for local accounts, Active Directory operations, and PKCS#12 certificates are wrapped in `zeroize::Zeroizing<String>`.
- **Supply Chain Integrity**: Release binaries are built in GitHub Actions with `--locked`, `cargo audit` (RustSec), `SHA256SUMS.txt`, and SLSA build provenance attestations.
