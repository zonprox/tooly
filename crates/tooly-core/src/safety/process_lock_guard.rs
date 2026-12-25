use crate::models::ProcessInfo;
use crate::traits::{ActivityLogger, FileSystemService, ProcessRunner};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_GRACEFUL_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const RESPAWN_SWEEP_DURATION: Duration = Duration::from_secs(1);
const RESPAWN_SWEEP_INTERVAL: Duration = Duration::from_millis(100);

const NON_RESTARTABLE_DAEMONS: &[&str] = &[
    "OFFICECLICKTORUN",
    "MSOIA",
    "MSOSYNC",
    "SPOOLSV",
    "OSPPSVC",
    "SDXHELPER",
    "SDXHELPERBGT",
];

pub const OFFICE_CORE_PROCESSES: &[&str] = &["OUTLOOK", "WINWORD", "EXCEL", "POWERPNT"];
pub const SPOOLER_PROCESSES: &[&str] = &["spoolsv"];

/// 4-phase process lock guard with RAII auto-restart for closed interactive applications.
pub struct ProcessLockGuard {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    logger: Option<Arc<dyn ActivityLogger>>,
    last_closed: Mutex<Vec<String>>,
}

/// RAII handle that automatically restarts closed non-daemon interactive applications on drop.
pub struct ProcessRestartGuard<'a> {
    guard: &'a ProcessLockGuard,
    closed_apps: Vec<String>,
    disarmed: bool,
}

impl<'a> ProcessRestartGuard<'a> {
    pub fn closed_apps(&self) -> &[String] {
        &self.closed_apps
    }

    pub fn disarm(&mut self) {
        self.disarmed = true;
    }

    pub fn restart_now(mut self) -> Vec<String> {
        self.disarmed = true;
        self.guard.restart_process_list(&self.closed_apps)
    }
}

impl Drop for ProcessRestartGuard<'_> {
    fn drop(&mut self) {
        if !self.disarmed && !self.closed_apps.is_empty() {
            let _ = self.guard.restart_process_list(&self.closed_apps);
        }
    }
}

impl ProcessLockGuard {
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            logger,
            last_closed: Mutex::new(Vec::new()),
        }
    }

    pub fn get_locking_processes(&self, names: &[&str]) -> Vec<ProcessInfo> {
        let mut results = Vec::new();
        for name in names {
            results.extend(self.runner.processes_by_name(name));
        }
        results
    }

    pub fn is_any_running(&self, names: &[&str]) -> bool {
        names.iter().any(|n| self.runner.is_process_running(n))
    }

    pub fn is_file_locked(&self, path: &str) -> bool {
        self.fs.is_file_locked(path)
    }

    /// Runs the 4-phase termination protocol:
    /// 1. Graceful `WM_CLOSE` on all detected PIDs.
    /// 2. Poll every 200ms until exit or timeout (default 5s).
    /// 3. Escalate to `kill_process_tree` + 1000ms respawn sweep if `force_kill` is true.
    /// 4. Verify zero matching processes remain running.
    pub async fn ensure_processes_closed(
        &self,
        names: &[&str],
        timeout: Option<Duration>,
        force_kill: bool,
        ct: &CancellationToken,
    ) -> bool {
        let active = self.get_locking_processes(names);
        if active.is_empty() {
            return true;
        }

        let mut closed_names = Vec::new();
        let mut seen = HashSet::new();
        for proc_info in &active {
            let normalized = strip_exe(&proc_info.name);
            let upper = normalized.to_ascii_uppercase();
            if !NON_RESTARTABLE_DAEMONS.contains(&upper.as_str()) && seen.insert(upper) {
                closed_names.push(normalized.to_string());
            }
        }
        *self.last_closed.lock() = closed_names.clone();

        if let Some(logger) = &self.logger {
            logger.info(
                "ProcessLockGuard",
                format!(
                    "Closing {} conflicting process(es): {}",
                    active.len(),
                    Self::format_app_names(names)
                ),
            );
        }

        // Phase 1: Graceful close
        let mut pending_pids: HashSet<u32> = active.iter().map(|p| p.pid).collect();
        for &pid in &pending_pids {
            let _ = self.runner.close_main_window(pid);
        }

        // Phase 2: Graceful poll
        let grace = timeout.unwrap_or(DEFAULT_GRACEFUL_TIMEOUT);
        let start = Instant::now();
        while !pending_pids.is_empty() && start.elapsed() < grace {
            if ct.is_cancelled() {
                return false;
            }
            let current_pids: HashSet<u32> = self
                .get_locking_processes(names)
                .into_iter()
                .map(|p| p.pid)
                .collect();
            pending_pids.retain(|pid| current_pids.contains(pid));
            if pending_pids.is_empty() {
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // Phase 3: Force kill escalation + respawn sweep
        if !pending_pids.is_empty() || self.is_any_running(names) {
            if !force_kill {
                if let Some(logger) = &self.logger {
                    logger.error(
                        "ProcessLockGuard",
                        "Processes remained running after graceful timeout and force_kill=false.",
                    );
                }
                return false;
            }

            let mut to_kill = pending_pids;
            for p in self.get_locking_processes(names) {
                to_kill.insert(p.pid);
            }
            for pid in to_kill {
                let _ = self.runner.kill_process_tree(pid);
            }

            let sweep_start = Instant::now();
            while sweep_start.elapsed() < RESPAWN_SWEEP_DURATION {
                if ct.is_cancelled() {
                    return false;
                }
                let lingering = self.get_locking_processes(names);
                if lingering.is_empty() {
                    break;
                }
                for p in lingering {
                    let _ = self.runner.kill_process_tree(p.pid);
                }
                tokio::time::sleep(RESPAWN_SWEEP_INTERVAL).await;
            }
        }

        // Phase 4: Lock release confirmation
        !self.is_any_running(names)
    }

    /// Closes conflicting processes and returns an RAII guard that auto-restarts them on drop.
    pub async fn acquire_restart_guard(
        &self,
        names: &[&str],
        timeout: Option<Duration>,
        force_kill: bool,
        ct: &CancellationToken,
    ) -> (bool, ProcessRestartGuard<'_>) {
        let closed_ok = self
            .ensure_processes_closed(names, timeout, force_kill, ct)
            .await;
        let snapshot = self.last_closed.lock().clone();
        (
            closed_ok,
            ProcessRestartGuard {
                guard: self,
                closed_apps: snapshot,
                disarmed: false,
            },
        )
    }

    pub fn restart_closed_processes(&self) -> Vec<String> {
        let to_restart = std::mem::take(&mut *self.last_closed.lock());
        self.restart_process_list(&to_restart)
    }

    fn restart_process_list(&self, process_names: &[String]) -> Vec<String> {
        let mut restarted = Vec::new();
        let mut seen_display = HashSet::new();

        for raw in process_names {
            let clean = strip_exe(raw);
            let upper = clean.to_ascii_uppercase();
            if NON_RESTARTABLE_DAEMONS.contains(&upper.as_str()) {
                continue;
            }
            let display = Self::display_name(clean);
            if !seen_display.insert(display.to_ascii_lowercase()) {
                continue;
            }
            let exe = format!("{clean}.exe");
            if self.runner.start_process(&exe, None) {
                restarted.push(display.to_string());
                if let Some(logger) = &self.logger {
                    logger.info(
                        "ProcessLockGuard",
                        format!("Restarted application '{display}' ({exe})"),
                    );
                }
            }
        }

        restarted
    }

    pub fn display_name(process_name: &str) -> String {
        let clean = strip_exe(process_name);
        match clean.to_ascii_uppercase().as_str() {
            "OUTLOOK" => "Microsoft Outlook".into(),
            "WINWORD" => "Microsoft Word".into(),
            "EXCEL" => "Microsoft Excel".into(),
            "POWERPNT" => "Microsoft PowerPoint".into(),
            "ONENOTE" => "Microsoft OneNote".into(),
            "MSACCESS" => "Microsoft Access".into(),
            "MSPUB" => "Microsoft Publisher".into(),
            "VISIO" => "Microsoft Visio".into(),
            "WINPROJ" => "Microsoft Project".into(),
            "TEAMS" | "MS-TEAMS" => "Microsoft Teams".into(),
            "ONEDRIVE" => "Microsoft OneDrive".into(),
            "CHROME" => "Google Chrome".into(),
            "MSEDGE" => "Microsoft Edge".into(),
            "FOXITPDFREADER" | "FOXITREADER" => "Foxit PDF Reader".into(),
            "UNIKEYNT" | "UNIKEY" => "UniKey".into(),
            "WINVNC" | "VNCVIEWER" => "UltraVNC".into(),
            "ULTRAVIEWER_DESKTOP" | "ULTRAVIEWER_SERVICE" => "UltraViewer".into(),
            "MPC-HC64" | "MPC-HC" | "MPC-BE64" => "K-Lite Codec Pack".into(),
            "WINRAR" => "WinRAR".into(),
            "ZALO" => "Zalo".into(),
            "ZOOM" | "CPTHOST" => "Zoom".into(),
            "SPOOLSV" => "Print Spooler".into(),
            _ => clean.to_string(),
        }
    }

    pub fn format_app_names(names: &[&str]) -> String {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for name in names {
            let disp = Self::display_name(name);
            if seen.insert(disp.to_ascii_lowercase()) {
                out.push(disp);
            }
        }
        out.join(", ")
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
