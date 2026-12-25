use crate::models::{
    BackupManifestData, BackupManifestItem, BackupValidationResult, BookmarkExportResult,
    CertExportFormat, CertStoreLocation, CertificateBackupResult, DomainReachabilityResult,
    DomainUserInfo, LocalAccountItem, ProfileRestoreResult, RobocopySyncResult, UserProfileMap,
};
use crate::safety::{AtomicRegistryService, ProcessLockGuard, ResourceGuard};
use crate::traits::{
    ActivityLogger, CertificateService, FileSystemService, HostIdentityProvider, NetworkService,
    ProcessRunner, RegistryService, WmiService, WmiValue,
};
use crate::utilities::formatters::quote_windows_arg;
use crate::{Result, ToolyError};
use chrono::Utc;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use zeroize::Zeroizing;

pub const BACKUP_MANIFEST_FILE_NAME: &str = "tooly_Backup_Manifest.json";

const STD_TIMEOUT: Duration = Duration::from_secs(60);
const SYNC_TIMEOUT: Duration = Duration::from_secs(3600);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

const BROWSER_PROCS: &[&str] = &["chrome", "msedge"];
const PROFILE_LOCKING_PROCS: &[&str] = &[
    "OUTLOOK", "WINWORD", "EXCEL", "POWERPNT", "ONENOTE", "chrome", "msedge",
];

const FORBIDDEN_USER_ROOTS: &[&str] = &[
    "c:\\",
    "c:\\windows",
    "c:\\program files",
    "c:\\program files (x86)",
    "c:\\users",
];

pub struct IdentityService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    network: Arc<dyn NetworkService>,
    host_identity: Arc<dyn HostIdentityProvider>,
    wmi: Option<Arc<dyn WmiService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl IdentityService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        network: Arc<dyn NetworkService>,
        host_identity: Arc<dyn HostIdentityProvider>,
        wmi: Option<Arc<dyn WmiService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            network,
            host_identity,
            wmi,
            logger,
        }
    }

    pub async fn get_local_accounts(&self, ct: &CancellationToken) -> Vec<LocalAccountItem> {
        let admin_members: HashSet<String> = self
            .host_identity
            .local_administrators_members()
            .into_iter()
            .map(|m| strip_domain_prefix(&m).to_ascii_lowercase())
            .collect();

        let mut list = Vec::new();
        if let Some(wmi) = &self.wmi
            && let Ok(rows) = wmi.query(
                "SELECT Name, SID, Disabled, Lockout FROM Win32_UserAccount WHERE LocalAccount = True",
                r"root\cimv2",
            )
        {
            for row in rows {
                let Some(name) = row.get("Name").and_then(|v| v.as_str()).map(str::trim) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let sid = row
                    .get("SID")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if is_hidden_system_account(name, &sid) {
                    continue;
                }
                let is_built_in = sid.ends_with("-500");
                let is_admin = is_built_in
                    || admin_members.contains(&name.to_ascii_lowercase())
                    || name.eq_ignore_ascii_case("Administrator");
                let disabled = row.get("Disabled").and_then(|v| v.as_bool()).unwrap_or(false);
                let locked = row.get("Lockout").and_then(|v| v.as_bool()).unwrap_or(false);

                list.push(LocalAccountItem {
                    username: name.to_string(),
                    sid,
                    is_enabled: !disabled,
                    is_locked: locked,
                    is_admin,
                    is_built_in_admin: is_built_in,
                });
            }
            if !list.is_empty() {
                return list;
            }
        }

        // Fallback: `net.exe user`
        if let Ok(res) = self
            .runner
            .run_async("net.exe", "user", None, STD_TIMEOUT, ct.clone())
            .await
            && res.exit_code == 0
        {
            let mut started = false;
            for line in res.stdout.lines() {
                let t = line.trim();
                if t.starts_with("---") {
                    started = true;
                    continue;
                }
                if !started {
                    continue;
                }
                if t.to_ascii_lowercase()
                    .contains("command completed successfully")
                {
                    break;
                }
                for token in t.split_whitespace() {
                    let sid = self
                        .host_identity
                        .translate_account_to_sid(token)
                        .unwrap_or_default();
                    if is_hidden_system_account(token, &sid) {
                        continue;
                    }
                    let is_built_in = sid.ends_with("-500")
                        || (sid.is_empty() && token.eq_ignore_ascii_case("Administrator"));
                    let is_admin = is_built_in
                        || admin_members.contains(&token.to_ascii_lowercase())
                        || token.eq_ignore_ascii_case("Administrator");
                    list.push(LocalAccountItem {
                        username: token.to_string(),
                        sid,
                        is_enabled: true,
                        is_locked: false,
                        is_admin,
                        is_built_in_admin: is_built_in,
                    });
                }
            }
        }
        list
    }

    pub async fn get_built_in_administrator(
        &self,
        ct: &CancellationToken,
    ) -> Option<LocalAccountItem> {
        self.get_local_accounts(ct)
            .await
            .into_iter()
            .find(|a| a.is_built_in_admin || a.sid.ends_with("-500"))
    }

    pub async fn enable_built_in_administrator(&self, ct: &CancellationToken) -> Result<bool> {
        let admin_name = self
            .get_built_in_administrator(ct)
            .await
            .map(|a| a.username)
            .unwrap_or_else(|| "Administrator".to_string());
        let q = quote_windows_arg(&admin_name)?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /active:yes"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn reset_built_in_admin_password(
        &self,
        new_password: &Zeroizing<String>,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if new_password.trim().is_empty() {
            return Err(ToolyError::Validation(
                "New administrator password cannot be empty.".into(),
            ));
        }
        let admin_name = self
            .get_built_in_administrator(ct)
            .await
            .map(|a| a.username)
            .unwrap_or_else(|| "Administrator".to_string());
        let q_user = quote_windows_arg(&admin_name)?;
        let q_pass = quote_windows_arg(new_password.as_str())?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q_user} {q_pass}"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn create_local_account(
        &self,
        username: &str,
        password: &Zeroizing<String>,
        description: Option<&str>,
        add_to_admin_group: bool,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if username.trim().is_empty() || password.trim().is_empty() {
            return Err(ToolyError::Validation(
                "Username and password are required.".into(),
            ));
        }
        let q_user = quote_windows_arg(username.trim())?;
        let q_pass = quote_windows_arg(password.as_str())?;
        let mut args = format!("user {q_user} {q_pass} /add");
        if let Some(desc) = description.map(str::trim).filter(|s| !s.is_empty()) {
            let q_desc = quote_windows_arg(desc)?;
            args.push_str(&format!(" /comment:{q_desc}"));
        }

        let res = self
            .runner
            .run_async("net.exe", &args, None, STD_TIMEOUT, ct.clone())
            .await?;
        if res.exit_code != 0 {
            return Ok(false);
        }

        if add_to_admin_group {
            let grp = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("localgroup Administrators {q_user} /add"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            return Ok(grp.exit_code == 0);
        }

        Ok(true)
    }

    pub async fn unlock_local_account(
        &self,
        username: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if username.trim().is_empty() {
            return Err(ToolyError::Validation("Username cannot be empty.".into()));
        }
        let q = quote_windows_arg(username.trim())?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /active:yes"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn set_account_enabled(
        &self,
        username: &str,
        enabled: bool,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if username.trim().is_empty() {
            return Err(ToolyError::Validation("Username cannot be empty.".into()));
        }
        let q = quote_windows_arg(username.trim())?;
        let flag = if enabled { "yes" } else { "no" };
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /active:{flag}"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn reset_user_password(
        &self,
        username: &str,
        new_password: &Zeroizing<String>,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if username.trim().is_empty() || new_password.trim().is_empty() {
            return Err(ToolyError::Validation(
                "Username and new password are required.".into(),
            ));
        }
        let q_user = quote_windows_arg(username.trim())?;
        let q_pass = quote_windows_arg(new_password.as_str())?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q_user} {q_pass}"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    pub async fn remove_local_account(
        &self,
        username: &str,
        sid: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<bool> {
        let trimmed = username.trim();
        if trimmed.is_empty() {
            return Err(ToolyError::Validation("Username cannot be empty.".into()));
        }
        let clean = strip_domain_prefix(trimmed);

        // Guardrail 1: Built-in Administrator protection
        if clean.eq_ignore_ascii_case("Administrator")
            || sid.is_some_and(|s| s.trim().ends_with("-500"))
        {
            return Err(ToolyError::SecurityViolation(
                "Cannot delete the built-in Administrator account (SID -500).".into(),
            ));
        }

        // Guardrail 2: Currently logged-in user protection (name + SID cross-check)
        let current_user = self.host_identity.current_username();
        if clean.eq_ignore_ascii_case(&current_user) {
            return Err(ToolyError::SecurityViolation(format!(
                "Cannot delete the currently logged-in user '{clean}'."
            )));
        }
        if let Some(target_sid) = sid.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(cur_sid) = self.host_identity.current_user_sid()
                && cur_sid.eq_ignore_ascii_case(target_sid)
            {
                return Err(ToolyError::SecurityViolation(
                    "Cannot delete the currently logged-in session SID.".into(),
                ));
            }
            for acc in self.get_local_accounts(ct).await {
                if (acc.username.eq_ignore_ascii_case(&current_user)
                    && acc.sid.eq_ignore_ascii_case(target_sid))
                    || (acc.sid.eq_ignore_ascii_case(target_sid)
                        && acc.username.eq_ignore_ascii_case(&current_user))
                {
                    return Err(ToolyError::SecurityViolation(
                        "Cannot delete the active session account.".into(),
                    ));
                }
            }
        }

        // Step 1: SAM deletion
        let q = quote_windows_arg(clean)?;
        let del = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /delete"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;

        // Step 2: Profile directory cleanup (forbidden-root guarded)
        let profile_dir = format!("C:\\Users\\{clean}");
        let low_dir = profile_dir.to_ascii_lowercase();
        if !FORBIDDEN_USER_ROOTS.contains(&low_dir.as_str()) && self.fs.dir_exists(&profile_dir) {
            let _ = self.fs.delete_dir(&profile_dir, true);
        }

        // Step 3: Atomic ProfileList registry removal
        if let Some(target_sid) = sid.map(str::trim).filter(|s| !s.is_empty()) {
            let prof_key = format!(
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\{target_sid}"
            );
            if self.registry.key_exists(&prof_key) {
                let _ = self.atomic_registry.execute_atomic_mutation(
                    &prof_key,
                    "Remove Deleted User ProfileList Entry",
                    |reg| {
                        reg.delete_key(&prof_key, true)?;
                        Ok(true)
                    },
                );
            }
        }

        Ok(del.exit_code == 0)
    }

    pub async fn test_domain_reachability(
        &self,
        domain_name: &str,
    ) -> Result<DomainReachabilityResult> {
        let domain = domain_name.trim();
        if domain.is_empty() {
            return Err(ToolyError::Validation(
                "Domain name cannot be empty.".into(),
            ));
        }
        let srv_query = format!("_ldap._tcp.dc._msdcs.{domain}");
        let (srv_targets, icmp, kerb, ldap, smb) = tokio::join!(
            self.network.resolve_srv_records(&srv_query),
            self.network.ping_host(domain, PROBE_TIMEOUT),
            self.network.test_port(domain, 88, PROBE_TIMEOUT),
            self.network.test_port(domain, 389, PROBE_TIMEOUT),
            self.network.test_port(domain, 445, PROBE_TIMEOUT),
        );

        let srv_ok = !srv_targets.is_empty();
        let reachable = (srv_ok || icmp) && kerb && ldap;
        let summary = format!(
            "Domain '{domain}': SRV={} ({} DC), ICMP={}, Kerberos:88={}, LDAP:389={}, SMB:445={}",
            if srv_ok { "PASS" } else { "FAIL" },
            srv_targets.len(),
            if icmp { "PASS" } else { "FAIL" },
            if kerb { "OPEN" } else { "CLOSED" },
            if ldap { "OPEN" } else { "CLOSED" },
            if smb { "OPEN" } else { "CLOSED" },
        );

        Ok(DomainReachabilityResult {
            domain: domain.to_string(),
            dns_srv_resolved: srv_ok,
            srv_targets,
            icmp_reachable: icmp,
            kerberos_port_open: kerb,
            ldap_port_open: ldap,
            smb_port_open: smb,
            is_reachable: reachable,
            diagnostics_summary: summary,
        })
    }

    pub async fn get_domain_user(
        &self,
        domain: &str,
        username: &str,
        ct: &CancellationToken,
    ) -> Result<Option<DomainUserInfo>> {
        if username.trim().is_empty() {
            return Err(ToolyError::Validation("Username cannot be empty.".into()));
        }
        let q = quote_windows_arg(username.trim())?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /domain"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        if res.exit_code != 0 {
            return Ok(None);
        }
        let low = res.stdout.to_ascii_lowercase();
        let locked = low.contains("account active") && low.contains("locked");
        let disabled = low.contains("account active               no");
        let upn = format!("{}@{}", username.trim(), domain.trim());
        Ok(Some(DomainUserInfo {
            sam_account_name: username.trim().to_string(),
            user_principal_name: upn.clone(),
            email_address: upn,
            is_enabled: !disabled,
            is_locked_out: locked,
        }))
    }

    pub async fn unlock_domain_user(
        &self,
        _domain: &str,
        username: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        if username.trim().is_empty() {
            return Err(ToolyError::Validation("Username cannot be empty.".into()));
        }
        let q = quote_windows_arg(username.trim())?;
        let res = self
            .runner
            .run_async(
                "net.exe",
                &format!("user {q} /active:yes /domain"),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await?;
        Ok(res.exit_code == 0)
    }

    fn resolve_computer_system_path(&self) -> String {
        if let Some(wmi) = &self.wmi
            && let Ok(Some(row)) =
                wmi.query_first("SELECT Name FROM Win32_ComputerSystem", r"root\cimv2")
            && let Some(name) = row.get("Name").and_then(|v| v.as_str())
        {
            return format!("Win32_ComputerSystem.Name=\"{name}\"");
        }
        let host = self
            .fs
            .env_var("COMPUTERNAME")
            .unwrap_or_else(|| "LOCALHOST".into());
        format!("Win32_ComputerSystem.Name=\"{host}\"")
    }

    pub fn join_domain(
        &self,
        domain: &str,
        username: Option<&str>,
        password: Option<&Zeroizing<String>>,
    ) -> Result<bool> {
        if domain.trim().is_empty() {
            return Err(ToolyError::Validation(
                "Domain name cannot be empty.".into(),
            ));
        }
        let Some(wmi) = &self.wmi else {
            return Err(ToolyError::Wmi("WMI service is unavailable.".into()));
        };
        let obj_path = self.resolve_computer_system_path();
        let mut params = HashMap::new();
        params.insert("Name".into(), WmiValue::String(domain.trim().to_string()));
        params.insert(
            "UserName".into(),
            username
                .map(|u| WmiValue::String(u.to_string()))
                .unwrap_or(WmiValue::Null),
        );
        params.insert(
            "Password".into(),
            password
                .map(|p| WmiValue::String(p.as_str().to_string()))
                .unwrap_or(WmiValue::Null),
        );
        params.insert("AccountOU".into(), WmiValue::Null);
        params.insert("FJoinOptions".into(), WmiValue::U64(3)); // JOIN_DOMAIN | ACCT_CREATE

        let rc = wmi.execute_method(
            &obj_path,
            "Win32_ComputerSystem",
            "JoinDomainOrWorkgroup",
            &params,
            r"root\cimv2",
        )?;
        Ok(rc == 0)
    }

    /// Critical Lockout Defense: requires at least one enabled member of local `Administrators`
    /// (`S-1-5-32-544`) before permitting domain disjoin.
    pub async fn disjoin_domain(
        &self,
        workgroup_name: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        let accounts = self.get_local_accounts(ct).await;
        let has_enabled_admin = accounts.iter().any(|a| a.is_admin && a.is_enabled);
        if !has_enabled_admin {
            if let Some(l) = &self.logger {
                l.error(
                    "IdentityService",
                    "CRITICAL LOCKOUT DEFENSE: Disjoin blocked because no enabled local Administrator exists.",
                );
            }
            return Err(ToolyError::LockoutDefenseTriggered(
                "Cannot disjoin domain without at least one active, enabled local Administrators member.".into(),
            ));
        }

        let Some(wmi) = &self.wmi else {
            return Err(ToolyError::Wmi("WMI service is unavailable.".into()));
        };
        let obj_path = self.resolve_computer_system_path();
        let mut params = HashMap::new();
        params.insert(
            "Name".into(),
            WmiValue::String(workgroup_name.trim().to_string()),
        );
        params.insert("Password".into(), WmiValue::Null);
        params.insert("UserName".into(), WmiValue::Null);
        params.insert("AccountOU".into(), WmiValue::Null);
        params.insert("FJoinOptions".into(), WmiValue::U64(0));

        let rc = wmi.execute_method(
            &obj_path,
            "Win32_ComputerSystem",
            "UnjoinDomainOrWorkgroup",
            &params,
            r"root\cimv2",
        )?;
        Ok(rc == 0)
    }
}

pub struct BackupService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    resource_guard: Arc<ResourceGuard>,
    lock_guard: Arc<ProcessLockGuard>,
    cert_service: Arc<dyn CertificateService>,
    host_identity: Arc<dyn HostIdentityProvider>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl BackupService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        resource_guard: Arc<ResourceGuard>,
        lock_guard: Arc<ProcessLockGuard>,
        cert_service: Arc<dyn CertificateService>,
        host_identity: Arc<dyn HostIdentityProvider>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            resource_guard,
            lock_guard,
            cert_service,
            host_identity,
            logger,
        }
    }

    pub fn get_user_profile_map(&self, username: Option<&str>) -> UserProfileMap {
        let user = username
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.host_identity.current_username());
        let profile = format!("C:\\Users\\{user}");
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";

        let desktop = self.resolve_shell_folder(
            key,
            "Desktop",
            &format!("{profile}\\Desktop"),
            &profile,
            &user,
        );
        let docs = self.resolve_shell_folder(
            key,
            "Personal",
            &format!("{profile}\\Documents"),
            &profile,
            &user,
        );
        let downloads = self.resolve_shell_folder(
            key,
            "{374DE290-123F-4565-9164-39C4925E467B}",
            &format!("{profile}\\Downloads"),
            &profile,
            &user,
        );
        let favs = self.resolve_shell_folder(
            key,
            "Favorites",
            &format!("{profile}\\Favorites"),
            &profile,
            &user,
        );
        let pics = self.resolve_shell_folder(
            key,
            "My Pictures",
            &format!("{profile}\\Pictures"),
            &profile,
            &user,
        );

        let is_onedrive = [&desktop, &docs, &downloads, &pics]
            .iter()
            .any(|p| p.to_ascii_lowercase().contains("onedrive"));

        UserProfileMap {
            username: user,
            profile_path: profile,
            desktop_path: desktop,
            documents_path: docs,
            downloads_path: downloads,
            favorites_path: favs,
            pictures_path: pics,
            is_onedrive_redirected: is_onedrive,
        }
    }

    fn resolve_shell_folder(
        &self,
        key: &str,
        value_name: &str,
        fallback: &str,
        profile_dir: &str,
        user: &str,
    ) -> String {
        if let Some(raw) = self.registry.get_string(key, value_name)
            && !raw.trim().is_empty()
        {
            return replace_case_insensitive(
                &replace_case_insensitive(&raw, "%USERPROFILE%", profile_dir),
                "%USERNAME%",
                user,
            );
        }
        fallback.to_string()
    }

    pub async fn export_browser_bookmarks(
        &self,
        destination_dir: &str,
        ct: &CancellationToken,
    ) -> Result<Vec<BookmarkExportResult>> {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(BROWSER_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        self.fs.create_dir_all(destination_dir)?;
        let local = self
            .fs
            .env_var("LOCALAPPDATA")
            .unwrap_or_else(|| r"C:\Users\Default\AppData\Local".into());

        let roots = [
            ("Chrome", format!("{local}\\Google\\Chrome\\User Data")),
            ("Edge", format!("{local}\\Microsoft\\Edge\\User Data")),
        ];

        let mut results = Vec::new();
        for (browser, root) in roots {
            if !self.fs.dir_exists(&root) {
                continue;
            }
            let mut profiles = vec![format!("{root}\\Default")];
            for dir in self.fs.enumerate_dirs(&root, false) {
                if let Some(name) = Path::new(&dir).file_name().and_then(|n| n.to_str())
                    && name.to_ascii_lowercase().starts_with("profile ")
                {
                    profiles.push(dir);
                }
            }

            for prof_dir in profiles {
                let src = format!("{prof_dir}\\Bookmarks");
                if !self.fs.file_exists(&src) {
                    continue;
                }
                let prof_name = Path::new(&prof_dir)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Default");
                let dst = format!(
                    "{}\\{browser}_{prof_name}_Bookmarks.json",
                    destination_dir.trim_end_matches(['\\', '/'])
                );
                self.fs.copy_file(&src, &dst, true)?;
                let hash = self.resource_guard.compute_sha256(&dst, ct).await?;
                let count = self
                    .fs
                    .read_to_string(&dst)
                    .ok()
                    .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                    .map(|val| count_bookmark_nodes(val.get("roots").unwrap_or(&val)))
                    .unwrap_or(0);

                results.push(BookmarkExportResult {
                    browser: browser.to_string(),
                    profile_name: prof_name.to_string(),
                    source_file: src,
                    export_path: dst,
                    sha256_hash: hash,
                    entry_count: count,
                    success: true,
                });
            }
        }
        Ok(results)
    }

    pub fn export_certificates(
        &self,
        store_name: &str,
        location: CertStoreLocation,
        format: CertExportFormat,
        destination_dir: &str,
        password: Option<&Zeroizing<String>>,
    ) -> Result<CertificateBackupResult> {
        self.cert_service.export_certificates(
            store_name,
            location,
            format,
            destination_dir,
            password,
        )
    }

    pub async fn run_robocopy_sync(
        &self,
        source: &str,
        destination: &str,
        mirror: bool,
        ct: &CancellationToken,
    ) -> Result<RobocopySyncResult> {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(
                PROFILE_LOCKING_PROCS,
                Some(Duration::from_secs(3)),
                true,
                ct,
            )
            .await;

        self.fs.create_dir_all(destination)?;
        let mode = if mirror { "/MIR" } else { "/E" };
        let args =
            format!("\"{source}\" \"{destination}\" {mode} /MT:16 /COPY:DAT /R:2 /W:2 /XJ /ZB /NP");
        let mut res = self
            .runner
            .run_async("robocopy.exe", &args, None, SYNC_TIMEOUT, ct.clone())
            .await?;

        // Privilege fallback when SeBackupPrivilege is unavailable
        let combined = format!("{} {}", res.stdout, res.stderr).to_ascii_lowercase();
        if res.exit_code == 16 && combined.contains("backup and restore files") {
            let fallback_args =
                format!("\"{source}\" \"{destination}\" {mode} /MT:16 /COPY:DAT /R:2 /W:2 /XJ /NP");
            res = self
                .runner
                .run_async(
                    "robocopy.exe",
                    &fallback_args,
                    None,
                    SYNC_TIMEOUT,
                    ct.clone(),
                )
                .await?;
        }

        // Strict bitmask evaluation: 0..=7 succeed; negative codes (error/timeout) and >= 8 fail
        let is_success = (0..8).contains(&res.exit_code);
        Ok(RobocopySyncResult {
            source: source.to_string(),
            destination: destination.to_string(),
            exit_code: res.exit_code,
            is_success,
            output: res.stdout,
            error_output: res.stderr,
        })
    }

    pub async fn create_backup_manifest(
        &self,
        source_directory: &str,
        manifest_output_path: &str,
        ct: &CancellationToken,
    ) -> Result<BackupManifestData> {
        let norm_root = source_directory
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_string();
        let all_files = self.fs.enumerate_files(source_directory, true);
        let mut items = Vec::new();
        let mut total_bytes = 0u64;

        for file in all_files {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            if file
                .to_ascii_lowercase()
                .ends_with(&BACKUP_MANIFEST_FILE_NAME.to_ascii_lowercase())
            {
                continue;
            }
            let size = self.fs.file_size(&file)?;
            let hash = self.resource_guard.compute_sha256(&file, ct).await?;
            let norm_file = file.replace('\\', "/");
            let prefix = format!("{norm_root}/");
            let rel = if norm_file.len() > prefix.len()
                && norm_file[..prefix.len()].eq_ignore_ascii_case(&prefix)
            {
                norm_file[prefix.len()..].to_string()
            } else {
                Path::new(&file)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(&file)
                    .to_string()
            };
            total_bytes = total_bytes.saturating_add(size);
            items.push(BackupManifestItem {
                relative_path: rel,
                sha256_hash: hash,
                size_bytes: size,
            });
        }

        let manifest = BackupManifestData {
            created_at_utc: Utc::now(),
            source_directory: source_directory.to_string(),
            total_size_bytes: total_bytes,
            files: items,
        };

        if let Some(parent) = Path::new(manifest_output_path)
            .parent()
            .and_then(|p| p.to_str())
            && !parent.is_empty()
        {
            self.fs.create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(&manifest)?;
        self.fs.write_string(manifest_output_path, &json)?;
        Ok(manifest)
    }

    pub async fn validate_backup_manifest(
        &self,
        target_directory: &str,
        manifest_path: &str,
        ct: &CancellationToken,
    ) -> Result<BackupValidationResult> {
        if !self.fs.file_exists(manifest_path) {
            return Err(ToolyError::NotFound(manifest_path.to_string()));
        }
        let json = self.fs.read_to_string(manifest_path)?;
        let manifest: BackupManifestData = serde_json::from_str(&json)?;

        let mut matched = 0usize;
        let mut missing = Vec::new();
        let mut corrupted = Vec::new();
        let base = target_directory.trim_end_matches(['\\', '/']);

        for item in &manifest.files {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            let rel_win = item.relative_path.replace('/', "\\");
            let full = format!("{base}\\{}", rel_win.trim_start_matches('\\'));
            if !self.fs.file_exists(&full) {
                missing.push(item.relative_path.clone());
                continue;
            }
            let sz = self.fs.file_size(&full).unwrap_or(u64::MAX);
            if sz != item.size_bytes {
                corrupted.push(item.relative_path.clone());
                continue;
            }
            let hash = self.resource_guard.compute_sha256(&full, ct).await?;
            if hash.eq_ignore_ascii_case(&item.sha256_hash) {
                matched += 1;
            } else {
                corrupted.push(item.relative_path.clone());
            }
        }

        let is_intact = missing.is_empty() && corrupted.is_empty();
        Ok(BackupValidationResult {
            matched_count: matched,
            corrupted_count: corrupted.len(),
            missing_count: missing.len(),
            is_intact,
            missing_files: missing,
            corrupted_files: corrupted,
        })
    }

    pub async fn restore_profile_data(
        &self,
        backup_directory: &str,
        manifest_path: &str,
        target_user: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<ProfileRestoreResult> {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(
                PROFILE_LOCKING_PROCS,
                Some(Duration::from_secs(3)),
                true,
                ct,
            )
            .await;

        let validation = self
            .validate_backup_manifest(backup_directory, manifest_path, ct)
            .await?;
        if !validation.is_intact {
            return Ok(ProfileRestoreResult {
                validated: false,
                files_restored: 0,
                success: false,
                message: format!(
                    "Pre-flight restore validation failed: {} missing, {} corrupted.",
                    validation.missing_count, validation.corrupted_count
                ),
            });
        }

        let json = self.fs.read_to_string(manifest_path)?;
        let manifest: BackupManifestData = serde_json::from_str(&json)?;
        let profile = self.get_user_profile_map(target_user);
        let src_base = backup_directory.trim_end_matches(['\\', '/']);
        let dst_base = profile.profile_path.trim_end_matches(['\\', '/']);

        let mut restored = 0usize;
        for item in &manifest.files {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            let rel_win = item.relative_path.replace('/', "\\");
            let rel_clean = rel_win.trim_start_matches('\\');
            let src = format!("{src_base}\\{rel_clean}");
            let dst = format!("{dst_base}\\{rel_clean}");
            if let Some(parent) = Path::new(&dst).parent().and_then(|p| p.to_str())
                && !parent.is_empty()
            {
                self.fs.create_dir_all(parent)?;
            }
            self.fs.copy_file(&src, &dst, true)?;
            restored += 1;
        }

        if let Some(l) = &self.logger {
            l.success(
                "BackupService",
                format!(
                    "Restored {restored} verified file(s) to '{}'.",
                    profile.profile_path
                ),
            );
        }

        Ok(ProfileRestoreResult {
            validated: true,
            files_restored: restored,
            success: true,
            message: format!(
                "Successfully restored {restored} SHA-256 verified file(s) to '{}'.",
                profile.profile_path
            ),
        })
    }
}

fn is_hidden_system_account(username: &str, sid: &str) -> bool {
    sid.ends_with("-501")
        || sid.ends_with("-503")
        || sid.ends_with("-504")
        || username.eq_ignore_ascii_case("Guest")
        || username.eq_ignore_ascii_case("DefaultAccount")
        || username.eq_ignore_ascii_case("WDAGUtilityAccount")
}

fn strip_domain_prefix(name: &str) -> &str {
    match name.rfind('\\') {
        Some(idx) => &name[idx + 1..],
        None => name,
    }
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    let low_h = haystack.to_ascii_lowercase();
    let low_n = needle.to_ascii_lowercase();
    if let Some(pos) = low_h.find(&low_n) {
        let mut out = String::with_capacity(haystack.len() + replacement.len());
        out.push_str(&haystack[..pos]);
        out.push_str(replacement);
        out.push_str(&haystack[pos + needle.len()..]);
        out
    } else {
        haystack.to_string()
    }
}

fn count_bookmark_nodes(val: &Value) -> usize {
    match val {
        Value::Object(map) => {
            let mut total = 0usize;
            if let Some(Value::String(t)) = map.get("type")
                && t.eq_ignore_ascii_case("url")
            {
                total += 1;
            }
            if let Some(Value::Array(children)) = map.get("children") {
                for c in children {
                    total += count_bookmark_nodes(c);
                }
            } else {
                for v in map.values() {
                    total += count_bookmark_nodes(v);
                }
            }
            total
        }
        Value::Array(arr) => arr.iter().map(count_bookmark_nodes).sum(),
        _ => 0,
    }
}
