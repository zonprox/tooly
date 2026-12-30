pub mod atomic_registry;
pub mod elevation_guard;
pub mod process_lock_guard;
pub mod resource_guard;

pub use atomic_registry::{
    AtomicRegistryService, RegistryBackupTarget, encode_reg_file_utf16, format_reg_assignment,
};
pub use elevation_guard::{ELEVATED_RELAUNCH_FLAG, ElevationGuard, StartupElevationDecision};
pub use process_lock_guard::{
    DEFAULT_GRACEFUL_TIMEOUT, ProcessLockGuard, ProcessRestartGuard, SPOOLER_PROCESSES,
};
pub use resource_guard::{DEFAULT_HEADROOM_MULTIPLIER, ResourceGuard};
