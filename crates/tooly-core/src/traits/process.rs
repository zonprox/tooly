use crate::models::{ProcessExecutionResult, ProcessInfo};
use crate::{BoxFuture, Result};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub trait ProcessRunner: Send + Sync {
    fn run_async<'a>(
        &'a self,
        file_name: &'a str,
        arguments: &'a str,
        working_dir: Option<&'a str>,
        timeout: Duration,
        cancel_token: CancellationToken,
    ) -> BoxFuture<'a, Result<ProcessExecutionResult>>;

    fn processes_by_name(&self, process_name: &str) -> Vec<ProcessInfo>;
    fn close_main_window(&self, pid: u32) -> bool;
    fn wait_for_exit(&self, pid: u32, timeout: Duration) -> bool;
    fn kill_process_tree(&self, pid: u32) -> bool;
    fn stop_process(&self, process_name: &str, timeout: Duration, force: bool) -> bool;
    fn is_process_running(&self, process_name: &str) -> bool;
    fn start_process(&self, file_name: &str, arguments: Option<&str>) -> bool;

    /// Returns Win32 GDI object handle count (`GetGuiResources(..., GR_GDIOBJECTS)`) for a PID.
    fn gdi_handle_count(&self, pid: u32) -> Option<u32>;
}
