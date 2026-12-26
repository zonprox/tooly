use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::domains::apps::PackageService;
use tooly_core::domains::apps::winget_parser::{
    EXIT_ALREADY_INSTALLED, EXIT_CANCELLED, EXIT_INSTALL_TECHNOLOGY_MISMATCH,
    EXIT_INSTALLER_HASH_MISMATCH, EXIT_MSI_FATAL_ERROR, EXIT_MSI_IN_PROGRESS,
    EXIT_MULTIPLE_APPLICATIONS_FOUND, EXIT_NO_APPLICATIONS_FOUND, EXIT_PACKAGE_IN_USE,
    EXIT_REBOOT_REQUIRED, EXIT_REQUIRES_ADMIN, EXIT_UPDATE_ALL_HAS_FAILURE,
    EXIT_UPDATE_NOT_APPLICABLE, EXIT_WININET_INVALID_CA, WingetCliParser,
};
use tooly_core::models::ProcessExecutionResult;
use tooly_core::safety::ProcessLockGuard;
use tooly_tests::doubles::{
    CapturingLogger, FakeFileSystem, FakeNetwork, FakeProcessRunner, FakeRegistry,
};

#[test]
fn tier1_and_tier2_winget_parser_handles_tables_unicode_noise_and_exit_codes() {
    let raw = "\
Searching...\r\n\
Name                   Id                    Version   Available Source\r\n\
-----------------------------------------------------------------------\r\n\
Google Chrome          Google.Chrome         130.0.1   131.0.0   winget\r\n\
Visual Studio Code     Microsoft.VSCode      1.95.0              winget\r\n\
< 2 upgrades available >\r\n\
1 upgrades available.\r\n\
The following packages have pins that prevent upgrade:\r\n";

    let installed = WingetCliParser::parse_installed_apps(raw);
    assert_eq!(installed.len(), 2);
    assert_eq!(installed[0].id, "Google.Chrome");
    assert_eq!(installed[0].available_version.as_deref(), Some("131.0.0"));
    assert_eq!(installed[1].available_version, None);

    let search = WingetCliParser::parse_packages(
        "Name          Id        Version Match         Source\n\
         -----------------------------------------------------\n\
         7-Zip (x64)   7zip.7zip 24.09   Tag: archive  winget\n",
    );
    assert_eq!(search.len(), 1);
    assert_eq!(search[0].match_info.as_deref(), Some("Tag: archive"));

    // Exit codes
    assert!(WingetCliParser::parse_exit_code(0, "Install", "7zip", None).success);
    assert!(
        WingetCliParser::parse_exit_code(EXIT_REBOOT_REQUIRED, "Install", "7zip", None)
            .reboot_required
    );
    assert!(
        WingetCliParser::parse_exit_code(EXIT_UPDATE_NOT_APPLICABLE, "Upgrade", "7zip", None)
            .already_up_to_date
    );
    assert!(
        WingetCliParser::parse_exit_code(EXIT_ALREADY_INSTALLED, "Install", "7zip", None).success
    );
    assert!(
        WingetCliParser::parse_exit_code(EXIT_CANCELLED, "Install", "7zip", None).cancelled_by_user
    );
    assert!(
        WingetCliParser::parse_exit_code(EXIT_REQUIRES_ADMIN, "Install", "7zip", None)
            .requires_admin
    );
    assert!(WingetCliParser::is_no_applications_found(
        EXIT_NO_APPLICATIONS_FOUND
    ));
    assert!(
        WingetCliParser::parse_exit_code(EXIT_INSTALLER_HASH_MISMATCH, "Upgrade", "7zip", None)
            .message
            .contains("0x8A150010")
    );
    assert!(
        WingetCliParser::parse_exit_code(EXIT_PACKAGE_IN_USE, "Upgrade", "7zip", None)
            .message
            .contains("0x8A1500A2")
    );
    let edge_mismatch = WingetCliParser::parse_exit_code(
        EXIT_INSTALL_TECHNOLOGY_MISMATCH,
        "Upgrade",
        "Microsoft.Edge",
        None,
    );
    assert!(!edge_mismatch.success);
    assert!(edge_mismatch.message.contains("0x8A15008E"));
    assert!(edge_mismatch.message.contains("About Microsoft Edge"));

    let app_mismatch = WingetCliParser::parse_exit_code(
        EXIT_INSTALL_TECHNOLOGY_MISMATCH,
        "Upgrade",
        "7zip.7zip",
        None,
    );
    assert!(!app_mismatch.success);
    assert!(
        app_mismatch
            .message
            .contains("Uninstall the existing version")
    );

    let tls_err = WingetCliParser::parse_exit_code(
        EXIT_WININET_INVALID_CA,
        "Upgrade",
        "OpenVPNTechnologies.OpenVPN",
        None,
    );
    assert!(!tls_err.success);
    assert!(tls_err.message.contains("0x80072F0D"));
    assert!(tls_err.message.contains("Root CA"));
    assert!(
        WingetCliParser::parse_exit_code(EXIT_MSI_IN_PROGRESS, "Upgrade", "7zip", None)
            .message
            .contains("1618")
    );
    assert!(
        WingetCliParser::parse_exit_code(
            EXIT_MSI_FATAL_ERROR,
            "Upgrade",
            "7zip",
            Some("File locked")
        )
        .message
        .contains("File locked")
    );
    assert!(
        WingetCliParser::parse_exit_code(
            EXIT_UPDATE_ALL_HAS_FAILURE,
            "Upgrade All",
            "all packages",
            Some("1 package failed")
        )
        .message
        .contains("1 package failed")
    );

    // Diagnostic extraction pulls meaningful stdout lines when stderr is empty, skipping spinners/bars.
    let detail = WingetCliParser::extract_diagnostic_detail(
        "",
        "-\r\n\\\r\n  12.4 MB / 48.0 MB  25%\r\nInstaller hash does not match\r\n",
    );
    assert_eq!(detail.as_deref(), Some("Installer hash does not match"));

    // Exact package ID parser for `winget show`
    let full_id = WingetCliParser::parse_show_package_id(
        "Found Visual Studio Code [Microsoft.VisualStudioCode]\r\nVersion: 1.96.0\r\n",
    );
    assert_eq!(full_id.as_deref(), Some("Microsoft.VisualStudioCode"));
}

#[tokio::test]
async fn tier3_and_tier4_winget_full_lifecycle_and_cancellation() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));

    runner.add_handler(|cmd, args| {
        if !cmd.eq_ignore_ascii_case("winget.exe") {
            return None;
        }
        if args.starts_with("search ") {
            return Some(ProcessExecutionResult::ok(
                "Name   Id        Version Source\n-------------------------------\n7-Zip  7zip.7zip 24.09   winget\n",
            ));
        }
        if args.contains("--upgrade-available") {
            return Some(ProcessExecutionResult::ok(
                "Name   Id        Version Available Source\n-----------------------------------------\n7-Zip  7zip.7zip 24.08   24.09     winget\n",
            ));
        }
        if args.starts_with("list ") {
            return Some(ProcessExecutionResult::ok(
                "Name   Id        Version Source\n-------------------------------\n7-Zip  7zip.7zip 24.08   winget\n",
            ));
        }
        Some(ProcessExecutionResult::ok("OK"))
    });

    let svc = PackageService::new(runner, fs, reg, lock, net, None, None);
    let ct = CancellationToken::new();

    // Search -> Install -> List -> Updates -> Upgrade -> Uninstall
    let found = svc.search_packages("7zip", &ct).await.unwrap();
    assert_eq!(found.len(), 1);
    assert!(
        svc.install_winget_package(&found[0].id, &ct)
            .await
            .unwrap()
            .success
    );
    assert_eq!(svc.get_installed_applications(&ct).await.unwrap().len(), 1);
    assert_eq!(svc.get_available_updates(&ct).await.unwrap().len(), 1);
    assert!(
        svc.upgrade_winget_package("7zip.7zip", &ct)
            .await
            .unwrap()
            .success
    );
    assert!(
        svc.uninstall_winget_package("7zip.7zip", &ct)
            .await
            .unwrap()
            .success
    );

    // Pre-cancelled token aborts immediately
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(svc.search_packages("7zip", &cancelled).await.is_err());
}

#[tokio::test]
async fn winget_upgrade_handles_non_winget_sources_multiple_match_retry_and_truncated_ids() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));
    let logger = Arc::new(CapturingLogger::new());

    runner.add_handler(|cmd, args| {
        if !cmd.eq_ignore_ascii_case("winget.exe") {
            return None;
        }
        // `winget show` resolves truncated IDs to their full untruncated ID.
        if args.starts_with("show --id Microsoft.VisualStudio") {
            return Some(ProcessExecutionResult::ok(
                "Found Visual Studio Code [Microsoft.VisualStudioCode]\r\nVersion: 1.96.0\r\n",
            ));
        }
        // Simulate msstore package: fails if `--source winget` is forced, succeeds without it.
        if args.contains("XP9KHM4BK9FZ7Q") {
            if args.contains("--source winget") {
                return Some(ProcessExecutionResult {
                    exit_code: EXIT_NO_APPLICATIONS_FOUND,
                    stdout: "No installed package found matching input criteria.".into(),
                    stderr: String::new(),
                    timed_out: false,
                    cancelled: false,
                });
            }
            return Some(ProcessExecutionResult::ok("Successfully upgraded"));
        }
        // Simulate multi-source collision requiring automatic `--source winget` retry.
        if args.contains("Ambiguous.Pkg") && !args.contains("--source winget") {
            return Some(ProcessExecutionResult {
                exit_code: EXIT_MULTIPLE_APPLICATIONS_FOUND,
                stdout: "Multiple installed packages found matching input criteria.".into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        Some(ProcessExecutionResult::ok("Successfully upgraded"))
    });

    let svc = PackageService::new(
        runner.clone(),
        fs,
        reg,
        lock,
        net,
        None,
        Some(logger.clone()),
    );
    let ct = CancellationToken::new();

    // 1. msstore package upgrades without `--source winget`
    let store_res = svc
        .upgrade_winget_package("XP9KHM4BK9FZ7Q", &ct)
        .await
        .unwrap();
    assert!(store_res.success);

    // 2. Multi-source collision retries cleanly with `--source winget`
    let ambig_res = svc
        .upgrade_winget_package("Ambiguous.Pkg", &ct)
        .await
        .unwrap();
    assert!(ambig_res.success);
    assert!(
        runner
            .invocations()
            .iter()
            .any(|(_, a)| a.contains("Ambiguous.Pkg") && a.contains("--source winget"))
    );

    // 3. Truncated ID ending in U+2026 resolves via `winget show` before upgrading
    let trunc_id = "Microsoft.VisualStudio\u{2026}";
    let trunc_res = svc.upgrade_winget_package(trunc_id, &ct).await.unwrap();
    assert!(trunc_res.success);
    assert_eq!(trunc_res.app_id, "Microsoft.VisualStudioCode");
    assert!(
        logger
            .entries()
            .iter()
            .any(|e| e.message.contains("Resolved truncated Winget ID"))
    );
}

#[tokio::test]
async fn winget_list_accepts_source_agreements_with_fallback_and_ultravnc_resolves_release() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));
    let logger = Arc::new(CapturingLogger::new());

    // Simulate msstore source agreement rejection unless `--source winget` is specified.
    runner.add_handler(|cmd, args| {
        if !cmd.eq_ignore_ascii_case("winget.exe") {
            return None;
        }
        if args.starts_with("list ") {
            assert!(
                args.contains("--accept-source-agreements"),
                "winget list must pass --accept-source-agreements: {args}"
            );
            if !args.contains("--source winget") {
                return Some(ProcessExecutionResult {
                    exit_code: -1978335189,
                    stdout: "The source requires the current machine's 2-letter geographic region to be sent to the backend service. One or more of the source agreements were not agreed to.".into(),
                    stderr: String::new(),
                    timed_out: false,
                    cancelled: false,
                });
            }
            if args.contains("--upgrade-available") {
                return Some(ProcessExecutionResult::ok(
                    "Name   Id        Version Available Source\n-----------------------------------------\n7-Zip  7zip.7zip 24.08   24.09     winget\n",
                ));
            }
            return Some(ProcessExecutionResult::ok(
                "Name   Id        Version Source\n-------------------------------\n7-Zip  7zip.7zip 24.08   winget\n",
            ));
        }
        Some(ProcessExecutionResult::ok("OK"))
    });

    // Simulate real uvnc.com downloads landing HTML (no direct .exe href, lists latest version)
    net.set_download_payload(
        "https://uvnc.com/downloads/ultravnc.html",
        br#"<p class="red"><span>Latest release version: UltraVNC 1.8.3.2<br /></span></p>"#
            .to_vec(),
    );

    let svc = PackageService::new(
        runner.clone(),
        fs,
        reg,
        lock,
        net,
        None,
        Some(logger.clone()),
    );
    let ct = CancellationToken::new();

    let installed = svc.get_installed_applications(&ct).await.unwrap();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].id, "7zip.7zip");

    let updates = svc.get_available_updates(&ct).await.unwrap();
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].available_version, "24.09");

    // UltraVNC resolves to official uvnc.eu direct x64 setup URL and extracts version 1.8.3.2
    let uvnc_app = svc.get_app("UltraVNC").unwrap().clone();
    let resolved = svc.resolve_download_url(&uvnc_app, &ct).await.unwrap();
    assert_eq!(
        resolved,
        "https://www.uvnc.eu/download/1800/UltraVNC_1832_x64_Setup.exe"
    );
    let statuses = svc
        .resolve_catalog_statuses(&installed, &updates, true, &ct)
        .await;
    let uvnc_status = statuses
        .iter()
        .find(|s| s.app_id == "UltraVNC")
        .expect("UltraVNC status");
    assert_eq!(uvnc_status.latest_version.as_deref(), Some("1.8.3.2"));

    // Zero error/warning logs for either Winget list or UltraVNC
    assert!(!logger.entries().iter().any(|e| {
        e.message
            .contains("Failed to extract installer download link")
    }));
}
