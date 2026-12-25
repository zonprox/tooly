use parking_lot::Mutex;
use std::collections::HashMap;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{ProcessExecutionResult, ProcessInfo};
use tooly_core::traits::ProcessRunner;
use tooly_core::{BoxFuture, Result, ToolyError};

pub type CommandHandler = Box<dyn Fn(&str, &str) -> Option<ProcessExecutionResult> + Send + Sync>;

pub struct FakeProcessRunner {
    invocations: Mutex<Vec<(String, String)>>,
    started: Mutex<Vec<(String, Option<String>)>>,
    processes: Mutex<Vec<ProcessInfo>>,
    gdi_counts: Mutex<HashMap<u32, u32>>,
    handlers: Mutex<Vec<CommandHandler>>,
    graceful_close_succeeds: Mutex<bool>,
}

impl Default for FakeProcessRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeProcessRunner {
    pub fn new() -> Self {
        Self {
            invocations: Mutex::new(Vec::new()),
            started: Mutex::new(Vec::new()),
            processes: Mutex::new(Vec::new()),
            gdi_counts: Mutex::new(HashMap::new()),
            handlers: Mutex::new(Vec::new()),
            graceful_close_succeeds: Mutex::new(true),
        }
    }

    pub fn add_handler<F>(&self, f: F)
    where
        F: Fn(&str, &str) -> Option<ProcessExecutionResult> + Send + Sync + 'static,
    {
        self.handlers.lock().push(Box::new(f));
    }

    pub fn add_process(&self, pid: u32, name: &str) {
        self.processes.lock().push(ProcessInfo {
            pid,
            name: name.to_string(),
            main_window_title: Some(name.to_string()),
        });
    }

    pub fn set_gdi_count(&self, pid: u32, count: u32) {
        self.gdi_counts.lock().insert(pid, count);
    }

    pub fn set_graceful_close_succeeds(&self, val: bool) {
        *self.graceful_close_succeeds.lock() = val;
    }

    pub fn invocations(&self) -> Vec<(String, String)> {
        self.invocations.lock().clone()
    }

    pub fn started_processes(&self) -> Vec<(String, Option<String>)> {
        self.started.lock().clone()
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

impl ProcessRunner for FakeProcessRunner {
    fn run_async<'a>(
        &'a self,
        file_name: &'a str,
        arguments: &'a str,
        _working_dir: Option<&'a str>,
        _timeout: Duration,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<ProcessExecutionResult>> {
        Box::pin(async move {
            if cancel_token.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            self.invocations
                .lock()
                .push((file_name.to_string(), arguments.to_string()));

            let handlers = self.handlers.lock();
            for h in handlers.iter().rev() {
                if let Some(res) = h(file_name, arguments) {
                    return Ok(res);
                }
            }
            Ok(ProcessExecutionResult::ok(""))
        })
    }

    fn processes_by_name(&self, process_name: &str) -> Vec<ProcessInfo> {
        let target = strip_exe(process_name);
        self.processes
            .lock()
            .iter()
            .filter(|p| strip_exe(&p.name).eq_ignore_ascii_case(target))
            .cloned()
            .collect()
    }

    fn close_main_window(&self, pid: u32) -> bool {
        if *self.graceful_close_succeeds.lock() {
            self.processes.lock().retain(|p| p.pid != pid);
            true
        } else {
            false
        }
    }

    fn wait_for_exit(&self, pid: u32, _timeout: Duration) -> bool {
        !self.processes.lock().iter().any(|p| p.pid == pid)
    }

    fn kill_process_tree(&self, pid: u32) -> bool {
        let mut procs = self.processes.lock();
        let before = procs.len();
        procs.retain(|p| p.pid != pid);
        procs.len() < before
    }

    fn stop_process(&self, process_name: &str, _timeout: Duration, _force: bool) -> bool {
        let target = strip_exe(process_name);
        self.processes
            .lock()
            .retain(|p| !strip_exe(&p.name).eq_ignore_ascii_case(target));
        true
    }

    fn is_process_running(&self, process_name: &str) -> bool {
        !self.processes_by_name(process_name).is_empty()
    }

    fn start_process(&self, file_name: &str, arguments: Option<&str>) -> bool {
        self.started
            .lock()
            .push((file_name.to_string(), arguments.map(str::to_string)));
        true
    }

    fn gdi_handle_count(&self, pid: u32) -> Option<u32> {
        self.gdi_counts.lock().get(&pid).copied()
    }
}
