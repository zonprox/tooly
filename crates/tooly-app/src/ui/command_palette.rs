use crate::services::AppServices;
use crate::state::{
    AppData, AppsSegment, CommandEntry, IdentitySegment, InspectorTarget, SystemSegment,
    ToolyAction,
};
use tooly_core::domains::PRINTER_ERROR_CATALOG;
use tooly_core::models::{PointAndPrintPreset, PrinterRemediationRole, WorkspaceDomain};

/// Builds the full searchable command index powering the `Ctrl+K` Command Palette.
pub fn build_command_index(data: &AppData, services: &AppServices) -> Vec<CommandEntry> {
    let mut cmds = vec![
        // Workspaces & Playbooks
        cmd(
            "Overview & Smart Triage",
            "Jump to live telemetry and diagnostic findings",
            "Navigation",
            "home dashboard triage health",
            ToolyAction::SwitchWorkspace(WorkspaceDomain::Overview),
        ),
        cmd(
            "Re-Run Endpoint Triage",
            "Re-scan OS, Spooler, Outlook, Winget, and Domain health",
            "Diagnostics",
            "scan refresh audit check",
            ToolyAction::RefreshAllTriage,
        ),
        cmd(
            "Playbook: Endpoint Health Tune-Up",
            "DISM + SFC -> Unified Storage Cleanup -> Winget Upgrade All",
            "Playbook",
            "tuneup repair full maintenance",
            ToolyAction::PlaybookEndpointTuneUp,
        ),
        cmd(
            "Playbook: Quick Support Backup",
            "Verified profile sync + Chromium bookmarks + certificates + SHA-256 manifest",
            "Playbook",
            "backup snapshot profile",
            ToolyAction::PlaybookQuickSupportBackup,
        ),
        // OS Health
        cmd(
            "DISM + SFC Smart System Repair",
            "Run DISM RestoreHealth followed by SFC /scannow",
            "OS Health",
            "dism sfc corruption windows image repair",
            ToolyAction::RunDismSfcCombo {
                wim_source: None,
                limit_access: false,
            },
        ),
        cmd(
            "Reset Windows Update Components",
            "Stop WU daemons, reset SoftwareDistribution & catroot2, register 35 DLLs",
            "OS Health",
            "windows update wuauserv bits dll reset",
            ToolyAction::ResetWindowsUpdate,
        ),
        cmd(
            "Block Windows Updates",
            "Disable automatic Windows Updates & WaaSMedicSvc with atomic backup",
            "OS Health",
            "block stop pause windows update",
            ToolyAction::BlockWindowsUpdates,
        ),
        cmd(
            "Unblock Windows Updates",
            "Restore Windows Update policies and servicing daemons",
            "OS Health",
            "unblock enable resume windows update",
            ToolyAction::UnblockWindowsUpdates,
        ),
        cmd(
            "Repair WMI Repository",
            "Verify, salvage, or reset corrupt WMI schema",
            "OS Health",
            "wmi winmgmt repository salvage",
            ToolyAction::RepairWmi,
        ),
        cmd(
            "Sync System Clock (W32Time NTP)",
            "Re-register W32Time and force sync against Windows/Cloudflare/NTP pool",
            "OS Health",
            "time clock ntp w32time sync",
            ToolyAction::SyncSystemTime,
        ),
        cmd(
            "Run Unified Storage Cleanup",
            "Clean WinSxS, WU Downloads, Delivery Optimization, dumps, and >24h Temp",
            "OS Health",
            "disk cleanup storage winsxs temp space",
            ToolyAction::RunUnifiedCleanup {
                temp_age_hours: data.temp_age_hours,
                reset_base: false,
                save_manifest: true,
            },
        ),
        // Network & Printers
        cmd(
            "Smart Network Stack Reset",
            "DNS flush, DHCP renew, ARP clear, Winsock, TCP/IP, NLA, atomic proxy reset",
            "Network",
            "network internet dns dhcp winsock tcpip proxy reset",
            ToolyAction::RemediateNetworkStack,
        ),
        cmd(
            "Enable SMB File Sharing (0x80070035 / 0x80070043)",
            "Enable firewall groups, SMB services, guest auth & NetBIOS with atomic backups",
            "Network",
            "smb share lan 0x80070035 0x80070043 netbios",
            ToolyAction::ConfigureSmbSharing,
        ),
        cmd(
            "Purge Print Spooler Queue",
            "Stop Spooler, delete stuck .spl/.shd/.tmp jobs, restart Spooler",
            "Printers",
            "spooler print queue stuck purge",
            ToolyAction::PurgeSpoolerQueue,
        ),
        cmd(
            "Harden Point & Print (Strict Admin Only)",
            "Enforce CVE-2021-1678 PrintNightmare protection",
            "Printers",
            "printnightmare cve 2021 1678 strict security harden",
            ToolyAction::ApplyPointAndPrint(PointAndPrintPreset::StrictAdminOnly),
        ),
        cmd(
            "Relax Point & Print (Compatibility Mode)",
            "Allow legacy shared printer connections",
            "Printers",
            "printnightmare compatibility driver install",
            ToolyAction::ApplyPointAndPrint(PointAndPrintPreset::Compatibility),
        ),
        cmd(
            "Batch Remediate Printers (Client + Server)",
            "Execute all 17 printer policy, ACL, DLL, port, and connection fixes",
            "Printers",
            "printer batch all client server",
            ToolyAction::RemediatePrinterRole(PrinterRemediationRole::Both),
        ),
        // Office & Outlook
        cmd(
            "Word Quick Repair",
            "Reset Normal.dotm, isolate startup add-ins, reset registry, clean ~$ lock files",
            "Office",
            "word docx template addin repair",
            ToolyAction::WordQuickRepair,
        ),
        cmd(
            "Excel Quick Repair & GDI Leak Audit",
            "Isolate XLSTART (keep personal.xls), reset UI/DDE/Resiliency, mitigate GDI leaks",
            "Office",
            "excel xlsx gdi xlstart dde repair",
            ToolyAction::ExcelQuickRepair,
        ),
        cmd(
            "PowerPoint Quick Repair",
            "Purge slide cache, resiliency, disable hardware acceleration",
            "Office",
            "powerpoint pptx cache hardware acceleration",
            ToolyAction::PowerPointQuickRepair,
        ),
        cmd(
            "Reset Office WAM / OneAuth Identity",
            "Resolve Microsoft 365 login loops & error 0x80090016",
            "Office",
            "office login token 0x80090016 wam oneauth identity",
            ToolyAction::ResetOfficeIdentity,
        ),
        cmd(
            "Expand Outlook PST/OST Limit to 100 GB",
            "Set 102,400 MB MaxLargeFileSize across user and policy registry hives",
            "Outlook",
            "outlook pst ost 50gb 100gb limit size",
            ToolyAction::ExpandOutlook100Gb,
        ),
        cmd(
            "Outlook Quick Mail & Cache Repair",
            "Clear stuck Outbox, reset .srs/NavPane, clean RoamCache (keeps Autocomplete)",
            "Outlook",
            "outlook mail outbox srs roamcache autocomplete navpane",
            ToolyAction::QuickMailRepair { profile_name: None },
        ),
        // Packages & Tuning
        cmd(
            "Upgrade All Winget Applications",
            "Run silent winget upgrade --all",
            "Apps",
            "winget upgrade update all apps packages",
            ToolyAction::WingetUpgradeAll,
        ),
        cmd(
            "Repair Winget Sources",
            "Reset Winget source cache (`winget source reset --force`)",
            "Apps",
            "winget source reset repair",
            ToolyAction::WingetRepairSources,
        ),
        cmd(
            "Enforce Chrome uBlock Origin Lite Policy",
            "Configure ExtensionInstallForcelist across HKLM & HKCU",
            "Tuning",
            "chrome ublock adblock extension policy",
            ToolyAction::ConfigureUblockPolicy,
        ),
        cmd(
            "Set Chrome as Default Browser",
            "Register ChromeHTML associations and open Default Apps",
            "Tuning",
            "chrome browser default",
            ToolyAction::SetDefaultBrowserChrome,
        ),
        cmd(
            "Set Foxit as Default PDF Viewer",
            "Register FoxitPDFReader.Document association",
            "Tuning",
            "foxit pdf viewer default",
            ToolyAction::SetDefaultPdfFoxit,
        ),
        // Identity
        cmd(
            "Enable Built-in Administrator (SID -500)",
            "Activate language-agnostic built-in local Administrator account",
            "Identity",
            "administrator sid 500 enable local admin",
            ToolyAction::EnableBuiltInAdmin,
        ),
        cmd(
            "Create New Local Account",
            "Open New Account slide-over inspector",
            "Identity",
            "new user local account create",
            ToolyAction::OpenInspector(InspectorTarget::NewLocalAccount),
        ),
        cmd(
            "Open System -> Network",
            "Jump to Network Stack & Adapters",
            "Navigation",
            "network adapters ip dns mtu",
            ToolyAction::SwitchSystemSegment(SystemSegment::Network),
        ),
        cmd(
            "Open System -> Printers",
            "Jump to Spooler, Printers & Error Resolver",
            "Navigation",
            "printers spooler",
            ToolyAction::SwitchSystemSegment(SystemSegment::Printers),
        ),
        cmd(
            "Open Apps -> Office & Mail",
            "Jump to Office Suite & Outlook MAPI Stores",
            "Navigation",
            "office outlook pst ost",
            ToolyAction::SwitchAppsSegment(AppsSegment::OfficeMail),
        ),
        cmd(
            "Open Identity -> Profile Backup",
            "Jump to Profile Backup, Certificates & Manifest Restore",
            "Navigation",
            "backup restore profile robocopy certificates",
            ToolyAction::SwitchIdentitySegment(IdentitySegment::ProfileBackup),
        ),
    ];

    // All 12 canonical printer error codes + human-readable symptoms
    for entry in PRINTER_ERROR_CATALOG {
        cmds.push(cmd(
            &format!("Fix Printer Error {}", entry.code),
            entry.symptom,
            "Printer Error",
            &format!("{} {} {}", entry.code, entry.symptom, entry.summary),
            ToolyAction::RemediatePrinterCode(entry.code.to_string()),
        ));
    }

    // All 10 enterprise bundle applications
    for app in services.packages.get_catalog() {
        cmds.push(cmd(
            &format!("Install {}", app.display_name),
            &format!("Enterprise bundle ({:?})", app.install_mode),
            "Install App",
            &format!(
                "install {} {} {}",
                app.app_id,
                app.display_name,
                app.winget_id.as_deref().unwrap_or("")
            ),
            ToolyAction::InstallCatalogApp {
                app_id: app.app_id.clone(),
                create_shortcuts: data.create_shortcuts,
            },
        ));
    }

    // Live discovered entities -> jump straight into their Slide-Over Inspector!
    for a in &data.adapters {
        cmds.push(cmd(
            &format!("Inspect Adapter: {}", a.name),
            &format!(
                "{} | {}",
                a.status,
                a.ip_addresses
                    .first()
                    .map(String::as_str)
                    .unwrap_or("No IP")
            ),
            "Adapter",
            &format!("adapter nic {} {}", a.name, a.description),
            ToolyAction::OpenInspector(InspectorTarget::Adapter(a.name.clone())),
        ));
    }
    for p in &data.printers {
        cmds.push(cmd(
            &format!("Inspect Printer: {}", p.name),
            &format!("{} ({})", p.port_name, p.status),
            "Printer",
            &format!("printer {} {}", p.name, p.driver_name),
            ToolyAction::OpenInspector(InspectorTarget::Printer(p.name.clone())),
        ));
    }
    for s in &data.mapi_stores {
        cmds.push(cmd(
            &format!("Inspect Outlook Store: {}", s.display_name),
            &format!(
                "{} | {} | {}",
                s.format_label(),
                s.formatted_size(),
                s.profile_name()
            ),
            "Outlook Store",
            &format!("pst ost mail {} {}", s.display_name, s.file_path),
            ToolyAction::OpenInspector(InspectorTarget::MapiStore(s.file_path.clone())),
        ));
    }
    for u in &data.local_accounts {
        cmds.push(cmd(
            &format!("Inspect Account: {}", u.username),
            &format!(
                "{} | {}",
                if u.is_admin { "Admin" } else { "Standard" },
                if u.is_enabled { "Enabled" } else { "Disabled" }
            ),
            "Account",
            &format!("user account {} {}", u.username, u.sid),
            ToolyAction::OpenInspector(InspectorTarget::LocalAccount(u.username.clone())),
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
