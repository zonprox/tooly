use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::domains::apps::PackageService;
use tooly_core::domains::apps::winget_parser::{
    EXIT_ALREADY_INSTALLED, EXIT_CANCELLED, EXIT_NO_APPLICATIONS_FOUND, EXIT_REBOOT_REQUIRED,
    EXIT_REQUIRES_ADMIN, EXIT_UPDATE_NOT_APPLICABLE, WingetCliParser,
};
use tooly_core::models::ProcessExecutionResult;
use tooly_core::safety::ProcessLockGuard;
use tooly_tests::doubles::{FakeFileSystem, FakeNetwork, FakeProcessRunner, FakeRegistry};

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
