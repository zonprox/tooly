//! Unit & E2E tests for Tooly's clean-room self-updater (`SelfUpdateService`).

use sha2::{Digest, Sha256};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::ToolyError;
use tooly_core::domains::{
    SelfUpdateService, is_newer_version, is_trusted_release_url, normalize_version_tag,
    parse_semver, parse_sha256sums_for_asset,
};
use tooly_core::models::{
    POST_UPDATE_FLAG, ReleaseAssetKind, TOOLY_LATEST_RELEASE_API_URL, UpdateSettings,
};
use tooly_core::safety::ResourceGuard;
use tooly_core::traits::FileSystemService;
use tooly_tests::doubles::{CapturingLogger, FakeFileSystem, FakeNetwork, FakeProcessRunner};

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode_upper(Sha256::digest(bytes))
}

fn build_test_harness(
    current_version: &str,
) -> (
    SelfUpdateService,
    Arc<FakeFileSystem>,
    Arc<FakeNetwork>,
    Arc<FakeProcessRunner>,
) {
    let fs = Arc::new(FakeFileSystem::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let runner = Arc::new(FakeProcessRunner::new());
    let logger = Arc::new(CapturingLogger::new());
    let rg = Arc::new(ResourceGuard::new(fs.clone(), Some(logger.clone())));
    let svc = SelfUpdateService::new(net.clone(), fs.clone(), runner.clone(), rg, Some(logger))
        .with_overrides(
            current_version,
            TOOLY_LATEST_RELEASE_API_URL,
            Some(r"C:\Tools\Tooly\tooly.exe".into()),
            Some(r"C:\Users\TestUser\AppData\Local\Tooly\updater.json".into()),
        );
    (svc, fs, net, runner)
}

#[test]
fn semver_parsing_and_comparison_rules() {
    assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0, None)));
    assert_eq!(parse_semver("V1.10.3+build.9"), Some((1, 10, 3, None)));
    assert_eq!(
        parse_semver("0.3.0-rc.1"),
        Some((0, 3, 0, Some("rc.1".into())))
    );
    assert_eq!(normalize_version_tag("v0.3.0"), Some("0.3.0".into()));
    assert_eq!(parse_semver(""), None);
    assert_eq!(parse_semver("not-a-version"), None);
    assert_eq!(parse_semver("1.2.3.4"), None);

    assert!(is_newer_version("0.2.0", "0.2.1"));
    assert!(is_newer_version("0.2.0", "0.10.0"));
    assert!(is_newer_version("0.2.0", "v1.0.0"));
    assert!(is_newer_version("0.3.0-rc.1", "0.3.0"));
    assert!(is_newer_version("0.3.0-rc.2", "0.3.0-rc.10"));

    assert!(!is_newer_version("0.2.0", "0.2.0"));
    assert!(!is_newer_version("0.2.0", "0.1.9"));
    assert!(!is_newer_version("0.3.0", "0.3.0-rc.9"));
    assert!(!is_newer_version("0.2.0", "invalid"));
}

#[test]
fn trusted_url_policy_and_sha256sums_parser() {
    assert!(is_trusted_release_url(
        "https://api.github.com/repos/zonprox/tooly/releases/latest"
    ));
    assert!(is_trusted_release_url(
        "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.exe"
    ));
    assert!(is_trusted_release_url(
        "https://objects.githubusercontent.com/github-production-release-asset/123"
    ));
    assert!(is_trusted_release_url(
        "https://release-assets.githubusercontent.com/asset"
    ));

    assert!(!is_trusted_release_url(
        "http://github.com/zonprox/tooly/releases/latest"
    ));
    assert!(!is_trusted_release_url("https://evil.example/tooly.exe"));
    assert!(!is_trusted_release_url(
        "https://api.github.com@evil.example/releases/latest"
    ));
    assert!(!is_trusted_release_url(
        "https://github.com.evil.example/releases/latest"
    ));
    assert!(!is_trusted_release_url(
        "https://github.com:8443/zonprox/tooly"
    ));

    let good_hash = "a".repeat(64);
    let sums = format!(
        "# Tooly checksums\n\
         malformed_line_without_space\n\
         short_hash  tooly-v0.3.0-x86_64.exe\n\
         {good_hash}  *dist/tooly-v0.3.0-x86_64.exe\n"
    );
    assert_eq!(
        parse_sha256sums_for_asset(&sums, "tooly-v0.3.0-x86_64.exe"),
        Some("A".repeat(64))
    );
    assert_eq!(parse_sha256sums_for_asset(&sums, "missing.exe"), None);
}

#[test]
fn settings_persistence_and_normalization() {
    let (svc, fs, _, _) = build_test_harness("0.2.0");

    // Defaults to both auto-check and auto-update enabled
    assert_eq!(
        svc.load_settings(),
        UpdateSettings {
            auto_check_updates: true,
            auto_update: true,
        }
    );

    // Turning off auto-check normalizes auto-update to false
    let saved = svc
        .save_settings(&UpdateSettings {
            auto_check_updates: false,
            auto_update: true,
        })
        .unwrap();
    assert!(!saved.auto_check_updates);
    assert!(!saved.auto_update);
    assert_eq!(svc.load_settings(), saved);

    // Auto-check on, auto-update off (notify-only mode)
    let notify_only = svc
        .save_settings(&UpdateSettings {
            auto_check_updates: true,
            auto_update: false,
        })
        .unwrap();
    assert!(notify_only.auto_check_updates);
    assert!(!notify_only.auto_update);
    assert_eq!(svc.load_settings(), notify_only);

    assert!(!svc.is_env_auto_update_disabled());
    fs.set_env("TOOLY_DISABLE_AUTO_UPDATE", "1");
    assert!(svc.is_env_auto_update_disabled());
}

#[tokio::test]
async fn check_for_updates_selects_standalone_exe_ignores_setup_and_handles_up_to_date() {
    let (svc, _, net, _) = build_test_harness("0.2.0");
    let ct = CancellationToken::new();

    let release_json = r#"{
        "tag_name": "v0.3.0",
        "name": "Tooly v0.3.0",
        "html_url": "https://github.com/zonprox/tooly/releases/tag/v0.3.0",
        "body": "Built-in verified auto-updater.",
        "published_at": "2026-12-30T10:00:00Z",
        "draft": false,
        "prerelease": false,
        "assets": [
            {
                "name": "tooly-v0.3.0-x86_64-setup.exe",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64-setup.exe",
                "size": 9000000
            },
            {
                "name": "tooly-v0.3.0-x86_64.zip",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.zip",
                "size": 8500000
            },
            {
                "name": "tooly-v0.3.0-x86_64.exe",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.exe",
                "size": 12000000
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/SHA256SUMS.txt",
                "size": 256
            }
        ]
    }"#;
    net.set_download_payload(
        TOOLY_LATEST_RELEASE_API_URL,
        release_json.as_bytes().to_vec(),
    );

    let check = svc.check_for_updates(&ct).await.unwrap();
    assert!(check.update_available);
    let rel = check.release.expect("release metadata");
    assert_eq!(rel.version, "0.3.0");
    assert_eq!(rel.asset_name, "tooly-v0.3.0-x86_64.exe");
    assert_eq!(rel.asset_kind, ReleaseAssetKind::StandaloneExe);
    assert!(rel.checksums_url.is_some());

    // ZIP fallback selects tooly-v0.3.0-x86_64.zip when standalone exe is absent
    let zip_only_json = r#"{
        "tag_name": "v0.3.0",
        "html_url": "https://github.com/zonprox/tooly/releases/tag/v0.3.0",
        "assets": [
            {
                "name": "tooly-v0.3.0-x86_64.zip",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.zip",
                "size": 8500000
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": "https://github.com/zonprox/tooly/releases/download/v0.3.0/SHA256SUMS.txt",
                "size": 128
            }
        ]
    }"#;
    net.set_download_payload(
        TOOLY_LATEST_RELEASE_API_URL,
        zip_only_json.as_bytes().to_vec(),
    );
    let zip_check = svc.check_for_updates(&ct).await.unwrap();
    let zip_rel = zip_check.release.expect("zip release");
    assert_eq!(zip_rel.asset_name, "tooly-v0.3.0-x86_64.zip");
    assert_eq!(zip_rel.asset_kind, ReleaseAssetKind::ZipArchive);

    // Prerelease is ignored cleanly
    let pre_json = release_json.replace("\"prerelease\": false", "\"prerelease\": true");
    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, pre_json.as_bytes().to_vec());
    let pre_check = svc.check_for_updates(&ct).await.unwrap();
    assert!(!pre_check.update_available);

    // Same version reports up to date
    let same_json = release_json.replace("v0.3.0", "v0.2.0");
    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, same_json.as_bytes().to_vec());
    let same_check = svc.check_for_updates(&ct).await.unwrap();
    assert!(!same_check.update_available);
    assert!(same_check.summary.contains("Up to date"));

    // Untrusted download host in release JSON is rejected
    let evil_json = release_json.replace(
        "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.exe",
        "https://evil.example/tooly-v0.3.0-x86_64.exe",
    );
    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, evil_json.as_bytes().to_vec());
    let err = svc.check_for_updates(&ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::SecurityViolation(_)));
}

#[tokio::test]
async fn apply_update_verifies_sha256_swaps_atomically_relaunches_and_cleans_artifacts() {
    let (svc, fs, net, runner) = build_test_harness("0.2.0");
    let ct = CancellationToken::new();

    let old_exe = b"MZ_OLD_TOOLY_020_BINARY";
    let new_exe = b"MZ_NEW_TOOLY_030_VERIFIED_BINARY_PAYLOAD";
    let new_sha = sha256_hex(new_exe);

    fs.write_bytes(r"C:\Tools\Tooly\tooly.exe", old_exe)
        .unwrap();

    let exe_url =
        "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.exe";
    let sums_url = "https://github.com/zonprox/tooly/releases/download/v0.3.0/SHA256SUMS.txt";
    let release_json = format!(
        r#"{{
            "tag_name": "v0.3.0",
            "name": "Tooly v0.3.0",
            "html_url": "https://github.com/zonprox/tooly/releases/tag/v0.3.0",
            "assets": [
                {{
                    "name": "tooly-v0.3.0-x86_64.exe",
                    "browser_download_url": "{exe_url}",
                    "size": {}
                }},
                {{
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "{sums_url}",
                    "size": 128
                }}
            ]
        }}"#,
        new_exe.len()
    );
    let sums_txt = format!(
        "{}  tooly-v0.3.0-x86_64.exe\n",
        new_sha.to_ascii_lowercase()
    );

    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, release_json.into_bytes());
    net.set_download_payload(exe_url, new_exe.to_vec());
    net.set_download_payload(sums_url, sums_txt.into_bytes());

    let check = svc.check_for_updates(&ct).await.unwrap();
    let release = check.release.unwrap();

    let applied = svc.apply_update(&release, true, &ct).await.unwrap();
    assert_eq!(applied.previous_version, "0.2.0");
    assert_eq!(applied.new_version, "0.3.0");
    assert_eq!(applied.verified_sha256, new_sha);
    assert!(applied.relaunched);

    // Live binary replaced, old binary backed up, .new removed, %TEMP% cleaned
    assert_eq!(fs.read_bytes(r"C:\Tools\Tooly\tooly.exe").unwrap(), new_exe);
    assert_eq!(
        fs.read_bytes(r"C:\Tools\Tooly\tooly.exe.old").unwrap(),
        old_exe
    );
    assert!(!fs.file_exists(r"C:\Tools\Tooly\tooly.exe.new"));
    assert!(fs.enumerate_dirs(r"C:\Temp", true).is_empty());
    assert!(fs.enumerate_files(r"C:\Temp", true).is_empty());

    // Relaunched with post-update sentinel flag
    assert_eq!(
        runner.started_processes(),
        vec![(
            r"C:\Tools\Tooly\tooly.exe".to_string(),
            Some(POST_UPDATE_FLAG.to_string())
        )]
    );

    // Post-update startup cleanup deletes tooly.exe.old cleanly
    assert_eq!(svc.cleanup_stale_update_artifacts(), 1);
    assert!(!fs.file_exists(r"C:\Tools\Tooly\tooly.exe.old"));
}

#[tokio::test]
async fn apply_update_fails_loud_on_checksum_mismatch_missing_checksum_invalid_pe_and_low_disk() {
    let (svc, fs, net, runner) = build_test_harness("0.2.0");
    let ct = CancellationToken::new();

    let old_exe = b"MZ_ORIGINAL_INTACT_BINARY";
    fs.write_bytes(r"C:\Tools\Tooly\tooly.exe", old_exe)
        .unwrap();

    let exe_url =
        "https://github.com/zonprox/tooly/releases/download/v0.3.0/tooly-v0.3.0-x86_64.exe";
    let sums_url = "https://github.com/zonprox/tooly/releases/download/v0.3.0/SHA256SUMS.txt";
    let release_json = format!(
        r#"{{
            "tag_name": "v0.3.0",
            "html_url": "https://github.com/zonprox/tooly/releases/tag/v0.3.0",
            "assets": [
                {{
                    "name": "tooly-v0.3.0-x86_64.exe",
                    "browser_download_url": "{exe_url}",
                    "size": 1024
                }},
                {{
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "{sums_url}",
                    "size": 128
                }}
            ]
        }}"#
    );
    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, release_json.into_bytes());
    let release = svc.check_for_updates(&ct).await.unwrap().release.unwrap();

    // 1. Tampered payload (SHA-256 mismatch)
    net.set_download_payload(exe_url, b"MZ_TAMPERED_PAYLOAD".to_vec());
    net.set_download_payload(
        sums_url,
        format!("{}  tooly-v0.3.0-x86_64.exe\n", "0".repeat(64)).into_bytes(),
    );
    let err = svc.apply_update(&release, true, &ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::IntegrityMismatch(_)));
    assert_eq!(fs.read_bytes(r"C:\Tools\Tooly\tooly.exe").unwrap(), old_exe);
    assert!(fs.enumerate_files(r"C:\Temp", true).is_empty());

    // 2. Non-PE payload even if checksum matches
    let html_bytes = b"not-a-windows-pe-file";
    net.set_download_payload(exe_url, html_bytes.to_vec());
    net.set_download_payload(
        sums_url,
        format!("{}  tooly-v0.3.0-x86_64.exe\n", sha256_hex(html_bytes)).into_bytes(),
    );
    let err = svc.apply_update(&release, true, &ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::IntegrityMismatch(_)));
    assert_eq!(fs.read_bytes(r"C:\Tools\Tooly\tooly.exe").unwrap(), old_exe);

    // 3. Missing checksum metadata completely
    let mut no_sums_release = release.clone();
    no_sums_release.checksums_url = None;
    no_sums_release.expected_sha256 = None;
    let err = svc
        .apply_update(&no_sums_release, true, &ct)
        .await
        .unwrap_err();
    assert!(matches!(err, ToolyError::IntegrityMismatch(_)));

    // 4. Insufficient disk headroom (1.2x guard)
    let valid_pe = b"MZ_VALID_NEW_EXE";
    net.set_download_payload(exe_url, valid_pe.to_vec());
    net.set_download_payload(
        sums_url,
        format!("{}  tooly-v0.3.0-x86_64.exe\n", sha256_hex(valid_pe)).into_bytes(),
    );
    fs.set_free_space(1024); // Far below 1.2x minimum headroom
    let err = svc.apply_update(&release, true, &ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::InsufficientDiskSpace { .. }));
    assert_eq!(fs.read_bytes(r"C:\Tools\Tooly\tooly.exe").unwrap(), old_exe);
    assert!(runner.started_processes().is_empty());

    // 5. Downgrade / same-version rejected
    fs.set_free_space(500 * 1024 * 1024 * 1024);
    let mut same_ver = release;
    same_ver.version = "0.2.0".into();
    let err = svc.apply_update(&same_ver, true, &ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::Validation(_)));
}
