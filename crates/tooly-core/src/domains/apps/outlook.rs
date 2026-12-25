use crate::models::{
    DataFileRelocationResult, MapiDataFileInfo, OperationResult, PstPipelineResult,
    QuickMailRepairResult, StoreCompactionInspection,
};
use crate::safety::{
    AtomicRegistryService, DEFAULT_HEADROOM_MULTIPLIER, ProcessLockGuard, ResourceGuard,
};
use crate::traits::{
    ActivityLogger, FileSystemService, OutlookComService, ProcessRunner, RegistryService,
    RegistryValue,
};
use crate::{Result, ToolyError};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const OUTLOOK_PROCS: &[&str] = &["OUTLOOK"];

const MAPI_PROFILE_BASES: &[&str] = &[
    r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles",
    r"HKCU\Software\Microsoft\Office\15.0\Outlook\Profiles",
    r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows Messaging Subsystem\Profiles",
];

pub const EXCLUDED_CLONE_FOLDERS: &[&str] = &[
    "Inbox",
    "Deleted Items",
    "Sent Items",
    "Drafts",
    "Outbox",
    "Junk E-mail",
    "Junk Email",
    "Conversation History",
    "Sync Issues",
    "Calendar",
    "Contacts",
    "Journal",
    "Notes",
    "Tasks",
    "RSS Feeds",
    "Conversation Action Settings",
    "Quick Step Settings",
    "Search Folders",
];

/// Decodes null-terminated UTF-16LE MAPI binary property (`001f6700`, `001f3001`, `001f3006`).
pub fn decode_mapi_unicode(bytes: &[u8]) -> String {
    let (chunks, _) = bytes.as_chunks::<2>();
    let mut units = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let u = u16::from_le_bytes(*chunk);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

/// Decodes null-terminated ANSI MAPI binary property (`001e6700`).
pub fn decode_mapi_ansi(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub struct OutlookService {
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    fs: Arc<dyn FileSystemService>,
    lock_guard: Arc<ProcessLockGuard>,
    resource_guard: Arc<ResourceGuard>,
    runner: Arc<dyn ProcessRunner>,
    outlook_com: Option<Arc<dyn OutlookComService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl OutlookService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        fs: Arc<dyn FileSystemService>,
        lock_guard: Arc<ProcessLockGuard>,
        resource_guard: Arc<ResourceGuard>,
        runner: Arc<dyn ProcessRunner>,
        outlook_com: Option<Arc<dyn OutlookComService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            registry,
            atomic_registry,
            fs,
            lock_guard,
            resource_guard,
            runner,
            outlook_com,
            logger,
        }
    }

    fn app_data(&self) -> String {
        self.fs
            .env_var("APPDATA")
            .unwrap_or_else(|| r"C:\Users\Default\AppData\Roaming".into())
    }

    fn local_app_data(&self) -> String {
        self.fs
            .env_var("LOCALAPPDATA")
            .unwrap_or_else(|| r"C:\Users\Default\AppData\Local".into())
    }

    fn user_profile(&self) -> String {
        self.fs
            .env_var("USERPROFILE")
            .unwrap_or_else(|| r"C:\Users\Default".into())
    }

    pub fn discover_data_files(&self) -> Vec<MapiDataFileInfo> {
        let mut found: HashMap<String, MapiDataFileInfo> = HashMap::new();

        // Source 1: MAPI Registry Profiles
        for &base in MAPI_PROFILE_BASES {
            if self.registry.key_exists(base) {
                self.scan_profile_keys_recursively(base, &mut found);
            }
        }

        // Source 2: Search\DefaultStorePath
        let search_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Search";
        if let Some(path) = self.registry.get_string(search_key, "DefaultStorePath") {
            self.register_discovered_file(&path, None, None, search_key, &mut found);
        }

        // Source 3: Standard filesystem Outlook folders
        for dir in [
            format!("{}\\Microsoft\\Outlook", self.local_app_data()),
            format!("{}\\Documents\\Outlook Files", self.user_profile()),
        ] {
            if self.fs.dir_exists(&dir) {
                for f in self.fs.enumerate_files(&dir, false) {
                    self.register_discovered_file(&f, None, None, "", &mut found);
                }
            }
        }

        let mut list: Vec<MapiDataFileInfo> = found.into_values().collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.file_size_bytes));
        list
    }

    fn scan_profile_keys_recursively(
        &self,
        key_path: &str,
        found: &mut HashMap<String, MapiDataFileInfo>,
    ) {
        let maybe_path = self
            .read_mapi_string(key_path, "001f6700", true)
            .or_else(|| self.read_mapi_string(key_path, "001e6700", false));

        if let Some(path) = maybe_path {
            let display = self.read_mapi_string(key_path, "001f3001", true);
            let provider = self.read_mapi_string(key_path, "001f3006", true);
            self.register_discovered_file(
                &path,
                display.as_deref(),
                provider.as_deref(),
                key_path,
                found,
            );
        }

        for sub in self.registry.sub_key_names(key_path) {
            let child = format!("{key_path}\\{sub}");
            self.scan_profile_keys_recursively(&child, found);
        }
    }

    fn read_mapi_string(&self, key_path: &str, value_name: &str, unicode: bool) -> Option<String> {
        match self.registry.get_value(key_path, value_name)? {
            RegistryValue::Binary(bytes) => {
                let s = if unicode {
                    decode_mapi_unicode(&bytes)
                } else {
                    decode_mapi_ansi(&bytes)
                };
                if s.trim().is_empty() { None } else { Some(s) }
            }
            RegistryValue::String(s) | RegistryValue::ExpandString(s) => {
                if s.trim().is_empty() {
                    None
                } else {
                    Some(s)
                }
            }
            _ => None,
        }
    }

    fn register_discovered_file(
        &self,
        raw_path: &str,
        display_name: Option<&str>,
        provider_name: Option<&str>,
        reg_path: &str,
        found: &mut HashMap<String, MapiDataFileInfo>,
    ) {
        let clean = raw_path.trim().trim_matches('\0');
        let low = clean.to_ascii_lowercase();
        let is_pst = low.ends_with(".pst");
        let is_ost = low.ends_with(".ost");
        if (!is_pst && !is_ost) || !self.fs.file_exists(clean) {
            return;
        }
        if found.contains_key(&low) {
            return;
        }

        let file_name = Path::new(clean)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(clean);
        let size = self.fs.file_size(clean).unwrap_or(0);

        found.insert(
            low,
            MapiDataFileInfo {
                file_path: clean.to_string(),
                display_name: display_name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(file_name)
                    .to_string(),
                provider_name: provider_name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("Outlook Store")
                    .to_string(),
                is_ost,
                is_pst,
                file_size_bytes: size,
                registry_path: reg_path.to_string(),
                exists_on_disk: true,
            },
        );
    }

    pub async fn repair_global_mail_settings(&self, ct: &CancellationToken) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;
        let mail_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Options\Mail";
        self.atomic_registry.execute_atomic_mutation(
            mail_key,
            "Enable Send Mail Immediately",
            |reg| {
                reg.create_key(mail_key)?;
                reg.set_value(mail_key, "Send Mail Immediately", &RegistryValue::DWord(1))?;
                Ok(true)
            },
        )
    }

    pub async fn quick_mail_and_cache_repair(
        &self,
        profile_name: Option<&str>,
        ct: &CancellationToken,
    ) -> QuickMailRepairResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        // 1. Stuck Outbox
        let mail_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Options\Mail";
        let outbox_ok = self
            .atomic_registry
            .execute_atomic_mutation(mail_key, "Quick Mail Outbox Flag", |reg| {
                reg.create_key(mail_key)?;
                reg.set_value(mail_key, "Send Mail Immediately", &RegistryValue::DWord(1))?;
                Ok(true)
            })
            .success;

        // 2. SRS Reset
        let roaming_outlook = format!("{}\\Microsoft\\Outlook", self.app_data());
        let mut srs_reset = false;
        let target_profile = profile_name.map(str::trim).filter(|s| !s.is_empty());
        if self.fs.dir_exists(&roaming_outlook) {
            for f in self.fs.enumerate_files(&roaming_outlook, false) {
                if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                    let low = name.to_ascii_lowercase();
                    if low.ends_with(".srs") {
                        let matches = match target_profile {
                            Some(prof) => low == format!("{}.srs", prof.to_ascii_lowercase()),
                            None => true,
                        };
                        if matches && self.fs.delete_file(&f).is_ok() {
                            srs_reset = true;
                        }
                    }
                }
            }
        }

        // 3. RoamCache purge STRICTLY preserving Stream_Autocomplete_*.dat
        let roam_cache = format!("{}\\Microsoft\\Outlook\\RoamCache", self.local_app_data());
        let mut roam_cleaned = false;
        let mut autocomplete_preserved = true;
        if self.fs.dir_exists(&roam_cache) {
            for f in self.fs.enumerate_files(&roam_cache, false) {
                if let Some(name) = Path::new(&f).file_name().and_then(|n| n.to_str()) {
                    let low = name.to_ascii_lowercase();
                    if low.starts_with("stream_autocomplete_") && low.ends_with(".dat") {
                        autocomplete_preserved = true;
                        continue;
                    }
                    if !self.fs.is_file_locked(&f) && self.fs.delete_file(&f).is_ok() {
                        roam_cleaned = true;
                    }
                }
            }
        }

        // 4. Profile-scoped NavPane XML & registry reset
        let mut nav_reset = false;
        let profiles_base = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles";
        if let Some(prof) = target_profile {
            let xml = format!("{roaming_outlook}\\{prof}.xml");
            if self.fs.file_exists(&xml) && self.fs.delete_file(&xml).is_ok() {
                nav_reset = true;
            }
            let pkey = format!("{profiles_base}\\{prof}");
            if self.registry.value_exists(&pkey, "NavPane")
                && self.registry.delete_value(&pkey, "NavPane").is_ok()
            {
                nav_reset = true;
            }
        } else {
            if self.fs.dir_exists(&roaming_outlook) {
                for f in self.fs.enumerate_files(&roaming_outlook, false) {
                    if f.to_ascii_lowercase().ends_with(".xml") && self.fs.delete_file(&f).is_ok() {
                        nav_reset = true;
                    }
                }
            }
            for sub in self.registry.sub_key_names(profiles_base) {
                let pkey = format!("{profiles_base}\\{sub}");
                if self.registry.value_exists(&pkey, "NavPane")
                    && self.registry.delete_value(&pkey, "NavPane").is_ok()
                {
                    nav_reset = true;
                }
            }
        }

        QuickMailRepairResult {
            stuck_outbox_cleared: outbox_ok,
            srs_reset,
            roam_cache_cleaned: roam_cleaned,
            autocomplete_preserved,
            nav_pane_reset: nav_reset,
            success: outbox_ok,
            message: format!(
                "Quick Mail & Cache Repair finished (autocomplete preserved={autocomplete_preserved})."
            ),
        }
    }

    pub async fn expand_data_file_limits_to_100gb(
        &self,
        ct: &CancellationToken,
    ) -> OperationResult {
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;
        self.expand_limits_core()
    }

    fn expand_limits_core(&self) -> OperationResult {
        let keys = [
            r"HKCU\Software\Policies\Microsoft\Office\16.0\Outlook\PST",
            r"HKCU\Software\Microsoft\Office\16.0\Outlook\PST",
            r"HKCU\Software\Policies\Microsoft\Office\16.0\Outlook\OST",
            r"HKCU\Software\Microsoft\Office\16.0\Outlook\OST",
        ];
        let mut last_backup = None;
        for key in keys {
            let res = self.atomic_registry.execute_atomic_mutation(
                key,
                "Expand Outlook PST/OST Limit to 100 GB",
                |reg| {
                    reg.create_key(key)?;
                    reg.set_value(key, "MaxLargeFileSize", &RegistryValue::DWord(102_400))?;
                    reg.set_value(key, "WarnLargeFileSize", &RegistryValue::DWord(97_280))?;
                    reg.set_value(key, "MaxFileSize", &RegistryValue::DWord(102_400))?;
                    reg.set_value(key, "WarnFileSize", &RegistryValue::DWord(97_280))?;
                    Ok(true)
                },
            );
            if !res.success {
                return res;
            }
            last_backup = res.backup_path;
        }
        OperationResult::ok_with_backup(
            "Outlook PST/OST size limits expanded to 100 GB (102,400 MB) across user & policy hives.",
            last_backup,
        )
    }

    pub async fn run_new_default_pst_pipeline(
        &self,
        target_pst_path: &str,
        source_pst_path: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<PstPipelineResult> {
        if target_pst_path.trim().is_empty() {
            return Err(ToolyError::Validation(
                "Target PST path cannot be empty.".into(),
            ));
        }

        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        let limit_ok = self.expand_limits_core().success;
        if let Some(parent) = Path::new(target_pst_path).parent().and_then(|p| p.to_str())
            && !parent.is_empty()
        {
            self.fs.create_dir_all(parent)?;
        }

        let mut folders_cloned = 0usize;
        let mut rules_migrated = 0usize;
        let mut is_default = false;

        if let Some(com) = &self.outlook_com {
            if let Some(src) =
                source_pst_path.filter(|s| !s.trim().is_empty() && self.fs.file_exists(s))
            {
                folders_cloned =
                    com.clone_folder_hierarchy(src, target_pst_path, EXCLUDED_CLONE_FOLDERS)?;
                rules_migrated = com.migrate_rules(src, target_pst_path)?;
            }
            is_default = com
                .check_default_delivery_store(target_pst_path)
                .unwrap_or(false);
        }

        // Strict no-stub integrity gate: never fabricate a fake PST file
        if !self.fs.file_exists(target_pst_path) {
            return Ok(PstPipelineResult {
                target_pst_path: target_pst_path.to_string(),
                size_limit_expanded: limit_ok,
                folders_cloned_count: folders_cloned,
                rules_migrated_count: rules_migrated,
                is_default_set: false,
                success: false,
                message: "Target PST was not created by Outlook COM. Aborted without writing stub or updating DefaultStorePath.".into(),
            });
        }

        let search_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Search";
        let reg_ok = self
            .atomic_registry
            .execute_atomic_mutation(search_key, "Update Outlook DefaultStorePath", |reg| {
                reg.create_key(search_key)?;
                reg.set_value(
                    search_key,
                    "DefaultStorePath",
                    &RegistryValue::String(target_pst_path.to_string()),
                )?;
                Ok(true)
            })
            .success;

        let msg = if is_default {
            format!(
                "New Default PST pipeline completed ({folders_cloned} folders, {rules_migrated} rules)."
            )
        } else {
            format!(
                "PST created ({folders_cloned} folders, {rules_migrated} rules). Outlook COM cannot reassign an existing account's default store automatically; confirm in Outlook Account Settings -> Data Files."
            )
        };

        Ok(PstPipelineResult {
            target_pst_path: target_pst_path.to_string(),
            size_limit_expanded: limit_ok,
            folders_cloned_count: folders_cloned,
            rules_migrated_count: rules_migrated,
            is_default_set: is_default,
            success: limit_ok && reg_ok,
            message: msg,
        })
    }

    pub async fn relocate_data_file(
        &self,
        source_file_path: &str,
        destination_dir: &str,
        registry_key_path: Option<&str>,
        ct: &CancellationToken,
    ) -> Result<DataFileRelocationResult> {
        if !self.fs.file_exists(source_file_path) {
            return Err(ToolyError::NotFound(source_file_path.to_string()));
        }
        let file_name = Path::new(source_file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| ToolyError::Validation("Invalid source file path.".into()))?;
        let dest_path = format!(
            "{}\\{file_name}",
            destination_dir.trim_end_matches(['\\', '/'])
        );

        let file_size = self.fs.file_size(source_file_path)?;
        if source_file_path.eq_ignore_ascii_case(&dest_path) {
            return Ok(DataFileRelocationResult {
                source_path: source_file_path.into(),
                destination_path: dest_path,
                file_size_bytes: file_size,
                sha256_matched: true,
                symlink_created: false,
                registry_updated: false,
                success: true,
                message: "Source and destination paths are identical; no relocation needed.".into(),
            });
        }

        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        self.resource_guard.validate_disk_space(
            destination_dir,
            file_size,
            DEFAULT_HEADROOM_MULTIPLIER,
        )?;
        self.fs.create_dir_all(destination_dir)?;

        let pre_hash = self
            .resource_guard
            .compute_sha256(source_file_path, ct)
            .await?;
        self.fs.copy_file(source_file_path, &dest_path, true)?;
        let post_hash = self.resource_guard.compute_sha256(&dest_path, ct).await?;

        if !pre_hash.eq_ignore_ascii_case(&post_hash) {
            let _ = self.fs.delete_file(&dest_path);
            return Err(ToolyError::IntegrityMismatch(format!(
                "SHA-256 mismatch after copying '{source_file_path}' -> '{dest_path}'"
            )));
        }

        let is_ost = source_file_path.to_ascii_lowercase().ends_with(".ost");
        if is_ost {
            let backup_src = format!("{source_file_path}.tooly.bak");
            self.fs.move_file(source_file_path, &backup_src)?;
            match self
                .fs
                .create_symlink_or_fallback(source_file_path, &dest_path)
            {
                Ok(()) => {
                    let _ = self.fs.delete_file(&backup_src);
                    Ok(DataFileRelocationResult {
                        source_path: source_file_path.into(),
                        destination_path: dest_path,
                        file_size_bytes: file_size,
                        sha256_matched: true,
                        symlink_created: true,
                        registry_updated: false,
                        success: true,
                        message: "OST relocated with SHA-256 match and symlink swap.".into(),
                    })
                }
                Err(err) => {
                    if !self.fs.file_exists(source_file_path) {
                        let _ = self.fs.move_file(&backup_src, source_file_path);
                    }
                    Err(err)
                }
            }
        } else {
            let reg_updated =
                self.update_mapi_profile_paths(source_file_path, &dest_path, registry_key_path);
            if let Some(com) = &self.outlook_com {
                let _ = com.clone_folder_hierarchy(source_file_path, &dest_path, &[]);
                let _ = com.migrate_rules(source_file_path, &dest_path);
            }
            let _ = self.fs.delete_file(source_file_path);
            Ok(DataFileRelocationResult {
                source_path: source_file_path.into(),
                destination_path: dest_path,
                file_size_bytes: file_size,
                sha256_matched: true,
                symlink_created: false,
                registry_updated: reg_updated,
                success: true,
                message: "PST relocated with SHA-256 match and MAPI registry path update.".into(),
            })
        }
    }

    fn update_mapi_profile_paths(
        &self,
        old_path: &str,
        new_path: &str,
        scoped_key: Option<&str>,
    ) -> bool {
        let mut updated = false;
        if let Some(k) = scoped_key.filter(|s| !s.trim().is_empty()) {
            updated |= self.rewrite_mapi_key_recursive(k, old_path, new_path);
        } else {
            for &base in MAPI_PROFILE_BASES {
                if self.registry.key_exists(base) {
                    updated |= self.rewrite_mapi_key_recursive(base, old_path, new_path);
                }
            }
        }

        let search_key = r"HKCU\Software\Microsoft\Office\16.0\Outlook\Search";
        if let Some(cur) = self.registry.get_string(search_key, "DefaultStorePath")
            && cur.eq_ignore_ascii_case(old_path)
            && self
                .atomic_registry
                .execute_atomic_mutation(search_key, "Relocate DefaultStorePath", |reg| {
                    reg.set_value(
                        search_key,
                        "DefaultStorePath",
                        &RegistryValue::String(new_path.to_string()),
                    )?;
                    Ok(true)
                })
                .success
        {
            updated = true;
        }
        updated
    }

    fn rewrite_mapi_key_recursive(&self, key_path: &str, old_path: &str, new_path: &str) -> bool {
        let mut updated = false;
        for (val_name, is_unicode) in [("001f6700", true), ("001e6700", false)] {
            if let Some(existing) = self.registry.get_value(key_path, val_name) {
                let decoded = match &existing {
                    RegistryValue::Binary(b) => {
                        if is_unicode {
                            decode_mapi_unicode(b)
                        } else {
                            decode_mapi_ansi(b)
                        }
                    }
                    RegistryValue::String(s) | RegistryValue::ExpandString(s) => s.clone(),
                    _ => continue,
                };
                if decoded.eq_ignore_ascii_case(old_path) {
                    let replacement = match existing {
                        RegistryValue::Binary(_) => {
                            if is_unicode {
                                let mut bytes = Vec::with_capacity((new_path.len() + 1) * 2);
                                for u in new_path.encode_utf16().chain(std::iter::once(0u16)) {
                                    bytes.extend_from_slice(&u.to_le_bytes());
                                }
                                RegistryValue::Binary(bytes)
                            } else {
                                let mut bytes = new_path.as_bytes().to_vec();
                                bytes.push(0);
                                RegistryValue::Binary(bytes)
                            }
                        }
                        _ => RegistryValue::String(new_path.to_string()),
                    };
                    if self
                        .atomic_registry
                        .execute_atomic_mutation(key_path, "Update MAPI Store Path", |reg| {
                            reg.set_value(key_path, val_name, &replacement)?;
                            Ok(true)
                        })
                        .success
                    {
                        updated = true;
                    }
                }
            }
        }
        for sub in self.registry.sub_key_names(key_path) {
            let child = format!("{key_path}\\{sub}");
            updated |= self.rewrite_mapi_key_recursive(&child, old_path, new_path);
        }
        updated
    }

    pub async fn backup_data_file(
        &self,
        source_file_path: &str,
        backup_dir: &str,
        ct: &CancellationToken,
    ) -> Result<OperationResult> {
        if !self.fs.file_exists(source_file_path) {
            return Err(ToolyError::NotFound(source_file_path.to_string()));
        }
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        let size = self.fs.file_size(source_file_path)?;
        self.resource_guard
            .validate_disk_space(backup_dir, size, DEFAULT_HEADROOM_MULTIPLIER)?;
        self.fs.create_dir_all(backup_dir)?;

        let file_name = Path::new(source_file_path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("outlook_store.pst");
        let dest = format!("{}\\{file_name}", backup_dir.trim_end_matches(['\\', '/']));

        let pre = self
            .resource_guard
            .compute_sha256(source_file_path, ct)
            .await?;
        self.fs.copy_file(source_file_path, &dest, true)?;
        let post = self.resource_guard.compute_sha256(&dest, ct).await?;
        if !pre.eq_ignore_ascii_case(&post) {
            let _ = self.fs.delete_file(&dest);
            return Ok(OperationResult::fail(
                "Backup aborted: post-copy SHA-256 verification failed.",
            ));
        }

        let sidecar = format!("{dest}.sha256");
        self.fs
            .write_string(&sidecar, &format!("{post} *{file_name}\r\n"))?;
        if let Some(l) = &self.logger {
            l.success(
                "OutlookService",
                format!("Backed up '{file_name}' with verified SHA-256 ({post})."),
            );
        }
        Ok(OperationResult::ok(format!(
            "Backup verified and saved to '{dest}' (SHA-256: {post})."
        )))
    }

    pub async fn restore_data_file(
        &self,
        backup_file_path: &str,
        target_file_path: &str,
        expected_sha256: &str,
        ct: &CancellationToken,
    ) -> Result<OperationResult> {
        if !self.fs.file_exists(backup_file_path) {
            return Err(ToolyError::NotFound(backup_file_path.to_string()));
        }
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        let matches = self
            .resource_guard
            .verify_file_hash(backup_file_path, expected_sha256, ct)
            .await?;
        if !matches {
            return Ok(OperationResult::fail(
                "Restore aborted: backup file failed SHA-256 integrity check.",
            ));
        }

        if let Some(parent) = Path::new(target_file_path)
            .parent()
            .and_then(|p| p.to_str())
            && !parent.is_empty()
        {
            self.fs.create_dir_all(parent)?;
        }
        self.fs
            .copy_file(backup_file_path, target_file_path, true)?;
        Ok(OperationResult::ok(format!(
            "Restored verified store to '{target_file_path}'."
        )))
    }

    /// Honest pre-flight PST inspection & optional SCANPST.EXE repair launcher (never fakes compaction).
    pub async fn inspect_store_for_compaction(
        &self,
        file_path: &str,
        launch_scanpst: bool,
        ct: &CancellationToken,
    ) -> Result<StoreCompactionInspection> {
        if !self.fs.file_exists(file_path) {
            return Err(ToolyError::NotFound(file_path.to_string()));
        }
        let (_, _restart) = self
            .lock_guard
            .acquire_restart_guard(OUTLOOK_PROCS, Some(Duration::from_secs(3)), true, ct)
            .await;

        let size = self.fs.file_size(file_path)?;
        let locked = self.fs.is_file_locked(file_path);
        let is_valid_pst = self
            .fs
            .read_bytes(file_path)
            .map(|b| b.len() >= 4 && &b[..4] == b"!BDN")
            .unwrap_or(false);
        let scanpst = self
            .outlook_com
            .as_ref()
            .and_then(|com| com.find_scanpst_path());

        let mut launched = false;
        if launch_scanpst && let Some(exe) = &scanpst {
            launched = self
                .runner
                .start_process(exe, Some(&format!("\"{file_path}\"")));
        }

        let guidance = if !is_valid_pst {
            "File does not begin with a valid Outlook PST/OST '!BDN' signature.".into()
        } else if launched {
            "Launched Microsoft Inbox Repair Tool (SCANPST.EXE). To reclaim whitespace afterward, use Outlook -> Account Settings -> Data Files -> Settings -> Compact Now.".into()
        } else {
            "Outlook COM does not expose a programmatic PST compaction API. Open Outlook -> File -> Account Settings -> Data Files -> Settings -> Compact Now (or launch SCANPST.EXE first).".into()
        };

        Ok(StoreCompactionInspection {
            file_path: file_path.to_string(),
            is_valid_pst_header: is_valid_pst,
            file_size_bytes: size,
            is_locked: locked,
            scanpst_path: scanpst,
            scanpst_launched: launched,
            guidance,
        })
    }
}
