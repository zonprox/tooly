use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tooly_core::safety::{
    AtomicRegistryService, DEFAULT_HEADROOM_MULTIPLIER, ELEVATED_RELAUNCH_FLAG, ElevationGuard,
    ProcessLockGuard, RegistryBackupTarget, ResourceGuard, StartupElevationDecision,
};
use tooly_core::traits::{
    ElevationRelaunchOutcome, ElevationService, FileSystemService, ProcessRunner, RegistryService,
    RegistryValue,
};
use tooly_core::utilities::formatters::{quote_windows_arg, sanitize_ascii};
use tooly_core::utilities::registry_path::RegistryPathNormalizer;
use tooly_tests::doubles::{
    CapturingLogger, FakeElevation, FakeFileSystem, FakeProcessRunner, FakeRegistry,
};

#[test]
fn registry_path_normalizer_handles_all_hives_and_slugs() {
    assert_eq!(
        RegistryPathNormalizer::to_standard_format(r"HKLM:\Software/Microsoft/Office/").unwrap(),
        r"HKEY_LOCAL_MACHINE\Software\Microsoft\Office"
    );
    assert_eq!(
        RegistryPathNormalizer::to_standard_format("hkcu\\Software\\Test").unwrap(),
        r"HKEY_CURRENT_USER\Software\Test"
    );
    assert_eq!(
        RegistryPathNormalizer::to_safe_filename_slug(r"HKLM:\Software\My App:Test"),
        "HKEY_LOCAL_MACHINE_Software_My_App_Test"
    );
    let (hive, sub) =
        RegistryPathNormalizer::split_hive_and_subkey(r"HKCU\Software\Tooly").unwrap();
    assert_eq!(hive, "HKEY_CURRENT_USER");
    assert_eq!(sub, r"Software\Tooly");
    assert!(RegistryPathNormalizer::to_standard_format("   ").is_err());
}

#[test]
fn atomic_registry_rolls_back_failed_mutation_and_restores_all_value_types() {
    let reg = Arc::new(FakeRegistry::new());
    let fs = Arc::new(FakeFileSystem::new());
    let logger = Arc::new(CapturingLogger::new());

    let key = r"HKCU\Software\ToolyTest\Atomic";
    reg.create_key(key).unwrap();
    reg.set_value(
        key,
        "StrVal",
        &RegistryValue::String("Original\\Path".into()),
    )
    .unwrap();
    reg.set_value(key, "DwordVal", &RegistryValue::DWord(42))
        .unwrap();
    reg.set_value(
        key,
        "QwordVal",
        &RegistryValue::QWord(0x0123_4567_89AB_CDEF),
    )
    .unwrap();
    reg.set_value(
        key,
        "BinVal",
        &RegistryValue::Binary(vec![0xDE, 0xAD, 0xBE, 0xEF]),
    )
    .unwrap();
    reg.set_value(
        key,
        "ExpandVal",
        &RegistryValue::ExpandString("%SystemRoot%\\System32".into()),
    )
    .unwrap();
    reg.set_value(
        key,
        "MultiVal",
        &RegistryValue::MultiString(vec!["Alpha".into(), "Beta".into()]),
    )
    .unwrap();

    let atomic = AtomicRegistryService::new(
        reg.clone(),
        fs.clone(),
        Some(logger),
        r"C:\Temp\Backups\Registry",
    );

    // Mutate then fail -> must automatically restore exact pre-mutation state & purge rogue key
    let res = atomic.execute_atomic_mutation(key, "Simulated Failure", |r| {
        r.set_value(key, "DwordVal", &RegistryValue::DWord(9999))?;
        r.set_value(key, "RogueValue", &RegistryValue::String("Injected".into()))?;
        r.create_key(&format!("{key}\\RogueSubKey"))?;
        Ok(false)
    });

    assert!(!res.success);
    assert!(res.backup_path.is_some());
    assert_eq!(reg.get_u32(key, "DwordVal"), Some(42));
    assert_eq!(
        reg.get_string(key, "StrVal").as_deref(),
        Some("Original\\Path")
    );
    assert_eq!(
        reg.get_value(key, "QwordVal"),
        Some(RegistryValue::QWord(0x0123_4567_89AB_CDEF))
    );
    assert_eq!(
        reg.get_value(key, "BinVal"),
        Some(RegistryValue::Binary(vec![0xDE, 0xAD, 0xBE, 0xEF]))
    );
    assert_eq!(
        reg.get_value(key, "ExpandVal"),
        Some(RegistryValue::ExpandString("%SystemRoot%\\System32".into()))
    );
    assert_eq!(
        reg.get_value(key, "MultiVal"),
        Some(RegistryValue::MultiString(vec![
            "Alpha".into(),
            "Beta".into()
        ]))
    );
    assert!(!reg.value_exists(key, "RogueValue"));
    assert!(!reg.key_exists(&format!("{key}\\RogueSubKey")));

    // Verify exported backup uses UTF-16LE with BOM
    let raw = fs.read_bytes(res.backup_path.as_deref().unwrap()).unwrap();
    assert_eq!(&raw[..2], &[0xFF, 0xFE]);
}

#[test]
fn atomic_registry_sentinel_deletes_newly_created_key_on_rollback() {
    let reg = Arc::new(FakeRegistry::new());
    let fs = Arc::new(FakeFileSystem::new());
    let atomic = AtomicRegistryService::new(reg.clone(), fs, None, r"C:\Temp\Backups");

    let new_key = r"HKCU\Software\ToolyTest\BrandNew";
    assert!(!reg.key_exists(new_key));

    let res = atomic.execute_atomic_mutation(new_key, "Create New Key", |r| {
        r.create_key(new_key)?;
        r.set_value(new_key, "Flag", &RegistryValue::DWord(1))?;
        Ok(true)
    });
    assert!(res.success);
    assert!(reg.key_exists(new_key));

    // 1-click session rollback by ID deletes the newly created key via [-KeyPath] sentinel
    let records = atomic.session_rollbacks();
    assert_eq!(records.len(), 1);
    assert!(atomic.rollback_by_id(&records[0].id).unwrap());
    assert!(!reg.key_exists(new_key));
    assert!(atomic.session_rollbacks()[0].rolled_back);
}

#[test]
fn atomic_registry_batch_value_backup_preserves_shared_keys_and_rolls_back_cleanly() {
    let reg = Arc::new(FakeRegistry::new());
    let fs = Arc::new(FakeFileSystem::new());
    let atomic =
        AtomicRegistryService::new(reg.clone(), fs.clone(), None, r"C:\Temp\Backups\Registry");

    let shared_key = r"HKCU\Software\ToolyTest\SharedKey";
    let absent_key = r"HKCU\Software\ToolyTest\AbsentKey";
    reg.create_key(shared_key).unwrap();
    reg.set_value(
        shared_key,
        "KeepMe",
        &RegistryValue::String("Intact".into()),
    )
    .unwrap();
    reg.set_value(shared_key, "Start", &RegistryValue::DWord(2))
        .unwrap();

    let targets = [
        RegistryBackupTarget::Values {
            key_path: shared_key.into(),
            value_names: vec!["Start".into(), "NewFlag".into()],
        },
        RegistryBackupTarget::FullKey(absent_key.into()),
    ];

    let op = atomic.execute_atomic_batch_mutation(&targets, "Batch Tweak", |r| {
        r.set_value(shared_key, "Start", &RegistryValue::DWord(4))?;
        r.set_value(shared_key, "NewFlag", &RegistryValue::DWord(1))?;
        r.create_key(absent_key)?;
        r.set_value(absent_key, "Policy", &RegistryValue::DWord(0))?;
        Ok(true)
    });
    assert!(op.success);
    assert_eq!(reg.get_u32(shared_key, "Start"), Some(4));
    assert_eq!(reg.get_u32(shared_key, "NewFlag"), Some(1));
    assert!(reg.key_exists(absent_key));

    // Exactly 1 RollbackRecord and UTF-16LE BOM .reg file
    let records = atomic.session_rollbacks();
    assert_eq!(records.len(), 1);
    let raw = fs.read_bytes(&records[0].backup_path).unwrap();
    assert_eq!(&raw[..2], &[0xFF, 0xFE]);

    // Rollback must restore Start=2, delete NewFlag, delete absent_key, and NEVER touch KeepMe
    assert!(atomic.rollback_by_id(&records[0].id).unwrap());
    assert_eq!(
        reg.get_string(shared_key, "KeepMe").as_deref(),
        Some("Intact")
    );
    assert_eq!(reg.get_u32(shared_key, "Start"), Some(2));
    assert!(!reg.value_exists(shared_key, "NewFlag"));
    assert!(!reg.key_exists(absent_key));
}

#[test]
fn elevation_guard_asserts_admin_state() {
    let fake = Arc::new(FakeElevation::new(false));
    let guard = ElevationGuard::new(Some(fake.clone()));
    assert!(!guard.is_elevated());
    assert!(guard.assert_elevated("Registry Repair").is_err());

    fake.set_elevated(true);
    assert!(guard.is_elevated());
    assert!(guard.assert_elevated("Registry Repair").is_ok());
    assert!(guard.assert_elevated("   ").is_err());
}

#[test]
fn elevation_guard_auto_relaunch_handles_uac_and_prevents_loops() {
    let fake = Arc::new(FakeElevation::new(true));
    let guard = ElevationGuard::new(Some(fake.clone()));

    // Already elevated -> proceed immediately with zero relaunch calls
    assert_eq!(
        guard.ensure_elevated_or_relaunch(&[]),
        StartupElevationDecision::Proceed
    );
    assert!(fake.relaunch_calls().is_empty());

    // Non-elevated first launch -> relaunches via UAC and appends sentinel flag
    fake.set_elevated(false);
    fake.set_relaunch_outcome(ElevationRelaunchOutcome::Relaunched);
    assert_eq!(
        guard.ensure_elevated_or_relaunch(&["--debug".into()]),
        StartupElevationDecision::Relaunched
    );
    assert_eq!(
        fake.relaunch_calls(),
        vec![vec![
            "--debug".to_string(),
            ELEVATED_RELAUNCH_FLAG.to_string()
        ]]
    );

    // User cancels UAC prompt -> CancelledByUser
    fake.set_relaunch_outcome(ElevationRelaunchOutcome::CancelledByUser);
    assert_eq!(
        guard.ensure_elevated_or_relaunch(&[]),
        StartupElevationDecision::CancelledByUser
    );

    // OS launch failure -> Failed
    fake.set_relaunch_outcome(ElevationRelaunchOutcome::Failed("access denied".into()));
    assert_eq!(
        guard.ensure_elevated_or_relaunch(&[]),
        StartupElevationDecision::Failed("access denied".into())
    );

    // Sentinel flag already present -> LoopBlocked without invoking ShellExecuteExW again
    let before = fake.relaunch_calls().len();
    assert_eq!(
        guard.ensure_elevated_or_relaunch(&[ELEVATED_RELAUNCH_FLAG.into()]),
        StartupElevationDecision::LoopBlocked
    );
    assert_eq!(fake.relaunch_calls().len(), before);
}

#[tokio::test]
async fn process_lock_guard_escalates_and_auto_restarts_non_daemons() {
    let runner = Arc::new(FakeProcessRunner::new());
    let fs = Arc::new(FakeFileSystem::new());
    let guard = ProcessLockGuard::new(runner.clone(), fs, None);

    runner.add_process(101, "OUTLOOK");
    runner.add_process(102, "OFFICECLICKTORUN");
    runner.set_graceful_close_succeeds(false);

    let ct = CancellationToken::new();
    {
        let (ok, _raii) = guard
            .acquire_restart_guard(
                &["OUTLOOK", "OFFICECLICKTORUN"],
                Some(Duration::from_millis(50)),
                true,
                &ct,
            )
            .await;
        assert!(ok);
        assert!(!runner.is_process_running("OUTLOOK"));
        assert!(!runner.is_process_running("OFFICECLICKTORUN"));
    }

    // Drop of RAII guard restarts OUTLOOK but NEVER restarts daemon OFFICECLICKTORUN
    let started = runner.started_processes();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].0, "OUTLOOK.exe");
}

#[tokio::test]
async fn resource_guard_validates_headroom_and_detects_manifest_tampering() {
    let fs = Arc::new(FakeFileSystem::new());
    let guard = ResourceGuard::new(fs.clone(), None);
    let ct = CancellationToken::new();

    assert_eq!(ResourceGuard::calculate_required_headroom(1000, 1.2), 1200);
    assert_eq!(ResourceGuard::calculate_required_headroom(0, 1.2), 0);

    fs.set_free_space(1000);
    assert!(
        guard
            .validate_disk_space("C:\\Dest", 900, DEFAULT_HEADROOM_MULTIPLIER)
            .is_err()
    );
    fs.set_free_space(1200);
    assert!(
        guard
            .validate_disk_space("C:\\Dest", 900, DEFAULT_HEADROOM_MULTIPLIER)
            .is_ok()
    );

    fs.write_bytes(r"C:\Data\doc1.txt", b"hello tooly").unwrap();
    fs.write_bytes(r"C:\Data\doc2.txt", b"second file").unwrap();

    let manifest = guard
        .generate_cleanup_manifest(
            r"C:\Data",
            &[r"C:\Data\doc1.txt".into(), r"C:\Data\doc2.txt".into()],
            &ct,
        )
        .await
        .unwrap();
    assert_eq!(manifest.files.len(), 2);

    let valid = guard.validate_manifest(&manifest, &ct).await.unwrap();
    assert!(valid.is_valid);
    assert_eq!(valid.matched_files, 2);

    // Tamper with doc1 and delete doc2
    fs.write_bytes(r"C:\Data\doc1.txt", b"TAMPERED!!").unwrap();
    fs.delete_file(r"C:\Data\doc2.txt").unwrap();
    let tampered = guard.validate_manifest(&manifest, &ct).await.unwrap();
    assert!(!tampered.is_valid);
    assert_eq!(tampered.mismatched_files.len(), 1);
    assert_eq!(tampered.missing_files.len(), 1);
}

#[test]
fn formatters_enforce_ascii_and_reject_control_char_injection() {
    assert_eq!(sanitize_ascii("Hello\n\tWorld"), "Hello World");
    assert_eq!(quote_windows_arg("simple").unwrap(), "\"simple\"");
    assert_eq!(quote_windows_arg(r#"a"b\"#).unwrap(), r#""a\"b\\""#);
    assert!(quote_windows_arg("bad\narg").is_err());
}
