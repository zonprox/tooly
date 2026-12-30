use std::path::PathBuf;
use std::sync::Arc;
use tokio::runtime::Runtime;
use tooly_core::diagnostics::DiagnosticsEngine;
use tooly_core::domains::{
    BackupService, IdentityService, NetworkOrchestrator, OfficeC2rService, OfficeService,
    OutlookService, PackageService, PrinterService, SelfUpdateService, SystemHealthService,
    TuningService,
};
use tooly_core::safety::{AtomicRegistryService, ElevationGuard, ProcessLockGuard, ResourceGuard};
use tooly_core::traits::{
    ActivityLogger, CertificateService, ElevationService, FileSystemService, HostIdentityProvider,
    NetworkService, OutlookComService, PrinterNativeService, ProcessRunner, RegistryService,
    SystemTelemetryService, WmiService,
};
use tooly_win::{
    FileActivityLogger, WinCertificateStore, WinElevationService, WinFileSystemService,
    WinHostIdentityProvider, WinNetworkService, WinOutlookComService, WinPrinterNativeService,
    WinProcessRunner, WinRegistryService, WinTelemetryService, WinWmiService,
};

/// Production dependency graph shared across the GPUI workbench and Tokio worker pool.
pub struct AppServices {
    pub rt: Arc<Runtime>,
    pub logger: Arc<dyn ActivityLogger>,
    pub file_logger: Arc<FileActivityLogger>,
    pub elevation: Arc<ElevationGuard>,
    pub atomic_registry: Arc<AtomicRegistryService>,
    pub fs: Arc<dyn FileSystemService>,
    pub telemetry: Arc<dyn SystemTelemetryService>,
    pub host_identity: Arc<dyn HostIdentityProvider>,

    // Streamlined operational domain facades + smart diagnostics engine
    pub system_health: Arc<SystemHealthService>,
    pub net_orch: Arc<NetworkOrchestrator>,
    pub printers: Arc<PrinterService>,
    pub office: Arc<OfficeService>,
    pub office_c2r: Arc<OfficeC2rService>,
    pub outlook: Arc<OutlookService>,
    pub tuning: Arc<TuningService>,
    pub packages: Arc<PackageService>,
    pub identity: Arc<IdentityService>,
    pub backup: Arc<BackupService>,
    pub diagnostics: Arc<DiagnosticsEngine>,
    pub updater: Arc<SelfUpdateService>,
}

impl AppServices {
    pub fn build(rt: Arc<Runtime>, file_logger: Arc<FileActivityLogger>) -> Arc<Self> {
        let logger: Arc<dyn ActivityLogger> = file_logger.clone();
        let base_dir = file_logger
            .logs_dir()
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let reg_backup_dir = base_dir
            .join("Backups")
            .join("Registry")
            .to_string_lossy()
            .into_owned();

        let native_elev: Arc<dyn ElevationService> = Arc::new(WinElevationService::new());
        let elevation = Arc::new(ElevationGuard::new(Some(native_elev)));

        let win_reg = Arc::new(WinRegistryService::new());
        let registry: Arc<dyn RegistryService> = win_reg;

        let win_fs = Arc::new(WinFileSystemService::new());
        let fs: Arc<dyn FileSystemService> = win_fs;

        let win_runner = Arc::new(WinProcessRunner::new());
        let runner: Arc<dyn ProcessRunner> = win_runner.clone();

        let win_net = Arc::new(WinNetworkService::new(win_runner));
        let network: Arc<dyn NetworkService> = win_net.clone();

        let wmi: Arc<dyn WmiService> = Arc::new(WinWmiService::new());
        let telemetry: Arc<dyn SystemTelemetryService> =
            Arc::new(WinTelemetryService::new(win_net));
        let outlook_com: Arc<dyn OutlookComService> = Arc::new(WinOutlookComService::new());
        let certs: Arc<dyn CertificateService> = Arc::new(WinCertificateStore::new());
        let host_identity: Arc<dyn HostIdentityProvider> = Arc::new(WinHostIdentityProvider::new());
        let printer_native: Arc<dyn PrinterNativeService> =
            Arc::new(WinPrinterNativeService::new());

        let atomic_registry = Arc::new(AtomicRegistryService::new(
            registry.clone(),
            fs.clone(),
            Some(logger.clone()),
            reg_backup_dir,
        ));
        let lock_guard = Arc::new(ProcessLockGuard::new(
            runner.clone(),
            fs.clone(),
            Some(logger.clone()),
        ));
        let resource_guard = Arc::new(ResourceGuard::new(fs.clone(), Some(logger.clone())));

        let system_health = Arc::new(SystemHealthService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            resource_guard.clone(),
            Some(logger.clone()),
        ));

        let net_orch = Arc::new(NetworkOrchestrator::new(
            network.clone(),
            runner.clone(),
            registry.clone(),
            atomic_registry.clone(),
            Some(logger.clone()),
        ));

        let printers = Arc::new(PrinterService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            lock_guard.clone(),
            Some(wmi.clone()),
            Some(network.clone()),
            Some(printer_native.clone()),
            Some(logger.clone()),
        ));

        let office = Arc::new(OfficeService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            lock_guard.clone(),
            Some(logger.clone()),
        ));

        let office_c2r = Arc::new(OfficeC2rService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            lock_guard.clone(),
            resource_guard.clone(),
            network.clone(),
            Some(wmi.clone()),
            Some(logger.clone()),
        ));

        let outlook = Arc::new(OutlookService::new(
            registry.clone(),
            atomic_registry.clone(),
            fs.clone(),
            lock_guard.clone(),
            resource_guard.clone(),
            runner.clone(),
            Some(outlook_com.clone()),
            Some(logger.clone()),
        ));

        let tuning = Arc::new(TuningService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            lock_guard.clone(),
            Some(wmi.clone()),
            Some(logger.clone()),
        ));

        let packages = Arc::new(PackageService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            lock_guard.clone(),
            network.clone(),
            Some(tuning.clone()),
            Some(logger.clone()),
        ));

        let identity = Arc::new(IdentityService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            atomic_registry.clone(),
            network.clone(),
            host_identity.clone(),
            Some(wmi.clone()),
            Some(logger.clone()),
        ));

        let backup = Arc::new(BackupService::new(
            runner.clone(),
            fs.clone(),
            registry.clone(),
            resource_guard.clone(),
            lock_guard.clone(),
            certs.clone(),
            host_identity.clone(),
            Some(logger.clone()),
        ));

        let diagnostics = Arc::new(DiagnosticsEngine::new(
            system_health.clone(),
            printers.clone(),
            office.clone(),
            outlook.clone(),
            packages.clone(),
            identity.clone(),
        ));

        let updater = Arc::new(SelfUpdateService::new(
            network,
            fs.clone(),
            runner,
            resource_guard,
            Some(logger.clone()),
        ));

        Arc::new(Self {
            rt,
            logger,
            file_logger,
            elevation,
            atomic_registry,
            fs,
            telemetry,
            host_identity,
            system_health,
            net_orch,
            printers,
            office,
            office_c2r,
            outlook,
            tuning,
            packages,
            identity,
            backup,
            diagnostics,
            updater,
        })
    }
}
