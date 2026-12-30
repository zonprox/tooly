use crate::domains::tuning::appx_catalog::{
    BLOAT_APP_CATALOG, find_bloat_app_spec, is_protected_appx, validate_appx_id,
};
use crate::domains::tuning::system_catalog::{
    BLOAT_SERVICE_CATALOG, BloatServiceSpec, RegMutation, SYSTEM_TWEAK_CATALOG, SystemTweakSpec,
    TELEMETRY_SCHEDULED_TASKS, TweakSideEffect, build_matches, find_service_spec, find_tweak_spec,
    service_registry_key,
};
use crate::models::{
    BloatAppStatus, BloatRemovalKind, BloatServiceState, BloatServiceStatus, SystemTweakStatus,
    TweakApplyState, WindowsDebloatPlan, WindowsDebloatReceipt,
};
use crate::safety::{AtomicRegistryService, RegistryBackupTarget};
use crate::traits::{
    ActivityLogger, FileSystemService, ProcessRunner, RegistryService, RegistryValue, WmiService,
    WmiValue,
};
use crate::{Result, ToolyError};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const CMD_TIMEOUT: Duration = Duration::from_secs(60);
const APPX_SCAN_TIMEOUT: Duration = Duration::from_secs(90);
const APPX_REMOVE_TIMEOUT: Duration = Duration::from_secs(120);

pub fn inspect_tweaks(reg: &dyn RegistryService, os_build: Option<u32>) -> Vec<SystemTweakStatus> {
    SYSTEM_TWEAK_CATALOG
        .iter()
        .filter(|spec| build_matches(os_build, spec.min_build, spec.max_build))
        .map(|spec| SystemTweakStatus {
            id: spec.id.to_string(),
            title: spec.title.to_string(),
            tag: spec.tag.to_string(),
            category: spec.category,
            default_recommended: spec.default_recommended,
            requires_explorer_restart: spec.requires_explorer_restart,
            state: probe_tweak_state(reg, spec),
        })
        .collect()
}

pub fn inspect_services(
    reg: &dyn RegistryService,
    os_build: Option<u32>,
) -> Vec<BloatServiceStatus> {
    BLOAT_SERVICE_CATALOG
        .iter()
        .filter(|spec| build_matches(os_build, spec.min_build, None))
        .filter(|spec| service_spec_present(reg, spec))
        .map(|spec| {
            let all_disabled_or_target = spec.services.iter().all(|entry| {
                let key = service_registry_key(entry.name);
                if !reg.key_exists(&key) {
                    return true;
                }
                reg.get_u32(&key, "Start")
                    .is_some_and(|v| v >= entry.disable_start)
            });
            BloatServiceStatus {
                id: spec.id.to_string(),
                title: spec.title.to_string(),
                service_names: spec.services.iter().map(|s| s.name.to_string()).collect(),
                target_label: spec.target_label.to_string(),
                default_recommended: spec.default_recommended,
                state: if all_disabled_or_target {
                    BloatServiceState::DisabledOrManual
                } else {
                    BloatServiceState::Active
                },
            }
        })
        .collect()
}

pub async fn scan_bloat_apps(
    runner: &dyn ProcessRunner,
    fs: &dyn FileSystemService,
    reg: &dyn RegistryService,
    logger: Option<&dyn ActivityLogger>,
    ct: &CancellationToken,
) -> Result<Vec<BloatAppStatus>> {
    if ct.is_cancelled() {
        return Err(ToolyError::Cancelled);
    }

    let script = concat!(
        "$u = $null; try { $u = Get-AppxPackage -AllUsers -ErrorAction Stop } catch {}; ",
        "if (-not $u) { try { $u = Get-AppxPackage -ErrorAction SilentlyContinue } catch {} }; ",
        "foreach ($p in $u) { if ($p.Name) { Write-Output ('U|' + $p.Name) } }; ",
        "$prov = $null; try { $prov = Get-AppxProvisionedPackage -Online -ErrorAction Stop } catch {}; ",
        "foreach ($p in $prov) { if ($p.DisplayName) { Write-Output ('P|' + $p.DisplayName) } }"
    );
    let args = format!("-NoProfile -NonInteractive -Command \"{script}\"");
    let exec = runner
        .run_async("powershell.exe", &args, None, APPX_SCAN_TIMEOUT, ct.clone())
        .await?;

    let mut installed_names: HashSet<String> = HashSet::new();
    let mut provisioned_names: HashSet<String> = HashSet::new();
    for line in exec.stdout.lines() {
        let trimmed = line.trim();
        if let Some(name) = trimmed.strip_prefix("U|") {
            let clean = name.trim();
            if !clean.is_empty() && !is_protected_appx(clean) {
                installed_names.insert(clean.to_ascii_lowercase());
            }
        } else if let Some(name) = trimmed.strip_prefix("P|") {
            let clean = name.trim();
            if !clean.is_empty() && !is_protected_appx(clean) {
                provisioned_names.insert(clean.to_ascii_lowercase());
            }
        }
    }

    let onedrive_desktop = is_onedrive_desktop_installed(fs, reg);
    let copilot_desktop = is_copilot_desktop_installed(reg);

    let mut statuses = Vec::with_capacity(BLOAT_APP_CATALOG.len());
    for spec in BLOAT_APP_CATALOG {
        if is_protected_appx(spec.id) {
            continue;
        }
        let inst = spec
            .package_ids
            .iter()
            .any(|pkg| package_set_matches(&installed_names, pkg));
        let prov = spec
            .package_ids
            .iter()
            .any(|pkg| package_set_matches(&provisioned_names, pkg));
        let installed_desktop = match spec.removal_kind {
            BloatRemovalKind::OneDrive => onedrive_desktop,
            BloatRemovalKind::Copilot => copilot_desktop,
            BloatRemovalKind::Appx => false,
        };
        statuses.push(BloatAppStatus {
            id: spec.id.to_string(),
            display_name: spec.display_name.to_string(),
            category: spec.category,
            removal_kind: spec.removal_kind,
            safe_recommended: spec.safe_recommended,
            installed_for_user: inst,
            provisioned_online: prov,
            installed_desktop,
        });
    }

    statuses.sort_by(|a, b| {
        b.is_detected()
            .cmp(&a.is_detected())
            .then_with(|| b.safe_recommended.cmp(&a.safe_recommended))
            .then_with(|| {
                a.display_name
                    .to_ascii_lowercase()
                    .cmp(&b.display_name.to_ascii_lowercase())
            })
    });

    let detected_count = statuses.iter().filter(|s| s.is_detected()).count();
    if let Some(l) = logger {
        l.info(
            "WindowsDebloat",
            format!(
                "Scanned bloatware catalog: {detected_count}/{} app(s) detected on host.",
                statuses.len()
            ),
        );
    }

    Ok(statuses)
}

#[allow(clippy::too_many_arguments)]
pub async fn run_windows_debloat(
    reg: &dyn RegistryService,
    fs: &dyn FileSystemService,
    atomic_registry: &AtomicRegistryService,
    runner: &dyn ProcessRunner,
    wmi: Option<&dyn WmiService>,
    logger: Option<&dyn ActivityLogger>,
    plan: &WindowsDebloatPlan,
    os_build: Option<u32>,
    ct: &CancellationToken,
) -> Result<WindowsDebloatReceipt> {
    if ct.is_cancelled() {
        return Err(ToolyError::Cancelled);
    }

    let mut tweaks: Vec<&'static SystemTweakSpec> = Vec::new();
    let mut seen_tw = HashSet::new();
    for id in &plan.tweak_ids {
        if let Some(spec) = find_tweak_spec(id)
            && build_matches(os_build, spec.min_build, spec.max_build)
            && seen_tw.insert(spec.id)
        {
            tweaks.push(spec);
        }
    }

    let mut services: Vec<&'static BloatServiceSpec> = Vec::new();
    let mut seen_sv = HashSet::new();
    for id in &plan.service_ids {
        if let Some(spec) = find_service_spec(id)
            && build_matches(os_build, spec.min_build, None)
            && service_spec_present(reg, spec)
            && seen_sv.insert(spec.id)
        {
            services.push(spec);
        }
    }

    // Validate all requested bloatware identifiers upfront (fail loud on protected/unsafe IDs).
    for app_id in &plan.bloat_app_ids {
        validate_appx_id(app_id)?;
        if let Some(spec) = find_bloat_app_spec(app_id) {
            for pkg in spec.package_ids {
                validate_appx_id(pkg)?;
            }
        }
    }

    let mut restore_point_created = false;
    if plan.create_restore_point
        && let Some(w) = wmi
    {
        restore_point_created = try_create_restore_point(w, logger);
    }

    let mut failed: Vec<(String, String)> = Vec::new();
    let mut applied_tweak_ids = Vec::new();
    let mut disabled_service_ids = Vec::new();
    let mut backup_path = None;

    // 1. Atomic batch registry mutation for all tweaks + service Start values
    let backup_targets = collect_backup_targets(reg, &tweaks, &services, false);
    if !backup_targets.is_empty() {
        let desc = format!(
            "Windows Debloat ({} tweaks, {} services)",
            tweaks.len(),
            services.len()
        );
        let op = atomic_registry.execute_atomic_batch_mutation(&backup_targets, &desc, |r| {
            for spec in &tweaks {
                for m in spec.apply_ops {
                    apply_reg_mutation(r, *m)?;
                }
            }
            for spec in &services {
                for entry in spec.services {
                    let key = service_registry_key(entry.name);
                    if r.key_exists(&key) {
                        r.set_value(&key, "Start", &RegistryValue::DWord(entry.disable_start))?;
                    }
                }
            }
            Ok(true)
        });
        backup_path = op.backup_path.clone();
        if op.success {
            applied_tweak_ids.extend(tweaks.iter().map(|t| t.id.to_string()));
            disabled_service_ids.extend(services.iter().map(|s| s.id.to_string()));
        } else {
            failed.push(("RegistryBatch".into(), op.message));
        }
    }

    // 2. Side effects: telemetry scheduled tasks + best-effort sc.exe stop for disabled services
    if failed.is_empty() {
        if tweaks
            .iter()
            .any(|t| t.side_effect == Some(TweakSideEffect::TelemetryScheduledTasks))
        {
            set_telemetry_tasks(runner, true, ct).await?;
        }
        for spec in &services {
            for entry in spec.services {
                if ct.is_cancelled() {
                    return Err(ToolyError::Cancelled);
                }
                if entry.disable_start == 4 {
                    let _ = runner
                        .run_async(
                            "sc.exe",
                            &format!("stop {}", entry.name),
                            None,
                            Duration::from_secs(15),
                            ct.clone(),
                        )
                        .await;
                }
            }
        }
    }

    // 3. Remove selected bloatware packages (one-by-one with cancellation support)
    let mut removed_app_ids = Vec::new();
    for app_id in &plan.bloat_app_ids {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }
        match remove_bloat_app(
            runner,
            fs,
            reg,
            atomic_registry,
            app_id,
            plan.bloat_all_users,
            ct,
        )
        .await
        {
            Ok(()) => removed_app_ids.push(app_id.clone()),
            Err(err) => failed.push((app_id.clone(), err.to_string())),
        }
    }

    // 4. Optional Explorer restart when UI/Shell tweaks were applied
    let needs_explorer = tweaks.iter().any(|t| t.requires_explorer_restart);
    let explorer_restarted =
        if plan.restart_explorer && needs_explorer && !applied_tweak_ids.is_empty() {
            restart_explorer(runner, ct).await
        } else {
            false
        };

    let success = failed.is_empty();
    let summary = format!(
        "{} tweaks, {} svcs, {} apps{}",
        applied_tweak_ids.len(),
        disabled_service_ids.len(),
        removed_app_ids.len(),
        if failed.is_empty() {
            String::new()
        } else {
            format!(" ({} failed)", failed.len())
        }
    );

    if let Some(l) = logger {
        if success {
            l.success("WindowsDebloat", format!("Completed: {summary}"));
        } else {
            l.warn("WindowsDebloat", format!("Finished with issues: {summary}"));
        }
    }

    Ok(WindowsDebloatReceipt {
        applied_tweak_ids,
        disabled_service_ids,
        removed_app_ids,
        failed,
        backup_path,
        explorer_restarted,
        restore_point_created,
        success,
        summary,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn revert_windows_debloat(
    reg: &dyn RegistryService,
    atomic_registry: &AtomicRegistryService,
    runner: &dyn ProcessRunner,
    logger: Option<&dyn ActivityLogger>,
    tweak_ids: &[String],
    service_ids: &[String],
    restart_exp: bool,
    ct: &CancellationToken,
) -> Result<WindowsDebloatReceipt> {
    if ct.is_cancelled() {
        return Err(ToolyError::Cancelled);
    }

    let tweaks: Vec<&'static SystemTweakSpec> = tweak_ids
        .iter()
        .filter_map(|id| find_tweak_spec(id))
        .collect();
    let services: Vec<&'static BloatServiceSpec> = service_ids
        .iter()
        .filter_map(|id| find_service_spec(id))
        .filter(|s| service_spec_present(reg, s))
        .collect();

    let backup_targets = collect_backup_targets(reg, &tweaks, &services, true);
    let mut failed = Vec::new();
    let mut reverted_tweaks = Vec::new();
    let mut reverted_services = Vec::new();
    let mut backup_path = None;

    if !backup_targets.is_empty() {
        let desc = format!(
            "Revert Windows Debloat ({} tweaks, {} services)",
            tweaks.len(),
            services.len()
        );
        let op = atomic_registry.execute_atomic_batch_mutation(&backup_targets, &desc, |r| {
            for spec in &tweaks {
                for m in spec.revert_ops {
                    apply_reg_mutation(r, *m)?;
                }
            }
            for spec in &services {
                for entry in spec.services {
                    let key = service_registry_key(entry.name);
                    if r.key_exists(&key) {
                        r.set_value(&key, "Start", &RegistryValue::DWord(entry.revert_start))?;
                    }
                }
            }
            Ok(true)
        });
        backup_path = op.backup_path.clone();
        if op.success {
            reverted_tweaks.extend(tweaks.iter().map(|t| t.id.to_string()));
            reverted_services.extend(services.iter().map(|s| s.id.to_string()));
        } else {
            failed.push(("RevertBatch".into(), op.message));
        }
    }

    if failed.is_empty()
        && tweaks
            .iter()
            .any(|t| t.side_effect == Some(TweakSideEffect::TelemetryScheduledTasks))
    {
        set_telemetry_tasks(runner, false, ct).await?;
    }

    let needs_explorer = tweaks.iter().any(|t| t.requires_explorer_restart);
    let explorer_restarted = if restart_exp && needs_explorer && !reverted_tweaks.is_empty() {
        restart_explorer(runner, ct).await
    } else {
        false
    };

    let success = failed.is_empty();
    let summary = format!(
        "Reverted {} tweaks, {} svcs",
        reverted_tweaks.len(),
        reverted_services.len()
    );
    if let Some(l) = logger {
        if success {
            l.success("WindowsDebloat", &summary);
        } else {
            l.warn("WindowsDebloat", format!("Revert partial: {summary}"));
        }
    }

    Ok(WindowsDebloatReceipt {
        applied_tweak_ids: reverted_tweaks,
        disabled_service_ids: reverted_services,
        removed_app_ids: Vec::new(),
        failed,
        backup_path,
        explorer_restarted,
        restore_point_created: false,
        success,
        summary,
    })
}

pub async fn restart_explorer(runner: &dyn ProcessRunner, ct: &CancellationToken) -> bool {
    if ct.is_cancelled() {
        return false;
    }
    let _ = runner.stop_process("explorer", Duration::from_secs(5), true);
    tokio::time::sleep(Duration::from_millis(350)).await;
    runner.start_process("explorer.exe", None)
}

fn service_spec_present(reg: &dyn RegistryService, spec: &BloatServiceSpec) -> bool {
    spec.services
        .iter()
        .any(|entry| reg.key_exists(&service_registry_key(entry.name)))
}

fn probe_tweak_state(reg: &dyn RegistryService, spec: &SystemTweakSpec) -> TweakApplyState {
    if spec.apply_ops.is_empty() {
        return TweakApplyState::Default;
    }
    let mut matched = 0usize;
    for op in spec.apply_ops {
        let is_match = match *op {
            RegMutation::SetDWord { key, name, value } => reg.get_u32(key, name) == Some(value),
            RegMutation::SetString { key, name, value } => {
                reg.get_string(key, name).as_deref() == Some(value)
            }
            RegMutation::DeleteValue { key, name } => !reg.value_exists(key, name),
            RegMutation::DeleteKey { key } => !reg.key_exists(key),
        };
        if is_match {
            matched += 1;
        }
    }
    if matched == spec.apply_ops.len() {
        TweakApplyState::Applied
    } else if matched == 0 {
        TweakApplyState::Default
    } else {
        TweakApplyState::Partial
    }
}

fn collect_backup_targets(
    reg: &dyn RegistryService,
    tweaks: &[&SystemTweakSpec],
    services: &[&BloatServiceSpec],
    is_revert: bool,
) -> Vec<RegistryBackupTarget> {
    let mut full_keys: BTreeSet<String> = BTreeSet::new();
    let mut value_map: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    for spec in tweaks {
        for &fk in spec.owned_full_keys {
            full_keys.insert(fk.to_string());
        }
        let ops = if is_revert {
            spec.revert_ops
        } else {
            spec.apply_ops
        };
        for op in ops {
            match *op {
                RegMutation::SetDWord { key, name, .. }
                | RegMutation::SetString { key, name, .. }
                | RegMutation::DeleteValue { key, name } => {
                    if !is_covered_by_full_key(key, &full_keys) {
                        value_map
                            .entry(key.to_string())
                            .or_default()
                            .insert(name.to_string());
                    }
                }
                RegMutation::DeleteKey { key } => {
                    full_keys.insert(key.to_string());
                }
            }
        }
    }

    for spec in services {
        for entry in spec.services {
            let key = service_registry_key(entry.name);
            if reg.key_exists(&key) {
                value_map
                    .entry(key)
                    .or_default()
                    .insert("Start".to_string());
            }
        }
    }

    let mut targets = Vec::with_capacity(full_keys.len() + value_map.len());
    for fk in full_keys {
        targets.push(RegistryBackupTarget::FullKey(fk));
    }
    for (key_path, names) in value_map {
        targets.push(RegistryBackupTarget::Values {
            key_path,
            value_names: names.into_iter().collect(),
        });
    }
    targets
}

fn is_covered_by_full_key(key: &str, full_keys: &BTreeSet<String>) -> bool {
    let key_low = key.to_ascii_lowercase();
    full_keys.iter().any(|fk| {
        let fk_low = fk.to_ascii_lowercase();
        key_low == fk_low
            || (key_low.starts_with(&fk_low)
                && key_low.as_bytes().get(fk_low.len()) == Some(&b'\\'))
    })
}

fn apply_reg_mutation(reg: &dyn RegistryService, op: RegMutation) -> Result<()> {
    match op {
        RegMutation::SetDWord { key, name, value } => {
            reg.create_key(key)?;
            reg.set_value(key, name, &RegistryValue::DWord(value))
        }
        RegMutation::SetString { key, name, value } => {
            reg.create_key(key)?;
            reg.set_value(key, name, &RegistryValue::String(value.to_string()))
        }
        RegMutation::DeleteValue { key, name } => {
            if reg.value_exists(key, name) {
                reg.delete_value(key, name)?;
            }
            Ok(())
        }
        RegMutation::DeleteKey { key } => {
            if reg.key_exists(key) {
                reg.delete_key(key, true)?;
            }
            Ok(())
        }
    }
}

async fn set_telemetry_tasks(
    runner: &dyn ProcessRunner,
    disable: bool,
    ct: &CancellationToken,
) -> Result<()> {
    let flag = if disable { "/DISABLE" } else { "/ENABLE" };
    for task in TELEMETRY_SCHEDULED_TASKS {
        if ct.is_cancelled() {
            return Err(ToolyError::Cancelled);
        }
        let _ = runner
            .run_async(
                "schtasks.exe",
                &format!("/Change /TN \"{task}\" {flag}"),
                None,
                CMD_TIMEOUT,
                ct.clone(),
            )
            .await;
    }
    Ok(())
}

fn package_set_matches(set: &HashSet<String>, spec_pkg: &str) -> bool {
    let low = spec_pkg.to_ascii_lowercase();
    if set.contains(&low) {
        return true;
    }
    let prefix = format!("{low}.");
    set.iter().any(|installed| installed.starts_with(&prefix))
}

fn is_onedrive_desktop_installed(fs: &dyn FileSystemService, reg: &dyn RegistryService) -> bool {
    if let Some(local_app) = fs.env_var("LOCALAPPDATA")
        && fs.file_exists(&format!(r"{local_app}\Microsoft\OneDrive\OneDrive.exe"))
    {
        return true;
    }
    let pf = fs
        .env_var("ProgramFiles")
        .unwrap_or_else(|| r"C:\Program Files".into());
    let pf86 = fs
        .env_var("ProgramFiles(x86)")
        .unwrap_or_else(|| r"C:\Program Files (x86)".into());
    if fs.file_exists(&format!(r"{pf}\Microsoft OneDrive\OneDrive.exe"))
        || fs.file_exists(&format!(r"{pf86}\Microsoft OneDrive\OneDrive.exe"))
    {
        return true;
    }
    for key in [
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\OneDriveSetup.exe",
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\OneDriveSetup.exe",
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\OneDriveSetup.exe",
    ] {
        if reg.key_exists(key) {
            return true;
        }
    }
    false
}

fn is_copilot_desktop_installed(reg: &dyn RegistryService) -> bool {
    for key in [
        r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Copilot",
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Copilot",
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft Copilot",
    ] {
        if reg.key_exists(key) {
            return true;
        }
    }
    false
}

async fn remove_bloat_app(
    runner: &dyn ProcessRunner,
    fs: &dyn FileSystemService,
    reg: &dyn RegistryService,
    atomic_registry: &AtomicRegistryService,
    app_id: &str,
    all_users: bool,
    ct: &CancellationToken,
) -> Result<()> {
    validate_appx_id(app_id)?;
    let Some(spec) = find_bloat_app_spec(app_id) else {
        return remove_single_appx(runner, app_id, all_users, ct).await;
    };

    match spec.removal_kind {
        BloatRemovalKind::Appx => {
            for pkg in spec.package_ids {
                remove_single_appx(runner, pkg, all_users, ct).await?;
            }
            Ok(())
        }
        BloatRemovalKind::Copilot => {
            remove_single_appx(runner, "Microsoft.Copilot", all_users, ct).await?;
            if is_copilot_desktop_installed(reg) {
                for winget_id in ["XP9CXNGPPJ97XX", r"ARP\Machine\X86\Microsoft Copilot"] {
                    let _ = runner
                        .run_async(
                            "winget.exe",
                            &format!(
                                "uninstall --accept-source-agreements --disable-interactivity --id \"{winget_id}\""
                            ),
                            None,
                            APPX_REMOVE_TIMEOUT,
                            ct.clone(),
                        )
                        .await;
                }
            }
            Ok(())
        }
        BloatRemovalKind::OneDrive => {
            let _ = runner.stop_process("OneDrive", Duration::from_secs(5), true);
            let winget_res = runner
                .run_async(
                    "winget.exe",
                    "uninstall --accept-source-agreements --disable-interactivity --id Microsoft.OneDrive",
                    None,
                    APPX_REMOVE_TIMEOUT,
                    ct.clone(),
                )
                .await;

            let winget_ok = winget_res.as_ref().is_ok_and(|r| r.exit_code == 0);
            if !winget_ok {
                let sys_root = fs
                    .env_var("SystemRoot")
                    .unwrap_or_else(|| r"C:\Windows".into());
                let setup_candidates = [
                    format!(r"{sys_root}\SysWOW64\OneDriveSetup.exe"),
                    format!(r"{sys_root}\System32\OneDriveSetup.exe"),
                ];
                if let Some(setup_exe) = setup_candidates.into_iter().find(|p| fs.file_exists(p)) {
                    let exec = runner
                        .run_async(
                            &setup_exe,
                            "/uninstall",
                            None,
                            APPX_REMOVE_TIMEOUT,
                            ct.clone(),
                        )
                        .await?;
                    if exec.exit_code != 0 {
                        return Err(ToolyError::Process(format!(
                            "OneDriveSetup.exe /uninstall failed (exit {})",
                            exec.exit_code
                        )));
                    }
                } else {
                    winget_res?;
                }
            }

            let run_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
            if reg.value_exists(run_key, "OneDrive") || reg.value_exists(run_key, "OneDriveSetup") {
                let targets = [RegistryBackupTarget::Values {
                    key_path: run_key.into(),
                    value_names: vec!["OneDrive".into(), "OneDriveSetup".into()],
                }];
                let _ = atomic_registry.execute_atomic_batch_mutation(
                    &targets,
                    "Remove OneDrive startup entries",
                    |r| {
                        for name in ["OneDrive", "OneDriveSetup"] {
                            if r.value_exists(run_key, name) {
                                r.delete_value(run_key, name)?;
                            }
                        }
                        Ok(true)
                    },
                );
            }
            Ok(())
        }
    }
}

async fn remove_single_appx(
    runner: &dyn ProcessRunner,
    app_id: &str,
    all_users: bool,
    ct: &CancellationToken,
) -> Result<()> {
    validate_appx_id(app_id)?;
    let script = if all_users {
        format!(
            "try {{ Get-AppxPackage -AllUsers -Name '{app_id}' -ErrorAction SilentlyContinue | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue }} catch {{}}; \
             try {{ Get-AppxPackage -AllUsers -Name '{app_id}.*' -ErrorAction SilentlyContinue | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue }} catch {{}}; \
             try {{ Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object {{ $_.DisplayName -ieq '{app_id}' -or $_.DisplayName -ilike '{app_id}.*' }} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null }} catch {{}}"
        )
    } else {
        format!(
            "try {{ Get-AppxPackage -Name '{app_id}' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue }} catch {{}}; \
             try {{ Get-AppxPackage -Name '{app_id}.*' -ErrorAction SilentlyContinue | Remove-AppxPackage -ErrorAction SilentlyContinue }} catch {{}}"
        )
    };
    let args = format!("-NoProfile -NonInteractive -Command \"{script}\"");
    let exec = runner
        .run_async(
            "powershell.exe",
            &args,
            None,
            APPX_REMOVE_TIMEOUT,
            ct.clone(),
        )
        .await?;
    if exec.exit_code == 0 {
        Ok(())
    } else {
        Err(ToolyError::Process(format!(
            "Failed removing '{app_id}' (exit {})",
            exec.exit_code
        )))
    }
}

fn try_create_restore_point(wmi: &dyn WmiService, logger: Option<&dyn ActivityLogger>) -> bool {
    let mut params = HashMap::new();
    params.insert(
        "Description".to_string(),
        WmiValue::String("Tooly Windows Debloat".to_string()),
    );
    params.insert("RestorePointType".to_string(), WmiValue::U64(12));
    params.insert("EventType".to_string(), WmiValue::U64(100));
    match wmi.execute_method(
        "SystemRestore",
        "SystemRestore",
        "CreateRestorePoint",
        &params,
        r"root\default",
    ) {
        Ok(0) => {
            if let Some(l) = logger {
                l.success("WindowsDebloat", "Created Windows System Restore Point.");
            }
            true
        }
        Ok(code) => {
            if let Some(l) = logger {
                l.warn(
                    "WindowsDebloat",
                    format!("System Restore Point returned code {code} (skipped)."),
                );
            }
            false
        }
        Err(err) => {
            if let Some(l) = logger {
                l.warn(
                    "WindowsDebloat",
                    format!("System Restore Point unavailable: {err}"),
                );
            }
            false
        }
    }
}
