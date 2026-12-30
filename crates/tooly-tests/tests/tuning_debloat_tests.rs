use std::collections::HashSet;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::ToolyError;
use tooly_core::domains::tuning::{
    BLOAT_APP_CATALOG, BLOAT_SERVICE_CATALOG, PROTECTED_APPX_DENYLIST, SYSTEM_TWEAK_CATALOG,
    TuningService, is_protected_appx, parse_windows_build, policies_for, ublock_forcelist_spec,
};
use tooly_core::models::{
    BloatServiceState, BrowserDebloatPlan, BrowserOptionId, BrowserSelection,
    ProcessExecutionResult, SupportedBrowser, TweakApplyState, WindowsDebloatPlan,
};
use tooly_core::safety::{AtomicRegistryService, ProcessLockGuard};
use tooly_core::traits::{FileSystemService, RegistryService, RegistryValue};
use tooly_tests::doubles::{
    CapturingLogger, FakeFileSystem, FakeProcessRunner, FakeRegistry, FakeWmi,
};

struct TuningFixture {
    runner: Arc<FakeProcessRunner>,
    fs: Arc<FakeFileSystem>,
    reg: Arc<FakeRegistry>,
    atomic: Arc<AtomicRegistryService>,
    wmi: Arc<FakeWmi>,
    tuning: TuningService,
}

fn make_fixture() -> TuningFixture {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let logger = Arc::new(CapturingLogger::new());
    let atomic = Arc::new(AtomicRegistryService::new(
        reg.clone(),
        fs.clone(),
        Some(logger.clone()),
        r"C:\Temp\Backups\Registry",
    ));
    let lock = Arc::new(ProcessLockGuard::new(
        runner.clone(),
        fs.clone(),
        Some(logger.clone()),
    ));
    let wmi = Arc::new(FakeWmi::new());
    let tuning = TuningService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        lock,
        Some(wmi.clone()),
        Some(logger),
    );
    TuningFixture {
        runner,
        fs,
        reg,
        atomic,
        wmi,
        tuning,
    }
}

#[test]
fn catalog_invariants_unique_ids_and_zero_unsafe_policies_or_services() {
    // 1. All tweak, service, and AppX IDs are unique
    let mut tw_ids = HashSet::new();
    for tw in SYSTEM_TWEAK_CATALOG {
        assert!(tw_ids.insert(tw.id), "Duplicate tweak id: {}", tw.id);
        assert!(!tw.apply_ops.is_empty(), "Empty apply_ops for {}", tw.id);
        assert!(!tw.revert_ops.is_empty(), "Empty revert_ops for {}", tw.id);
    }

    let mut sv_ids = HashSet::new();
    let critical_services = [
        "WinDefend",
        "SecurityHealthService",
        "wscsvc",
        "wuauserv",
        "Spooler",
        "RpcSs",
        "Dhcp",
        "Dnscache",
        "LanmanWorkstation",
        "Audiosrv",
    ];
    for sv in BLOAT_SERVICE_CATALOG {
        assert!(sv_ids.insert(sv.id), "Duplicate service id: {}", sv.id);
        for entry in sv.services {
            assert!(
                !critical_services
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(entry.name)),
                "Critical service must never be in bloat catalog: {}",
                entry.name
            );
        }
    }

    let mut app_ids = HashSet::new();
    assert!(
        BLOAT_APP_CATALOG.len() >= 120,
        "Expected full Win11Debloat catalog (>=120 apps), got {}",
        BLOAT_APP_CATALOG.len()
    );
    for app in BLOAT_APP_CATALOG {
        assert!(app_ids.insert(app.id), "Duplicate AppX id: {}", app.id);
        assert!(
            !app.package_ids.is_empty(),
            "Empty package_ids for {}",
            app.id
        );
        assert!(
            !is_protected_appx(app.id),
            "Protected package appeared in bloat catalog: {}",
            app.id
        );
        for pkg in app.package_ids {
            assert!(
                !is_protected_appx(pkg),
                "Protected alias appeared in bloat catalog: {pkg}"
            );
        }
    }
    assert!(!PROTECTED_APPX_DENYLIST.is_empty());

    // 2. Strictly Chrome & Edge only; zero intrusive policies (Sign-In, Sync, Passwords,
    //    SmartScreen, Site Permissions, or cookie-banner extensions).
    assert_eq!(
        SupportedBrowser::ALL,
        &[SupportedBrowser::Chrome, SupportedBrowser::Edge]
    );
    let forbidden_policies = [
        "BrowserSignin",
        "SyncDisabled",
        "PasswordManagerEnabled",
        "SmartScreenEnabled",
        "SafeBrowsingEnabled",
        "DefaultGeolocationSetting",
        "DefaultNotificationsSetting",
        "DefaultMediaStreamSetting",
        "DefaultCookiesSetting",
    ];
    for &browser in SupportedBrowser::ALL {
        for &opt in BrowserOptionId::ALL {
            for entry in policies_for(browser, opt) {
                assert!(
                    !forbidden_policies
                        .iter()
                        .any(|f| f.eq_ignore_ascii_case(entry.name)),
                    "Forbidden intrusive policy '{}' found for {:?}",
                    entry.name,
                    browser
                );
            }
        }
        let (ext_id, _) = ublock_forcelist_spec(browser);
        assert_ne!(ext_id, "dcpihecpambacapedldabdbpakmachpb"); // ISDCAC strictly excluded
    }

    assert_eq!(parse_windows_build("10.0.19045.5011"), Some(19045));
    assert_eq!(parse_windows_build("26100"), Some(26100));
    assert_eq!(parse_windows_build(""), None);
}

#[test]
fn windows_scan_filters_by_os_build_and_present_services() {
    let f = make_fixture();

    // Only register DiagTrack and WerSvc in HKLM Services
    let diag_key = r"HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack";
    let wer_key = r"HKLM\SYSTEM\CurrentControlSet\Services\WerSvc";
    f.reg.create_key(diag_key).unwrap();
    f.reg
        .set_value(diag_key, "Start", &RegistryValue::DWord(2))
        .unwrap();
    f.reg.create_key(wer_key).unwrap();
    f.reg
        .set_value(wer_key, "Start", &RegistryValue::DWord(4))
        .unwrap();

    // Windows 10 (build 19045): includes hide_3d_objects, excludes Win11-only tweaks
    let win10 = f.tuning.scan_fast("10.0.19045");
    assert!(!win10.is_windows_11);
    assert_eq!(win10.os_build, Some(19045));
    assert!(win10.tweaks.iter().any(|t| t.id == "hide_3d_objects"));
    assert!(!win10.tweaks.iter().any(|t| t.id == "disable_copilot"));
    assert!(!win10.tweaks.iter().any(|t| t.id == "disable_recall"));
    assert!(!win10.tweaks.iter().any(|t| t.id == "taskbar_end_task"));
    assert!(!win10.tweaks.iter().any(|t| t.id == "classic_context_menu"));

    // Services filtered to ONLY present keys (DiagTrack Active, WerSvc DisabledOrManual)
    assert_eq!(win10.services.len(), 2);
    let diag = win10.services.iter().find(|s| s.id == "diagtrack").unwrap();
    assert_eq!(diag.state, BloatServiceState::Active);
    let wer = win10.services.iter().find(|s| s.id == "wersvc").unwrap();
    assert_eq!(wer.state, BloatServiceState::DisabledOrManual);

    // Windows 11 24H2 (build 26100): excludes Win10-only hide_3d_objects, includes Win11 tweaks
    let win11 = f.tuning.scan_fast("26100");
    assert!(win11.is_windows_11);
    assert!(!win11.tweaks.iter().any(|t| t.id == "hide_3d_objects"));
    assert!(win11.tweaks.iter().any(|t| t.id == "disable_copilot"));
    assert!(win11.tweaks.iter().any(|t| t.id == "disable_recall"));
    assert!(win11.tweaks.iter().any(|t| t.id == "taskbar_end_task"));
    assert!(win11.tweaks.iter().any(|t| t.id == "classic_context_menu"));
}

#[tokio::test]
async fn windows_debloat_apply_rollback_and_revert_preserve_unrelated_values() {
    let f = make_fixture();
    let ct = CancellationToken::new();

    // Seed shared Explorer\Advanced key and DiagTrack service key with unrelated values
    let exp_adv = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    f.reg.create_key(exp_adv).unwrap();
    f.reg
        .set_value(exp_adv, "UnrelatedUserPref", &RegistryValue::DWord(77))
        .unwrap();
    f.reg
        .set_value(exp_adv, "HideFileExt", &RegistryValue::DWord(1))
        .unwrap();

    let diag_key = r"HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack";
    f.reg.create_key(diag_key).unwrap();
    f.reg
        .set_value(diag_key, "Start", &RegistryValue::DWord(2))
        .unwrap();
    f.reg
        .set_value(
            diag_key,
            "ImagePath",
            &RegistryValue::String(r"%SystemRoot%\System32\svchost.exe".into()),
        )
        .unwrap();

    let plan = WindowsDebloatPlan {
        tweak_ids: vec![
            "telemetry_ceip".into(),
            "show_file_extensions".into(),
            "classic_context_menu".into(),
        ],
        service_ids: vec!["diagtrack".into()],
        bloat_app_ids: Vec::new(),
        bloat_all_users: true,
        restart_explorer: true,
        create_restore_point: true,
    };

    let receipt = f
        .tuning
        .run_windows_debloat(&plan, "26100", &ct)
        .await
        .unwrap();
    assert!(receipt.success);
    assert_eq!(receipt.applied_tweak_ids.len(), 3);
    assert_eq!(receipt.disabled_service_ids, vec!["diagtrack"]);
    assert!(receipt.backup_path.is_some());
    assert!(receipt.explorer_restarted);
    assert!(receipt.restore_point_created);
    assert_eq!(f.wmi.method_calls().len(), 1);

    // Verify all 3 tweaks + DiagTrack show Applied / DisabledOrManual in live probe
    let after_apply = f.tuning.scan_fast("26100");
    for id in [
        "telemetry_ceip",
        "show_file_extensions",
        "classic_context_menu",
    ] {
        let tw = after_apply.tweaks.iter().find(|t| t.id == id).unwrap();
        assert_eq!(tw.state, TweakApplyState::Applied, "tweak {id} not Applied");
    }
    assert_eq!(f.reg.get_u32(diag_key, "Start"), Some(4));

    // Verify schtasks /DISABLE and sc.exe stop DiagTrack were invoked
    let cmds = f.runner.invocations();
    assert!(
        cmds.iter()
            .filter(|(c, a)| c.eq_ignore_ascii_case("schtasks.exe") && a.contains("/DISABLE"))
            .count()
            == 8
    );
    assert!(
        cmds.iter()
            .any(|(c, a)| c.eq_ignore_ascii_case("sc.exe") && a == "stop DiagTrack")
    );

    // 1-click AtomicRegistryService rollback must restore Start=2, HideFileExt=1, delete
    // classic context menu key, AND strictly preserve DiagTrack\ImagePath + UnrelatedUserPref!
    let rollbacks = f.atomic.session_rollbacks();
    assert_eq!(rollbacks.len(), 1);
    assert!(f.atomic.rollback_by_id(&rollbacks[0].id).unwrap());

    assert_eq!(f.reg.get_u32(diag_key, "Start"), Some(2));
    assert_eq!(
        f.reg.get_string(diag_key, "ImagePath").as_deref(),
        Some(r"%SystemRoot%\System32\svchost.exe")
    );
    assert_eq!(f.reg.get_u32(exp_adv, "UnrelatedUserPref"), Some(77));
    assert_eq!(f.reg.get_u32(exp_adv, "HideFileExt"), Some(1));
    assert!(
        !f.reg
            .key_exists(r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}")
    );

    // Re-apply and test explicit revert_windows_debloat (also re-enables telemetry tasks)
    f.tuning
        .run_windows_debloat(&plan, "26100", &ct)
        .await
        .unwrap();
    let rev = f
        .tuning
        .revert_windows_debloat(&plan.tweak_ids, &plan.service_ids, false, &ct)
        .await
        .unwrap();
    assert!(rev.success);
    assert_eq!(f.reg.get_u32(diag_key, "Start"), Some(2));
    assert_eq!(f.reg.get_u32(exp_adv, "HideFileExt"), Some(1));
    assert!(
        f.runner
            .invocations()
            .iter()
            .filter(|(c, a)| c.eq_ignore_ascii_case("schtasks.exe") && a.contains("/ENABLE"))
            .count()
            == 8
    );
}

#[tokio::test]
async fn appx_bloat_scan_removal_and_protected_denylist_enforcement() {
    let f = make_fixture();
    let ct = CancellationToken::new();

    // Seed desktop OneDrive + startup entry and desktop Copilot Uninstall key
    f.fs.set_env("LOCALAPPDATA", r"C:\Users\TestUser\AppData\Local");
    f.fs.set_env("SystemRoot", r"C:\Windows");
    f.fs.write_bytes(
        r"C:\Users\TestUser\AppData\Local\Microsoft\OneDrive\OneDrive.exe",
        b"MZ",
    )
    .unwrap();
    f.fs.write_bytes(r"C:\Windows\SysWOW64\OneDriveSetup.exe", b"MZ")
        .unwrap();
    let run_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    f.reg.create_key(run_key).unwrap();
    f.reg
        .set_value(
            run_key,
            "OneDrive",
            &RegistryValue::String(
                r"C:\Users\TestUser\AppData\Local\Microsoft\OneDrive\OneDrive.exe".into(),
            ),
        )
        .unwrap();
    f.reg
        .create_key(
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Copilot",
        )
        .unwrap();

    f.runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("powershell.exe") && args.contains("Get-AppxPackage") {
            return Some(ProcessExecutionResult::ok(concat!(
                "U|Microsoft.WindowsStore\r\n",
                "U|Microsoft.DesktopAppInstaller\r\n",
                "U|Microsoft.VCLibs.140.00\r\n",
                "U|Microsoft.BingNews\r\n",
                "P|Microsoft.BingNews\r\n",
                "U|Microsoft.Copilot\r\n",
                "U|Microsoft.MicrosoftPCManager\r\n",
                "U|MicrosoftTeams\r\n",
                "U|ActiproSoftwareLLC.562882FEEB491\r\n",
            )));
        }
        // Force winget failure for OneDrive so OneDriveSetup.exe /uninstall fallback is exercised
        if cmd.eq_ignore_ascii_case("winget.exe") && args.contains("Microsoft.OneDrive") {
            return Some(ProcessExecutionResult {
                exit_code: 1,
                stdout: String::new(),
                stderr: "not found in winget".into(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });

    // Full catalog is returned, with detected apps sorted to the top
    let catalog = f.tuning.scan_bloat_apps(&ct).await.unwrap();
    assert_eq!(catalog.len(), BLOAT_APP_CATALOG.len());

    let detected: Vec<_> = catalog.iter().filter(|a| a.is_detected()).collect();
    assert_eq!(detected.len(), 6);
    assert!(catalog[..6].iter().all(|a| a.is_detected()));

    let news = catalog
        .iter()
        .find(|a| a.id == "Microsoft.BingNews")
        .unwrap();
    assert!(news.installed_for_user && news.provisioned_online);

    let copilot = catalog
        .iter()
        .find(|a| a.id == "Microsoft.Copilot")
        .unwrap();
    assert!(copilot.installed_for_user && copilot.installed_desktop);

    let onedrive = catalog
        .iter()
        .find(|a| a.id == "Microsoft.OneDrive")
        .unwrap();
    assert!(onedrive.installed_desktop);

    // Multi-ID alias & publisher-prefix matching
    assert!(
        catalog
            .iter()
            .find(|a| a.id == "Microsoft.PCManager")
            .unwrap()
            .installed_for_user
    );
    assert!(
        catalog
            .iter()
            .find(|a| a.id == "MSTeams")
            .unwrap()
            .installed_for_user
    );
    assert!(
        catalog
            .iter()
            .find(|a| a.id == "ActiproSoftwareLLC")
            .unwrap()
            .installed_for_user
    );

    // Protected packages MUST be rejected upfront with SecurityViolation
    for protected in [
        "Microsoft.WindowsStore",
        "Microsoft.DesktopAppInstaller",
        "Microsoft.VCLibs.140.00",
        "Microsoft.SecHealthUI",
        "Microsoft.WindowsTerminal",
        "Microsoft.GetHelp",
        "Microsoft.Edge",
        "Microsoft.Xbox.TCUI",
    ] {
        let bad_plan = WindowsDebloatPlan {
            tweak_ids: Vec::new(),
            service_ids: Vec::new(),
            bloat_app_ids: vec![protected.into()],
            bloat_all_users: true,
            restart_explorer: false,
            create_restore_point: false,
        };
        let err = f
            .tuning
            .run_windows_debloat(&bad_plan, "26100", &ct)
            .await
            .unwrap_err();
        assert!(
            matches!(err, ToolyError::SecurityViolation(_)),
            "Expected SecurityViolation for {protected}, got {err:?}"
        );
    }

    // PowerShell injection attempt MUST be rejected
    let inject_plan = WindowsDebloatPlan {
        tweak_ids: Vec::new(),
        service_ids: Vec::new(),
        bloat_app_ids: vec!["Microsoft.BingNews'; Start-Process calc".into()],
        bloat_all_users: true,
        restart_explorer: false,
        create_restore_point: false,
    };
    assert!(matches!(
        f.tuning
            .run_windows_debloat(&inject_plan, "26100", &ct)
            .await,
        Err(ToolyError::SecurityViolation(_))
    ));

    // Multi-engine removal: standard Appx + Copilot (Appx & WinGet desktop) + OneDrive (fallback + Run cleanup)
    let ok_plan = WindowsDebloatPlan {
        tweak_ids: Vec::new(),
        service_ids: Vec::new(),
        bloat_app_ids: vec![
            "Microsoft.BingNews".into(),
            "Microsoft.Copilot".into(),
            "Microsoft.OneDrive".into(),
        ],
        bloat_all_users: true,
        restart_explorer: false,
        create_restore_point: false,
    };
    let receipt = f
        .tuning
        .run_windows_debloat(&ok_plan, "26100", &ct)
        .await
        .unwrap();
    assert!(receipt.success);
    assert_eq!(receipt.removed_app_ids.len(), 3);

    let invs = f.runner.invocations();
    assert!(
        invs.iter()
            .any(|(c, a)| c.eq_ignore_ascii_case("winget.exe") && a.contains("XP9CXNGPPJ97XX"))
    );
    assert!(
        invs.iter()
            .any(|(c, a)| c.ends_with("OneDriveSetup.exe") && a == "/uninstall")
    );
    assert!(!f.reg.value_exists(run_key, "OneDrive"));

    // AtomicRegistryService rollback restores OneDrive Run startup value cleanly
    let rb_id = f.atomic.session_rollbacks().last().unwrap().id.clone();
    assert!(f.atomic.rollback_by_id(&rb_id).unwrap());
    assert!(f.reg.value_exists(run_key, "OneDrive"));
}

#[test]
fn browser_debloat_detects_chrome_edge_preserves_corporate_policies_and_exports_reg() {
    let f = make_fixture();

    // Install Chrome via App Paths + FakeFileSystem; leave Edge uninstalled
    let chrome_exe = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    f.fs.write_bytes(chrome_exe, b"MZ").unwrap();
    let app_path_key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\chrome.exe";
    f.reg.create_key(app_path_key).unwrap();
    f.reg
        .set_value(app_path_key, "", &RegistryValue::String(chrome_exe.into()))
        .unwrap();

    let scan = f.tuning.scan_fast("26100");
    assert_eq!(scan.browsers.len(), 2);
    let ch = scan
        .browsers
        .iter()
        .find(|b| b.browser == SupportedBrowser::Chrome)
        .unwrap();
    let ed = scan
        .browsers
        .iter()
        .find(|b| b.browser == SupportedBrowser::Edge)
        .unwrap();
    assert!(ch.installed);
    assert_eq!(ch.executable_path.as_deref(), Some(chrome_exe));
    assert!(!ed.installed);

    // Pre-populate external corporate policy, pre-existing enterprise extension, and obsolete policy
    let chrome_root = SupportedBrowser::Chrome.policy_root();
    let fl_key = format!(r"{chrome_root}\ExtensionInstallForcelist");
    f.reg.create_key(chrome_root).unwrap();
    f.reg
        .set_value(
            chrome_root,
            "HomepageLocation",
            &RegistryValue::String("https://intranet.corp".into()),
        )
        .unwrap();
    f.reg
        .set_value(
            chrome_root,
            "SuggestedContentEnabled",
            &RegistryValue::DWord(0),
        )
        .unwrap();
    f.reg.create_key(&fl_key).unwrap();
    f.reg
        .set_value(
            &fl_key,
            "1",
            &RegistryValue::String("corpext999;https://corp/ext.xml".into()),
        )
        .unwrap();

    let selection = BrowserSelection {
        browser: SupportedBrowser::Chrome,
        option_ids: BrowserOptionId::ALL.to_vec(),
        remove_obsolete: true,
    };
    let receipt = f.tuning.run_browser_debloat(&BrowserDebloatPlan {
        browsers: vec![selection.clone()],
    });
    assert!(receipt.success);
    assert_eq!(receipt.results.len(), 1);
    assert!(receipt.results[0].backup_path.is_some());

    // External corporate policy + enterprise extension preserved; obsolete policy cleaned; uBlock added at "2"
    assert_eq!(
        f.reg.get_string(chrome_root, "HomepageLocation").as_deref(),
        Some("https://intranet.corp")
    );
    assert!(!f.reg.value_exists(chrome_root, "SuggestedContentEnabled"));
    assert_eq!(
        f.reg.get_string(&fl_key, "1").as_deref(),
        Some("corpext999;https://corp/ext.xml")
    );
    assert_eq!(
        f.reg.get_string(&fl_key, "2").as_deref(),
        Some(ublock_forcelist_spec(SupportedBrowser::Chrome).1)
    );

    // Re-scan confirms all 5 options are fully applied
    let post = f.tuning.scan_fast("26100");
    let ch_post = post
        .browsers
        .iter()
        .find(|b| b.browser == SupportedBrowser::Chrome)
        .unwrap();
    assert!(ch_post.options.iter().all(|o| o.is_fully_applied()));

    // Export standalone UTF-16LE .reg file
    let reg_export = r"C:\Temp\tooly_chrome_policies.reg";
    let exported = f
        .tuning
        .export_browser_policies_reg(&selection, reg_export)
        .unwrap();
    assert!(exported >= 30);
    let bytes = f.fs.read_bytes(reg_export).unwrap();
    assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
    let u16s: Vec<u16> = bytes[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let decoded = String::from_utf16(&u16s).unwrap();
    assert!(decoded.contains("Windows Registry Editor Version 5.00"));
    assert!(decoded.contains(r"[HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Google\Chrome]"));
    assert!(decoded.contains("ExtensionInstallForcelist"));

    // Clear browser policies deletes key, and 1-click rollback restores it completely
    let cleared = f.tuning.clear_browser_policies(SupportedBrowser::Chrome);
    assert!(cleared.success);
    assert!(!f.reg.key_exists(chrome_root));

    let last_rb = f.atomic.session_rollbacks().last().unwrap().id.clone();
    assert!(f.atomic.rollback_by_id(&last_rb).unwrap());
    assert!(f.reg.key_exists(chrome_root));
    assert_eq!(
        f.reg.get_string(chrome_root, "HomepageLocation").as_deref(),
        Some("https://intranet.corp")
    );
}
