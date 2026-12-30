use crate::services::AppServices;
use crate::state::{
    AdminDetail, AdminSection, AppData, AppsMode, BackupMode, CommandEntry, FixDetail, FixTopic,
    GuidedTab, SheetKind, ToolyAction, TweakTopic,
};
use tooly_core::domains::all_printer_role_fixes;
use tooly_core::models::{
    AppVersionState, OfficeCleanUninstallOptions, PointAndPrintPreset, PrinterRemediationRole,
};

/// Builds the full searchable command index powering the `Ctrl+K` Command Palette.
pub fn build_command_index(data: &AppData, services: &AppServices) -> Vec<CommandEntry> {
    let mut cmds = vec![
        // Primary Guided Tabs & Sheets
        cmd(
            "Care",
            "Endpoint health score, findings, and one-click batch fix",
            "Tab",
            "home care triage health score scan",
            ToolyAction::SwitchTab(GuidedTab::Care),
        ),
        cmd(
            "Scan Endpoint",
            "Re-run diagnostics, inventory, and catalog version check",
            "Care",
            "scan refresh audit check triage",
            ToolyAction::RefreshAllTriage,
        ),
        cmd(
            "Endpoint Tune-Up",
            "DISM + SFC -> Unified Cleanup -> Winget Upgrade All",
            "Care",
            "tuneup playbook repair maintenance",
            ToolyAction::PlaybookEndpointTuneUp,
        ),
        cmd(
            "Fix -> Windows",
            "Storage cleanup, DISM + SFC, Windows Update, WMI, NTP",
            "Fix",
            "windows os dism sfc storage cleanup wu wmi clock",
            ToolyAction::OpenFixTopic(FixTopic::Windows),
        ),
        cmd(
            "Fix -> Network",
            "Stack reset, SMB sharing, adapters IPv4/DNS/MTU",
            "Fix",
            "network lan smb dns dhcp winsock adapter",
            ToolyAction::OpenFixTopic(FixTopic::Network),
        ),
        cmd(
            "Fix -> Printers",
            "Server/Client/Both fixes, Spooler, PrintNightmare, port probe",
            "Fix",
            "printers spooler server client printnightmare",
            ToolyAction::OpenFixTopic(FixTopic::Printers),
        ),
        cmd(
            "Fix -> Office & Mail",
            "Word, Excel, PowerPoint, M365 WAM, Outlook PST wizard",
            "Fix",
            "office word excel powerpoint outlook pst ost wam",
            ToolyAction::OpenFixTopic(FixTopic::Office),
        ),
        cmd(
            "Apps -> Bundle Wizard",
            "Guided 3-step deployment with live versions",
            "Apps",
            "apps bundle install upgrade new pc",
            ToolyAction::OpenAppsMode(AppsMode::BundleWizard),
        ),
        cmd(
            "Apps -> Winget Catalog",
            "Search, upgrade, or uninstall Winget packages",
            "Apps",
            "winget catalog search packages updates",
            ToolyAction::OpenAppsMode(AppsMode::WingetCatalog),
        ),
        cmd(
            "Apps -> Office C2R",
            "Deploy Microsoft Office C2R with full edition picker or clean uninstall",
            "Apps",
            "office c2r odt 365 2024 2021 2019 visio project install uninstall",
            ToolyAction::OpenAppsMode(AppsMode::OfficeC2r),
        ),
        cmd(
            "Office Clean Uninstall (2-Stage)",
            "Graceful ODT Remove All + RemoveMSI followed by deep residual cleanup",
            "Office",
            "office clean uninstall remove scrub odt msi appx",
            ToolyAction::CleanUninstallOffice(OfficeCleanUninstallOptions::default()),
        ),
        cmd(
            "Tweak -> Hub",
            "Windows and Browser debloat hub",
            "Tweak",
            "tweak debloat hub windows browser optimize",
            ToolyAction::OpenTweakTopic(None),
        ),
        cmd(
            "Tweak -> Windows",
            "Win10/11 tweaks, bloat services, AppX cleaner",
            "Tweak",
            "tweak windows debloat telemetry copilot services appx bloatware",
            ToolyAction::OpenTweakTopic(Some(TweakTopic::Windows)),
        ),
        cmd(
            "Tweak -> Browsers",
            "Chrome and Edge policy debloat + uBlock Lite",
            "Tweak",
            "tweak browser chrome edge policy debloat ublock copilot",
            ToolyAction::OpenTweakTopic(Some(TweakTopic::Browsers)),
        ),
        cmd(
            "Scan Tweak Environment",
            "Refresh OS tweaks, services, AppX bloat, browsers",
            "Tweak",
            "scan tweak debloat appx browsers refresh",
            ToolyAction::ScanTweakEnvironment,
        ),
        cmd(
            "Restart Windows Explorer",
            "Restart explorer.exe to apply shell tweaks",
            "Tweak",
            "restart explorer taskbar shell",
            ToolyAction::RestartExplorer,
        ),
        cmd(
            "Backup -> Profile Backup",
            "Robocopy profile, bookmarks, certificates, SHA-256 manifest",
            "Backup",
            "backup profile bookmarks certificates sha256",
            ToolyAction::OpenBackupMode(BackupMode::Backup),
        ),
        cmd(
            "Backup -> Verified Restore",
            "Validate SHA-256 manifest before restoring profile data",
            "Backup",
            "restore manifest verify profile",
            ToolyAction::OpenBackupMode(BackupMode::Restore),
        ),
        cmd(
            "Admin -> Accounts",
            "Local SAM accounts, built-in -500 admin, password reset",
            "Admin",
            "accounts local users admin sid 500",
            ToolyAction::OpenAdminSection(AdminSection::Accounts),
        ),
        cmd(
            "Admin -> Domain",
            "AD DC port probe, unlock user, join/disjoin with lockout defense",
            "Admin",
            "domain ad ldap kerberos join disjoin unlock",
            ToolyAction::OpenAdminSection(AdminSection::Domain),
        ),
        cmd(
            "Admin -> Defaults",
            "Chrome, Foxit PDF, uBlock Origin Lite",
            "Admin",
            "defaults chrome foxit ublock",
            ToolyAction::OpenAdminSection(AdminSection::Defaults),
        ),
        cmd(
            "Activity Log",
            "Open live activity log sheet",
            "Sheet",
            "log activity console history",
            ToolyAction::OpenSheet(SheetKind::Activity),
        ),
        cmd(
            "Undo / Registry Rollbacks",
            "Replay UTF-16LE atomic registry backups",
            "Sheet",
            "undo rollback registry snapshot backup",
            ToolyAction::OpenSheet(SheetKind::Rollbacks),
        ),
        cmd(
            "Hardware & OS Specs",
            "CPU, RAM, disk, motherboard, and OS metadata",
            "Sheet",
            "specs hardware cpu ram disk info",
            ToolyAction::OpenSheet(SheetKind::Specs),
        ),
        cmd(
            "Updates & Auto-Update",
            "Version status, auto-check, and automatic self-update settings",
            "Sheet",
            "update auto check version release github upgrade self update",
            ToolyAction::OpenSheet(SheetKind::Updates),
        ),
        cmd(
            "Check for Tooly Updates",
            "Query GitHub Releases for a newer portable version",
            "Updater",
            "check update latest version release tooly",
            ToolyAction::CheckForAppUpdate { manual: true },
        ),
        // Direct Actions: Windows
        cmd(
            "DISM + SFC Repair",
            "DISM RestoreHealth followed by SFC /scannow",
            "Windows",
            "dism sfc corruption windows image repair",
            ToolyAction::RunDismSfcCombo {
                wim_source: None,
                limit_access: false,
            },
        ),
        cmd(
            "Reset Windows Update",
            "Reset SoftwareDistribution, catroot2, and 35 WU DLLs",
            "Windows",
            "windows update wuauserv bits dll reset",
            ToolyAction::ResetWindowsUpdate,
        ),
        cmd(
            "Block Windows Updates",
            "Disable WU services & policies with atomic rollback",
            "Windows",
            "block stop pause windows update",
            ToolyAction::BlockWindowsUpdates,
        ),
        cmd(
            "Unblock Windows Updates",
            "Restore Windows Update policies and services",
            "Windows",
            "unblock enable resume windows update",
            ToolyAction::UnblockWindowsUpdates,
        ),
        cmd(
            "Repair WMI Repository",
            "Verify, salvage, or reset WMI schema",
            "Windows",
            "wmi winmgmt repository salvage",
            ToolyAction::RepairWmi,
        ),
        cmd(
            "Sync NTP Clock",
            "Re-register W32Time and sync NTP",
            "Windows",
            "time clock ntp w32time sync",
            ToolyAction::SyncSystemTime,
        ),
        cmd(
            "Unified Storage Cleanup",
            "Clean WinSxS, WU, Delivery Opt, dumps, and old Temp",
            "Windows",
            "disk cleanup storage winsxs temp space",
            ToolyAction::RunUnifiedCleanup {
                temp_age_hours: data.temp_age_hours,
                reset_base: false,
                save_manifest: true,
            },
        ),
        // Direct Actions: Network & Printers
        cmd(
            "Network Stack Reset",
            "DNS, DHCP, ARP, Winsock, TCP/IP, NLA, atomic proxy reset",
            "Network",
            "network internet dns dhcp winsock tcpip proxy reset",
            ToolyAction::RemediateNetworkStack,
        ),
        cmd(
            "SMB File Sharing",
            "Firewall, SMB services, guest auth & NetBIOS (0x80070035)",
            "Network",
            "smb share lan 0x80070035 0x80070043 netbios",
            ToolyAction::ConfigureSmbSharing,
        ),
        cmd(
            "Purge Print Spooler",
            "Clear stuck .spl/.shd/.tmp jobs and restart Spooler",
            "Printers",
            "spooler print queue stuck purge",
            ToolyAction::PurgeSpoolerQueue,
        ),
        cmd(
            "Register Print Spooler DLLs",
            "Re-register printui.dll, prntvpt.dll, prnprov.mof & RPCSS",
            "Printers",
            "spooler dll printui prntvpt rpcss register",
            ToolyAction::RegisterSpoolerComponents,
        ),
        cmd(
            "Reset Orphaned NeXX Ports",
            "Clean stale Ne00-Ne99 port bindings in registry",
            "Printers",
            "printer port nexx ne00 reset clean",
            ToolyAction::ResetNePorts,
        ),
        cmd(
            "Point & Print: Strict (CVE-2021-1678)",
            "Enforce admin-only printer driver installation",
            "Printers",
            "printnightmare cve 2021 1678 strict harden",
            ToolyAction::ApplyPointAndPrint(PointAndPrintPreset::StrictAdminOnly),
        ),
        cmd(
            "Point & Print: Compat",
            "Relax driver install policy for legacy print servers",
            "Printers",
            "printnightmare compatibility driver install",
            ToolyAction::ApplyPointAndPrint(PointAndPrintPreset::Compatibility),
        ),
        cmd(
            "Printer Batch: Server + Client",
            "Apply all Server, Client, and Both printer fixes",
            "Printers",
            "printer batch all client server kit",
            ToolyAction::RemediatePrinterRole(PrinterRemediationRole::Both),
        ),
        // Direct Actions: Office & Outlook
        cmd(
            "Word Quick Repair",
            "Reset Normal.dotm, startup add-ins, and lock files",
            "Office",
            "word docx template addin repair",
            ToolyAction::WordQuickRepair,
        ),
        cmd(
            "Excel Quick Repair",
            "Isolate XLSTART, reset DDE/UI, mitigate GDI leaks",
            "Office",
            "excel xlsx gdi xlstart dde repair",
            ToolyAction::ExcelQuickRepair,
        ),
        cmd(
            "PowerPoint Quick Repair",
            "Purge slide cache and disable HW acceleration",
            "Office",
            "powerpoint pptx cache hardware acceleration",
            ToolyAction::PowerPointQuickRepair,
        ),
        cmd(
            "Reset M365 WAM Identity",
            "Fix Microsoft 365 login loop / 0x80090016",
            "Office",
            "office login token 0x80090016 wam oneauth identity",
            ToolyAction::ResetOfficeIdentity,
        ),
        cmd(
            "Expand Outlook Limit -> 100 GB",
            "Set 102,400 MB PST/OST cap in registry",
            "Office",
            "outlook pst ost 50gb 100gb limit size",
            ToolyAction::ExpandOutlook100Gb,
        ),
        cmd(
            "Outlook Mail & Cache Repair",
            "Clear Outbox, reset .srs/NavPane, clean RoamCache",
            "Office",
            "outlook mail outbox srs roamcache autocomplete navpane",
            ToolyAction::QuickMailRepair { profile_name: None },
        ),
        cmd(
            "New Default PST / Move Store",
            "Open 3-step Outlook PST wizard (default D:\\Outlook Files)",
            "Office",
            "outlook pst new default relocate move folder",
            ToolyAction::OpenFixDetail(
                FixTopic::Office,
                FixDetail::PstWizard {
                    source_path: None,
                    registry_path: None,
                    display_name: "New Default PST".into(),
                },
            ),
        ),
        // Direct Actions: Apps & Admin
        cmd(
            "Refresh App Versions",
            "Re-check installed and latest catalog versions",
            "Apps",
            "apps versions refresh check updates",
            ToolyAction::RefreshCatalogVersions,
        ),
        cmd(
            "Winget Upgrade All",
            "Silent winget upgrade --all",
            "Apps",
            "winget upgrade update all apps packages",
            ToolyAction::WingetUpgradeAll,
        ),
        cmd(
            "Repair Winget Sources",
            "Reset Winget source cache",
            "Apps",
            "winget source reset repair",
            ToolyAction::WingetRepairSources,
        ),
        cmd(
            "Enforce uBlock Origin Lite",
            "Apply Chrome ExtensionInstallForcelist policy",
            "Admin",
            "chrome ublock adblock extension policy",
            ToolyAction::ConfigureUblockPolicy,
        ),
        cmd(
            "Set Chrome Default Browser",
            "Register ChromeHTML association",
            "Admin",
            "chrome browser default",
            ToolyAction::SetDefaultBrowserChrome,
        ),
        cmd(
            "Set Foxit Default PDF",
            "Register FoxitPDFReader.Document association",
            "Admin",
            "foxit pdf viewer default",
            ToolyAction::SetDefaultPdfFoxit,
        ),
        cmd(
            "Enable Built-in Admin (-500)",
            "Activate language-agnostic SID -500 Administrator",
            "Admin",
            "administrator sid 500 enable local admin",
            ToolyAction::EnableBuiltInAdmin,
        ),
        cmd(
            "New Local Account",
            "Create a local Windows account",
            "Admin",
            "new user local account create",
            ToolyAction::OpenAdminDetail(AdminDetail::NewLocalAccount),
        ),
        cmd(
            "Quick Support Backup",
            "Profile + bookmarks + SHA-256 manifest snapshot",
            "Backup",
            "quick backup snapshot profile",
            ToolyAction::PlaybookQuickSupportBackup,
        ),
    ];

    // Available Tooly self-update shortcut
    if let Some(rel) = data
        .last_update_check
        .as_ref()
        .filter(|c| c.update_available)
        .and_then(|c| c.release.as_ref())
    {
        cmds.push(cmd(
            &format!("Install Tooly v{}", rel.version),
            &format!("SHA-256 verified update ({})", rel.asset_name),
            "Updater",
            &format!("update install upgrade tooly {} release", rel.version),
            ToolyAction::InstallAppUpdate,
        ));
    }

    // All role-tagged printer fixes (Server / Client / Both)
    for entry in all_printer_role_fixes() {
        let role_cat = match entry.role {
            PrinterRemediationRole::Server => "Printer [Server]",
            PrinterRemediationRole::Client => "Printer [Client]",
            PrinterRemediationRole::Both => "Printer [Both]",
        };
        cmds.push(cmd(
            &format!("Fix {} - {}", entry.code, entry.symptom),
            entry.summary,
            role_cat,
            &format!(
                "printer {} {} {} {:?}",
                entry.code, entry.symptom, entry.summary, entry.role
            ),
            ToolyAction::RemediatePrinterCode(entry.code.to_string()),
        ));
    }

    // All 10 catalog applications with live version awareness
    for app in services.packages.get_catalog() {
        let status = data.catalog_status_for(&app.app_id);
        let state = status
            .map(|s| s.state)
            .unwrap_or(AppVersionState::NotInstalled);
        let cur = status
            .and_then(|s| s.installed_version.as_deref())
            .unwrap_or("-");
        let lat = status
            .and_then(|s| s.latest_version.as_deref())
            .unwrap_or("-");

        let (title, action) = match state {
            AppVersionState::UpdateAvailable => (
                format!("Upgrade {}", app.display_name),
                ToolyAction::UpgradeCatalogApp {
                    app_id: app.app_id.clone(),
                    create_shortcuts: data.create_shortcuts,
                },
            ),
            AppVersionState::NotInstalled => (
                format!("Install {}", app.display_name),
                ToolyAction::InstallCatalogApp {
                    app_id: app.app_id.clone(),
                    create_shortcuts: data.create_shortcuts,
                },
            ),
            AppVersionState::UpToDate => (
                format!("{} (Installed)", app.display_name),
                ToolyAction::OpenAppsMode(AppsMode::BundleWizard),
            ),
        };
        cmds.push(cmd(
            &title,
            &format!("v{cur} -> v{lat}"),
            "App",
            &format!(
                "app install upgrade {} {} {}",
                app.app_id,
                app.display_name,
                app.winget_id.as_deref().unwrap_or("")
            ),
            action,
        ));
    }

    // Live discovered entities -> direct drill-down
    for a in &data.adapters {
        cmds.push(cmd(
            &format!("Adapter: {}", a.name),
            &format!(
                "{} | {}",
                a.status,
                a.ip_addresses.first().map(String::as_str).unwrap_or("-")
            ),
            "Adapter",
            &format!("adapter nic {} {}", a.name, a.description),
            ToolyAction::OpenFixDetail(FixTopic::Network, FixDetail::Adapter(a.name.clone())),
        ));
    }
    for p in &data.printers {
        cmds.push(cmd(
            &format!("Printer: {}", p.name),
            &format!("{} ({})", p.port_name, p.status),
            "Printer",
            &format!("printer {} {}", p.name, p.driver_name),
            ToolyAction::OpenFixDetail(FixTopic::Printers, FixDetail::Printer(p.name.clone())),
        ));
    }
    for s in &data.mapi_stores {
        cmds.push(cmd(
            &format!("Outlook Store: {}", s.display_name),
            &format!("{} | {}", s.format_label(), s.formatted_size()),
            "Outlook",
            &format!("pst ost mail {} {}", s.display_name, s.file_path),
            ToolyAction::OpenFixDetail(
                FixTopic::Office,
                FixDetail::PstWizard {
                    source_path: Some(s.file_path.clone()),
                    registry_path: (!s.registry_path.is_empty()).then(|| s.registry_path.clone()),
                    display_name: s.display_name.clone(),
                },
            ),
        ));
    }
    for u in &data.local_accounts {
        cmds.push(cmd(
            &format!("Account: {}", u.username),
            &format!(
                "{} | {}",
                if u.is_admin { "Admin" } else { "User" },
                if u.is_enabled { "Enabled" } else { "Disabled" }
            ),
            "Account",
            &format!("user account {} {}", u.username, u.sid),
            ToolyAction::OpenAdminDetail(AdminDetail::LocalAccount(u.username.clone())),
        ));
    }

    cmds
}

/// Scores and filters commands using case-insensitive multi-token + subsequence matching.
pub fn filter_commands<'a>(entries: &'a [CommandEntry], query: &str) -> Vec<&'a CommandEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return entries.iter().take(12).collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(i32, &CommandEntry)> = entries
        .iter()
        .filter_map(|e| {
            let hay = format!(
                "{} {} {} {}",
                e.title.to_ascii_lowercase(),
                e.subtitle.to_ascii_lowercase(),
                e.category.to_ascii_lowercase(),
                e.keywords.to_ascii_lowercase()
            );
            let mut score = 0i32;
            for tok in &tokens {
                if e.title.to_ascii_lowercase().starts_with(tok) {
                    score += 40;
                } else if e.title.to_ascii_lowercase().contains(tok) {
                    score += 25;
                } else if hay.contains(tok) {
                    score += 12;
                } else if is_subsequence(tok, &hay) {
                    score += 4;
                } else {
                    return None;
                }
            }
            Some((score, e))
        })
        .collect();

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored.into_iter().take(12).map(|(_, e)| e).collect()
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut n_iter = needle.chars();
    let mut current = match n_iter.next() {
        Some(c) => c,
        None => return true,
    };
    for h in haystack.chars() {
        if h == current {
            match n_iter.next() {
                Some(next) => current = next,
                None => return true,
            }
        }
    }
    false
}

fn cmd(
    title: &str,
    subtitle: &str,
    category: &'static str,
    keywords: &str,
    action: ToolyAction,
) -> CommandEntry {
    CommandEntry {
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        category,
        keywords: keywords.to_string(),
        action,
    }
}
