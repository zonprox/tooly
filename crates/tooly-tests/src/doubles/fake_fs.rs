use chrono::{DateTime, Utc};
use parking_lot::RwLock;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use tokio_util::sync::CancellationToken;
use tooly_core::traits::FileSystemService;
use tooly_core::{BoxFuture, Result, ToolyError};

struct FakeFileEntry {
    orig_path: String,
    bytes: Vec<u8>,
    last_write_utc: DateTime<Utc>,
    locked: bool,
}

/// Case-insensitive in-memory filesystem double for deterministic unit & E2E tests.
pub struct FakeFileSystem {
    state: RwLock<FakeFsState>,
}

struct FakeFsState {
    files: BTreeMap<String, FakeFileEntry>,
    dirs: BTreeSet<String>,
    free_space_bytes: u64,
    symlinks: Vec<(String, String)>,
    shortcuts: Vec<(String, String, Option<String>)>,
    extracted_zips: Vec<(String, String)>,
    env_vars: BTreeMap<String, String>,
    temp_dir: String,
}

impl Default for FakeFileSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeFileSystem {
    pub fn new() -> Self {
        let mut env_vars = BTreeMap::new();
        env_vars.insert("SYSTEMROOT".into(), "C:\\Windows".into());
        env_vars.insert("USERPROFILE".into(), "C:\\Users\\TestUser".into());
        env_vars.insert("USERNAME".into(), "TestUser".into());
        env_vars.insert(
            "LOCALAPPDATA".into(),
            "C:\\Users\\TestUser\\AppData\\Local".into(),
        );
        env_vars.insert(
            "APPDATA".into(),
            "C:\\Users\\TestUser\\AppData\\Roaming".into(),
        );
        env_vars.insert("PROGRAMDATA".into(), "C:\\ProgramData".into());
        env_vars.insert("PROGRAMFILES".into(), "C:\\Program Files".into());

        let mut dirs = BTreeSet::new();
        for d in [
            "c:",
            "c:\\windows",
            "c:\\windows\\temp",
            "c:\\temp",
            "c:\\users\\testuser",
            "c:\\users\\testuser\\desktop",
            "c:\\program files",
            "c:\\programdata",
        ] {
            dirs.insert(d.to_string());
        }

        Self {
            state: RwLock::new(FakeFsState {
                files: BTreeMap::new(),
                dirs,
                free_space_bytes: 500 * 1024 * 1024 * 1024, // 500 GB default
                symlinks: Vec::new(),
                shortcuts: Vec::new(),
                extracted_zips: Vec::new(),
                env_vars,
                temp_dir: "C:\\Temp".into(),
            }),
        }
    }

    pub fn set_free_space(&self, bytes: u64) {
        self.state.write().free_space_bytes = bytes;
    }

    pub fn set_env(&self, key: &str, value: &str) {
        self.state
            .write()
            .env_vars
            .insert(key.to_ascii_uppercase(), value.to_string());
    }

    pub fn add_file_with_time(&self, path: &str, bytes: &[u8], mtime: DateTime<Utc>, locked: bool) {
        let key = norm_key(path);
        let mut guard = self.state.write();
        ensure_parent_dirs(&mut guard.dirs, &key);
        guard.files.insert(
            key,
            FakeFileEntry {
                orig_path: clean_path(path),
                bytes: bytes.to_vec(),
                last_write_utc: mtime,
                locked,
            },
        );
    }

    pub fn set_locked(&self, path: &str, locked: bool) {
        if let Some(entry) = self.state.write().files.get_mut(&norm_key(path)) {
            entry.locked = locked;
        }
    }

    pub fn shortcuts(&self) -> Vec<(String, String, Option<String>)> {
        self.state.read().shortcuts.clone()
    }

    pub fn symlinks(&self) -> Vec<(String, String)> {
        self.state.read().symlinks.clone()
    }

    pub fn extracted_zips(&self) -> Vec<(String, String)> {
        self.state.read().extracted_zips.clone()
    }
}

fn clean_path(path: &str) -> String {
    path.trim()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_string()
}

fn norm_key(path: &str) -> String {
    clean_path(path).to_ascii_lowercase()
}

fn ensure_parent_dirs(dirs: &mut BTreeSet<String>, norm_file_or_dir: &str) {
    let mut parts = norm_file_or_dir.split('\\').peekable();
    let mut accum = String::new();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        if accum.is_empty() {
            accum.push_str(part);
        } else {
            accum.push('\\');
            accum.push_str(part);
        }
        dirs.insert(accum.clone());
    }
}

impl FileSystemService for FakeFileSystem {
    fn file_exists(&self, path: &str) -> bool {
        self.state.read().files.contains_key(&norm_key(path))
    }

    fn dir_exists(&self, path: &str) -> bool {
        let k = norm_key(path);
        let guard = self.state.read();
        if guard.dirs.contains(&k) {
            return true;
        }
        let prefix = format!("{k}\\");
        guard.files.keys().any(|f| f.starts_with(&prefix))
            || guard.dirs.iter().any(|d| d.starts_with(&prefix))
    }

    fn create_dir_all(&self, path: &str) -> Result<()> {
        let k = norm_key(path);
        let mut guard = self.state.write();
        ensure_parent_dirs(&mut guard.dirs, &k);
        guard.dirs.insert(k);
        Ok(())
    }

    fn delete_file(&self, path: &str) -> Result<()> {
        let k = norm_key(path);
        let mut guard = self.state.write();
        if let Some(entry) = guard.files.get(&k)
            && entry.locked
        {
            return Err(ToolyError::Io(format!("File is locked: {path}")));
        }
        guard.files.remove(&k);
        Ok(())
    }

    fn delete_dir(&self, path: &str, recursive: bool) -> Result<()> {
        let k = norm_key(path);
        let prefix = format!("{k}\\");
        let mut guard = self.state.write();
        if !recursive {
            if guard.files.keys().any(|f| f.starts_with(&prefix)) {
                return Err(ToolyError::Io(format!("Directory not empty: {path}")));
            }
            guard.dirs.remove(&k);
        } else {
            guard.files.retain(|f, _| !f.starts_with(&prefix));
            guard.dirs.retain(|d| d != &k && !d.starts_with(&prefix));
        }
        Ok(())
    }

    fn copy_file(&self, source: &str, destination: &str, overwrite: bool) -> Result<()> {
        let src_k = norm_key(source);
        let dst_k = norm_key(destination);
        let mut guard = self.state.write();
        if !overwrite && guard.files.contains_key(&dst_k) {
            return Err(ToolyError::Io(format!("Destination exists: {destination}")));
        }
        let src = guard
            .files
            .get(&src_k)
            .ok_or_else(|| ToolyError::NotFound(source.to_string()))?;
        let bytes = src.bytes.clone();
        ensure_parent_dirs(&mut guard.dirs, &dst_k);
        guard.files.insert(
            dst_k,
            FakeFileEntry {
                orig_path: clean_path(destination),
                bytes,
                last_write_utc: Utc::now(),
                locked: false,
            },
        );
        Ok(())
    }

    fn move_file(&self, source: &str, destination: &str) -> Result<()> {
        self.copy_file(source, destination, true)?;
        self.delete_file(source)
    }

    fn move_dir(&self, source: &str, destination: &str) -> Result<()> {
        let src_k = norm_key(source);
        let dst_clean = clean_path(destination);
        let dst_k = dst_clean.to_ascii_lowercase();
        let src_prefix = format!("{src_k}\\");
        let mut guard = self.state.write();
        if !guard.dirs.contains(&src_k) && !guard.files.keys().any(|f| f.starts_with(&src_prefix)) {
            return Err(ToolyError::NotFound(source.to_string()));
        }
        let mut moved_files = Vec::new();
        for (k, entry) in guard.files.iter() {
            if let Some(rest) = k.strip_prefix(&src_prefix) {
                let suffix = &entry.orig_path[entry.orig_path.len() - rest.len()..];
                let new_orig = format!("{dst_clean}\\{suffix}");
                moved_files.push((
                    format!("{dst_k}\\{rest}"),
                    FakeFileEntry {
                        orig_path: new_orig,
                        bytes: entry.bytes.clone(),
                        last_write_utc: entry.last_write_utc,
                        locked: entry.locked,
                    },
                ));
            }
        }
        guard.files.retain(|k, _| !k.starts_with(&src_prefix));
        guard
            .dirs
            .retain(|d| d != &src_k && !d.starts_with(&src_prefix));
        ensure_parent_dirs(&mut guard.dirs, &dst_k);
        guard.dirs.insert(dst_k);
        for (k, v) in moved_files {
            ensure_parent_dirs(&mut guard.dirs, &k);
            guard.files.insert(k, v);
        }
        Ok(())
    }

    fn extract_zip(&self, zip_path: &str, destination_dir: &str, _overwrite: bool) -> Result<()> {
        if !self.file_exists(zip_path) {
            return Err(ToolyError::NotFound(zip_path.to_string()));
        }
        self.create_dir_all(destination_dir)?;
        self.state
            .write()
            .extracted_zips
            .push((clean_path(zip_path), clean_path(destination_dir)));
        Ok(())
    }

    fn file_size(&self, path: &str) -> Result<u64> {
        self.state
            .read()
            .files
            .get(&norm_key(path))
            .map(|e| e.bytes.len() as u64)
            .ok_or_else(|| ToolyError::NotFound(path.to_string()))
    }

    fn available_free_space(&self, _path: &str) -> Result<u64> {
        Ok(self.state.read().free_space_bytes)
    }

    fn compute_sha256_async<'a>(
        &'a self,
        path: &'a str,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if cancel_token.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            let bytes = self.read_bytes(path)?;
            let digest = Sha256::digest(&bytes);
            Ok(hex::encode_upper(digest))
        })
    }

    fn is_file_locked(&self, path: &str) -> bool {
        self.state
            .read()
            .files
            .get(&norm_key(path))
            .map(|e| e.locked)
            .unwrap_or(false)
    }

    fn create_symlink_or_fallback(&self, link_path: &str, target_path: &str) -> Result<()> {
        let mut guard = self.state.write();
        guard
            .symlinks
            .push((clean_path(link_path), clean_path(target_path)));
        let target_bytes = guard
            .files
            .get(&norm_key(target_path))
            .map(|e| e.bytes.clone())
            .unwrap_or_default();
        let k = norm_key(link_path);
        ensure_parent_dirs(&mut guard.dirs, &k);
        guard.files.insert(
            k,
            FakeFileEntry {
                orig_path: clean_path(link_path),
                bytes: target_bytes,
                last_write_utc: Utc::now(),
                locked: false,
            },
        );
        Ok(())
    }

    fn create_shortcut(
        &self,
        shortcut_path: &str,
        target_path: &str,
        arguments: Option<&str>,
    ) -> Result<()> {
        self.write_bytes(shortcut_path, b"LNK")?;
        self.state.write().shortcuts.push((
            clean_path(shortcut_path),
            clean_path(target_path),
            arguments.map(str::to_string),
        ));
        Ok(())
    }

    fn read_to_string(&self, path: &str) -> Result<String> {
        let bytes = self.read_bytes(path)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn write_string(&self, path: &str, contents: &str) -> Result<()> {
        self.write_bytes(path, contents.as_bytes())
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>> {
        self.state
            .read()
            .files
            .get(&norm_key(path))
            .map(|e| e.bytes.clone())
            .ok_or_else(|| ToolyError::NotFound(path.to_string()))
    }

    fn write_bytes(&self, path: &str, bytes: &[u8]) -> Result<()> {
        self.add_file_with_time(path, bytes, Utc::now(), false);
        Ok(())
    }

    fn last_write_time_utc(&self, path: &str) -> Result<DateTime<Utc>> {
        self.state
            .read()
            .files
            .get(&norm_key(path))
            .map(|e| e.last_write_utc)
            .ok_or_else(|| ToolyError::NotFound(path.to_string()))
    }

    fn enumerate_files(&self, path: &str, recursive: bool) -> Vec<String> {
        let prefix = format!("{}\\", norm_key(path));
        let guard = self.state.read();
        guard
            .files
            .iter()
            .filter_map(|(k, entry)| {
                let rest = k.strip_prefix(&prefix)?;
                if !recursive && rest.contains('\\') {
                    return None;
                }
                Some(entry.orig_path.clone())
            })
            .collect()
    }

    fn enumerate_dirs(&self, path: &str, recursive: bool) -> Vec<String> {
        let prefix = format!("{}\\", norm_key(path));
        let guard = self.state.read();
        let mut out = BTreeSet::new();
        for d in &guard.dirs {
            if let Some(rest) = d.strip_prefix(&prefix) {
                if !recursive && rest.contains('\\') {
                    continue;
                }
                if !rest.is_empty() {
                    out.insert(format!("{}\\{rest}", clean_path(path)));
                }
            }
        }
        out.into_iter().collect()
    }

    fn temp_dir(&self) -> String {
        self.state.read().temp_dir.clone()
    }

    fn env_var(&self, name: &str) -> Option<String> {
        self.state
            .read()
            .env_vars
            .get(&name.to_ascii_uppercase())
            .cloned()
    }
}
