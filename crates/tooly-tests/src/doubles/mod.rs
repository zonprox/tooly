pub mod fake_fs;
pub mod fake_logger;
pub mod fake_network;
pub mod fake_outlook;
pub mod fake_process;
pub mod fake_registry;
pub mod fake_system_native;
pub mod fake_wmi;

pub use fake_fs::FakeFileSystem;
pub use fake_logger::CapturingLogger;
pub use fake_network::FakeNetwork;
pub use fake_outlook::FakeOutlookCom;
pub use fake_process::FakeProcessRunner;
pub use fake_registry::FakeRegistry;
pub use fake_system_native::{
    FakeCertificateStore, FakeElevation, FakeHostIdentity, FakePrinterNative, FakeTelemetry,
};
pub use fake_wmi::FakeWmi;
