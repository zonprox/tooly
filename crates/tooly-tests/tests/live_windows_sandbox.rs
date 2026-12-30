//! Opt-in live Windows host verification tests.
//! Every test isolates state inside a UUID-scoped HKCU key and `%TEMP%` directory
//! with RAII Drop cleanup guaranteeing zero host residue.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;
use tooly_core::ToolyError;
use tooly_core::domains::tuning::{TuningService, is_protected_appx};
use tooly_core::domains::updater::SelfUpdateService;
use tooly_core::models::{
    BrowserDebloatPlan, BrowserOptionId, BrowserSelection, LogLevel, POST_UPDATE_FLAG,
    SupportedBrowser, TOOLY_LATEST_RELEASE_API_URL, TweakApplyState, WindowsDebloatPlan,
};
use tooly_core::safety::{
    AtomicRegistryService, ProcessLockGuard, RegistryBackupTarget, ResourceGuard,
};
use tooly_core::traits::{
    ActivityLogger, ElevationService, FileSystemService, HostIdentityProvider, NetworkService,
    ProcessRunner, RegistryService, RegistryValue, SystemTelemetryService, WmiService,
};
use tooly_win::{
    FileActivityLogger, WinElevationService, WinFileSystemService, WinHostIdentityProvider,
    WinNetworkService, WinProcessRunner, WinRegistryService, WinTelemetryService, WinWmiService,
};
use uuid::Uuid;

struct RegCleanupGuard {
    reg: Arc<WinRegistryService>,
    key_path: String,
}

impl Drop for RegCleanupGuard {
    fn drop(&mut self) {
        if self.reg.key_exists(&self.key_path) {
            let _ = self.reg.delete_key(&self.key_path, true);
        }
    }
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_registry_atomic_rollback_and_zero_residue() {
    let reg = Arc::new(WinRegistryService::new());
    let fs = Arc::new(WinFileSystemService::new());
    let tmp = TempDir::new().unwrap();
    let sandbox_key = format!(r"HKCU\Software\Tooly_LiveTest_{}", Uuid::new_v4().simple());
    let _guard = RegCleanupGuard {
        reg: reg.clone(),
        key_path: sandbox_key.clone(),
    };

    reg.create_key(&sandbox_key).unwrap();
    reg.set_value(&sandbox_key, "Original", &RegistryValue::DWord(77))
        .unwrap();

    let atomic = AtomicRegistryService::new(
        reg.clone(),
        fs,
        None,
        tmp.path().to_string_lossy().into_owned(),
    );

    let res = atomic.execute_atomic_mutation(&sandbox_key, "Live Rollback Check", |r| {
        r.set_value(&sandbox_key, "Original", &RegistryValue::DWord(999))?;
        r.set_value(&sandbox_key, "Rogue", &RegistryValue::String("bad".into()))?;
        Ok(false)
    });
    assert!(!res.success);
    assert_eq!(reg.get_u32(&sandbox_key, "Original"), Some(77));
    assert!(!reg.value_exists(&sandbox_key, "Rogue"));
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_filesystem_sha256_shortcut_and_logger() {
    let fs = Arc::new(WinFileSystemService::new());
    let tmp = TempDir::new().unwrap();
    let logger = FileActivityLogger::new(Some(tmp.path()));
    logger.log(LogLevel::Info, "LiveTest", "Hello live Windows");

    let log_file = logger.current_log_file_path();
    assert!(log_file.exists());
    let log_bytes = std::fs::read(&log_file).unwrap();
    assert!(!log_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));

    let sample = tmp.path().join("sample.bin");
    let sample_str = sample.to_string_lossy().into_owned();
    fs.write_bytes(&sample_str, b"tooly-live-sha256").unwrap();

    let rg = ResourceGuard::new(fs.clone(), None);
    let ct = CancellationToken::new();
    let h1 = rg.compute_sha256(&sample_str, &ct).await.unwrap();
    assert_eq!(h1.len(), 64);

    // Genuine COM IShellLinkW .lnk creation
    let lnk = tmp.path().join("ToolyTest.lnk");
    fs.create_shortcut(
        &lnk.to_string_lossy(),
        r"C:\Windows\System32\notepad.exe",
        None,
    )
    .unwrap();
    assert!(lnk.exists());
    assert!(std::fs::metadata(&lnk).unwrap().len() > 64);
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_process_network_wmi_security_and_telemetry() {
    let runner = Arc::new(WinProcessRunner::new());
    let ct = CancellationToken::new();
    let res = runner
        .run_async(
            "cmd.exe",
            "/c echo tooly_ok",
            None,
            Duration::from_secs(10),
            ct.clone(),
        )
        .await
        .unwrap();
    assert_eq!(res.exit_code, 0);
    assert!(res.stdout.contains("tooly_ok"));

    let net = Arc::new(WinNetworkService::new(runner));
    assert!(net.ping_host("127.0.0.1", Duration::from_secs(2)).await);
    let _adapters = net.get_adapters();

    let wmi = WinWmiService::new();
    let os_rows = wmi
        .query("SELECT Caption FROM Win32_OperatingSystem", r"root\cimv2")
        .unwrap();
    assert!(!os_rows.is_empty());

    let host_id = WinHostIdentityProvider::new();
    assert!(!host_id.current_username().is_empty());
    assert!(!host_id.local_administrators_members().is_empty());

    let _elevated = WinElevationService::new().is_elevated();

    let tel = WinTelemetryService::new(net);
    let snap = tel.get_snapshot_async(ct).await;
    assert!(!snap.os_description.is_empty());
    assert!(snap.memory_total_bytes > 0);
    assert!(snap.system_drive_total_bytes > 0);
}

struct PanicSafeRollbackGuard {
    atomic: Arc<AtomicRegistryService>,
    record_id: Option<String>,
}

impl PanicSafeRollbackGuard {
    fn arm(&mut self, record_id: String) {
        self.record_id = Some(record_id);
    }

    fn rollback_now(&mut self) -> bool {
        if let Some(id) = self.record_id.take() {
            self.atomic.rollback_by_id(&id).unwrap_or(false)
        } else {
            true
        }
    }
}

impl Drop for PanicSafeRollbackGuard {
    fn drop(&mut self) {
        if let Some(id) = self.record_id.take() {
            let _ = self.atomic.rollback_by_id(&id);
        }
    }
}

fn snapshot_key_values(
    reg: &WinRegistryService,
    key_path: &str,
) -> (bool, BTreeMap<String, RegistryValue>) {
    if !reg.key_exists(key_path) {
        return (false, BTreeMap::new());
    }
    let mut map = BTreeMap::new();
    for name in reg.value_names(key_path) {
        if let Some(val) = reg.get_value(key_path, &name) {
            map.insert(name, val);
        }
    }
    (true, map)
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_tweak_scan_apply_rollback_and_zero_residue() {
    let reg = Arc::new(WinRegistryService::new());
    let fs = Arc::new(WinFileSystemService::new());
    let runner = Arc::new(WinProcessRunner::new());
    let wmi = Arc::new(WinWmiService::new());
    let tmp = TempDir::new().unwrap();
    let backup_dir = tmp.path().join("RegBackups");
    let atomic = Arc::new(AtomicRegistryService::new(
        reg.clone(),
        fs.clone(),
        None,
        backup_dir.to_string_lossy().into_owned(),
    ));
    let lock = Arc::new(ProcessLockGuard::new(runner.clone(), fs.clone(), None));
    let tuning = TuningService::new(
        runner.clone(),
        fs.clone(),
        reg.clone(),
        atomic.clone(),
        lock,
        Some(wmi),
        None,
    );
    let ct = CancellationToken::new();
    let is_elevated = WinElevationService::new().is_elevated();

    // 1. Live full host discovery (OS build, Win10/11 tweaks, services, AppX bloat, Chrome/Edge)
    let env = tuning.scan_full("", &ct).await.unwrap();
    assert!(env.os_build.is_some(), "Expected live OS build from HKLM");
    assert!(env.bloat_scanned);
    assert!(!env.tweaks.is_empty());
    assert!(env.bloat_apps.len() >= 120);
    assert!(env.bloat_apps.iter().all(|a| !is_protected_appx(&a.id)));
    assert_eq!(env.browsers.len(), 2);

    let applied_count = env
        .tweaks
        .iter()
        .filter(|t| t.state == TweakApplyState::Applied)
        .count();
    let detected_bloat: Vec<_> = env.bloat_apps.iter().filter(|a| a.is_detected()).collect();
    let installed_browsers: Vec<String> = env
        .browsers
        .iter()
        .map(|b| {
            format!(
                "{}={}({} pol)",
                b.browser.short_name(),
                if b.installed { "installed" } else { "missing" },
                b.managed_policy_count
            )
        })
        .collect();
    println!(
        "[LIVE TWEAK SCAN] elevated={is_elevated} os_build={:?} win11={} tweaks={applied_count}/{} services={} bloat={}/{} browsers=[{}]",
        env.os_build,
        env.is_windows_11,
        env.tweaks.len(),
        env.services.len(),
        detected_bloat.len(),
        env.bloat_apps.len(),
        installed_browsers.join(", ")
    );
    for app in &detected_bloat {
        println!(
            "  [BLOAT] {} ({}) user={} prov={} desktop={}",
            app.display_name,
            app.id,
            app.installed_for_user,
            app.provisioned_online,
            app.installed_desktop
        );
    }

    // 2. Live Windows Registry batch value-level backup + 1-click rollback in UUID HKCU sandbox
    let shared_key = format!(
        r"HKCU\Software\Tooly_LiveTweakShared_{}",
        Uuid::new_v4().simple()
    );
    let new_key = format!(
        r"HKCU\Software\Tooly_LiveTweakNew_{}",
        Uuid::new_v4().simple()
    );
    let _g1 = RegCleanupGuard {
        reg: reg.clone(),
        key_path: shared_key.clone(),
    };
    let _g2 = RegCleanupGuard {
        reg: reg.clone(),
        key_path: new_key.clone(),
    };
    reg.create_key(&shared_key).unwrap();
    reg.set_value(
        &shared_key,
        "KeepMe",
        &RegistryValue::String("Intact".into()),
    )
    .unwrap();
    reg.set_value(&shared_key, "Start", &RegistryValue::DWord(2))
        .unwrap();

    let batch_targets = [
        RegistryBackupTarget::Values {
            key_path: shared_key.clone(),
            value_names: vec!["Start".into(), "AddedFlag".into()],
        },
        RegistryBackupTarget::FullKey(new_key.clone()),
    ];
    let batch_op = atomic.execute_atomic_batch_mutation(&batch_targets, "Live Batch Check", |r| {
        r.set_value(&shared_key, "Start", &RegistryValue::DWord(4))?;
        r.set_value(&shared_key, "AddedFlag", &RegistryValue::DWord(1))?;
        r.create_key(&new_key)?;
        r.set_value(&new_key, "Policy", &RegistryValue::DWord(0))?;
        Ok(true)
    });
    assert!(batch_op.success);
    assert_eq!(reg.get_u32(&shared_key, "Start"), Some(4));
    assert_eq!(reg.get_u32(&shared_key, "AddedFlag"), Some(1));
    assert!(reg.key_exists(&new_key));

    let batch_rb_id = atomic.session_rollbacks().last().unwrap().id.clone();
    assert!(atomic.rollback_by_id(&batch_rb_id).unwrap());
    assert_eq!(
        reg.get_string(&shared_key, "KeepMe").as_deref(),
        Some("Intact")
    );
    assert_eq!(reg.get_u32(&shared_key, "Start"), Some(2));
    assert!(!reg.value_exists(&shared_key, "AddedFlag"));
    assert!(!reg.key_exists(&new_key));
    println!("[LIVE BATCH REGISTRY] Value-level apply + 1-click rollback verified OK");

    // 3. Live safe HKCU-only tweak apply -> probe Applied -> immediate panic-safe 1-click rollback
    let hkcu_candidates: &[(&str, &str)] = &[
        (
            "taskbar_end_task",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings",
        ),
        (
            "classic_context_menu",
            r"HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}",
        ),
        (
            "show_hidden_files",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        ),
        (
            "explorer_to_this_pc",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        ),
        (
            "show_file_extensions",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        ),
    ];

    if let Some(&(tweak_id, inspect_key)) = hkcu_candidates.iter().find(|&&(id, _)| {
        env.tweaks
            .iter()
            .any(|t| t.id == id && t.state == TweakApplyState::Default)
    }) {
        let before_snap = snapshot_key_values(&reg, inspect_key);
        let mut guard = PanicSafeRollbackGuard {
            atomic: atomic.clone(),
            record_id: None,
        };

        let receipt = tuning
            .run_windows_debloat(
                &WindowsDebloatPlan {
                    tweak_ids: vec![tweak_id.into()],
                    service_ids: Vec::new(),
                    bloat_app_ids: Vec::new(),
                    bloat_all_users: false,
                    restart_explorer: false,
                    create_restore_point: false,
                },
                "",
                &ct,
            )
            .await
            .unwrap();
        assert!(receipt.success);
        let rb_id = atomic.session_rollbacks().last().unwrap().id.clone();
        guard.arm(rb_id);

        let mid = tuning.scan_fast("");
        let mid_tw = mid.tweaks.iter().find(|t| t.id == tweak_id).unwrap();
        assert_eq!(mid_tw.state, TweakApplyState::Applied);

        assert!(guard.rollback_now());
        let after_snap = snapshot_key_values(&reg, inspect_key);
        assert_eq!(
            before_snap, after_snap,
            "Host HKCU state for '{tweak_id}' was not restored identically"
        );
        let post = tuning.scan_fast("");
        let post_tw = post.tweaks.iter().find(|t| t.id == tweak_id).unwrap();
        assert_eq!(post_tw.state, TweakApplyState::Default);
        println!(
            "[LIVE HKCU TWEAK] Applied '{tweak_id}', verified Applied, rolled back & restored exact pre-test state OK"
        );
    }

    // 4. Protected AppX denylist rejects Microsoft.WindowsStore without touching host
    let bad_appx = tuning
        .run_windows_debloat(
            &WindowsDebloatPlan {
                tweak_ids: Vec::new(),
                service_ids: Vec::new(),
                bloat_app_ids: vec!["Microsoft.WindowsStore".into()],
                bloat_all_users: true,
                restart_explorer: false,
                create_restore_point: false,
            },
            "",
            &ct,
        )
        .await;
    assert!(matches!(bad_appx, Err(ToolyError::SecurityViolation(_))));
    println!("[LIVE APPX DENYLIST] Protected Microsoft.WindowsStore blocked cleanly OK");

    // 5. Real UTF-16LE .reg export for Chrome & Edge into TempDir (auto-cleaned on drop)
    for &browser in SupportedBrowser::ALL {
        let out_file = tmp.path().join(format!(
            "live_{}_policies.reg",
            browser.short_name().to_ascii_lowercase()
        ));
        let out_str = out_file.to_string_lossy().into_owned();
        let count = tuning
            .export_browser_policies_reg(
                &BrowserSelection {
                    browser,
                    option_ids: BrowserOptionId::ALL.to_vec(),
                    remove_obsolete: true,
                },
                &out_str,
            )
            .unwrap();
        assert!(count >= 30);
        let raw = std::fs::read(&out_file).unwrap();
        assert_eq!(&raw[..2], &[0xFF, 0xFE]);
        let u16s: Vec<u16> = raw[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        let text = String::from_utf16(&u16s).unwrap();
        assert!(text.contains("Windows Registry Editor Version 5.00"));
        assert!(text.contains("ExtensionInstallForcelist"));
    }
    println!("[LIVE BROWSER .REG EXPORT] Chrome & Edge UTF-16LE .reg export verified OK");

    // 6. Optional elevated live HKLM Browser Telemetry policy round-trip (non-extension, instant rollback)
    if is_elevated {
        let target_browser = env
            .browsers
            .iter()
            .find(|b| b.installed)
            .map(|b| b.browser)
            .unwrap_or(SupportedBrowser::Edge);
        let policy_root = target_browser.policy_root();
        let before_pol = snapshot_key_values(&reg, policy_root);
        let mut pol_guard = PanicSafeRollbackGuard {
            atomic: atomic.clone(),
            record_id: None,
        };

        let receipt = tuning.run_browser_debloat(&BrowserDebloatPlan {
            browsers: vec![BrowserSelection {
                browser: target_browser,
                option_ids: vec![BrowserOptionId::Telemetry],
                remove_obsolete: false,
            }],
        });
        assert!(receipt.success);
        let rb_id = atomic.session_rollbacks().last().unwrap().id.clone();
        pol_guard.arm(rb_id);

        let mid = tuning.scan_fast("");
        let b_mid = mid
            .browsers
            .iter()
            .find(|b| b.browser == target_browser)
            .unwrap();
        let tel_opt = b_mid
            .options
            .iter()
            .find(|o| o.id == BrowserOptionId::Telemetry)
            .unwrap();
        assert!(tel_opt.is_fully_applied());

        assert!(pol_guard.rollback_now());
        let after_pol = snapshot_key_values(&reg, policy_root);
        assert_eq!(
            before_pol, after_pol,
            "Host HKLM browser policy key was not restored identically"
        );
        println!(
            "[LIVE HKLM BROWSER POLICY] Applied {} Telemetry policies, verified Active, rolled back identically OK",
            target_browser.short_name()
        );
    } else {
        println!("[LIVE HKLM BROWSER POLICY] Skipped HKLM write (process is not elevated)");
    }
}

#[tokio::test]
#[ignore = "live-windows"]
async fn live_windows_self_updater_atomic_swap_and_zero_residue() {
    use sha2::{Digest, Sha256};
    use tooly_tests::doubles::{FakeNetwork, FakeProcessRunner};

    let fs = Arc::new(WinFileSystemService::new());
    let net = Arc::new(FakeNetwork::new(Some(fs.clone())));
    let runner = Arc::new(FakeProcessRunner::new());
    let rg = Arc::new(ResourceGuard::new(fs.clone(), None));
    let tmp = TempDir::new().unwrap();

    let exe_path = tmp.path().join("tooly.exe");
    let exe_str = exe_path.to_string_lossy().into_owned();
    let settings_str = tmp
        .path()
        .join("updater.json")
        .to_string_lossy()
        .into_owned();

    let old_bytes = b"MZ_LIVE_OLD_BINARY_020";
    let new_bytes = b"MZ_LIVE_NEW_BINARY_030_SHA256_VERIFIED";
    let new_sha = hex::encode_upper(Sha256::digest(new_bytes));
    fs.write_bytes(&exe_str, old_bytes).unwrap();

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
        new_bytes.len()
    );
    net.set_download_payload(TOOLY_LATEST_RELEASE_API_URL, release_json.into_bytes());
    net.set_download_payload(exe_url, new_bytes.to_vec());
    net.set_download_payload(
        sums_url,
        format!(
            "{}  tooly-v0.3.0-x86_64.exe\n",
            new_sha.to_ascii_lowercase()
        )
        .into_bytes(),
    );

    let updater = SelfUpdateService::new(net, fs.clone(), runner.clone(), rg, None).with_overrides(
        "0.2.0",
        TOOLY_LATEST_RELEASE_API_URL,
        Some(exe_str.clone()),
        Some(settings_str.clone()),
    );
    let ct = CancellationToken::new();

    let check = updater.check_for_updates(&ct).await.unwrap();
    assert!(check.update_available);
    let rel = check.release.unwrap();

    let applied = updater.apply_update(&rel, true, &ct).await.unwrap();
    assert!(applied.relaunched);
    assert_eq!(applied.verified_sha256, new_sha);
    assert_eq!(std::fs::read(&exe_path).unwrap(), new_bytes);
    assert_eq!(std::fs::read(format!("{exe_str}.old")).unwrap(), old_bytes);
    assert!(!std::path::Path::new(&format!("{exe_str}.new")).exists());
    assert_eq!(
        runner.started_processes(),
        vec![(exe_str.clone(), Some(POST_UPDATE_FLAG.to_string()))]
    );

    assert_eq!(updater.cleanup_stale_update_artifacts(), 1);
    assert!(!std::path::Path::new(&format!("{exe_str}.old")).exists());
    println!("[LIVE SELF-UPDATER] SHA-256 verified atomic swap, relaunch & cleanup OK");
}
