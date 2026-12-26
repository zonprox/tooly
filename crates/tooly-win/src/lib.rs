//! Native Windows 10/11 x64 implementations of Tooly platform traits.

pub mod certificate;
pub mod filesystem;
pub mod logger;
pub mod network;
pub mod outlook_com;
pub mod printer_native;
pub mod process;
pub mod registry;
pub mod security;
pub mod telemetry;
pub mod window_theme;
pub mod wmi;

pub use certificate::WinCertificateStore;
pub use filesystem::WinFileSystemService;
pub use logger::FileActivityLogger;
pub use network::WinNetworkService;
pub use outlook_com::WinOutlookComService;
pub use printer_native::WinPrinterNativeService;
pub use process::WinProcessRunner;
pub use registry::WinRegistryService;
pub use security::{WinElevationService, WinHostIdentityProvider};
pub use telemetry::WinTelemetryService;
pub use window_theme::sync_thread_windows_dark_mode;
pub use wmi::WinWmiService;
