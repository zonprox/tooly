use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use tokio::io::AsyncReadExt;
use tokio_util::sync::CancellationToken;
use tooly_core::traits::FileSystemService;
use tooly_core::{BoxFuture, Result, ToolyError};
use walkdir::WalkDir;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};
use zip::ZipArchive;

struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    fn init_sta() -> Self {
        // SAFETY: Initializes COM STA on the current thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches successful CoInitializeEx on the same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Native Windows filesystem implementation with `GetDiskFreeSpaceExW`,
/// streaming 128 KB SHA-256, `zip`, and genuine COM `IShellLinkW` `.lnk` creation.
pub struct WinFileSystemService;

impl Default for WinFileSystemService {
    fn default() -> Self {
        Self::new()
    }
}

impl WinFileSystemService {
    pub fn new() -> Self {
        Self
    }
}

impl FileSystemService for WinFileSystemService {
    fn file_exists(&self, path: &str) -> bool {
        Path::new(path).is_file()
    }

    fn dir_exists(&self, path: &str) -> bool {
        Path::new(path).is_dir()
    }

    fn create_dir_all(&self, path: &str) -> Result<()> {
        fs::create_dir_all(path)?;
        Ok(())
    }

    fn delete_file(&self, path: &str) -> Result<()> {
        if Path::new(path).exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    fn delete_dir(&self, path: &str, recursive: bool) -> Result<()> {
        if !Path::new(path).exists() {
            return Ok(());
        }
        if recursive {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_dir(path)?;
        }
        Ok(())
    }

    fn copy_file(&self, source: &str, destination: &str, overwrite: bool) -> Result<()> {
        if !overwrite && Path::new(destination).exists() {
            return Err(ToolyError::Io(format!(
                "Destination already exists: '{destination}'"
            )));
        }
        if let Some(parent) = Path::new(destination).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, destination)?;
        Ok(())
    }

    fn move_file(&self, source: &str, destination: &str) -> Result<()> {
        if let Some(parent) = Path::new(destination).parent() {
            fs::create_dir_all(parent)?;
        }
        if Path::new(destination).exists() {
            let _ = fs::remove_file(destination);
        }
        if fs::rename(source, destination).is_err() {
            fs::copy(source, destination)?;
            fs::remove_file(source)?;
        }
        Ok(())
    }

    fn move_dir(&self, source: &str, destination: &str) -> Result<()> {
        if let Some(parent) = Path::new(destination).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(source, destination)?;
        Ok(())
    }

    fn extract_zip(&self, zip_path: &str, destination_dir: &str, _overwrite: bool) -> Result<()> {
        let file = File::open(zip_path)?;
        let mut archive = ZipArchive::new(file)
            .map_err(|e| ToolyError::Io(format!("ZIP open error '{zip_path}': {e}")))?;
        fs::create_dir_all(destination_dir)?;
        archive
            .extract(destination_dir)
            .map_err(|e| ToolyError::Io(format!("ZIP extract error '{zip_path}': {e}")))?;
        Ok(())
    }

    fn file_size(&self, path: &str) -> Result<u64> {
        Ok(fs::metadata(path)?.len())
    }

    fn available_free_space(&self, path: &str) -> Result<u64> {
        let target = Path::new(path);
        let probe = target
            .ancestors()
            .find(|a| a.exists())
            .and_then(|p| p.to_str())
            .unwrap_or("C:\\");
        let wide: Vec<u16> = probe.encode_utf16().chain(std::iter::once(0)).collect();
        let mut free_avail = 0u64;
        // SAFETY: `wide` is null-terminated UTF-16 and `free_avail` receives available bytes.
        unsafe {
            GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free_avail), None, None)
                .map_err(|e| ToolyError::Io(format!("GetDiskFreeSpaceExW('{probe}'): {e}")))?;
        }
        Ok(free_avail)
    }

    fn compute_sha256_async<'a>(
        &'a self,
        path: &'a str,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let mut file = tokio::fs::File::open(path).await?;
            let mut hasher = Sha256::new();
            let mut buf = vec![0u8; 131_072]; // 128 KB streaming buffer
            loop {
                if cancel_token.is_cancelled() {
                    return Err(ToolyError::Cancelled);
                }
                let n = file.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(hex::encode_upper(hasher.finalize()))
        })
    }

    fn is_file_locked(&self, path: &str) -> bool {
        if !Path::new(path).exists() {
            return false;
        }
        OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(path)
            .is_err()
    }

    fn create_symlink_or_fallback(&self, link_path: &str, target_path: &str) -> Result<()> {
        if Path::new(target_path).is_dir() {
            std::os::windows::fs::symlink_dir(target_path, link_path)?;
            return Ok(());
        }
        if std::os::windows::fs::symlink_file(target_path, link_path).is_ok() {
            return Ok(());
        }
        if fs::hard_link(target_path, link_path).is_ok() {
            return Ok(());
        }
        fs::copy(target_path, link_path)?;
        Ok(())
    }

    fn create_shortcut(
        &self,
        shortcut_path: &str,
        target_path: &str,
        arguments: Option<&str>,
    ) -> Result<()> {
        if let Some(parent) = Path::new(shortcut_path).parent() {
            fs::create_dir_all(parent)?;
        }
        let _com = ComApartmentGuard::init_sta();

        // SAFETY: Standard Windows COM IShellLinkW + IPersistFile .lnk creation.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| ToolyError::Com(format!("CoCreateInstance(ShellLink): {e}")))?;

            let wide_target = to_wide(target_path);
            link.SetPath(PCWSTR(wide_target.as_ptr()))
                .map_err(|e| ToolyError::Com(format!("IShellLinkW::SetPath: {e}")))?;

            if let Some(args) = arguments.filter(|a| !a.trim().is_empty()) {
                let wide_args = to_wide(args);
                link.SetArguments(PCWSTR(wide_args.as_ptr()))
                    .map_err(|e| ToolyError::Com(format!("IShellLinkW::SetArguments: {e}")))?;
            }

            if let Some(work_dir) = Path::new(target_path).parent().and_then(|p| p.to_str())
                && !work_dir.is_empty()
            {
                let wide_wd = to_wide(work_dir);
                let _ = link.SetWorkingDirectory(PCWSTR(wide_wd.as_ptr()));
            }

            let persist: IPersistFile = link
                .cast()
                .map_err(|e| ToolyError::Com(format!("QueryInterface(IPersistFile): {e}")))?;
            let wide_lnk = to_wide(shortcut_path);
            persist
                .Save(PCWSTR(wide_lnk.as_ptr()), true)
                .map_err(|e| ToolyError::Com(format!("IPersistFile::Save: {e}")))?;
        }
        Ok(())
    }

    fn read_to_string(&self, path: &str) -> Result<String> {
        Ok(fs::read_to_string(path)?)
    }

    fn write_string(&self, path: &str, contents: &str) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, contents.as_bytes())?;
        Ok(())
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>> {
        Ok(fs::read(path)?)
    }

    fn write_bytes(&self, path: &str, bytes: &[u8]) -> Result<()> {
        if let Some(parent) = Path::new(path).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
        Ok(())
    }

    fn last_write_time_utc(&self, path: &str) -> Result<DateTime<Utc>> {
        let modified = fs::metadata(path)?.modified()?;
        Ok(DateTime::<Utc>::from(modified))
    }

    fn enumerate_files(&self, path: &str, recursive: bool) -> Vec<String> {
        if !Path::new(path).is_dir() {
            return Vec::new();
        }
        let mut walker = WalkDir::new(path).min_depth(1);
        if !recursive {
            walker = walker.max_depth(1);
        }
        walker
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.path().to_str().map(str::to_string))
            .collect()
    }

    fn enumerate_dirs(&self, path: &str, recursive: bool) -> Vec<String> {
        if !Path::new(path).is_dir() {
            return Vec::new();
        }
        let mut walker = WalkDir::new(path).min_depth(1);
        if !recursive {
            walker = walker.max_depth(1);
        }
        walker
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_dir())
            .filter_map(|e| e.path().to_str().map(str::to_string))
            .collect()
    }

    fn temp_dir(&self) -> String {
        std::env::temp_dir().to_string_lossy().into_owned()
    }

    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0u16)).collect()
}
