use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::ToolyError;
use tooly_core::domains::apps::{
    ODT_CDN_SETUP_URL, OFFICE_C2R_PRODUCTS, OFFICE_SPP_APPLICATION_ID, OfficeC2rService,
    describe_odt_exit_code,
};
use tooly_core::models::{
    OfficeArchitecture, OfficeC2rInventory, OfficeCleanUninstallOptions, OfficeInstallConfig,
    OfficeUpdateChannel, OfficeValidationSeverity, ProcessExecutionResult,
};
use tooly_core::safety::{AtomicRegistryService, ProcessLockGuard, ResourceGuard};
use tooly_core::traits::{FileSystemService, RegistryService, RegistryValue, WmiRow, WmiValue};
use tooly_tests::doubles::{
    CapturingLogger, FakeFileSystem, FakeNetwork, FakeProcessRunner, FakeRegistry, FakeWmi,
};

struct TestHarness {
    svc: OfficeC2rService,
    runner: Arc<FakeProcessRunner>,
    fs: Arc<FakeFileSystem>,
    reg: Arc<FakeRegistry>,
    net: Arc<FakeNetwork>,
    wmi: Arc<FakeWmi>,
}

fn make_harness() -> TestHarness {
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
    let resource = Arc::new(ResourceGuard::new(fs.clone(), Some(logger.clone())));
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let wmi = Arc::new(FakeWmi::new());

    let svc = OfficeC2rService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic,
        lock,
        resource,
        net.clone(),
        Some(wmi.clone()),
        Some(logger),
    );

    TestHarness {
        svc,
        runner,
        fs,
        reg,
        net,
        wmi,
    }
}

#[test]
fn catalog_xml_generation_and_escaping() {
    let h = make_harness();

    assert!(OFFICE_C2R_PRODUCTS.len() >= 40);

    // 1. Default M365 configuration XML
    let def_cfg = OfficeInstallConfig::default();
    let xml = h.svc.generate_configuration_xml(&def_cfg);
    assert!(xml.contains(r#"OfficeClientEdition="64""#));
    assert!(xml.contains(r#"Channel="Current""#));
    assert!(xml.contains(r#"<Product ID="O365ProPlusRetail">"#));
    assert!(xml.contains(r#"<Language ID="en-us" />"#));
    assert!(xml.contains(r#"<ExcludeApp ID="Teams" />"#));
    assert!(xml.contains(r#"<ExcludeApp ID="Groove" />"#));
    assert!(xml.contains(r#"<RemoveMSI />"#));
    assert!(xml.contains(r#"<Display Level="Full" AcceptEULA="TRUE" />"#));
    assert!(xml.contains(r#"<Property Name="FORCEAPPSHUTDOWN" Value="TRUE" />"#));

    // 2. Office LTSC 2024 VL + Visio + Project + multi-lang + XML-escaped SourcePath + silent
    let ltsc_cfg = OfficeInstallConfig {
        primary_product_id: "ProPlus2024Volume".into(),
        addon_product_ids: vec!["VisioPro2024Volume".into(), "ProjectPro2024Volume".into()],
        architecture: OfficeArchitecture::X86,
        migrate_arch: true,
        channel: OfficeUpdateChannel::PerpetualVL2024,
        languages: vec!["en-us".into(), "vi-vn".into()],
        excluded_apps: vec!["Access".into(), "OneDrive".into()],
        remove_msi: false,
        auto_updates: false,
        silent_display: true,
        allow_cdn_fallback: false,
        download_first: false,
        local_source_path: Some(r"D:\Office & ISO\2024 <x86>".into()),
        create_shortcuts: false,
    };
    let ltsc_xml = h.svc.generate_configuration_xml(&ltsc_cfg);
    assert!(ltsc_xml.contains(r#"OfficeClientEdition="32""#));
    assert!(ltsc_xml.contains(r#"Channel="PerpetualVL2024""#));
    assert!(ltsc_xml.contains(r#"SourcePath="D:\Office &amp; ISO\2024 &lt;x86&gt;""#));
    assert!(ltsc_xml.contains(r#"MigrateArch="TRUE""#));
    assert!(ltsc_xml.contains(r#"<Product ID="ProPlus2024Volume">"#));
    assert!(ltsc_xml.contains(r#"<Product ID="VisioPro2024Volume">"#));
    assert!(ltsc_xml.contains(r#"<Product ID="ProjectPro2024Volume">"#));
    assert!(ltsc_xml.contains(r#"<Language ID="vi-vn" />"#));
    assert!(ltsc_xml.contains(r#"<ExcludeApp ID="Access" />"#));
    assert!(!ltsc_xml.contains("<RemoveMSI />"));
    assert!(ltsc_xml.contains(r#"<Updates Enabled="FALSE" />"#));
    assert!(ltsc_xml.contains(r#"<Display Level="None" AcceptEULA="TRUE" />"#));

    // 3. Uninstall XML
    let rm_xml = h.svc.generate_uninstall_xml(true);
    assert!(rm_xml.contains(r#"<Remove All="TRUE" />"#));
    assert!(rm_xml.contains(r#"<RemoveMSI />"#));
    let rm_no_msi = h.svc.generate_uninstall_xml(false);
    assert!(!rm_no_msi.contains("<RemoveMSI />"));
}

#[test]
fn validation_enforces_channel_bitness_and_coexistence_rules() {
    let h = make_harness();
    let empty_inv = OfficeC2rInventory::default();

    // Volume LTSC 2024 on Current channel -> Error
    let bad_channel = OfficeInstallConfig {
        primary_product_id: "ProPlus2024Volume".into(),
        channel: OfficeUpdateChannel::Current,
        ..Default::default()
    };
    let issues = h.svc.validate_config(&bad_channel, &empty_inv);
    assert!(
        issues
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Error
                && i.message.contains("PerpetualVL2024"))
    );

    // Retail M365 on PerpetualVL2024 channel -> Error
    let bad_retail = OfficeInstallConfig {
        primary_product_id: "O365ProPlusRetail".into(),
        channel: OfficeUpdateChannel::PerpetualVL2024,
        ..Default::default()
    };
    let issues = h.svc.validate_config(&bad_retail, &empty_inv);
    assert!(
        issues
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Error)
    );

    // Empty languages -> Error
    let no_langs = OfficeInstallConfig {
        languages: Vec::new(),
        ..Default::default()
    };
    assert!(
        h.svc
            .validate_config(&no_langs, &empty_inv)
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Error)
    );

    // Missing local source folder -> Error
    let bad_src = OfficeInstallConfig {
        local_source_path: Some(r"Z:\NonExistentOfficeFolder".into()),
        ..Default::default()
    };
    assert!(
        h.svc
            .validate_config(&bad_src, &empty_inv)
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Error)
    );

    // Architecture mismatch blocked unless migrate_arch = true; suite family conflict warns
    let existing_inv = OfficeC2rInventory {
        installed_products: vec!["O365ProPlusRetail".into()],
        architecture: Some(OfficeArchitecture::X86),
        click_to_run_present: true,
        ..Default::default()
    };
    let mut target_ltsc = OfficeInstallConfig {
        primary_product_id: "ProPlus2024Volume".into(),
        architecture: OfficeArchitecture::X64,
        migrate_arch: false,
        channel: OfficeUpdateChannel::PerpetualVL2024,
        ..Default::default()
    };
    let arch_issues = h.svc.validate_config(&target_ltsc, &existing_inv);
    assert!(arch_issues.iter().any(
        |i| i.severity == OfficeValidationSeverity::Error && i.message.contains("Migrate Arch")
    ));
    assert!(
        arch_issues
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Warning
                && i.message.contains("Clean Uninstall"))
    );

    target_ltsc.migrate_arch = true;
    let migrated_issues = h.svc.validate_config(&target_ltsc, &existing_inv);
    assert!(
        !migrated_issues
            .iter()
            .any(|i| i.severity == OfficeValidationSeverity::Error)
    );
}

#[tokio::test]
async fn inventory_detection_reads_c2r_msi_and_store_appx() {
    let h = make_harness();
    let ct = CancellationToken::new();

    // Populate authoritative C2R Inventory & Configuration keys
    let inv_key = r"HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Inventory\Office\16.0";
    h.reg
        .set_value(
            inv_key,
            "OfficeProductReleaseIds",
            &RegistryValue::String("ProPlus2024Volume,VisioPro2024Volume".into()),
        )
        .unwrap();
    h.reg
        .set_value(
            inv_key,
            "OfficePackageVersion",
            &RegistryValue::String("16.0.17932.20162".into()),
        )
        .unwrap();

    let cfg_key = r"HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Configuration";
    h.reg
        .set_value(cfg_key, "Platform", &RegistryValue::String("x64".into()))
        .unwrap();
    h.reg
        .set_value(
            cfg_key,
            "CDNBaseUrl",
            &RegistryValue::String(
                "http://officecdn.microsoft.com/pr/7983bac0-e531-40cf-be00-fd24fe66619c".into(),
            ),
        )
        .unwrap();
    h.reg
        .set_value(
            cfg_key,
            "ClientCulture",
            &RegistryValue::String("en-us".into()),
        )
        .unwrap();

    // Legacy MSI Office entry + unrelated LibreOffice entry (must be ignored)
    let msi_key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{90160000-0011-0000}";
    h.reg
        .set_value(
            msi_key,
            "DisplayName",
            &RegistryValue::String("Microsoft Office Professional Plus 2016".into()),
        )
        .unwrap();
    h.reg
        .set_value(
            msi_key,
            "Publisher",
            &RegistryValue::String("Microsoft Corporation".into()),
        )
        .unwrap();
    h.reg
        .set_value(msi_key, "WindowsInstaller", &RegistryValue::DWord(1))
        .unwrap();

    let libre_key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\LibreOffice";
    h.reg
        .set_value(
            libre_key,
            "DisplayName",
            &RegistryValue::String("LibreOffice 24.8".into()),
        )
        .unwrap();
    h.reg
        .set_value(libre_key, "WindowsInstaller", &RegistryValue::DWord(1))
        .unwrap();

    h.runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("powershell.exe") && args.contains("Get-AppxPackage") {
            return Some(ProcessExecutionResult {
                exit_code: 0,
                stdout: "Microsoft.Office.Desktop\r\n".into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });

    let inv = h.svc.detect_installed_office_full(&ct).await;
    assert!(inv.click_to_run_present);
    assert_eq!(
        inv.installed_products,
        vec!["ProPlus2024Volume", "VisioPro2024Volume"]
    );
    assert_eq!(inv.version.as_deref(), Some("16.0.17932.20162"));
    assert_eq!(inv.architecture, Some(OfficeArchitecture::X64));
    assert_eq!(inv.channel, Some(OfficeUpdateChannel::PerpetualVL2024));
    assert_eq!(inv.languages, vec!["en-us"]);
    assert_eq!(
        inv.msi_products,
        vec!["Microsoft Office Professional Plus 2016"]
    );
    assert_eq!(inv.store_appx_packages, vec!["Microsoft.Office.Desktop"]);
}

#[tokio::test]
async fn deploy_enforces_disk_headroom_download_first_shortcuts_and_raii_cleanup() {
    let h = make_harness();
    let ct = CancellationToken::new();

    // 1. Insufficient free space (< 6 GB for 5 GB * 1.2x) MUST fail loudly before download
    h.fs.set_free_space(2 * 1024 * 1024 * 1024);
    let cfg = OfficeInstallConfig {
        primary_product_id: "ProPlus2024Volume".into(),
        channel: OfficeUpdateChannel::PerpetualVL2024,
        download_first: true,
        create_shortcuts: true,
        excluded_apps: vec![
            "Access".into(),
            "OneDrive".into(),
            "Lync".into(),
            "Outlook".into(),
        ],
        ..Default::default()
    };
    let err = h.svc.deploy_office(&cfg, &ct).await.unwrap_err();
    assert!(matches!(err, ToolyError::InsufficientDiskSpace { .. }));

    // 2. Restore disk space, stage Office binaries to verify selective shortcut creation
    h.fs.set_free_space(100 * 1024 * 1024 * 1024);
    for exe in ["WINWORD.EXE", "EXCEL.EXE", "POWERPNT.EXE", "OUTLOOK.EXE"] {
        h.fs.write_bytes(
            &format!(r"C:\Program Files\Microsoft Office\root\Office16\{exe}"),
            b"MZ",
        )
        .unwrap();
    }

    let res = h.svc.deploy_office(&cfg, &ct).await.unwrap();
    assert!(res.success);
    assert_eq!(res.exit_code, 0);
    assert_eq!(res.method_used, "ODT /download + /configure");
    assert!(res.temp_cleaned_up);
    // Word, Excel, PowerPoint created; Outlook excluded so only 3 shortcuts
    assert_eq!(res.shortcuts_created, 3);

    assert!(
        h.net
            .calls()
            .iter()
            .any(|c| c == &format!("download_file:{ODT_CDN_SETUP_URL}"))
    );
    let calls = h.runner.invocations();
    assert!(
        calls
            .iter()
            .any(|(cmd, args)| cmd.ends_with("setup.exe") && args.starts_with("/download "))
    );
    assert!(
        calls
            .iter()
            .any(|(cmd, args)| cmd.ends_with("setup.exe") && args.starts_with("/configure "))
    );

    // Verify no leftover tooly_odt_* directories in C:\Temp
    let leftover =
        h.fs.enumerate_dirs(r"C:\Temp", false)
            .into_iter()
            .filter(|d| d.to_ascii_lowercase().contains("tooly_odt_"))
            .count();
    assert_eq!(leftover, 0);

    // 3. ODT error exit code reports loudly without faking success
    h.runner.add_handler(|cmd, args| {
        if cmd.ends_with("setup.exe") && args.starts_with("/configure ") {
            return Some(ProcessExecutionResult {
                exit_code: 17006,
                stdout: String::new(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });
    let mut cfg_online = cfg;
    cfg_online.download_first = false;
    let fail_res = h.svc.deploy_office(&cfg_online, &ct).await.unwrap();
    assert!(!fail_res.success);
    assert_eq!(fail_res.exit_code, 17006);
    assert!(fail_res.temp_cleaned_up);
    assert!(fail_res.message.contains(describe_odt_exit_code(17006)));
}

#[tokio::test]
async fn clean_uninstall_runs_two_stages_and_fixes_all_legacy_scrubber_gaps() {
    let h = make_harness();
    let ct = CancellationToken::new();

    // Seed running Office processes
    h.runner.add_process(1001, "WINWORD");
    h.runner.add_process(1002, "OFFICECLICKTORUN");

    // Seed 64-bit & 32-bit registry trees + orphaned Uninstall entries + non-Office Uninstall entry
    for key in [
        r"HKLM\SOFTWARE\Microsoft\Office\ClickToRun\Configuration",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Office\16.0",
        r"HKLM\SOFTWARE\Microsoft\AppVISV\Subsystems",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\AppVISV\Subsystems",
        r"HKLM\SOFTWARE\Microsoft\OfficeSoftwareProtectionPlatform",
        r"HKCU\Software\Microsoft\Office\16.0\Word",
    ] {
        h.reg.create_key(key).unwrap();
    }

    let c2r_uninst =
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\ProPlus2024Volume - en-us";
    h.reg
        .set_value(
            c2r_uninst,
            "DisplayName",
            &RegistryValue::String("Microsoft Office LTSC Professional Plus 2024 - en-us".into()),
        )
        .unwrap();
    h.reg
        .set_value(
            c2r_uninst,
            "UninstallString",
            &RegistryValue::String(
                r#""C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe" scenario=install"#.into(),
            ),
        )
        .unwrap();

    let chrome_uninst = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Google Chrome";
    h.reg
        .set_value(
            chrome_uninst,
            "DisplayName",
            &RegistryValue::String("Google Chrome".into()),
        )
        .unwrap();
    h.reg
        .set_value(
            chrome_uninst,
            "Publisher",
            &RegistryValue::String("Google LLC".into()),
        )
        .unwrap();

    // Seed filesystem artifacts + protected user PST/Documents that MUST survive
    let office_files = [
        r"C:\ProgramData\Microsoft\OfficeSoftwareProtectionPlatform\tokens.dat",
        r"C:\ProgramData\Microsoft\ClickToRun\state.bin",
        r"C:\ProgramData\Microsoft\Office\Licenses\vnext.json",
        r"C:\Users\TestUser\AppData\Local\Microsoft\Office\Licenses\user.json",
        r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
        r"C:\Program Files (x86)\Microsoft Office\root\Office16\EXCEL.EXE",
        r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe",
        r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Word.lnk",
    ];
    for f in office_files {
        h.fs.write_bytes(f, b"data").unwrap();
    }

    let user_doc = r"C:\Users\TestUser\Documents\quarterly_report.docx";
    let user_pst = r"D:\Outlook Files\archive.pst";
    h.fs.write_bytes(user_doc, b"keep-doc").unwrap();
    h.fs.write_bytes(user_pst, b"!BDNkeep-pst").unwrap();

    // Mock schtasks /query returning child tasks inside \Microsoft\Office\
    h.runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("schtasks.exe") && args.contains("/query") {
            return Some(ProcessExecutionResult {
                exit_code: 0,
                stdout: concat!(
                    "\"\\Microsoft\\Office\\Office Automatic Updates 2.0\",\"Ready\",\"N/A\"\r\n",
                    "\"\\Microsoft\\Office\\Office ClickToRun Service Monitor\",\"Ready\",\"N/A\"\r\n",
                    "\"\\Microsoft\\Windows\\UpdateOrchestrator\\Schedule Scan\",\"Ready\",\"N/A\"\r\n"
                )
                .into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        if cmd.eq_ignore_ascii_case("powershell.exe") && args.contains("Remove-AppxPackage") {
            return Some(ProcessExecutionResult {
                exit_code: 0,
                stdout: "2\r\n".into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });

    // Mock WMI SoftwareLicensingProduct strictly for OFFICE_SPP_APPLICATION_ID
    let mut lic_row = WmiRow::new();
    lic_row.insert("ID".into(), WmiValue::String("office-lic-guid-1".into()));
    lic_row.insert("PartialProductKey".into(), WmiValue::String("ABCDE".into()));
    h.wmi
        .add_query_response(OFFICE_SPP_APPLICATION_ID, vec![lic_row]);

    let opts = OfficeCleanUninstallOptions {
        force_scrub_only: false,
        remove_msi: true,
        remove_store_appx: true,
        clear_activation_licenses: true,
        reset_identity_and_user_settings: true,
    };

    let res = h.svc.clean_uninstall_office(&opts, &ct).await.unwrap();
    assert!(res.success);
    assert!(res.odt_uninstall_attempted && res.odt_uninstall_succeeded);
    assert_eq!(res.processes_terminated, 2);
    assert_eq!(res.services_cleaned, 4);
    assert_eq!(res.tasks_removed, 2);
    assert_eq!(res.uninstall_entries_removed, 1);
    assert_eq!(res.store_appx_removed, 2);
    assert!(res.licenses_cleared >= 3); // WMI key + tokens.dat + vNext license dirs
    assert!(!res.backup_paths.is_empty());

    // Verify both 64-bit and WOW6432Node Office keys removed, Chrome untouched
    assert!(!h.reg.key_exists(r"HKLM\SOFTWARE\Microsoft\Office"));
    assert!(
        !h.reg
            .key_exists(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Office")
    );
    assert!(
        !h.reg
            .key_exists(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\AppVISV")
    );
    assert!(!h.reg.key_exists(c2r_uninst));
    assert!(h.reg.key_exists(chrome_uninst));

    // Verify individual child scheduled tasks deleted (and Windows task untouched)
    let calls = h.runner.invocations();
    assert!(
        calls
            .iter()
            .any(|(c, a)| c.eq_ignore_ascii_case("schtasks.exe")
                && a.contains(r"\Microsoft\Office\Office Automatic Updates 2.0"))
    );
    assert!(
        !calls.iter().any(
            |(c, a)| c.eq_ignore_ascii_case("schtasks.exe") && a.contains("UpdateOrchestrator")
        )
    );
    // Verify sc.exe delete invoked for ClickToRunSvc, never for sppsvc
    assert!(
        calls
            .iter()
            .any(|(c, a)| c.eq_ignore_ascii_case("sc.exe") && a == "delete ClickToRunSvc")
    );
    assert!(
        !calls
            .iter()
            .any(|(_, a)| a.to_ascii_lowercase().contains("sppsvc"))
    );

    // Verify WMI UninstallProductKey invoked ONLY for Office license ID
    let wmi_calls = h.wmi.method_calls();
    assert_eq!(wmi_calls.len(), 1);
    assert_eq!(
        wmi_calls[0].0,
        "SoftwareLicensingProduct.ID='office-lic-guid-1'"
    );
    assert_eq!(wmi_calls[0].2, "UninstallProductKey");

    // Verify Start Menu shortcut and Office binaries removed, while user docs & PST strictly preserved!
    assert!(
        !h.fs
            .file_exists(r"C:\Program Files (x86)\Microsoft Office\root\Office16\EXCEL.EXE")
    );
    assert!(
        !h.fs
            .file_exists(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Word.lnk")
    );
    assert!(h.fs.file_exists(user_doc));
    assert!(h.fs.file_exists(user_pst));
}

#[tokio::test]
async fn force_scrub_only_skips_odt_and_preserves_licenses_when_disabled() {
    let h = make_harness();
    let ct = CancellationToken::new();

    h.reg
        .create_key(r"HKCU\Software\Microsoft\Office\16.0")
        .unwrap();
    let tokens = r"C:\ProgramData\Microsoft\OfficeSoftwareProtectionPlatform\tokens.dat";
    h.fs.write_bytes(tokens, b"keep-license").unwrap();

    let opts = OfficeCleanUninstallOptions {
        force_scrub_only: true,
        remove_msi: false,
        remove_store_appx: false,
        clear_activation_licenses: false,
        reset_identity_and_user_settings: false,
    };

    let res = h.svc.clean_uninstall_office(&opts, &ct).await.unwrap();
    assert!(res.success);
    assert!(!res.odt_uninstall_attempted);
    assert_eq!(res.licenses_cleared, 0);
    // HKCU user settings and license tokens preserved because both toggles were false
    assert!(h.reg.key_exists(r"HKCU\Software\Microsoft\Office\16.0"));
    assert!(h.fs.file_exists(tokens));
    assert!(h.wmi.method_calls().is_empty());
}
