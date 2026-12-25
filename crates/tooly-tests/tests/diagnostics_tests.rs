use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tooly_core::diagnostics::DiagnosticsEngine;
use tooly_core::domains::{
    IdentityService, OfficeService, OutlookService, PackageService, PrinterService,
    SystemHealthService,
};
use tooly_core::models::{
    FindingSeverity, ProcessExecutionResult, RecommendedAction, TelemetrySnapshot,
};
use tooly_core::safety::{AtomicRegistryService, ProcessLockGuard, ResourceGuard};
use tooly_core::traits::{FileSystemService, RegistryService, RegistryValue, WmiRow, WmiValue};
use tooly_tests::doubles::{
    FakeFileSystem, FakeHostIdentity, FakeNetwork, FakeProcessRunner, FakeRegistry, FakeWmi,
};

#[tokio::test]
async fn diagnostics_engine_detects_and_prioritizes_real_endpoint_findings() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let reg = Arc::new(FakeRegistry::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let wmi = Arc::new(FakeWmi::new());
    let host_id = Arc::new(FakeHostIdentity::default());
    let atomic = Arc::new(AtomicRegistryService::new(
        reg.clone(),
        fs.clone(),
        None,
        r"C:\Temp\Backups",
    ));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));
    let res_guard = Arc::new(ResourceGuard::new(fs.clone(), None));

    // Seed issues:
    // 1. Stalled spooler job
    fs.write_bytes(r"C:\Windows\System32\spool\PRINTERS\00001.SPL", b"stuck")
        .unwrap();
    // 2. Relaxed CVE-2021-1678 policy
    reg.set_value(
        r"HKLM\SYSTEM\CurrentControlSet\Control\Print",
        "RpcAuthnLevelPrivacyEnabled",
        &RegistryValue::DWord(0),
    )
    .unwrap();
    // 3. Excel GDI leak
    runner.add_process(777, "EXCEL");
    runner.set_gdi_count(777, 6200);
    // 4. Domain joined with NO enabled local admin
    host_id.set_admin_members(vec!["Administrator".into()]);
    let mut row = WmiRow::new();
    row.insert("Name".into(), WmiValue::String("Administrator".into()));
    row.insert("SID".into(), WmiValue::String("S-1-5-21-1-500".into()));
    row.insert("Disabled".into(), WmiValue::Bool(true));
    row.insert("Lockout".into(), WmiValue::Bool(false));
    wmi.add_query_response("win32_useraccount", vec![row]);

    // 5. Healthy winget with 1 update available
    runner.add_handler(|cmd, args| {
        if cmd.eq_ignore_ascii_case("winget.exe") {
            if args.contains("--version") {
                return Some(ProcessExecutionResult::ok("v1.12.0"));
            }
            if args.contains("source list") {
                return Some(ProcessExecutionResult::ok("Name   Argument\nwinget https://cdn"));
            }
            if args.contains("--upgrade-available") {
                return Some(ProcessExecutionResult::ok(
                    "Name    Id          Version Available Source\n--------------------------------------------\n7-Zip   7zip.7zip   24.08   24.09     winget\n",
                ));
            }
        }
        None
    });

    let system = Arc::new(SystemHealthService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        res_guard.clone(),
        None,
    ));
    let printers = Arc::new(PrinterService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        lock.clone(),
        Some(wmi.clone()),
        Some(net.clone()),
        None,
        None,
    ));
    let office = Arc::new(OfficeService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        lock.clone(),
        None,
    ));
    let outlook = Arc::new(OutlookService::new(
        reg.clone(),
        atomic.clone(),
        fs.clone(),
        lock.clone(),
        res_guard,
        runner.clone(),
        None,
        None,
    ));
    let packages = Arc::new(PackageService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        lock,
        net.clone(),
        None,
        None,
    ));
    let identity = Arc::new(IdentityService::new(
        runner,
        fs,
        reg,
        atomic,
        net,
        host_id,
        Some(wmi),
        None,
    ));

    let engine = DiagnosticsEngine::new(system, printers, office, outlook, packages, identity);

    let telemetry = TelemetrySnapshot {
        system_drive_free_bytes: 5 * 1024 * 1024 * 1024, // 5 GB -> Critical
        system_drive_total_bytes: 256 * 1024 * 1024 * 1024,
        part_of_domain: true,
        ..Default::default()
    };

    let ct = CancellationToken::new();
    let findings = engine.run_triage(&telemetry, &ct).await;

    assert!(findings.len() >= 6);
    // Critical items sorted strictly first
    assert_eq!(findings[0].severity, FindingSeverity::Critical);
    assert!(
        findings
            .iter()
            .any(|f| f.recommended_action == Some(RecommendedAction::EnableBuiltInAdmin))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.recommended_action == Some(RecommendedAction::PurgeSpoolerQueue))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.recommended_action == Some(RecommendedAction::HardenPointAndPrint))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.recommended_action == Some(RecommendedAction::AuditExcelGdi))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.recommended_action == Some(RecommendedAction::UpgradeAllWinget))
    );
}
