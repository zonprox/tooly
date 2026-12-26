use chrono::{Duration as ChronoDuration, Utc};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::ToolyError;
use tooly_core::domains::apps::{
    OfficeService, OutlookService, PackageService, TuningService, compare_versions,
    decode_mapi_ansi, decode_mapi_unicode,
};
use tooly_core::domains::connectivity::{
    NetworkOrchestrator, PRINTER_ERROR_CATALOG, PrinterService, all_printer_role_fixes,
};
use tooly_core::domains::identity::{BACKUP_MANIFEST_FILE_NAME, BackupService, IdentityService};
use tooly_core::domains::system::SystemHealthService;
use tooly_core::models::{
    AdapterDnsConfig, AdapterIpConfig, AppVersionState, CertExportFormat, CertStoreLocation,
    PointAndPrintPreset, PrinterRemediationRole, ProcessExecutionResult, WingetInstalledApp,
    WingetUpdateItem,
};
use tooly_core::safety::{AtomicRegistryService, ProcessLockGuard, ResourceGuard};
use tooly_core::traits::{FileSystemService, RegistryService, RegistryValue, WmiRow, WmiValue};
use tooly_tests::doubles::{
    CapturingLogger, FakeCertificateStore, FakeFileSystem, FakeHostIdentity, FakeNetwork,
    FakeOutlookCom, FakePrinterNative, FakeProcessRunner, FakeRegistry, FakeWmi,
};
use zeroize::Zeroizing;

type CommonFixtures = (
    Arc<FakeProcessRunner>,
    Arc<FakeFileSystem>,
    Arc<FakeRegistry>,
    Arc<AtomicRegistryService>,
    Arc<ProcessLockGuard>,
    Arc<ResourceGuard>,
    Arc<CapturingLogger>,
);

fn make_common() -> CommonFixtures {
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
    let res = Arc::new(ResourceGuard::new(fs.clone(), Some(logger.clone())));
    (runner, fs, reg, atomic, lock, res, logger)
}

#[tokio::test]
async fn system_health_wu_reset_block_unblock_and_storage_cleanup_invariants() {
    let (runner, fs, reg, atomic, _, res_guard, logger) = make_common();
    let svc = SystemHealthService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        res_guard,
        Some(logger),
    );
    let ct = CancellationToken::new();

    // 1. DISM + SFC combo with reboot required (3010)
    runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("dism.exe") && args.contains("/RestoreHealth") {
            return Some(ProcessExecutionResult {
                exit_code: 3010,
                stdout: "Restored".into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });
    let (dism, sfc) = svc
        .run_dism_sfc_pipeline(Some(r"D:\sources\install.wim"), true, &ct)
        .await
        .unwrap();
    assert!(dism.success && dism.needs_reboot);
    assert!(sfc.success);

    // 2. Windows Update reset registers all 35 DLLs
    fs.create_dir_all(r"C:\Windows\SoftwareDistribution")
        .unwrap();
    fs.create_dir_all(r"C:\Windows\System32\catroot2").unwrap();
    let wu = svc.reset_windows_update_components(&ct).await.unwrap();
    assert!(wu.success);
    assert_eq!(wu.reregistered_dll_count, 35);

    // 3. Block & Unblock Windows Updates backs up BOTH WU policy and WaaSMedicSvc
    let blk = svc.block_windows_updates(&ct).await.unwrap();
    assert!(blk.success && blk.is_blocked);
    assert_eq!(blk.backup_paths.len(), 2);
    assert!(svc.is_windows_updates_blocked());
    assert_eq!(
        reg.get_u32(
            r"HKLM\SYSTEM\CurrentControlSet\Services\WaaSMedicSvc",
            "Start"
        ),
        Some(4)
    );
    let unblk = svc.unblock_windows_updates(&ct).await.unwrap();
    assert!(unblk.success && !unblk.is_blocked);
    assert!(!svc.is_windows_updates_blocked());
    assert_eq!(
        reg.get_u32(
            r"HKLM\SYSTEM\CurrentControlSet\Services\WaaSMedicSvc",
            "Start"
        ),
        Some(3)
    );

    // 4. Unified storage cleanup strictly preserves CBS.log, dism.log, recent temp, locked files
    let old_time = Utc::now() - ChronoDuration::hours(48);
    let fresh_time = Utc::now() - ChronoDuration::hours(2);
    fs.add_file_with_time(r"C:\Windows\Logs\CBS\CBS.log", b"active", old_time, false);
    fs.add_file_with_time(
        r"C:\Windows\Logs\CBS\CbsPersist_01.cab",
        b"oldcab",
        old_time,
        false,
    );
    fs.add_file_with_time(r"C:\Windows\Logs\DISM\dism.log", b"active", old_time, false);
    fs.add_file_with_time(
        r"C:\Windows\Logs\DISM\dism.log.bak",
        b"oldlog",
        old_time,
        false,
    );
    fs.add_file_with_time(r"C:\Windows\Temp\stale.tmp", b"12345678", old_time, false);
    fs.add_file_with_time(r"C:\Windows\Temp\fresh.tmp", b"fresh", fresh_time, false);
    fs.add_file_with_time(r"C:\Windows\Temp\locked.tmp", b"locked", old_time, true);

    let est = svc.estimate_storage_cleanup(24);
    assert!(est.total_bytes() > 0);

    let manifest_out = r"C:\Temp\cleanup_manifest.json";
    let clean = svc
        .run_unified_disk_cleanup(24, false, Some(manifest_out), &ct)
        .await
        .unwrap();
    assert!(clean.success);
    assert!(clean.manifest_path.is_some());
    assert!(fs.file_exists(manifest_out));
    assert!(fs.file_exists(r"C:\Windows\Logs\CBS\CBS.log"));
    assert!(!fs.file_exists(r"C:\Windows\Logs\CBS\CbsPersist_01.cab"));
    assert!(fs.file_exists(r"C:\Windows\Logs\DISM\dism.log"));
    assert!(!fs.file_exists(r"C:\Windows\Logs\DISM\dism.log.bak"));
    assert!(!fs.file_exists(r"C:\Windows\Temp\stale.tmp"));
    assert!(fs.file_exists(r"C:\Windows\Temp\fresh.tmp"));
    assert!(fs.file_exists(r"C:\Windows\Temp\locked.tmp"));
}

#[tokio::test]
async fn connectivity_uses_atomic_registry_and_validates_adapter_inputs() {
    let (runner, fs, reg, atomic, lock, _, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    net.set_port_open("192.168.1.50", 445);
    net.set_port_open("192.168.1.50", 9100);

    let orch = NetworkOrchestrator::new(
        net.clone(),
        runner.clone(),
        reg.clone(),
        atomic.clone(),
        Some(logger.clone()),
    );
    let ct = CancellationToken::new();

    let stack = orch.remediate_network_stack(&ct).await;
    assert!(stack.success && stack.proxy_reset);
    assert!(!stack.backup_paths.is_empty());
    assert_eq!(
        reg.get_u32(
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            "ProxyEnable"
        ),
        Some(0)
    );

    let smb = orch.configure_smb_sharing(&ct).await;
    assert!(smb.success);
    assert_eq!(smb.backup_paths.len(), 2);

    // Input validation
    assert!(orch.set_adapter_mtu("Ethernet", 400, &ct).await.is_err());
    assert!(orch.set_adapter_mtu("Ethernet", 1500, &ct).await.unwrap());
    assert!(
        orch.set_adapter_ip(
            "Ethernet",
            &AdapterIpConfig {
                use_dhcp: false,
                ip_address: Some("not-an-ip".into()),
                subnet_mask: Some("255.255.255.0".into()),
                default_gateway: None,
            },
            &ct
        )
        .await
        .is_err()
    );
    assert!(
        orch.set_adapter_dns(
            "Ethernet",
            &AdapterDnsConfig {
                use_dhcp: false,
                preferred_dns: Some("1.1.1.1".into()),
                alternate_dns: Some("8.8.8.8".into()),
            },
            &ct
        )
        .await
        .unwrap()
    );

    let diag = orch.diagnose_printer_ports("192.168.1.50").await.unwrap();
    assert!(diag.is_smb_port_open && diag.is_raw_port_open && !diag.is_rpc_port_open);

    // All 12 canonical printer error codes & 3 role batches
    let wmi = Arc::new(FakeWmi::new());
    let native = Arc::new(FakePrinterNative::default());
    let printers = PrinterService::new(
        runner,
        fs,
        reg.clone(),
        atomic,
        lock,
        Some(wmi),
        Some(net),
        Some(native.clone()),
        Some(logger),
    );
    assert_eq!(PRINTER_ERROR_CATALOG.len(), 12);
    for entry in PRINTER_ERROR_CATALOG {
        let res = printers.remediate_printer_error(entry.code, &ct).await;
        assert!(res.success, "Failed error code {}", entry.code);
    }

    let srv = printers
        .remediate_role(PrinterRemediationRole::Server, &ct)
        .await;
    assert_eq!(srv.actions_executed, 9);
    let cli = printers
        .remediate_role(PrinterRemediationRole::Client, &ct)
        .await;
    assert_eq!(cli.actions_executed, 13);
    let both = printers
        .remediate_role(PrinterRemediationRole::Both, &ct)
        .await;
    assert_eq!(both.actions_executed, 17);

    let (ok_pnp, _) = printers
        .apply_point_and_print_preset(PointAndPrintPreset::StrictAdminOnly, &ct)
        .await;
    assert!(ok_pnp);
    assert!(!printers.audit_point_and_print_policy().is_vulnerable());

    assert!(printers.purge_printer_queue("HP LaserJet"));
    assert_eq!(native.purged.lock().len(), 1);
}

#[tokio::test]
async fn office_and_outlook_repairs_mapi_decoding_and_autocomplete_preservation() {
    let (runner, fs, reg, atomic, lock, res_guard, logger) = make_common();
    let office = OfficeService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        lock.clone(),
        Some(logger.clone()),
    );
    let com = Arc::new(FakeOutlookCom::new(Some(fs.clone())));
    let outlook = OutlookService::new(
        reg.clone(),
        atomic.clone(),
        fs.clone(),
        lock,
        res_guard,
        runner.clone(),
        Some(com.clone()),
        Some(logger),
    );
    let ct = CancellationToken::new();

    // Excel GDI leak audit & personal.xls preservation
    runner.add_process(555, "EXCEL");
    runner.set_gdi_count(555, 8500);
    fs.write_bytes(
        r"C:\Users\TestUser\AppData\Roaming\Microsoft\Excel\XLSTART\PERSONAL.XLSB",
        b"macros",
    )
    .unwrap();
    fs.write_bytes(
        r"C:\Users\TestUser\AppData\Roaming\Microsoft\Excel\XLSTART\bad_addin.xlam",
        b"bad",
    )
    .unwrap();
    let xl = office.excel_quick_repair(&ct).await;
    assert!(xl.success);
    assert_eq!(xl.addins_disabled_count, 1);
    assert!(
        fs.file_exists(r"C:\Users\TestUser\AppData\Roaming\Microsoft\Excel\XLSTART\PERSONAL.XLSB")
    );

    // MAPI Unicode & ANSI binary decoding
    let pst_path = r"C:\Mail\work.pst";
    let mut pst_bytes = vec![0u8; 512];
    pst_bytes[..4].copy_from_slice(b"!BDN");
    fs.write_bytes(pst_path, &pst_bytes).unwrap();
    let mut utf16_bin = Vec::new();
    for u in pst_path.encode_utf16().chain(std::iter::once(0u16)) {
        utf16_bin.extend_from_slice(&u.to_le_bytes());
    }
    assert_eq!(decode_mapi_unicode(&utf16_bin), pst_path);
    assert_eq!(
        decode_mapi_ansi(b"C:\\Mail\\ansi.pst\0extra"),
        r"C:\Mail\ansi.pst"
    );

    let prof_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles\Corp\Store1";
    reg.set_value(prof_key, "001f6700", &RegistryValue::Binary(utf16_bin))
        .unwrap();
    let discovered = outlook.discover_data_files();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].profile_name(), "Corp");

    // Quick mail repair strictly preserves Stream_Autocomplete_*.dat
    let roam = r"C:\Users\TestUser\AppData\Local\Microsoft\Outlook\RoamCache";
    fs.write_bytes(&format!("{roam}\\Stream_Autocomplete_0_ABC.dat"), b"keep")
        .unwrap();
    fs.write_bytes(&format!("{roam}\\Stream_Junk_0.dat"), b"purge")
        .unwrap();
    let qm = outlook.quick_mail_and_cache_repair(Some("Corp"), &ct).await;
    assert!(qm.success && qm.autocomplete_preserved);
    assert!(fs.file_exists(&format!("{roam}\\Stream_Autocomplete_0_ABC.dat")));
    assert!(!fs.file_exists(&format!("{roam}\\Stream_Junk_0.dat")));

    // 100 GB expansion & honest compaction inspection (no stub lie)
    assert!(outlook.expand_data_file_limits_to_100gb(&ct).await.success);
    assert_eq!(
        reg.get_u32(
            r"HKCU\Software\Microsoft\Office\16.0\Outlook\PST",
            "MaxLargeFileSize"
        ),
        Some(102_400)
    );
    let inspect = outlook
        .inspect_store_for_compaction(pst_path, false, &ct)
        .await
        .unwrap();
    assert!(inspect.is_valid_pst_header);
    assert!(!inspect.scanpst_launched);

    // No-stub gate: if COM does not create target PST, pipeline fails cleanly
    com.set_create_target_on_clone(false);
    let pipe = outlook
        .run_new_default_pst_pipeline(r"D:\Mail\New.pst", Some(pst_path), &ct)
        .await
        .unwrap();
    assert!(!pipe.success);
    assert!(!fs.file_exists(r"D:\Mail\New.pst"));

    // 6-phase clean Office scrubber creates atomic registry backups
    reg.create_key(r"HKCU\Software\Microsoft\Office\16.0")
        .unwrap();
    let scrub = office.scrub_office_suite_cleanly(&ct).await;
    assert!(scrub.success);
    assert!(!scrub.backup_paths.is_empty());
}

#[tokio::test]
async fn identity_lockout_defense_and_backup_cert_robocopy_invariants() {
    let (runner, fs, reg, atomic, lock, res_guard, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    net.set_srv_records(
        "_ldap._tcp.dc._msdcs.corp.local",
        vec!["dc01.corp.local".into()],
    );
    net.set_port_open("corp.local", 88);
    net.set_port_open("corp.local", 389);
    net.set_port_open("corp.local", 445);

    let host_id = Arc::new(FakeHostIdentity::default());
    let wmi = Arc::new(FakeWmi::new());

    // Simulate disabled built-in Admin + enabled LocalOps in Administrators group
    let mut row_admin = WmiRow::new();
    row_admin.insert("Name".into(), WmiValue::String("Administrator".into()));
    row_admin.insert("SID".into(), WmiValue::String("S-1-5-21-1-500".into()));
    row_admin.insert("Disabled".into(), WmiValue::Bool(true));
    row_admin.insert("Lockout".into(), WmiValue::Bool(false));

    let mut row_ops = WmiRow::new();
    row_ops.insert("Name".into(), WmiValue::String("LocalOps".into()));
    row_ops.insert("SID".into(), WmiValue::String("S-1-5-21-1-1002".into()));
    row_ops.insert("Disabled".into(), WmiValue::Bool(false));
    row_ops.insert("Lockout".into(), WmiValue::Bool(false));

    wmi.add_query_response("win32_useraccount", vec![row_admin, row_ops]);

    let id_svc = IdentityService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic,
        net,
        host_id.clone(),
        Some(wmi.clone()),
        Some(logger.clone()),
    );
    let ct = CancellationToken::new();

    // Non-bypassable guardrails: cannot delete built-in -500 or active session user
    assert!(matches!(
        id_svc
            .remove_local_account("Administrator", Some("S-1-5-21-1-500"), &ct)
            .await,
        Err(ToolyError::SecurityViolation(_))
    ));
    assert!(matches!(
        id_svc.remove_local_account("TestUser", None, &ct).await,
        Err(ToolyError::SecurityViolation(_))
    ));

    // Domain reachability includes SRV record check
    let reach = id_svc.test_domain_reachability("corp.local").await.unwrap();
    assert!(reach.is_reachable && reach.dns_srv_resolved);

    // Lockout defense: when LocalOps is NOT in Administrators and built-in is disabled -> BLOCKED
    host_id.set_admin_members(vec!["Administrator".into()]);
    assert!(matches!(
        id_svc.disjoin_domain("WORKGROUP", &ct).await,
        Err(ToolyError::LockoutDefenseTriggered(_))
    ));

    // When LocalOps IS in real Administrators group -> ALLOWED and targets Win32_ComputerSystem instance
    host_id.set_admin_members(vec!["Administrator".into(), "LocalOps".into()]);
    assert!(id_svc.disjoin_domain("WORKGROUP", &ct).await.unwrap());
    let calls = wmi.method_calls();
    assert!(calls[0].0.starts_with("Win32_ComputerSystem.Name="));

    // BackupService: LocalMachine .cer + CurrentUser .pfx + empty store skip + strict Robocopy 0..8
    let certs = Arc::new(FakeCertificateStore::new(fs.clone(), 2));
    let backup = BackupService::new(
        runner.clone(),
        fs.clone(),
        reg,
        res_guard,
        lock,
        certs.clone(),
        host_id,
        Some(logger),
    );

    let pass = Zeroizing::new("S3cr3t!".to_string());
    let pfx = backup
        .export_certificates(
            "My",
            CertStoreLocation::CurrentUser,
            CertExportFormat::Pfx,
            r"D:\Certs",
            Some(&pass),
        )
        .unwrap();
    assert!(pfx.success && pfx.export_path.unwrap().ends_with(".pfx"));

    let cer = backup
        .export_certificates(
            "Root",
            CertStoreLocation::LocalMachine,
            CertExportFormat::Cer,
            r"D:\Certs",
            None,
        )
        .unwrap();
    assert!(cer.success && cer.export_path.unwrap().ends_with(".cer"));

    certs.set_cert_count(0);
    let empty_cert = backup
        .export_certificates(
            "My",
            CertStoreLocation::CurrentUser,
            CertExportFormat::Pfx,
            r"D:\Certs",
            None,
        )
        .unwrap();
    assert!(empty_cert.export_path.is_none());

    // Negative Robocopy exit code (-1) MUST be treated as failure (fixing legacy `< 8` bug)
    runner.add_handler(|cmd, _| {
        if cmd.eq_ignore_ascii_case("robocopy.exe") {
            return Some(ProcessExecutionResult {
                exit_code: -1,
                stdout: String::new(),
                stderr: "Spawn error".into(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });
    let robo = backup
        .run_robocopy_sync(r"C:\Users\TestUser", r"D:\Backup", false, &ct)
        .await
        .unwrap();
    assert!(!robo.is_success);

    // Manifest create -> validate -> restore
    fs.write_bytes(r"D:\ProfileSrc\Desktop\notes.txt", b"important")
        .unwrap();
    let mpath = format!(r"D:\ProfileSrc\{BACKUP_MANIFEST_FILE_NAME}");
    backup
        .create_backup_manifest(r"D:\ProfileSrc", &mpath, &ct)
        .await
        .unwrap();
    let restore = backup
        .restore_profile_data(r"D:\ProfileSrc", &mpath, Some("TestUser"), &ct)
        .await
        .unwrap();
    assert!(restore.success && restore.validated && restore.files_restored == 1);
}

#[tokio::test]
async fn packages_batch_sequences_vcredist_first_and_tuning_blocks_subdomain_bypass() {
    let (runner, fs, reg, atomic, lock, _, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let tuning = Arc::new(TuningService::new(
        runner.clone(),
        fs.clone(),
        atomic,
        lock.clone(),
        net.clone(),
        Some(logger.clone()),
    ));
    let pkgs = PackageService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        lock,
        net.clone(),
        Some(tuning.clone()),
        Some(logger),
    );
    let ct = CancellationToken::new();

    assert_eq!(pkgs.get_catalog().len(), 10);

    // Provide realistic UniKey download page HTML so scrape-to-zip resolution is exercised.
    net.set_download_payload(
        "https://www.unikey.org/download.html",
        b"<html><a href=\"https://www.unikey.org/assets/release/unikey46RC2-230919-win64.zip\">Download</a></html>".to_vec(),
    );

    // VCRedistAIO must always execute FIRST even when passed last
    let results = pkgs
        .install_batch(
            &["Chrome".into(), "UniKey".into(), "VCRedistAIO".into()],
            true,
            &ct,
        )
        .await;
    assert_eq!(results.len(), 3);
    assert_eq!(results[0].app_id, "VCRedistAIO");
    assert!(results.iter().all(|r| r.success && r.temp_cleaned_up));

    // Chrome post-install automatically sets uBlock Origin Lite policy in HKLM & HKCU
    assert!(reg.value_exists(
        r"HKLM\SOFTWARE\Policies\Google\Chrome\ExtensionInstallForcelist",
        "1"
    ));

    // Hardened debloat URL whitelist rejects HTTP, unknown repos, AND evil.github.com subdomain bypass!
    assert!(TuningService::validate_debloat_url("https://debloat.raphi.re/").is_ok());
    assert!(
        TuningService::validate_debloat_url(
            "https://raw.githubusercontent.com/ChrisTitusTech/winutil/main/winutil.ps1"
        )
        .is_ok()
    );
    assert!(TuningService::validate_debloat_url("http://debloat.raphi.re/").is_err());
    assert!(
        TuningService::validate_debloat_url("https://evil.github.com/ChrisTitusTech/winutil/p.ps1")
            .is_err()
    );
    assert!(
        TuningService::validate_debloat_url(
            "https://raw.githubusercontent.com/attacker/repo/x.ps1"
        )
        .is_err()
    );

    // HTML landing page is rejected cleanly
    net.set_download_payload(
        "https://debloat.raphi.re/",
        b"<!DOCTYPE html><html><body>Error</body></html>".to_vec(),
    );
    let html_res = tuning.launch_win11_debloat(None, &ct).await.unwrap();
    assert!(!html_res.syntax_valid && !html_res.execution_success && html_res.exit_code == -2);
}

#[tokio::test]
async fn printer_role_fixes_and_selected_tokens_remediation() {
    let (runner, fs, reg, atomic, lock, _, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let wmi = Arc::new(FakeWmi::new());
    let native = Arc::new(FakePrinterNative::default());
    let printers = PrinterService::new(
        runner,
        fs,
        reg,
        atomic,
        lock,
        Some(wmi),
        Some(net),
        Some(native),
        Some(logger),
    );
    let ct = CancellationToken::new();

    let all_fixes = all_printer_role_fixes();
    assert_eq!(all_fixes.len(), 14);
    assert!(
        all_fixes
            .iter()
            .any(|f| f.role == PrinterRemediationRole::Server)
    );
    assert!(
        all_fixes
            .iter()
            .any(|f| f.role == PrinterRemediationRole::Client)
    );
    assert!(
        all_fixes
            .iter()
            .any(|f| f.role == PrinterRemediationRole::Both)
    );

    let empty_res = printers.remediate_selected_tokens(&[], &ct).await;
    assert!(!empty_res.success);

    let tokens = vec![
        "0x0000011b".to_string(),
        "0x00000709".to_string(),
        "RpcProtocols".to_string(),
    ];
    let mixed = printers.remediate_selected_tokens(&tokens, &ct).await;
    assert!(mixed.success);
    assert_eq!(mixed.actions_executed, 3);
}

#[tokio::test]
async fn package_catalog_version_comparison_and_status_classification() {
    let (runner, fs, reg, atomic, lock, _, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let tuning = Arc::new(TuningService::new(
        runner.clone(),
        fs.clone(),
        atomic,
        lock.clone(),
        net.clone(),
        Some(logger.clone()),
    ));
    let pkgs = PackageService::new(
        runner,
        fs,
        reg.clone(),
        lock,
        net,
        Some(tuning),
        Some(logger),
    );
    let ct = CancellationToken::new();

    assert_eq!(
        compare_versions("1.10.0", "1.2.0"),
        std::cmp::Ordering::Greater
    );
    assert_eq!(
        compare_versions("4.6.2", "4.6.2"),
        std::cmp::Ordering::Equal
    );
    assert_eq!(
        compare_versions("130.0.6723.58", "132.0.6834.110"),
        std::cmp::Ordering::Less
    );
    assert!(
        AppVersionState::UpdateAvailable.sort_rank() < AppVersionState::NotInstalled.sort_rank()
    );
    assert!(AppVersionState::NotInstalled.sort_rank() < AppVersionState::UpToDate.sort_rank());

    // Simulate Chrome outdated, Foxit up-to-date, and UniKey installed via Uninstall registry
    let installed = vec![
        WingetInstalledApp {
            name: "Google Chrome".into(),
            id: "Google.Chrome".into(),
            version: "130.0.6723.58".into(),
            available_version: Some("132.0.6834.110".into()),
            source: "winget".into(),
        },
        WingetInstalledApp {
            name: "Foxit PDF Reader".into(),
            id: "Foxit.FoxitReader".into(),
            version: "2024.4.0.27683".into(),
            available_version: None,
            source: "winget".into(),
        },
    ];
    let updates = vec![WingetUpdateItem {
        name: "Google Chrome".into(),
        id: "Google.Chrome".into(),
        installed_version: "130.0.6723.58".into(),
        available_version: "132.0.6834.110".into(),
        source: "winget".into(),
    }];

    reg.set_value(
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UniKey",
        "DisplayName",
        &RegistryValue::String("UniKey 4.6".into()),
    )
    .unwrap();
    reg.set_value(
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\UniKey",
        "DisplayVersion",
        &RegistryValue::String("4.6.230919".into()),
    )
    .unwrap();

    let statuses = pkgs
        .resolve_catalog_statuses(&installed, &updates, false, &ct)
        .await;
    assert_eq!(statuses.len(), 10);

    let chrome = statuses.iter().find(|s| s.app_id == "Chrome").unwrap();
    assert_eq!(chrome.state, AppVersionState::UpdateAvailable);
    assert_eq!(chrome.installed_version.as_deref(), Some("130.0.6723.58"));
    assert_eq!(chrome.latest_version.as_deref(), Some("132.0.6834.110"));

    let foxit = statuses.iter().find(|s| s.app_id == "FoxitReader").unwrap();
    assert_eq!(foxit.state, AppVersionState::UpToDate);
    assert_eq!(foxit.installed_version.as_deref(), Some("2024.4.0.27683"));

    let unikey = statuses.iter().find(|s| s.app_id == "UniKey").unwrap();
    assert_eq!(unikey.state, AppVersionState::UpToDate);

    let zalo = statuses.iter().find(|s| s.app_id == "Zalo").unwrap();
    assert_eq!(zalo.state, AppVersionState::NotInstalled);
}

#[tokio::test]
async fn package_upgrade_closes_processes_avoids_false_success_and_logs_failures() {
    let (runner, fs, reg, atomic, lock, _, logger) = make_common();
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let tuning = Arc::new(TuningService::new(
        runner.clone(),
        fs.clone(),
        atomic,
        lock.clone(),
        net.clone(),
        Some(logger.clone()),
    ));
    let pkgs = PackageService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        lock,
        net.clone(),
        Some(tuning),
        Some(logger.clone()),
    );
    let ct = CancellationToken::new();

    // Simulate Chrome running during upgrade and Winget upgrade failing with MSI 1603.
    runner.add_process(4242, "chrome");
    runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("winget.exe") && args.starts_with("upgrade ") {
            return Some(ProcessExecutionResult {
                exit_code: 1603,
                stdout: "-\r\nInstaller failed with exit code: 1603\r\n".into(),
                stderr: String::new(),
                timed_out: false,
                cancelled: false,
            });
        }
        None
    });

    let up_res = pkgs.upgrade_catalog_app("Chrome", false, &ct).await;
    assert!(up_res.success);
    assert_eq!(up_res.method_used, "DirectDownload");
    assert!(up_res.temp_cleaned_up);

    // Must NOT fall back to `winget install` (which would return EXIT_ALREADY_INSTALLED false-success).
    let invocations = runner.invocations();
    assert!(
        !invocations
            .iter()
            .any(|(cmd, args)| cmd.eq_ignore_ascii_case("winget.exe")
                && args.starts_with("install ")),
        "upgrade_catalog_app must fall back to DirectDownload, never winget install"
    );
    // Failure detail from winget stdout must be logged.
    let logs = logger.entries();
    assert!(
        logs.iter()
            .any(|e| e.message.contains("1603") && e.component == "PackageService"),
        "expected winget failure diagnostics in PackageService logs"
    );

    // deploy_batch routes upgrade_ids to winget upgrade while keeping VCRedistAIO first.
    let (runner2, fs2, reg2, _atomic2, lock2, _, logger2) = make_common();
    let net2 = Arc::new(FakeNetwork::new(Some(fs2.clone())));
    let pkgs2 = PackageService::new(
        runner2.clone(),
        fs2,
        reg2,
        lock2,
        net2.clone(),
        None,
        Some(logger2.clone()),
    );
    let batch = pkgs2
        .deploy_batch(
            &["Chrome".into(), "FoxitReader".into(), "VCRedistAIO".into()],
            &["Chrome".into()],
            false,
            &ct,
        )
        .await;
    assert_eq!(batch.len(), 3);
    assert_eq!(batch[0].app_id, "VCRedistAIO");
    assert_eq!(batch[1].method_used, "WingetUpgrade");
    assert_eq!(batch[2].method_used, "Winget");

    // Scraping an HTML page without a matching installer link must return None, not the HTML URL.
    net2.set_download_payload(
        "https://www.unikey.org/download.html",
        b"<html><body>No links available</body></html>".to_vec(),
    );
    let unikey_app = pkgs2.get_app("UniKey").unwrap();
    assert!(pkgs2.resolve_download_url(unikey_app, &ct).await.is_none());
    assert!(logger2.entries().iter().any(|e| {
        e.message
            .contains("Failed to extract installer download link")
    }));
}
