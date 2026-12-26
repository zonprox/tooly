use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{ProcessExecutionResult, ProcessInfo};
use tooly_core::traits::{ProcessRunner, RegistryService};
use tooly_core::{BoxFuture, Result, ToolyError};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::GetOEMCP;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GetGuiResources, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, PostMessageW, SW_SHOWNORMAL, WM_CLOSE,
};
use windows::core::{BOOL, PCWSTR};

use crate::registry::WinRegistryService;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct OwnedHandle(HANDLE);

// SAFETY: Windows kernel HANDLEs (JobObject / Process / Snapshot) can safely cross threads.
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Owned valid Win32 HANDLE.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Native Windows process controller using Job Objects for deterministic tree cancellation,
/// Toolhelp32 for process-tree termination, `GetOEMCP` output decoding, and `GetGuiResources`.
pub struct WinProcessRunner {
    registry: WinRegistryService,
}

impl Default for WinProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl WinProcessRunner {
    pub fn new() -> Self {
        Self {
            registry: WinRegistryService::new(),
        }
    }

    fn create_kill_on_close_job(pid: u32) -> Option<OwnedHandle> {
        // SAFETY: Creates an anonymous Job Object with KILL_ON_CLOSE and assigns `pid`.
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let _ = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if let Ok(proc_handle) = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, pid)
            {
                let _proc_guard = OwnedHandle(proc_handle);
                let _ = AssignProcessToJobObject(job, proc_handle);
            }
            Some(OwnedHandle(job))
        }
    }

    fn snapshot_all_processes() -> Vec<(u32, u32, String)> {
        let mut rows = Vec::new();
        // SAFETY: Standard Toolhelp32 snapshot iteration.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return rows;
            };
            let _guard = OwnedHandle(snap);
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    rows.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
        }
        rows
    }

    fn resolve_executable_path(&self, file_name: &str) -> String {
        let trimmed = file_name.trim();
        if Path::new(trimmed).exists() {
            return trimmed.to_string();
        }
        let exe = if trimmed.to_ascii_lowercase().ends_with(".exe") {
            trimmed.to_string()
        } else {
            format!("{trimmed}.exe")
        };

        for base in [
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
            r"HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths",
        ] {
            let key = format!("{base}\\{exe}");
            if let Some(p) = self.registry.get_string(&key, "") {
                let cleaned = p.trim().trim_matches('"');
                if !cleaned.is_empty() && Path::new(cleaned).exists() {
                    return cleaned.to_string();
                }
            }
        }

        let candidates = [
            format!(r"C:\Program Files\Microsoft Office\root\Office16\{exe}"),
            format!(r"C:\Program Files (x86)\Microsoft Office\root\Office16\{exe}"),
            format!(r"C:\Program Files\Google\Chrome\Application\{exe}"),
            format!(r"C:\Program Files (x86)\Microsoft\Edge\Application\{exe}"),
            format!(r"C:\Program Files (x86)\Foxit Software\Foxit PDF Reader\{exe}"),
            format!(r"C:\Program Files\WinRAR\{exe}"),
            format!(r"C:\Program Files\UniKey\{exe}"),
        ];
        for c in candidates {
            if Path::new(&c).exists() {
                return c;
            }
        }

        exe
    }
}

impl ProcessRunner for WinProcessRunner {
    fn run_async<'a>(
        &'a self,
        file_name: &'a str,
        arguments: &'a str,
        working_dir: Option<&'a str>,
        timeout: Duration,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<ProcessExecutionResult>> {
        Box::pin(async move {
            if cancel_token.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }

            let spawn_cmd = |exe: &str| {
                let mut cmd = Command::new(exe);
                cmd.raw_arg(arguments)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .kill_on_drop(true);
                if let Some(cwd) = working_dir.filter(|s| !s.trim().is_empty()) {
                    cmd.current_dir(cwd);
                }
                cmd.spawn()
            };

            let mut child = match spawn_cmd(file_name) {
                Ok(child) => child,
                Err(first_err)
                    if file_name.eq_ignore_ascii_case("winget.exe")
                        && matches!(
                            first_err.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                        ) =>
                {
                    if let Some(alt_winget) = resolve_elevated_winget_exe() {
                        spawn_cmd(&alt_winget).map_err(|e| {
                            ToolyError::Process(format!(
                                "Failed to launch '{alt_winget} {arguments}': {e}"
                            ))
                        })?
                    } else {
                        return Err(ToolyError::Process(format!(
                            "Failed to launch '{file_name} {arguments}': {first_err}"
                        )));
                    }
                }
                Err(e) => {
                    return Err(ToolyError::Process(format!(
                        "Failed to launch '{file_name} {arguments}': {e}"
                    )));
                }
            };

            // Attach child to a KILL_ON_JOB_CLOSE Job Object so cancel/timeout cleans entire tree
            let job = child.id().and_then(Self::create_kill_on_close_job);

            let mut stdout_pipe = child.stdout.take();
            let mut stderr_pipe = child.stderr.take();

            let stdout_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                if let Some(ref mut p) = stdout_pipe {
                    let _ = p.read_to_end(&mut buf).await;
                }
                buf
            });
            let stderr_task = tokio::spawn(async move {
                let mut buf = Vec::new();
                if let Some(ref mut p) = stderr_pipe {
                    let _ = p.read_to_end(&mut buf).await;
                }
                buf
            });

            let wait_outcome = tokio::select! {
                _ = cancel_token.cancelled() => {
                    drop(job);
                    let _ = child.kill().await;
                    return Err(ToolyError::Cancelled);
                }
                res = tokio::time::timeout(timeout, child.wait()) => res,
            };

            match wait_outcome {
                Ok(Ok(status)) => {
                    drop(job);
                    let out_bytes = stdout_task.await.unwrap_or_default();
                    let err_bytes = stderr_task.await.unwrap_or_default();
                    Ok(ProcessExecutionResult {
                        exit_code: status.code().unwrap_or(-1),
                        stdout: decode_console_bytes(&out_bytes),
                        stderr: decode_console_bytes(&err_bytes),
                        timed_out: false,
                        cancelled: false,
                    })
                }
                Ok(Err(err)) => {
                    drop(job);
                    Err(ToolyError::Process(format!(
                        "Error waiting for '{file_name}': {err}"
                    )))
                }
                Err(_) => {
                    // Timeout: drop JobObject (kills whole tree) and kill handle
                    drop(job);
                    let _ = child.kill().await;
                    let out_bytes = stdout_task.await.unwrap_or_default();
                    let err_bytes = stderr_task.await.unwrap_or_default();
                    let err_text = decode_console_bytes(&err_bytes);
                    Ok(ProcessExecutionResult {
                        exit_code: -1,
                        stdout: decode_console_bytes(&out_bytes),
                        stderr: format!(
                            "Process timed out after {}ms: {err_text}",
                            timeout.as_millis()
                        ),
                        timed_out: true,
                        cancelled: false,
                    })
                }
            }
        })
    }

    fn processes_by_name(&self, process_name: &str) -> Vec<ProcessInfo> {
        let target = strip_exe(process_name);
        Self::snapshot_all_processes()
            .into_iter()
            .filter(|(_, _, name)| strip_exe(name).eq_ignore_ascii_case(target))
            .map(|(pid, _, name)| ProcessInfo {
                pid,
                name: strip_exe(&name).to_string(),
                main_window_title: None,
            })
            .collect()
    }

    fn close_main_window(&self, pid: u32) -> bool {
        struct Ctx {
            target_pid: u32,
            posted: bool,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = unsafe { &mut *(lparam.0 as *mut Ctx) };
            let mut wnd_pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(hwnd, Some(&mut wnd_pid));
            }
            if wnd_pid == ctx.target_pid {
                let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                ctx.posted = true;
            }
            BOOL(1)
        }
        let mut ctx = Ctx {
            target_pid: pid,
            posted: false,
        };
        // SAFETY: `ctx` outlives synchronous `EnumWindows`.
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM((&raw mut ctx) as isize));
        }
        ctx.posted
    }

    fn wait_for_exit(&self, pid: u32, timeout: Duration) -> bool {
        // SAFETY: Waits on valid SYNCHRONIZE process handle.
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
                return true;
            };
            let _guard = OwnedHandle(h);
            let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
            WaitForSingleObject(h, ms).0 == 0
        }
    }

    fn kill_process_tree(&self, pid: u32) -> bool {
        let snap = Self::snapshot_all_processes();
        let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
        for (p, parent, _) in &snap {
            children_map.entry(*parent).or_default().push(*p);
        }

        let mut order = Vec::new();
        let mut visited = HashSet::new();
        fn collect(
            curr: u32,
            map: &HashMap<u32, Vec<u32>>,
            visited: &mut HashSet<u32>,
            out: &mut Vec<u32>,
        ) {
            if !visited.insert(curr) {
                return;
            }
            if let Some(kids) = map.get(&curr) {
                for &k in kids {
                    collect(k, map, visited, out);
                }
            }
            out.push(curr);
        }
        collect(pid, &children_map, &mut visited, &mut order);

        let mut any_ok = false;
        for target_pid in order {
            // SAFETY: Terminates each PID in child-first order.
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, target_pid) {
                    let _guard = OwnedHandle(h);
                    if TerminateProcess(h, 1).is_ok() {
                        any_ok = true;
                    }
                }
            }
        }
        any_ok
    }

    fn stop_process(&self, process_name: &str, timeout: Duration, force: bool) -> bool {
        let procs = self.processes_by_name(process_name);
        if procs.is_empty() {
            return true;
        }
        for p in &procs {
            let _ = self.close_main_window(p.pid);
        }
        let start = Instant::now();
        while start.elapsed() < timeout {
            if !self.is_process_running(process_name) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if force {
            for p in self.processes_by_name(process_name) {
                let _ = self.kill_process_tree(p.pid);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        !self.is_process_running(process_name)
    }

    fn is_process_running(&self, process_name: &str) -> bool {
        !self.processes_by_name(process_name).is_empty()
    }

    fn start_process(&self, file_name: &str, arguments: Option<&str>) -> bool {
        let resolved = self.resolve_executable_path(file_name);
        let wide_file: Vec<u16> = resolved.encode_utf16().chain(std::iter::once(0)).collect();
        let wide_args: Option<Vec<u16>> =
            arguments.map(|a| a.encode_utf16().chain(std::iter::once(0)).collect());
        let wide_op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();

        // SAFETY: Null-terminated UTF-16 strings remain valid for `ShellExecuteW`.
        let hinst = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(wide_op.as_ptr()),
                PCWSTR(wide_file.as_ptr()),
                wide_args
                    .as_ref()
                    .map(|v| PCWSTR(v.as_ptr()))
                    .unwrap_or(PCWSTR::null()),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        (hinst.0 as isize) > 32
    }

    fn gdi_handle_count(&self, pid: u32) -> Option<u32> {
        // SAFETY: Queries GR_GDIOBJECTS on limited-info process handle.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let _guard = OwnedHandle(h);
            Some(GetGuiResources(h, GR_GDIOBJECTS))
        }
    }
}

fn strip_exe(name: &str) -> &str {
    let trimmed = name.trim();
    if trimmed.len() >= 4 && trimmed[trimmed.len() - 4..].eq_ignore_ascii_case(".exe") {
        &trimmed[..trimmed.len() - 4]
    } else {
        trimmed
    }
}

fn resolve_elevated_winget_exe() -> Option<String> {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let alias = Path::new(&local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("winget.exe");
        if alias.is_file() {
            return Some(alias.to_string_lossy().into_owned());
        }
    }

    let win_apps = Path::new(r"C:\Program Files\WindowsApps");
    let entries = std::fs::read_dir(win_apps).ok()?;
    let mut candidates: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let low = name.to_ascii_lowercase();
            if low.starts_with("microsoft.desktopappinstaller_")
                && low.ends_with("_x64__8wekyb3d8bbwe")
            {
                let exe = entry.path().join("winget.exe");
                if exe.is_file() {
                    return Some(exe.to_string_lossy().into_owned());
                }
            }
            None
        })
        .collect();
    candidates.sort();
    candidates.pop()
}

fn decode_console_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    // SAFETY: GetOEMCP takes no pointers and returns active OEM codepage ID.
    let cp = unsafe { GetOEMCP() };
    let enc = match cp {
        1252 | 437 | 850 => encoding_rs::WINDOWS_1252,
        1258 => encoding_rs::WINDOWS_1258,
        932 => encoding_rs::SHIFT_JIS,
        936 => encoding_rs::GBK,
        949 => encoding_rs::EUC_KR,
        950 => encoding_rs::BIG5,
        _ => encoding_rs::WINDOWS_1252,
    };
    enc.decode(bytes).0.into_owned()
}
