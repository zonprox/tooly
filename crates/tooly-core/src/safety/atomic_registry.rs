use crate::models::{OperationResult, RollbackRecord};
use crate::traits::{ActivityLogger, FileSystemService, RegistryService, RegistryValue};
use crate::utilities::registry_path::RegistryPathNormalizer;
use crate::{Result, ToolyError};
use chrono::{Local, Utc};
use parking_lot::RwLock;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use uuid::Uuid;

/// Granular registry snapshot target for transactional multi-key mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryBackupTarget {
    /// Captures the full key subtree (emits `[-Key]` + recursive contents, or `[-Key]` sentinel if absent).
    FullKey(String),
    /// Captures only the specified values on a shared Windows or service key.
    /// Existing values are restored verbatim; absent values emit `"Name"=-` so rollback deletes only added entries.
    /// If the parent key itself did not exist before mutation, emits `[-Key]`.
    Values {
        key_path: String,
        value_names: Vec<String>,
    },
}

enum MergedTarget {
    FullKey(String),
    Values {
        key_path: String,
        value_names: BTreeSet<String>,
    },
}

/// Transactional Windows Registry safety engine with UTF-16LE `.reg` snapshots,
/// reversible `[-KeyPath]` rollback sentinels, and session rollback history.
pub struct AtomicRegistryService {
    registry: Arc<dyn RegistryService>,
    fs: Arc<dyn FileSystemService>,
    logger: Option<Arc<dyn ActivityLogger>>,
    backup_root: String,
    session_records: RwLock<Vec<RollbackRecord>>,
}

impl AtomicRegistryService {
    pub fn new(
        registry: Arc<dyn RegistryService>,
        fs: Arc<dyn FileSystemService>,
        logger: Option<Arc<dyn ActivityLogger>>,
        backup_root: impl Into<String>,
    ) -> Self {
        Self {
            registry,
            fs,
            logger,
            backup_root: backup_root.into(),
            session_records: RwLock::new(Vec::new()),
        }
    }

    pub fn backup_root(&self) -> &str {
        &self.backup_root
    }

    pub fn session_rollbacks(&self) -> Vec<RollbackRecord> {
        self.session_records.read().clone()
    }

    /// Exports a `.reg` backup (UTF-16LE with BOM) for `key_path`.
    /// If the key does not exist prior to mutation, writes a reversible `[-KeyPath]` deletion sentinel.
    pub fn export_key_backup(&self, key_path: &str, description: &str) -> Result<String> {
        let standard = RegistryPathNormalizer::to_standard_format(key_path)?;
        let (_, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(&standard)?;

        self.fs.create_dir_all(&self.backup_root)?;

        let slug = RegistryPathNormalizer::to_safe_filename_slug(&standard);
        let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let backup_path = format!(
            "{}\\RegistryBackup_{slug}_{ts}.reg",
            self.backup_root.trim_end_matches(['\\', '/'])
        );

        let content = if !self.registry.key_exists(&standard) {
            if sub_key.is_empty() {
                return Err(ToolyError::Registry(
                    "Refusing to emit root-hive deletion sentinel.".into(),
                ));
            }
            format!(
                "Windows Registry Editor Version 5.00\r\n\r\n; Tooly Rollback Sentinel\r\n; Key did not exist prior to modification. Restore removes this key.\r\n[-{standard}]\r\n"
            )
        } else {
            self.generate_reg_content(&standard, &sub_key)
        };

        let utf16_bytes = encode_reg_file_utf16(&content);
        self.fs.write_bytes(&backup_path, &utf16_bytes)?;

        let record = RollbackRecord {
            id: Uuid::new_v4().to_string(),
            created_at: Local::now(),
            key_path: standard.clone(),
            description: description.to_string(),
            backup_path: backup_path.clone(),
            rolled_back: false,
        };
        self.session_records.write().push(record);

        if let Some(logger) = &self.logger {
            logger.debug(
                "AtomicRegistry",
                format!("Exported registry snapshot for '{standard}' -> '{backup_path}'"),
            );
        }

        Ok(backup_path)
    }

    /// Exports one combined UTF-16LE `.reg` snapshot covering multiple keys and/or targeted values.
    /// Records a single session `RollbackRecord` so an entire tweak or policy batch undoes in one click.
    pub fn export_batch_backup(
        &self,
        targets: &[RegistryBackupTarget],
        description: &str,
    ) -> Result<String> {
        if targets.is_empty() {
            return Err(ToolyError::Validation(
                "Registry batch backup targets cannot be empty.".into(),
            ));
        }

        let mut merged: BTreeMap<String, MergedTarget> = BTreeMap::new();
        for target in targets {
            match target {
                RegistryBackupTarget::FullKey(raw) => {
                    let std_path = RegistryPathNormalizer::to_standard_format(raw)?;
                    let (_, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(&std_path)?;
                    if sub_key.is_empty() {
                        return Err(ToolyError::Registry(
                            "Refusing to emit root-hive deletion sentinel.".into(),
                        ));
                    }
                    merged.insert(
                        std_path.to_ascii_lowercase(),
                        MergedTarget::FullKey(std_path),
                    );
                }
                RegistryBackupTarget::Values {
                    key_path,
                    value_names,
                } => {
                    let std_path = RegistryPathNormalizer::to_standard_format(key_path)?;
                    let (_, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(&std_path)?;
                    if sub_key.is_empty() {
                        return Err(ToolyError::Registry(
                            "Refusing to snapshot root hive without subkey.".into(),
                        ));
                    }
                    let key_low = std_path.to_ascii_lowercase();
                    match merged.get_mut(&key_low) {
                        Some(MergedTarget::FullKey(_)) => {}
                        Some(MergedTarget::Values {
                            value_names: existing,
                            ..
                        }) => {
                            for name in value_names {
                                existing.insert(name.clone());
                            }
                        }
                        None => {
                            let set: BTreeSet<String> = value_names.iter().cloned().collect();
                            merged.insert(
                                key_low,
                                MergedTarget::Values {
                                    key_path: std_path,
                                    value_names: set,
                                },
                            );
                        }
                    }
                }
            }
        }

        self.fs.create_dir_all(&self.backup_root)?;

        let mut slug = RegistryPathNormalizer::to_safe_filename_slug(description);
        if slug.is_empty() {
            slug = "Batch".to_string();
        } else if slug.len() > 48 {
            slug.truncate(48);
        }
        let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
        let backup_path = format!(
            "{}\\RegistryBackup_{slug}_{ts}.reg",
            self.backup_root.trim_end_matches(['\\', '/'])
        );

        let mut content = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
        let mut first_key: Option<String> = None;

        for entry in merged.values() {
            match entry {
                MergedTarget::FullKey(std_path) => {
                    if first_key.is_none() {
                        first_key = Some(std_path.clone());
                    }
                    if !self.registry.key_exists(std_path) {
                        content.push_str(&format!("[-{std_path}]\r\n\r\n"));
                    } else {
                        content.push_str(&format!("[-{std_path}]\r\n\r\n"));
                        self.write_key_recursive(std_path, &mut content);
                    }
                }
                MergedTarget::Values {
                    key_path,
                    value_names,
                } => {
                    if first_key.is_none() {
                        first_key = Some(key_path.clone());
                    }
                    if !self.registry.key_exists(key_path) {
                        content.push_str(&format!("[-{key_path}]\r\n\r\n"));
                    } else {
                        content.push_str(&format!("[{key_path}]\r\n"));
                        for name in value_names {
                            if let Some(val) = self.registry.get_value(key_path, name) {
                                content.push_str(&format_reg_assignment(name, &val));
                            } else {
                                content.push_str(&format_reg_value_delete(name));
                            }
                            content.push_str("\r\n");
                        }
                        content.push_str("\r\n");
                    }
                }
            }
        }

        let utf16_bytes = encode_reg_file_utf16(&content);
        self.fs.write_bytes(&backup_path, &utf16_bytes)?;

        let key_summary = match first_key {
            Some(first) if merged.len() == 1 => first,
            Some(first) => format!("{first} (+{} keys)", merged.len() - 1),
            None => "Batch".to_string(),
        };

        let record = RollbackRecord {
            id: Uuid::new_v4().to_string(),
            created_at: Local::now(),
            key_path: key_summary.clone(),
            description: description.to_string(),
            backup_path: backup_path.clone(),
            rolled_back: false,
        };
        self.session_records.write().push(record);

        if let Some(logger) = &self.logger {
            logger.debug(
                "AtomicRegistry",
                format!(
                    "Exported batch snapshot ({} targets: '{key_summary}') -> '{backup_path}'",
                    merged.len()
                ),
            );
        }

        Ok(backup_path)
    }

    /// Executes `mutation_fn` guarded by a single combined pre-mutation snapshot for all `targets`.
    /// Automatically rolls back the entire batch if `mutation_fn` returns `Err` or `Ok(false)`.
    pub fn execute_atomic_batch_mutation<F>(
        &self,
        targets: &[RegistryBackupTarget],
        description: &str,
        mutation_fn: F,
    ) -> OperationResult
    where
        F: FnOnce(&dyn RegistryService) -> Result<bool>,
    {
        let backup_path = match self.export_batch_backup(targets, description) {
            Ok(path) => path,
            Err(err) => {
                if let Some(logger) = &self.logger {
                    logger.error(
                        "AtomicRegistry",
                        format!("Batch backup failed before '{description}': {err}"),
                    );
                }
                return OperationResult::fail_with_detail(
                    format!("Backup failed before '{description}': {err}"),
                    None,
                    Some(err.to_string()),
                );
            }
        };

        self.run_guarded_mutation(backup_path, description, mutation_fn)
    }

    /// Executes `mutation_fn` guarded by an automatic pre-mutation snapshot.
    /// Automatically rolls back if `mutation_fn` returns `Err` or `Ok(false)`.
    pub fn execute_atomic_mutation<F>(
        &self,
        key_path: &str,
        description: &str,
        mutation_fn: F,
    ) -> OperationResult
    where
        F: FnOnce(&dyn RegistryService) -> Result<bool>,
    {
        let backup_path = match self.export_key_backup(key_path, description) {
            Ok(path) => path,
            Err(err) => {
                if let Some(logger) = &self.logger {
                    logger.error(
                        "AtomicRegistry",
                        format!("Pre-mutation backup failed for '{key_path}': {err}"),
                    );
                }
                return OperationResult::fail_with_detail(
                    format!("Backup failed before '{description}': {err}"),
                    None,
                    Some(err.to_string()),
                );
            }
        };

        self.run_guarded_mutation(backup_path, description, mutation_fn)
    }

    fn run_guarded_mutation<F>(
        &self,
        backup_path: String,
        description: &str,
        mutation_fn: F,
    ) -> OperationResult
    where
        F: FnOnce(&dyn RegistryService) -> Result<bool>,
    {
        match mutation_fn(self.registry.as_ref()) {
            Ok(true) => {
                if let Some(logger) = &self.logger {
                    logger.success(
                        "AtomicRegistry",
                        format!("Atomic mutation succeeded: {description} (backup: {backup_path})"),
                    );
                }
                OperationResult::ok_with_backup(
                    format!("{description} completed successfully."),
                    Some(backup_path),
                )
            }
            Ok(false) => {
                if let Some(logger) = &self.logger {
                    logger.warn(
                        "AtomicRegistry",
                        format!("Mutation '{description}' returned false; initiating rollback..."),
                    );
                }
                let rolled = self.rollback(&backup_path);
                OperationResult::fail_with_detail(
                    format!(
                        "{description} failed; rollback {}",
                        if rolled { "succeeded" } else { "failed" }
                    ),
                    Some(backup_path),
                    None,
                )
            }
            Err(err) => {
                if let Some(logger) = &self.logger {
                    logger.error(
                        "AtomicRegistry",
                        format!("Mutation '{description}' errored ({err}); initiating rollback..."),
                    );
                }
                let rolled = self.rollback(&backup_path);
                OperationResult::fail_with_detail(
                    format!(
                        "{description} errored; rollback {}",
                        if rolled { "succeeded" } else { "failed" }
                    ),
                    Some(backup_path),
                    Some(err.to_string()),
                )
            }
        }
    }

    /// Rolls back a session record by its UUID.
    pub fn rollback_by_id(&self, record_id: &str) -> Result<bool> {
        let backup_path = {
            let records = self.session_records.read();
            records
                .iter()
                .find(|r| r.id == record_id)
                .map(|r| r.backup_path.clone())
        }
        .ok_or_else(|| ToolyError::NotFound(format!("Rollback record '{record_id}'")))?;

        let ok = self.rollback(&backup_path);
        if ok {
            let mut records = self.session_records.write();
            if let Some(rec) = records.iter_mut().find(|r| r.id == record_id) {
                rec.rolled_back = true;
            }
        }
        Ok(ok)
    }

    /// Parses and applies a `.reg` backup file back into the registry abstraction.
    pub fn rollback(&self, backup_path: &str) -> bool {
        let bytes = match self.fs.read_bytes(backup_path) {
            Ok(b) if !b.is_empty() => b,
            _ => return false,
        };

        let content = decode_reg_bytes(&bytes);
        let applied = self.apply_reg_content(&content);

        if applied {
            let mut records = self.session_records.write();
            for rec in records.iter_mut() {
                if rec.backup_path.eq_ignore_ascii_case(backup_path) {
                    rec.rolled_back = true;
                }
            }
            if let Some(logger) = &self.logger {
                logger.info(
                    "AtomicRegistry",
                    format!("Registry rollback applied from '{backup_path}'"),
                );
            }
        } else if let Some(logger) = &self.logger {
            logger.error(
                "AtomicRegistry",
                format!("Registry rollback failed for '{backup_path}'"),
            );
        }

        applied
    }

    fn generate_reg_content(&self, standard_path: &str, sub_key: &str) -> String {
        let mut out = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
        if !sub_key.is_empty() {
            out.push_str(&format!("[-{standard_path}]\r\n\r\n"));
        }
        self.write_key_recursive(standard_path, &mut out);
        out
    }

    fn write_key_recursive(&self, path: &str, out: &mut String) {
        out.push_str(&format!("[{path}]\r\n"));

        let mut value_names = self.registry.value_names(path);
        value_names.sort();
        for name in value_names {
            if let Some(val) = self.registry.get_value(path, &name) {
                out.push_str(&format_reg_assignment(&name, &val));
                out.push_str("\r\n");
            }
        }
        out.push_str("\r\n");

        let mut sub_keys = self.registry.sub_key_names(path);
        sub_keys.sort();
        for sub in sub_keys {
            let child = format!("{path}\\{sub}");
            self.write_key_recursive(&child, out);
        }
    }

    fn apply_reg_content(&self, content: &str) -> bool {
        let mut current_key: Option<String> = None;
        let mut accumulator = String::new();
        let mut in_continuation = false;
        let mut had_any_directive = false;

        for raw_line in content.lines() {
            let trimmed = raw_line.trim();

            if !in_continuation
                && (trimmed.is_empty()
                    || trimmed.starts_with(';')
                    || trimmed.eq_ignore_ascii_case("Windows Registry Editor Version 5.00")
                    || trimmed.eq_ignore_ascii_case("REGEDIT4"))
            {
                continue;
            }

            if let Some(stripped) = trimmed.strip_suffix('\\') {
                accumulator.push_str(stripped.trim_end());
                in_continuation = true;
                continue;
            }

            let line = if in_continuation {
                accumulator.push_str(trimmed);
                in_continuation = false;
                std::mem::take(&mut accumulator)
            } else {
                trimmed.to_string()
            };

            if line.starts_with('[') && line.ends_with(']') && line.len() >= 3 {
                had_any_directive = true;
                let inner = &line[1..line.len() - 1];
                if let Some(delete_target) = inner.strip_prefix('-') {
                    if let Ok((hive, sub)) =
                        RegistryPathNormalizer::split_hive_and_subkey(delete_target)
                        && !sub.is_empty()
                    {
                        let full = format!("{hive}\\{sub}");
                        if self.registry.key_exists(&full) {
                            let _ = self.registry.delete_key(&full, true);
                        }
                    }
                    current_key = None;
                } else if let Ok(std_path) = RegistryPathNormalizer::to_standard_format(inner) {
                    if self.registry.create_key(&std_path).is_err() {
                        return false;
                    }
                    current_key = Some(std_path);
                }
                continue;
            }

            if let Some(key_path) = &current_key
                && let Some((val_name, rhs)) = parse_value_assignment(&line)
            {
                if rhs == "-" {
                    let _ = self.registry.delete_value(key_path, &val_name);
                } else if let Some(val) = parse_reg_value(rhs)
                    && self.registry.set_value(key_path, &val_name, &val).is_err()
                {
                    return false;
                }
            }
        }

        had_any_directive
    }
}

/// Encodes Windows Registry Editor 5.00 text as UTF-16LE with BOM.
pub fn encode_reg_file_utf16(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

fn decode_reg_bytes(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        return decode_utf16_le(&bytes[2..]);
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    let as_utf16 = decode_utf16_le(bytes);
    if is_valid_reg_header(&as_utf16) {
        return as_utf16;
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_le_bytes(*chunk))
        .collect();
    String::from_utf16_lossy(&units)
}

fn is_valid_reg_header(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("windows registry editor") || lower.contains("regedit4")
}

fn escape_reg_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_reg_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            } else {
                out.push('\\');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn format_hex_csv(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn format_reg_value_delete(name: &str) -> String {
    if name.is_empty() {
        "@=-".to_string()
    } else {
        format!("\"{}\"=-", escape_reg_string(name))
    }
}

/// Formats a single `.reg` value assignment line (`@=...` or `"Name"=...`).
pub fn format_reg_assignment(name: &str, value: &RegistryValue) -> String {
    let prefix = if name.is_empty() {
        "@".to_string()
    } else {
        format!("\"{}\"", escape_reg_string(name))
    };

    match value {
        RegistryValue::String(s) => format!("{prefix}=\"{}\"", escape_reg_string(s)),
        RegistryValue::DWord(d) => format!("{prefix}=dword:{d:08x}"),
        RegistryValue::QWord(q) => format!("{prefix}=hex(b):{}", format_hex_csv(&q.to_le_bytes())),
        RegistryValue::Binary(b) => format!("{prefix}=hex:{}", format_hex_csv(b)),
        RegistryValue::ExpandString(s) => {
            let mut bytes = Vec::with_capacity((s.len() + 1) * 2);
            for u in s.encode_utf16().chain(std::iter::once(0u16)) {
                bytes.extend_from_slice(&u.to_le_bytes());
            }
            format!("{prefix}=hex(2):{}", format_hex_csv(&bytes))
        }
        RegistryValue::MultiString(items) => {
            let mut bytes = Vec::new();
            for item in items {
                for u in item.encode_utf16().chain(std::iter::once(0u16)) {
                    bytes.extend_from_slice(&u.to_le_bytes());
                }
            }
            bytes.extend_from_slice(&0u16.to_le_bytes());
            format!("{prefix}=hex(7):{}", format_hex_csv(&bytes))
        }
    }
}

fn parse_value_assignment(line: &str) -> Option<(String, &str)> {
    if let Some(rest) = line.strip_prefix("@=") {
        return Some((String::new(), rest.trim()));
    }
    if !line.starts_with('"') {
        return None;
    }

    let bytes = line.as_bytes();
    let mut i = 1usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            let name_raw = &line[1..i];
            let after = line[i + 1..].trim_start();
            if let Some(rhs) = after.strip_prefix('=') {
                return Some((unescape_reg_string(name_raw), rhs.trim()));
            }
            return None;
        }
        i += 1;
    }
    None
}

fn parse_hex_csv(csv: &str) -> Option<Vec<u8>> {
    if csv.trim().is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for part in csv.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let byte = u8::from_str_radix(p, 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

fn parse_reg_value(rhs: &str) -> Option<RegistryValue> {
    if rhs.starts_with('"') && rhs.ends_with('"') && rhs.len() >= 2 {
        return Some(RegistryValue::String(unescape_reg_string(
            &rhs[1..rhs.len() - 1],
        )));
    }
    let lower = rhs.to_ascii_lowercase();
    if let Some(hex_str) = lower.strip_prefix("dword:") {
        let val = u32::from_str_radix(hex_str.trim(), 16).ok()?;
        return Some(RegistryValue::DWord(val));
    }
    if let Some(csv) = lower.strip_prefix("hex(b):") {
        let bytes = parse_hex_csv(csv)?;
        if bytes.len() == 8 {
            let mut arr = [0u8; 8];
            arr.copy_from_slice(&bytes);
            return Some(RegistryValue::QWord(u64::from_le_bytes(arr)));
        }
        return None;
    }
    if let Some(csv) = lower.strip_prefix("hex(7):") {
        let bytes = parse_hex_csv(csv)?;
        let decoded = decode_utf16_le(&bytes);
        let items: Vec<String> = decoded
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        return Some(RegistryValue::MultiString(items));
    }
    if let Some(csv) = lower.strip_prefix("hex(2):") {
        let bytes = parse_hex_csv(csv)?;
        let decoded = decode_utf16_le(&bytes).trim_end_matches('\0').to_string();
        return Some(RegistryValue::ExpandString(decoded));
    }
    if let Some(csv) = lower.strip_prefix("hex:") {
        let bytes = parse_hex_csv(csv)?;
        return Some(RegistryValue::Binary(bytes));
    }
    None
}
