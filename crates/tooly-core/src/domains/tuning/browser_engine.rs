use crate::domains::tuning::browser_catalog::{
    BrowserPolicyVal, obsolete_policy_names, policies_for, ublock_forcelist_spec,
};
use crate::models::{
    BrowserDebloatInventory, BrowserDebloatPlan, BrowserDebloatReceipt, BrowserOptionId,
    BrowserOptionStatus, BrowserPolicyApplyResult, BrowserSelection, SupportedBrowser,
};
use crate::safety::{
    AtomicRegistryService, RegistryBackupTarget, encode_reg_file_utf16, format_reg_assignment,
};
use crate::traits::{ActivityLogger, FileSystemService, RegistryService, RegistryValue};
use crate::utilities::registry_path::RegistryPathNormalizer;
use crate::{Result, ToolyError};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

const FORCELIST_SUBKEY: &str = "ExtensionInstallForcelist";

pub fn detect_browser_executable(
    reg: &dyn RegistryService,
    fs: &dyn FileSystemService,
    browser: SupportedBrowser,
) -> Option<String> {
    let exe_name = match browser {
        SupportedBrowser::Chrome => "chrome.exe",
        SupportedBrowser::Edge => "msedge.exe",
    };

    for hive in ["HKLM", "HKCU"] {
        let key = format!(r"{hive}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe_name}");
        if let Some(path) = reg.get_string(&key, "") {
            let trimmed = path.trim().trim_matches('"');
            if !trimmed.is_empty() && fs.file_exists(trimmed) {
                return Some(trimmed.to_string());
            }
        }
    }

    let pf = fs
        .env_var("ProgramFiles")
        .unwrap_or_else(|| r"C:\Program Files".into());
    let pf86 = fs
        .env_var("ProgramFiles(x86)")
        .unwrap_or_else(|| r"C:\Program Files (x86)".into());
    let local_app = fs.env_var("LOCALAPPDATA").unwrap_or_default();

    let candidates: Vec<String> = match browser {
        SupportedBrowser::Chrome => vec![
            format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
            format!(r"{pf86}\Google\Chrome\Application\chrome.exe"),
            format!(r"{local_app}\Google\Chrome\Application\chrome.exe"),
        ],
        SupportedBrowser::Edge => vec![
            format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
            format!(r"{pf}\Microsoft\Edge\Application\msedge.exe"),
        ],
    };

    candidates
        .into_iter()
        .find(|p| !p.starts_with('\\') && fs.file_exists(p))
}

pub fn inspect_browsers(
    reg: &dyn RegistryService,
    fs: &dyn FileSystemService,
) -> Vec<BrowserDebloatInventory> {
    SupportedBrowser::ALL
        .iter()
        .map(|&browser| inspect_single_browser(reg, fs, browser))
        .collect()
}

pub fn inspect_single_browser(
    reg: &dyn RegistryService,
    fs: &dyn FileSystemService,
    browser: SupportedBrowser,
) -> BrowserDebloatInventory {
    let policy_root = browser.policy_root();
    let exe = detect_browser_executable(reg, fs, browser);
    let installed = exe.is_some();

    let mut options = Vec::with_capacity(BrowserOptionId::ALL.len());
    for &opt in BrowserOptionId::ALL {
        let (total, applied) = if opt == BrowserOptionId::UblockOriginLite {
            let (ext_id, _) = ublock_forcelist_spec(browser);
            let active = usize::from(forcelist_contains_ext(reg, policy_root, ext_id));
            (1, active)
        } else {
            let entries = policies_for(browser, opt);
            let active = entries
                .iter()
                .filter(|entry| match entry.value {
                    BrowserPolicyVal::DWord(expected) => {
                        reg.get_u32(policy_root, entry.name) == Some(expected)
                    }
                })
                .count();
            (entries.len(), active)
        };

        options.push(BrowserOptionStatus {
            id: opt,
            title: opt.title().to_string(),
            total_policies: total,
            applied_policies: applied,
        });
    }

    let obsolete_policy_names: Vec<String> = obsolete_policy_names(browser)
        .iter()
        .filter(|name| reg.value_exists(policy_root, name))
        .map(|s| (*s).to_string())
        .collect();

    let managed_policy_count = count_managed_policies(reg, policy_root);

    BrowserDebloatInventory {
        browser,
        display_name: browser.display_name().to_string(),
        policy_root: policy_root.to_string(),
        reload_url: browser.reload_url().to_string(),
        installed,
        executable_path: exe,
        managed_policy_count,
        options,
        obsolete_policy_names,
    }
}

pub fn apply_browser_plan(
    atomic_registry: &AtomicRegistryService,
    logger: Option<&dyn ActivityLogger>,
    plan: &BrowserDebloatPlan,
) -> BrowserDebloatReceipt {
    let mut results = Vec::with_capacity(plan.browsers.len());
    let mut total_applied = 0usize;

    for sel in &plan.browsers {
        let res = apply_single_browser(atomic_registry, logger, sel);
        total_applied += res.applied_count;
        results.push(res);
    }

    let success = results.iter().all(|r| r.success);
    let reload_urls: Vec<&str> = results
        .iter()
        .filter(|r| r.success)
        .map(|r| r.reload_url.as_str())
        .collect();
    let summary = if reload_urls.is_empty() {
        format!("{total_applied} policies applied")
    } else {
        format!(
            "{total_applied} policies | Reload {}",
            reload_urls.join(" / ")
        )
    };

    BrowserDebloatReceipt {
        results,
        success,
        summary,
    }
}

fn apply_single_browser(
    atomic_registry: &AtomicRegistryService,
    logger: Option<&dyn ActivityLogger>,
    sel: &BrowserSelection,
) -> BrowserPolicyApplyResult {
    let browser = sel.browser;
    let policy_root = browser.policy_root();
    let selected: HashSet<BrowserOptionId> = sel.option_ids.iter().copied().collect();

    let mut applied_count = 0usize;
    let mut removed_count = 0usize;

    let desc = format!("Browser Debloat: {}", browser.display_name());
    let targets = [RegistryBackupTarget::FullKey(policy_root.to_string())];

    let op = atomic_registry.execute_atomic_batch_mutation(&targets, &desc, |r| {
        let any_enable = !selected.is_empty();
        if any_enable {
            r.create_key(policy_root)?;
        }

        // Write selected Tooly-managed policies and remove unchecked Tooly-managed policies only.
        // External corporate policies (HomepageLocation, ProxyServer, etc.) are never modified.
        for &opt in BrowserOptionId::ALL {
            if opt == BrowserOptionId::UblockOriginLite {
                let (ext_id, full_entry) = ublock_forcelist_spec(browser);
                let enable = selected.contains(&opt);
                let had_it = forcelist_contains_ext(r, policy_root, ext_id);
                merge_ublock_forcelist(r, policy_root, enable, ext_id, full_entry)?;
                if enable {
                    applied_count += 1;
                } else if had_it {
                    removed_count += 1;
                }
                continue;
            }

            let enable = selected.contains(&opt);
            for entry in policies_for(browser, opt) {
                if enable {
                    match entry.value {
                        BrowserPolicyVal::DWord(v) => {
                            r.set_value(policy_root, entry.name, &RegistryValue::DWord(v))?;
                        }
                    }
                    applied_count += 1;
                } else if r.value_exists(policy_root, entry.name) {
                    r.delete_value(policy_root, entry.name)?;
                    removed_count += 1;
                }
            }
        }

        if sel.remove_obsolete {
            for &obsolete in obsolete_policy_names(browser) {
                if r.value_exists(policy_root, obsolete) {
                    r.delete_value(policy_root, obsolete)?;
                    removed_count += 1;
                }
            }
        }

        Ok(true)
    });

    if let Some(l) = logger {
        if op.success {
            l.success(
                "BrowserDebloat",
                format!(
                    "{}: {applied_count} active, {removed_count} removed ({policy_root})",
                    browser.display_name()
                ),
            );
        } else {
            l.error(
                "BrowserDebloat",
                format!("{}: {}", browser.display_name(), op.message),
            );
        }
    }

    BrowserPolicyApplyResult {
        browser,
        display_name: browser.display_name().to_string(),
        policy_root: policy_root.to_string(),
        reload_url: browser.reload_url().to_string(),
        applied_count,
        removed_count,
        backup_path: op.backup_path,
        success: op.success,
        message: if op.success {
            format!(
                "{}: {applied_count} policies applied. Reload {}.",
                browser.short_name(),
                browser.reload_url()
            )
        } else {
            op.message
        },
    }
}

pub fn clear_browser_policies(
    atomic_registry: &AtomicRegistryService,
    logger: Option<&dyn ActivityLogger>,
    browser: SupportedBrowser,
) -> BrowserPolicyApplyResult {
    let policy_root = browser.policy_root();
    let desc = format!("Clear Browser Policies: {}", browser.display_name());
    let targets = [RegistryBackupTarget::FullKey(policy_root.to_string())];

    let op = atomic_registry.execute_atomic_batch_mutation(&targets, &desc, |r| {
        if r.key_exists(policy_root) {
            r.delete_key(policy_root, true)?;
        }
        Ok(true)
    });

    if let Some(l) = logger {
        if op.success {
            l.success(
                "BrowserDebloat",
                format!(
                    "Cleared managed policies for {} ({policy_root}).",
                    browser.display_name()
                ),
            );
        } else {
            l.error("BrowserDebloat", &op.message);
        }
    }

    BrowserPolicyApplyResult {
        browser,
        display_name: browser.display_name().to_string(),
        policy_root: policy_root.to_string(),
        reload_url: browser.reload_url().to_string(),
        applied_count: 0,
        removed_count: 0,
        backup_path: op.backup_path,
        success: op.success,
        message: if op.success {
            format!("Cleared {} policies.", browser.short_name())
        } else {
            op.message
        },
    }
}

/// Generates standard Windows Registry Editor 5.00 text for a browser selection.
pub fn generate_browser_reg_content(selection: &BrowserSelection) -> (String, usize) {
    let browser = selection.browser;
    let std_root = RegistryPathNormalizer::to_standard_format(browser.policy_root())
        .unwrap_or_else(|_| browser.policy_root().to_string());
    let selected: HashSet<BrowserOptionId> = selection.option_ids.iter().copied().collect();

    let mut scalars: BTreeMap<&'static str, RegistryValue> = BTreeMap::new();
    for &opt in BrowserOptionId::ALL {
        if opt == BrowserOptionId::UblockOriginLite || !selected.contains(&opt) {
            continue;
        }
        for entry in policies_for(browser, opt) {
            match entry.value {
                BrowserPolicyVal::DWord(v) => {
                    scalars.insert(entry.name, RegistryValue::DWord(v));
                }
            }
        }
    }

    let include_ublock = selected.contains(&BrowserOptionId::UblockOriginLite);
    let total_count = scalars.len() + usize::from(include_ublock);

    let mut out = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    out.push_str(&format!(
        "; Tooly Clean-Room Policy Export ({})\r\n\r\n",
        browser.display_name()
    ));

    if !scalars.is_empty() {
        out.push_str(&format!("[{std_root}]\r\n"));
        for (name, val) in &scalars {
            out.push_str(&format_reg_assignment(name, val));
            out.push_str("\r\n");
        }
        out.push_str("\r\n");
    }

    if include_ublock {
        let (_, full_entry) = ublock_forcelist_spec(browser);
        out.push_str(&format!("[{std_root}\\{FORCELIST_SUBKEY}]\r\n"));
        out.push_str(&format_reg_assignment(
            "1",
            &RegistryValue::String(full_entry.to_string()),
        ));
        out.push_str("\r\n\r\n");
    }

    (out, total_count)
}

pub fn export_browser_policies_reg(
    fs: &dyn FileSystemService,
    selection: &BrowserSelection,
    dest_path: &str,
) -> Result<usize> {
    if dest_path.trim().is_empty() {
        return Err(ToolyError::Validation(
            "Export destination path cannot be empty.".into(),
        ));
    }
    if let Some(parent) = Path::new(dest_path).parent().and_then(|p| p.to_str())
        && !parent.is_empty()
    {
        fs.create_dir_all(parent)?;
    }
    let (content, count) = generate_browser_reg_content(selection);
    let bytes = encode_reg_file_utf16(&content);
    fs.write_bytes(dest_path, &bytes)?;
    Ok(count)
}

/// Non-destructively adds or removes an extension inside `<policy_root>\ExtensionInstallForcelist`
/// without overwriting unrelated enterprise extensions.
pub fn merge_ublock_forcelist(
    reg: &dyn RegistryService,
    policy_root: &str,
    enable: bool,
    ext_id: &str,
    full_entry: &str,
) -> Result<()> {
    let fl_key = format!(r"{policy_root}\{FORCELIST_SUBKEY}");
    let mut existing = read_numbered_forcelist(reg, &fl_key);

    if enable {
        let already = existing.iter().any(|item| ext_entry_matches(item, ext_id));
        if !already {
            existing.push(full_entry.to_string());
        }
    } else {
        existing.retain(|item| !ext_entry_matches(item, ext_id));
    }

    if existing.is_empty() {
        if reg.key_exists(&fl_key) {
            reg.delete_key(&fl_key, true)?;
        }
        return Ok(());
    }

    reg.create_key(&fl_key)?;
    // Rewrite cleanly numbered 1..=N values and remove any trailing stale index
    for old_name in reg.value_names(&fl_key) {
        if old_name.parse::<u32>().is_ok() {
            let _ = reg.delete_value(&fl_key, &old_name);
        }
    }
    for (idx, item) in existing.iter().enumerate() {
        reg.set_value(
            &fl_key,
            &(idx + 1).to_string(),
            &RegistryValue::String(item.clone()),
        )?;
    }

    Ok(())
}

fn read_numbered_forcelist(reg: &dyn RegistryService, fl_key: &str) -> Vec<String> {
    if !reg.key_exists(fl_key) {
        return Vec::new();
    }
    let mut numbered: Vec<(u32, String)> = reg
        .value_names(fl_key)
        .into_iter()
        .filter_map(|name| {
            let order = name.parse::<u32>().ok()?;
            let val = reg.get_string(fl_key, &name)?;
            let trimmed = val.trim();
            (!trimmed.is_empty()).then(|| (order, trimmed.to_string()))
        })
        .collect();
    numbered.sort_by_key(|(order, _)| *order);
    numbered.into_iter().map(|(_, v)| v).collect()
}

fn forcelist_contains_ext(reg: &dyn RegistryService, policy_root: &str, ext_id: &str) -> bool {
    let fl_key = format!(r"{policy_root}\{FORCELIST_SUBKEY}");
    read_numbered_forcelist(reg, &fl_key)
        .iter()
        .any(|entry| ext_entry_matches(entry, ext_id))
}

fn ext_entry_matches(entry: &str, ext_id: &str) -> bool {
    let head = entry.split(';').next().unwrap_or(entry).trim();
    head.eq_ignore_ascii_case(ext_id)
}

fn count_managed_policies(reg: &dyn RegistryService, policy_root: &str) -> usize {
    if !reg.key_exists(policy_root) {
        return 0;
    }
    let scalar_count = reg
        .value_names(policy_root)
        .into_iter()
        .filter(|n| !n.is_empty())
        .count();
    let fl_key = format!(r"{policy_root}\{FORCELIST_SUBKEY}");
    let fl_count = usize::from(!read_numbered_forcelist(reg, &fl_key).is_empty());
    scalar_count + fl_count
}
