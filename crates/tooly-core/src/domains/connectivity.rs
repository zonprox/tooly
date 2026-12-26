use crate::models::{
    AdapterDnsConfig, AdapterIpConfig, BatchPrinterRemediationResult, NetworkAdapterInfo,
    NetworkRemediationResult, PointAndPrintPolicyAuditResult, PointAndPrintPreset,
    PrinterConnectionResetResult, PrinterErrorCatalogEntry, PrinterInfo, PrinterJobInfo,
    PrinterPortDiagnosticResult, PrinterRemediationResult, PrinterRemediationRole, SmbConfigResult,
    SpoolerQueueResult, SpoolerServiceStatus,
};
use crate::safety::{AtomicRegistryService, ProcessLockGuard, SPOOLER_PROCESSES};
use crate::traits::{
    ActivityLogger, FileSystemService, NetworkService, PrinterNativeService, ProcessRunner,
    RegistryService, RegistryValue, WmiService,
};
use crate::{Result, ToolyError};
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const STD_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

const SMB_SERVICES: &[&str] = &[
    "FDResPub",
    "SSDPSRV",
    "upnphost",
    "LanmanServer",
    "LanmanWorkstation",
];

/// Full 12-item canonical printer error catalog enriched with role and human-readable symptoms.
pub const PRINTER_ERROR_CATALOG: &[PrinterErrorCatalogEntry] = &[
    PrinterErrorCatalogEntry {
        code: "0x0000011b",
        role: PrinterRemediationRole::Server,
        symptom: "RPC Privacy & Endpoint",
        summary: "Disables RPC privacy requirement & registers remote RPC endpoint",
    },
    PrinterErrorCatalogEntry {
        code: "0x00000709",
        role: PrinterRemediationRole::Both,
        symptom: "Named Pipes & Default",
        summary: "Forces RPC over Named Pipes (RpcProtocols=7) & enables legacy default printer mode",
    },
    PrinterErrorCatalogEntry {
        code: "0x0000007c",
        role: PrinterRemediationRole::Client,
        symptom: "Win 11 CopyFilesPolicy",
        summary: "Enables CopyFilesPolicy=1 for client-side driver copy",
    },
    PrinterErrorCatalogEntry {
        code: "0x0000007e",
        role: PrinterRemediationRole::Both,
        symptom: "Print DLLs & mscms",
        summary: "Re-registers printui/prntvpt, recompiles prnprov.mof, restores mscms.dll",
    },
    PrinterErrorCatalogEntry {
        code: "0x00000bcb",
        role: PrinterRemediationRole::Client,
        symptom: "Point & Print Install",
        summary: "Configures Point & Print non-admin installation & suppresses elevation prompts",
    },
    PrinterErrorCatalogEntry {
        code: "0x00000002",
        role: PrinterRemediationRole::Both,
        symptom: "x64 Driver Store",
        summary: "Restores x64 driver/prtprocs directories, sets W32X64 registry keys, runs pnputil scan",
    },
    PrinterErrorCatalogEntry {
        code: "0x00000006",
        role: PrinterRemediationRole::Both,
        symptom: "Stalled Print Queue",
        summary: "Purges stalled spool files and restarts Print Spooler",
    },
    PrinterErrorCatalogEntry {
        code: "0x00000057",
        role: PrinterRemediationRole::Client,
        symptom: "Reset HKCU Links",
        summary: "Backs up & resets HKCU\\Printers\\Connections and restores DefaultSpoolDirectory",
    },
    PrinterErrorCatalogEntry {
        code: "0x000003e3",
        role: PrinterRemediationRole::Both,
        symptom: "Aborted I/O Jobs",
        summary: "Purges stuck .spl/.shd/.tmp files and restarts Spooler",
    },
    PrinterErrorCatalogEntry {
        code: "SpoolerCrash",
        role: PrinterRemediationRole::Both,
        symptom: "Spooler Crash Recovery",
        summary: "Purges queue, repairs SYSTEM/Admin ACLs via icacls, links RPCSS dependency",
    },
    PrinterErrorCatalogEntry {
        code: "NePortConflict",
        role: PrinterRemediationRole::Client,
        symptom: "Clean NeXX Ports",
        summary: "Removes orphaned NeXX entries in HKCU\\...\\PrinterPorts",
    },
    PrinterErrorCatalogEntry {
        code: "RefreshConnections",
        role: PrinterRemediationRole::Client,
        symptom: "Refresh UNC Shares",
        summary: "Probes UNC servers (ICMP/445), reconnects reachable printers, cleans dead links",
    },
];

/// Additional print-server host fixes surfaced alongside `PRINTER_ERROR_CATALOG`.
pub const PRINTER_SERVER_EXTRAS: &[PrinterErrorCatalogEntry] = &[
    PrinterErrorCatalogEntry {
        code: "RpcProtocols",
        role: PrinterRemediationRole::Server,
        symptom: "Host Named Pipes",
        summary: "Sets RpcProtocols=7 on print host to accept Named Pipes",
    },
    PrinterErrorCatalogEntry {
        code: "SpoolerHealth",
        role: PrinterRemediationRole::Server,
        symptom: "Spool ACL & RPCSS",
        summary: "Repairs SYSTEM/Admin ACLs on spool\\PRINTERS and enforces RPCSS dependency",
    },
];

/// Returns all role-tagged printer fixes (Server, Client, and Both) for guided checklist selection.
pub fn all_printer_role_fixes() -> Vec<PrinterErrorCatalogEntry> {
    let mut out = Vec::with_capacity(PRINTER_ERROR_CATALOG.len() + PRINTER_SERVER_EXTRAS.len());
    out.extend_from_slice(PRINTER_ERROR_CATALOG);
    out.extend_from_slice(PRINTER_SERVER_EXTRAS);
    out
}

pub const SERVER_BATCH_TOKENS: &[&str] = &[
    "RpcAuthnLevel",
    "RemoteRpcEndPoint",
    "RpcProtocols",
    "SpoolerHealth",
    "SpoolerDLLs",
    "DriverStoreRepair",
    "SpoolerHandles",
    "ClearStalledJobs",
    "SpoolerCrash",
];

pub const CLIENT_BATCH_TOKENS: &[&str] = &[
    "PointAndPrintAdmin",
    "PointAndPrintPrompts",
    "RpcNamedPipe",
    "DefaultPrinterKey",
    "CopyFilesPolicy",
    "SpoolerDLLs",
    "DriverStoreRepair",
    "SpoolerHandles",
    "DriverConfig",
    "ClearStalledJobs",
    "SpoolerQueue",
    "NePorts",
    "RefreshConnections",
];

pub const COMBINED_BATCH_TOKENS: &[&str] = &[
    "RpcAuthnLevel",
    "RemoteRpcEndPoint",
    "RpcProtocols",
    "SpoolerHealth",
    "PointAndPrintAdmin",
    "PointAndPrintPrompts",
    "RpcNamedPipe",
    "DefaultPrinterKey",
    "CopyFilesPolicy",
    "SpoolerDLLs",
    "DriverStoreRepair",
    "SpoolerHandles",
    "DriverConfig",
    "ClearStalledJobs",
    "SpoolerCrash",
    "NePorts",
    "RefreshConnections",
];

/// Network stack remediation, SMB sharing hardening, and validated per-adapter controls.
pub struct NetworkOrchestrator {
    network: Arc<dyn NetworkService>,
    runner: Arc<dyn ProcessRunner>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl NetworkOrchestrator {
    pub fn new(
        network: Arc<dyn NetworkService>,
        runner: Arc<dyn ProcessRunner>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            network,
            runner,
            registry,
            atomic_registry,
            logger,
        }
    }

    pub fn get_adapters(&self) -> Vec<NetworkAdapterInfo> {
        self.network.get_adapters()
    }

    pub async fn flush_dns(&self, ct: &CancellationToken) -> bool {
        let ok = self.network.flush_dns(ct.clone()).await;
        let reg = self
            .runner
            .run_async(
                "ipconfig.exe",
                "/registerdns",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        ok || reg
    }

    pub async fn release_renew_dhcp(&self, ct: &CancellationToken) -> bool {
        let ok = self.network.release_renew_dhcp(ct.clone()).await;
        let _ = self
            .runner
            .run_async("net.exe", "stop dhcp /y", None, STD_TIMEOUT, ct.clone())
            .await;
        let start = self
            .runner
            .run_async("net.exe", "start dhcp", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false);
        ok || start
    }

    pub async fn clear_arp_and_route_cache(&self, ct: &CancellationToken) -> bool {
        let arp = self
            .runner
            .run_async(
                "netsh.exe",
                "interface ip delete arpcache",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let dst = self
            .runner
            .run_async(
                "netsh.exe",
                "interface ipv4 delete destinationcache",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        arp || dst
    }

    pub async fn reset_winsock(&self, ct: &CancellationToken) -> bool {
        self.network.reset_winsock(ct.clone()).await
    }

    pub async fn reset_tcp_ip_stack(&self, ct: &CancellationToken) -> bool {
        let ip = self.network.reset_tcp_ip(ct.clone()).await;
        let tcp = self
            .runner
            .run_async("netsh.exe", "int tcp reset", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        ip || tcp
    }

    pub async fn reset_nla(&self, ct: &CancellationToken) -> bool {
        let _ = self
            .runner
            .run_async("net.exe", "stop netprofm /y", None, STD_TIMEOUT, ct.clone())
            .await;
        let _ = self
            .runner
            .run_async("net.exe", "stop nlasvc /y", None, STD_TIMEOUT, ct.clone())
            .await;
        let s1 = self
            .runner
            .run_async("net.exe", "start nlasvc", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false);
        let s2 = self
            .runner
            .run_async("net.exe", "start netprofm", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false);
        s1 && s2
    }

    pub async fn reset_proxy_and_winhttp(&self, ct: &CancellationToken) -> (bool, Option<String>) {
        let _ = self
            .runner
            .run_async(
                "netsh.exe",
                "winhttp reset proxy",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await;
        let inet_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let res = self.atomic_registry.execute_atomic_mutation(
            inet_key,
            "Reset User Internet Proxy Settings",
            |reg| {
                reg.create_key(inet_key)?;
                reg.set_value(inet_key, "ProxyEnable", &RegistryValue::DWord(0))?;
                reg.set_value(
                    inet_key,
                    "ProxyServer",
                    &RegistryValue::String(String::new()),
                )?;
                reg.set_value(
                    inet_key,
                    "AutoConfigURL",
                    &RegistryValue::String(String::new()),
                )?;
                reg.set_value(inet_key, "MigrateProxy", &RegistryValue::DWord(0))?;
                reg.set_value(
                    inet_key,
                    "ProxyOverride",
                    &RegistryValue::String("<local>".into()),
                )?;
                Ok(true)
            },
        );
        (res.success, res.backup_path)
    }

    pub async fn remediate_network_stack(
        &self,
        ct: &CancellationToken,
    ) -> NetworkRemediationResult {
        if let Some(l) = &self.logger {
            l.info("Network", "Running full network stack remediation...");
        }
        let dns = self.flush_dns(ct).await;
        let dhcp = self.release_renew_dhcp(ct).await;
        let arp = self.clear_arp_and_route_cache(ct).await;
        let winsock = self.reset_winsock(ct).await;
        let tcp = self.reset_tcp_ip_stack(ct).await;
        let nla = self.reset_nla(ct).await;
        let (proxy, proxy_backup) = self.reset_proxy_and_winhttp(ct).await;

        let success = dns && winsock && tcp;
        let backup_paths = proxy_backup.into_iter().collect();
        let message = if success {
            "Network stack remediation completed. Reboot recommended for Winsock/TCP resets."
                .to_string()
        } else {
            "Network stack remediation completed with partial failures.".to_string()
        };

        if let Some(l) = &self.logger {
            if success {
                l.success("Network", &message);
            } else {
                l.warn("Network", &message);
            }
        }

        NetworkRemediationResult {
            dns_flushed: dns,
            dhcp_renewed: dhcp,
            arp_cleared: arp,
            winsock_reset: winsock,
            tcp_ip_reset: tcp,
            nla_reset: nla,
            proxy_reset: proxy,
            success,
            requires_reboot: true,
            backup_paths,
            message,
        }
    }

    pub async fn configure_smb_sharing(&self, ct: &CancellationToken) -> SmbConfigResult {
        if let Some(l) = &self.logger {
            l.info(
                "Network",
                "Configuring SMB sharing & 0x80070035/0x80070043 remediation...",
            );
        }
        let fw1 = self
            .runner
            .run_async(
                "netsh.exe",
                r#"advfirewall firewall set rule group="Network Discovery" new enable=Yes"#,
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let fw2 = self
            .runner
            .run_async(
                "netsh.exe",
                r#"advfirewall firewall set rule group="File and Printer Sharing" new enable=Yes"#,
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let fw_ok = fw1 || fw2;

        let mut svcs_ok = true;
        for &svc in SMB_SERVICES {
            let _ = self
                .runner
                .run_async(
                    "sc.exe",
                    &format!("config {svc} start= auto"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await;
            let start = self
                .runner
                .run_async(
                    "net.exe",
                    &format!("start {svc}"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await
                .map(|r| r.exit_code == 0 || r.exit_code == 2)
                .unwrap_or(false);
            svcs_ok = svcs_ok && start;
        }

        let mut backup_paths = Vec::new();
        let lanman_key = r"HKLM\SYSTEM\CurrentControlSet\Services\LanmanWorkstation\Parameters";
        let lanman_res = self.atomic_registry.execute_atomic_mutation(
            lanman_key,
            "Configure LanmanWorkstation SMB Sharing Parameters",
            |reg| {
                reg.create_key(lanman_key)?;
                reg.set_value(
                    lanman_key,
                    "AllowInsecureGuestAuth",
                    &RegistryValue::DWord(1),
                )?;
                reg.set_value(
                    lanman_key,
                    "RequireSecuritySignature",
                    &RegistryValue::DWord(0),
                )?;
                Ok(true)
            },
        );
        if let Some(bp) = lanman_res.backup_path {
            backup_paths.push(bp);
        }

        let netbt_key = r"HKLM\SYSTEM\CurrentControlSet\Services\NetBT\Parameters";
        let iface_parent = format!("{netbt_key}\\Interfaces");
        let ifaces = self.registry.sub_key_names(&iface_parent);
        let netbt_res = self.atomic_registry.execute_atomic_mutation(
            netbt_key,
            "Enable NetBIOS over TCP/IP",
            |reg| {
                reg.create_key(netbt_key)?;
                reg.set_value(netbt_key, "NetbiosOptions", &RegistryValue::DWord(1))?;
                for iface in &ifaces {
                    let sub = format!("{iface_parent}\\{iface}");
                    reg.set_value(&sub, "NetbiosOptions", &RegistryValue::DWord(1))?;
                }
                Ok(true)
            },
        );
        if let Some(bp) = netbt_res.backup_path {
            backup_paths.push(bp);
        }

        let success = lanman_res.success && netbt_res.success;
        let message = if success {
            "SMB file sharing and NetBIOS parameters configured with atomic backups.".to_string()
        } else {
            "SMB sharing configuration encountered registry write errors.".to_string()
        };

        SmbConfigResult {
            firewall_rules_configured: fw_ok,
            services_started: svcs_ok,
            insecure_guest_auth_enabled: lanman_res.success,
            netbios_enabled: netbt_res.success,
            success,
            backup_paths,
            message,
        }
    }

    pub async fn restart_adapter(&self, name: &str, ct: &CancellationToken) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        self.network.restart_adapter(name, ct.clone()).await
    }

    pub async fn enable_adapter(&self, name: &str, ct: &CancellationToken) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        self.network.enable_adapter(name, ct.clone()).await
    }

    pub async fn disable_adapter(&self, name: &str, ct: &CancellationToken) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        self.network.disable_adapter(name, ct.clone()).await
    }

    pub async fn release_renew_adapter_dhcp(
        &self,
        name: &str,
        ct: &CancellationToken,
    ) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        self.network
            .release_renew_adapter_dhcp(name, ct.clone())
            .await
    }

    pub async fn set_adapter_ip(
        &self,
        name: &str,
        config: &AdapterIpConfig,
        ct: &CancellationToken,
    ) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        if !config.use_dhcp {
            let ip = config
                .ip_address
                .as_deref()
                .ok_or_else(|| ToolyError::Validation("Static IP address is required.".into()))?;
            let mask = config
                .subnet_mask
                .as_deref()
                .ok_or_else(|| ToolyError::Validation("Subnet mask is required.".into()))?;
            ip.trim()
                .parse::<Ipv4Addr>()
                .map_err(|_| ToolyError::Validation(format!("Invalid IPv4 address: '{ip}'")))?;
            mask.trim()
                .parse::<Ipv4Addr>()
                .map_err(|_| ToolyError::Validation(format!("Invalid subnet mask: '{mask}'")))?;
            if let Some(gw) = config
                .default_gateway
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                gw.parse::<Ipv4Addr>().map_err(|_| {
                    ToolyError::Validation(format!("Invalid default gateway: '{gw}'"))
                })?;
            }
        }
        self.network.set_adapter_ip(name, config, ct.clone()).await
    }

    pub async fn set_adapter_dns(
        &self,
        name: &str,
        config: &AdapterDnsConfig,
        ct: &CancellationToken,
    ) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        if !config.use_dhcp {
            let primary = config
                .preferred_dns
                .as_deref()
                .ok_or_else(|| ToolyError::Validation("Preferred DNS is required.".into()))?;
            primary.trim().parse::<Ipv4Addr>().map_err(|_| {
                ToolyError::Validation(format!("Invalid Preferred DNS: '{primary}'"))
            })?;
            if let Some(alt) = config
                .alternate_dns
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                alt.parse::<Ipv4Addr>().map_err(|_| {
                    ToolyError::Validation(format!("Invalid Alternate DNS: '{alt}'"))
                })?;
            }
        }
        self.network.set_adapter_dns(name, config, ct.clone()).await
    }

    pub async fn set_adapter_mtu(
        &self,
        name: &str,
        mtu: u32,
        ct: &CancellationToken,
    ) -> Result<bool> {
        ensure_non_empty(name, "Adapter name")?;
        if !(576..=9000).contains(&mtu) {
            return Err(ToolyError::Validation(
                "MTU must be between 576 and 9000.".into(),
            ));
        }
        self.network.set_adapter_mtu(name, mtu, ct.clone()).await
    }

    pub async fn diagnose_printer_ports(&self, host: &str) -> Result<PrinterPortDiagnosticResult> {
        let clean = host.trim();
        ensure_non_empty(clean, "Printer host or IP")?;
        let (ping, smb, rpc, raw) = tokio::join!(
            self.network.ping_host(clean, PROBE_TIMEOUT),
            self.network.test_port(clean, 445, PROBE_TIMEOUT),
            self.network.test_port(clean, 135, PROBE_TIMEOUT),
            self.network.test_port(clean, 9100, PROBE_TIMEOUT),
        );

        let summary = format!(
            "Host '{clean}': ICMP={}, SMB:445={}, RPC:135={}, RAW:9100={}",
            if ping { "PASS" } else { "FAIL" },
            if smb { "OPEN" } else { "CLOSED" },
            if rpc { "OPEN" } else { "CLOSED" },
            if raw { "OPEN" } else { "CLOSED" },
        );

        Ok(PrinterPortDiagnosticResult {
            host: clean.to_string(),
            is_ping_successful: ping,
            is_smb_port_open: smb,
            is_rpc_port_open: rpc,
            is_raw_port_open: raw,
            summary,
        })
    }
}

/// Print Spooler, Point & Print policy, 12-error catalog, role-batch & per-printer engine.
pub struct PrinterService {
    runner: Arc<dyn ProcessRunner>,
    fs: Arc<dyn FileSystemService>,
    registry: Arc<dyn RegistryService>,
    atomic_registry: Arc<AtomicRegistryService>,
    lock_guard: Arc<ProcessLockGuard>,
    wmi: Option<Arc<dyn WmiService>>,
    network: Option<Arc<dyn NetworkService>>,
    printer_native: Option<Arc<dyn PrinterNativeService>>,
    logger: Option<Arc<dyn ActivityLogger>>,
}

impl PrinterService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        runner: Arc<dyn ProcessRunner>,
        fs: Arc<dyn FileSystemService>,
        registry: Arc<dyn RegistryService>,
        atomic_registry: Arc<AtomicRegistryService>,
        lock_guard: Arc<ProcessLockGuard>,
        wmi: Option<Arc<dyn WmiService>>,
        network: Option<Arc<dyn NetworkService>>,
        printer_native: Option<Arc<dyn PrinterNativeService>>,
        logger: Option<Arc<dyn ActivityLogger>>,
    ) -> Self {
        Self {
            runner,
            fs,
            registry,
            atomic_registry,
            lock_guard,
            wmi,
            network,
            printer_native,
            logger,
        }
    }

    fn system_root(&self) -> String {
        self.fs
            .env_var("SystemRoot")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| r"C:\Windows".to_string())
    }

    fn backup_key_once(
        &self,
        key_path: &str,
        desc: &str,
        seen: &mut HashSet<String>,
        out: &mut Vec<String>,
    ) {
        let low = key_path.to_ascii_lowercase();
        if seen.insert(low)
            && let Ok(bp) = self.atomic_registry.export_key_backup(key_path, desc)
        {
            out.push(bp);
        }
    }

    pub async fn restart_spooler(&self, ct: &CancellationToken) -> bool {
        let _ = self
            .runner
            .run_async("net.exe", "stop spooler /y", None, STD_TIMEOUT, ct.clone())
            .await;
        let _ = self
            .lock_guard
            .ensure_processes_closed(SPOOLER_PROCESSES, Some(Duration::from_secs(2)), true, ct)
            .await;
        self.runner
            .run_async("net.exe", "start spooler", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false)
    }

    pub async fn purge_spooler_queue(&self, ct: &CancellationToken) -> SpoolerQueueResult {
        let stop_ok = self
            .runner
            .run_async("net.exe", "stop spooler /y", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false);
        let _ = self
            .lock_guard
            .ensure_processes_closed(SPOOLER_PROCESSES, Some(Duration::from_secs(2)), true, ct)
            .await;

        let spool_dir = self.resolve_spool_directory();
        let mut purged = 0usize;
        if self.fs.dir_exists(&spool_dir) {
            for f in self.fs.enumerate_files(&spool_dir, false) {
                let low = f.to_ascii_lowercase();
                if (low.ends_with(".shd") || low.ends_with(".spl") || low.ends_with(".tmp"))
                    && self.fs.delete_file(&f).is_ok()
                {
                    purged += 1;
                }
            }
        }

        let restart_ok = self
            .runner
            .run_async("net.exe", "start spooler", None, STD_TIMEOUT, ct.clone())
            .await
            .map(|r| r.exit_code == 0 || r.exit_code == 2)
            .unwrap_or(false);

        let message = format!(
            "Spooler queue purge completed: {purged} file(s) removed (restarted={restart_ok})."
        );
        if let Some(l) = &self.logger {
            l.success("Printer", &message);
        }

        SpoolerQueueResult {
            spooler_stopped: stop_ok,
            spool_files_purged: true,
            spooler_restarted: restart_ok,
            purged_files_count: purged,
            success: restart_ok,
            message,
        }
    }

    pub async fn register_spooler_components(&self, ct: &CancellationToken) -> bool {
        let sys_root = self.system_root();
        let r1 = self
            .runner
            .run_async(
                "regsvr32.exe",
                &format!("/s \"{sys_root}\\System32\\printui.dll\""),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let r2 = self
            .runner
            .run_async(
                "regsvr32.exe",
                &format!("/s \"{sys_root}\\System32\\prntvpt.dll\""),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let _ = self
            .runner
            .run_async(
                "mofcomp.exe",
                &format!("\"{sys_root}\\System32\\wbem\\prnprov.mof\""),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await;
        let r4 = self
            .runner
            .run_async(
                "sc.exe",
                "config spooler depend= RPCSS start= auto",
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        r1 && r2 && r4
    }

    pub fn reset_ne_port_bindings(&self) -> (usize, Option<String>) {
        let ports_key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\PrinterPorts";
        if !self.registry.key_exists(ports_key) {
            return (0, None);
        }
        let backup = self
            .atomic_registry
            .export_key_backup(ports_key, "Reset Stale NeXX Printer Ports")
            .ok();

        let mut installed = HashSet::new();
        if let Some(wmi) = &self.wmi
            && let Ok(rows) = wmi.query("SELECT Name FROM Win32_Printer", r"root\cimv2")
        {
            for row in rows {
                if let Some(name) = row.get("Name").and_then(|v| v.as_str()) {
                    installed.insert(name.trim().to_ascii_lowercase());
                }
            }
        }
        let devices_key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Devices";
        for dev in self.registry.value_names(devices_key) {
            installed.insert(dev.trim().to_ascii_lowercase());
        }

        if installed.is_empty() {
            return (0, backup);
        }

        let mut removed = 0usize;
        for port_entry in self.registry.value_names(ports_key) {
            if !installed.contains(&port_entry.trim().to_ascii_lowercase())
                && self.registry.delete_value(ports_key, &port_entry).is_ok()
            {
                removed += 1;
            }
        }
        (removed, backup)
    }

    pub async fn apply_point_and_print_preset(
        &self,
        preset: PointAndPrintPreset,
        ct: &CancellationToken,
    ) -> (bool, Vec<String>) {
        let val = match preset {
            PointAndPrintPreset::StrictAdminOnly => 1u32,
            PointAndPrintPreset::Compatibility => 0u32,
        };
        let print_key = r"HKLM\SYSTEM\CurrentControlSet\Control\Print";
        let pnp_key = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
        let mut backups = Vec::new();

        let r1 = self.atomic_registry.execute_atomic_mutation(
            print_key,
            "Apply Point & Print RPC Privacy Policy",
            |reg| {
                reg.create_key(print_key)?;
                reg.set_value(
                    print_key,
                    "RpcAuthnLevelPrivacyEnabled",
                    &RegistryValue::DWord(val),
                )?;
                Ok(true)
            },
        );
        if let Some(b) = r1.backup_path {
            backups.push(b);
        }

        let r2 = self.atomic_registry.execute_atomic_mutation(
            pnp_key,
            "Apply Point & Print Admin Restriction Policy",
            |reg| {
                reg.create_key(pnp_key)?;
                reg.set_value(
                    pnp_key,
                    "RestrictDriverInstallationToAdministrators",
                    &RegistryValue::DWord(val),
                )?;
                Ok(true)
            },
        );
        if let Some(b) = r2.backup_path {
            backups.push(b);
        }

        let _ = self.restart_spooler(ct).await;
        (r1.success && r2.success, backups)
    }

    pub fn audit_point_and_print_policy(&self) -> PointAndPrintPolicyAuditResult {
        let print_key = r"HKLM\SYSTEM\CurrentControlSet\Control\Print";
        let rpc_enabled = self
            .registry
            .get_u32(print_key, "RpcAuthnLevelPrivacyEnabled")
            .map(|v| v != 0)
            .unwrap_or(true);

        let pnp_key = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
        let restrict_admin = self
            .registry
            .get_u32(pnp_key, "RestrictDriverInstallationToAdministrators")
            .map(|v| v != 0)
            .unwrap_or(true);
        let no_warning = self
            .registry
            .get_u32(pnp_key, "NoWarningNoElevationOnInstall")
            .map(|v| v != 0)
            .unwrap_or(false);
        let update_prompt = self
            .registry
            .get_u32(pnp_key, "UpdatePromptSettings")
            .unwrap_or(0);

        let vuln_cve = !rpc_enabled;
        let mut recs = Vec::new();
        if vuln_cve {
            recs.push("RpcAuthnLevelPrivacyEnabled is 0 (vulnerable to CVE-2021-1678). Set to 1 for strict hardening.".into());
        }
        if !restrict_admin {
            recs.push("RestrictDriverInstallationToAdministrators is 0. Non-administrators can install print drivers.".into());
        }
        if no_warning {
            recs.push(
                "NoWarningNoElevationOnInstall is enabled, suppressing elevation warnings.".into(),
            );
        }

        let posture = if vuln_cve || !restrict_admin {
            "Relaxed / Compatibility Mode (Vulnerable to CVE-2021-1678 or non-admin driver install)"
                .into()
        } else {
            "Hardened (Strict Admin Only)".into()
        };

        PointAndPrintPolicyAuditResult {
            rpc_authn_level_privacy_enabled: rpc_enabled,
            restrict_driver_install_to_admins: restrict_admin,
            no_warning_no_elevation_on_install: no_warning,
            update_prompt_settings: update_prompt,
            is_vulnerable_to_cve_2021_1678: vuln_cve,
            posture_description: posture,
            recommendations: recs,
        }
    }

    pub fn resolve_spool_directory(&self) -> String {
        let key = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Printers";
        self.registry
            .get_string(key, "DefaultSpoolDirectory")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{}\\System32\\spool\\PRINTERS", self.system_root()))
    }

    pub async fn get_spooler_status(&self, ct: &CancellationToken) -> SpoolerServiceStatus {
        let mut is_running = false;
        let mut status = "Stopped".to_string();
        let mut startup = "Automatic".to_string();
        let mut pid = None;

        if let Some(wmi) = &self.wmi
            && let Ok(Some(row)) = wmi.query_first(
                "SELECT State, StartMode, ProcessId FROM Win32_Service WHERE Name='Spooler'",
                r"root\cimv2",
            )
        {
            if let Some(st) = row.get("State").and_then(|v| v.as_str()) {
                status = st.to_string();
                is_running = st.eq_ignore_ascii_case("Running");
            }
            if let Some(mode) = row.get("StartMode").and_then(|v| v.as_str()) {
                startup = mode.to_string();
            }
            if let Some(p) = row.get("ProcessId").and_then(|v| v.as_u64())
                && p > 0
            {
                pid = u32::try_from(p).ok();
            }
        }

        if !is_running {
            if let Ok(sc) = self
                .runner
                .run_async("sc.exe", "query spooler", None, STD_TIMEOUT, ct.clone())
                .await
            {
                let up = sc.stdout.to_ascii_uppercase();
                if up.contains("RUNNING") {
                    is_running = true;
                    status = "Running".into();
                } else if up.contains("PAUSED") {
                    status = "Paused".into();
                }
            }
            let procs = self.runner.processes_by_name("spoolsv");
            if let Some(first) = procs.first() {
                is_running = true;
                if status == "Stopped" {
                    status = "Running".into();
                }
                pid = pid.or(Some(first.pid));
            }
        }

        let spool_dir = self.resolve_spool_directory();
        let mut pending = 0usize;
        let mut total_bytes = 0u64;
        if self.fs.dir_exists(&spool_dir) {
            for f in self.fs.enumerate_files(&spool_dir, false) {
                let low = f.to_ascii_lowercase();
                if low.ends_with(".spl") || low.ends_with(".shd") || low.ends_with(".tmp") {
                    pending += 1;
                    total_bytes = total_bytes.saturating_add(self.fs.file_size(&f).unwrap_or(0));
                }
            }
        }

        let summary = format!(
            "Spooler: {status} (PID: {}), Queue: {pending} file(s), {} bytes",
            pid.map(|p| p.to_string()).unwrap_or_else(|| "N/A".into()),
            total_bytes
        );

        SpoolerServiceStatus {
            is_running,
            service_status: status,
            spool_directory: spool_dir,
            pending_job_file_count: pending,
            total_queue_size_bytes: total_bytes,
            has_stalled_jobs: pending > 0,
            pid,
            startup_type: startup,
            summary,
        }
    }

    pub async fn remediate_role(
        &self,
        role: PrinterRemediationRole,
        ct: &CancellationToken,
    ) -> BatchPrinterRemediationResult {
        let tokens = match role {
            PrinterRemediationRole::Server => SERVER_BATCH_TOKENS,
            PrinterRemediationRole::Client => CLIENT_BATCH_TOKENS,
            PrinterRemediationRole::Both => COMBINED_BATCH_TOKENS,
        };

        let mut results = Vec::with_capacity(tokens.len());
        let mut backups = Vec::new();
        let mut backed_up_keys = HashSet::new();

        for &token in tokens {
            let res = self
                .execute_granular_token(token, &mut backed_up_keys, &mut backups, true, ct)
                .await;
            results.push(res);
        }

        let restarted = self.restart_spooler(ct).await;
        let all_ok = results.iter().all(|r| r.success);
        let msg = format!(
            "Role batch remediation ({role:?}) executed {} action(s) (spooler_restarted={restarted}).",
            results.len()
        );

        BatchPrinterRemediationResult {
            role,
            actions_executed: results.len(),
            results,
            backup_paths: backups,
            spooler_restarted: restarted,
            success: all_ok && restarted,
            message: msg,
        }
    }

    /// Executes an arbitrary user-selected subset of printer error codes or granular tokens,
    /// deduplicating registry backups and restarting Print Spooler once at completion.
    pub async fn remediate_selected_tokens(
        &self,
        tokens: &[String],
        ct: &CancellationToken,
    ) -> BatchPrinterRemediationResult {
        let mut unique = Vec::new();
        let mut seen_tokens = HashSet::new();
        for tok in tokens {
            let trimmed = tok.trim();
            if !trimmed.is_empty() && seen_tokens.insert(trimmed.to_ascii_lowercase()) {
                unique.push(trimmed.to_string());
            }
        }

        let mut results = Vec::with_capacity(unique.len());
        let mut backups = Vec::new();
        let mut backed_up_keys = HashSet::new();

        for token in &unique {
            if ct.is_cancelled() {
                break;
            }
            let res = self
                .execute_selected_item(token, &mut backed_up_keys, &mut backups, ct)
                .await;
            results.push(res);
        }

        let restarted = if results.is_empty() || ct.is_cancelled() {
            false
        } else {
            self.restart_spooler(ct).await
        };
        let all_ok = !results.is_empty() && results.iter().all(|r| r.success);
        let msg = format!(
            "Applied {}/{} selected printer fix(es) (spooler_restarted={restarted}).",
            results.iter().filter(|r| r.success).count(),
            results.len()
        );

        BatchPrinterRemediationResult {
            role: PrinterRemediationRole::Both,
            actions_executed: results.len(),
            results,
            backup_paths: backups,
            spooler_restarted: restarted,
            success: all_ok && restarted,
            message: msg,
        }
    }

    async fn execute_selected_item(
        &self,
        token: &str,
        seen: &mut HashSet<String>,
        backups: &mut Vec<String>,
        ct: &CancellationToken,
    ) -> PrinterRemediationResult {
        let lower = token.to_ascii_lowercase();
        let sub_tokens: Option<&[&str]> = match lower.as_str() {
            "0x0000011b" => Some(&["RpcAuthnLevel", "RemoteRpcEndPoint"]),
            "0x00000709" => Some(&["RpcNamedPipe", "RpcProtocols", "DefaultPrinterKey"]),
            "0x0000007c" => Some(&["CopyFilesPolicy"]),
            "0x00000bcb" => Some(&["PointAndPrintAdmin", "PointAndPrintPrompts"]),
            "0x00000002" => Some(&["DriverStoreRepair"]),
            "0x00000006" | "0x000003e3" => Some(&["ClearStalledJobs"]),
            "neportconflict" => Some(&["NePorts"]),
            "refreshconnections" => Some(&["RefreshConnections"]),
            _ => None,
        };

        if let Some(steps) = sub_tokens {
            let mut all_ok = true;
            for &step in steps {
                let r = self
                    .execute_granular_token(step, seen, backups, true, ct)
                    .await;
                all_ok = all_ok && r.success;
            }
            return PrinterRemediationResult {
                error_code: token.to_string(),
                remediation_action: format!("Selected printer fix '{token}'"),
                policy_applied: all_ok,
                services_restarted: false,
                success: all_ok,
                message: format!(
                    "Remediation for '{token}' {}",
                    if all_ok { "succeeded" } else { "failed" }
                ),
                backup_paths: backups.clone(),
            };
        }

        match lower.as_str() {
            "0x0000007e" | "0x00000057" | "0x0000057" | "spoolercrash" => {
                let r = self.remediate_printer_error(token, ct).await;
                backups.extend(r.backup_paths.clone());
                r
            }
            _ => {
                self.execute_granular_token(token, seen, backups, true, ct)
                    .await
            }
        }
    }

    pub async fn remediate_printer_error(
        &self,
        error_code: &str,
        ct: &CancellationToken,
    ) -> PrinterRemediationResult {
        let token = error_code.trim();
        let lower = token.to_ascii_lowercase();

        match lower.as_str() {
            "allserver" | "server" => {
                let b = self
                    .remediate_role(PrinterRemediationRole::Server, ct)
                    .await;
                return PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Server Role Batch Remediation".into(),
                    policy_applied: b.success,
                    services_restarted: b.spooler_restarted,
                    success: b.success,
                    message: b.message,
                    backup_paths: b.backup_paths,
                };
            }
            "allclient" | "client" => {
                let b = self
                    .remediate_role(PrinterRemediationRole::Client, ct)
                    .await;
                return PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Client Role Batch Remediation".into(),
                    policy_applied: b.success,
                    services_restarted: b.spooler_restarted,
                    success: b.success,
                    message: b.message,
                    backup_paths: b.backup_paths,
                };
            }
            "all" | "both" | "allboth" => {
                let b = self.remediate_role(PrinterRemediationRole::Both, ct).await;
                return PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Combined Role Batch Remediation".into(),
                    policy_applied: b.success,
                    services_restarted: b.spooler_restarted,
                    success: b.success,
                    message: b.message,
                    backup_paths: b.backup_paths,
                };
            }
            _ => {}
        }

        let mut seen = HashSet::new();
        let mut backups = Vec::new();
        let sys_root = self.system_root();

        match lower.as_str() {
            "0x0000011b" => {
                let k1 = r"HKLM\SYSTEM\CurrentControlSet\Control\Print";
                let k2 = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers";
                self.backup_key_once(k1, "Fix 0x0000011b", &mut seen, &mut backups);
                self.backup_key_once(k2, "Fix 0x0000011b", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(k1, "RpcAuthnLevelPrivacyEnabled", &RegistryValue::DWord(0))
                    .is_ok()
                    && self
                        .registry
                        .set_value(
                            k2,
                            "RegisterSpoolerRemoteRpcEndPoint",
                            &RegistryValue::DWord(1),
                        )
                        .is_ok();
                let restarted = self.restart_spooler(ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action:
                        "Disable RPC privacy requirement & register remote RPC endpoint".into(),
                    policy_applied: ok,
                    services_restarted: restarted,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "0x00000709" => {
                let k1 = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\RPC";
                let k2 = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows";
                self.backup_key_once(k1, "Fix 0x00000709", &mut seen, &mut backups);
                self.backup_key_once(k2, "Fix 0x00000709", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(k1, "RpcUseNamedPipeProtocol", &RegistryValue::DWord(1))
                    .is_ok()
                    && self
                        .registry
                        .set_value(k1, "RpcProtocols", &RegistryValue::DWord(7))
                        .is_ok()
                    && self
                        .registry
                        .set_value(k2, "UserSelectedDefault", &RegistryValue::DWord(1))
                        .is_ok()
                    && self
                        .registry
                        .set_value(k2, "LegacyDefaultPrinterMode", &RegistryValue::DWord(1))
                        .is_ok();
                let restarted = self.restart_spooler(ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action:
                        "Force RPC over Named Pipes & preserve default printer mode".into(),
                    policy_applied: ok,
                    services_restarted: restarted,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "0x0000007c" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers";
                self.backup_key_once(k, "Fix 0x0000007c", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(k, "CopyFilesPolicy", &RegistryValue::DWord(1))
                    .is_ok();
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Set CopyFilesPolicy=1 for client-side driver copy".into(),
                    policy_applied: ok,
                    services_restarted: false,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "0x0000007e" => {
                let _ = self.register_spooler_components(ct).await;
                let src = format!("{sys_root}\\System32\\mscms.dll");
                let dst = format!("{sys_root}\\System32\\spool\\drivers\\x64\\3\\mscms.dll");
                if self.fs.file_exists(&src) {
                    if let Some(p) = Path::new(&dst).parent().and_then(|x| x.to_str()) {
                        let _ = self.fs.create_dir_all(p);
                    }
                    let _ = self.fs.copy_file(&src, &dst, true);
                }
                let restarted = self.restart_spooler(ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Re-register print DLLs/MOF & restore mscms.dll".into(),
                    policy_applied: true,
                    services_restarted: restarted,
                    success: true,
                    message: format!("Remediation for '{token}' executed."),
                    backup_paths: backups,
                }
            }
            "0x00000bcb" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
                self.backup_key_once(k, "Fix 0x00000bcb", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(
                        k,
                        "RestrictDriverInstallationToAdministrators",
                        &RegistryValue::DWord(0),
                    )
                    .is_ok()
                    && self
                        .registry
                        .set_value(k, "NoWarningNoElevationOnInstall", &RegistryValue::DWord(1))
                        .is_ok()
                    && self
                        .registry
                        .set_value(k, "UpdatePromptSettings", &RegistryValue::DWord(2))
                        .is_ok();
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Configure Point & Print non-admin driver installation"
                        .into(),
                    policy_applied: ok,
                    services_restarted: false,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "0x00000002" => {
                let _ = self
                    .fs
                    .create_dir_all(&format!("{sys_root}\\System32\\spool\\drivers\\x64\\3"));
                let _ = self
                    .fs
                    .create_dir_all(&format!("{sys_root}\\System32\\spool\\prtprocs\\x64"));
                let k1 = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Environments\Windows x64\Directory";
                let k2 = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Environments\Windows x64";
                self.backup_key_once(k1, "Fix 0x00000002", &mut seen, &mut backups);
                self.backup_key_once(k2, "Fix 0x00000002", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(k1, "Directory", &RegistryValue::String("W32X64".into()))
                    .is_ok()
                    && self
                        .registry
                        .set_value(k2, "Directory", &RegistryValue::String("W32X64".into()))
                        .is_ok();
                let _ = self
                    .runner
                    .run_async(
                        "pnputil.exe",
                        "/scan-devices",
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Restore x64 spool driver directories & run pnputil scan"
                        .into(),
                    policy_applied: ok,
                    services_restarted: false,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "0x00000006" | "0x000003e3" => {
                let q = self.purge_spooler_queue(ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Purge stuck spooler queue & restart Print Spooler".into(),
                    policy_applied: true,
                    services_restarted: q.spooler_restarted,
                    success: q.success,
                    message: q.message,
                    backup_paths: backups,
                }
            }
            "0x00000057" | "0x0000057" => {
                let conn_k = r"HKCU\Printers\Connections";
                if self.registry.key_exists(conn_k) {
                    self.backup_key_once(conn_k, "Fix 0x00000057", &mut seen, &mut backups);
                    let _ = self.registry.delete_key(conn_k, true);
                }
                let p_k = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Printers";
                self.backup_key_once(p_k, "Fix 0x00000057", &mut seen, &mut backups);
                let ok = self
                    .registry
                    .set_value(
                        p_k,
                        "DefaultSpoolDirectory",
                        &RegistryValue::String(format!("{sys_root}\\System32\\spool\\PRINTERS")),
                    )
                    .is_ok();
                let restarted = self.restart_spooler(ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Reset corrupt connections & restore DefaultSpoolDirectory"
                        .into(),
                    policy_applied: ok,
                    services_restarted: restarted,
                    success: ok,
                    message: format!(
                        "Remediation for '{token}' {}",
                        if ok { "succeeded" } else { "failed" }
                    ),
                    backup_paths: backups,
                }
            }
            "spoolercrash" => {
                let _ = self.purge_spooler_queue(ct).await;
                let spool_dir = format!("{sys_root}\\System32\\spool\\PRINTERS");
                let _ = self
                    .runner
                    .run_async(
                        "icacls.exe",
                        &format!("\"{spool_dir}\" /grant \"SYSTEM:(OI)(CI)F\" \"Administrators:(OI)(CI)F\" /T /C /Q"),
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                let _ = self
                    .runner
                    .run_async(
                        "sc.exe",
                        "config spooler depend= RPCSS start= auto",
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                let started = self
                    .runner
                    .run_async("net.exe", "start spooler", None, STD_TIMEOUT, ct.clone())
                    .await
                    .map(|r| r.exit_code == 0 || r.exit_code == 2)
                    .unwrap_or(false);
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Purge spooler, repair SYSTEM/Admin ACLs, link RPCSS"
                        .into(),
                    policy_applied: true,
                    services_restarted: started,
                    success: started,
                    message: "SpoolerCrash remediation completed.".into(),
                    backup_paths: backups,
                }
            }
            "neportconflict" => {
                let (removed, bp) = self.reset_ne_port_bindings();
                if let Some(b) = bp {
                    backups.push(b);
                }
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Reset stale NeXX virtual printer ports".into(),
                    policy_applied: true,
                    services_restarted: false,
                    success: true,
                    message: format!("Removed {removed} stale NeXX port binding(s)."),
                    backup_paths: backups,
                }
            }
            "refreshconnections" => {
                let r = self.reset_printer_connections(true, None, ct).await;
                PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Probe & refresh network UNC printer connections".into(),
                    policy_applied: true,
                    services_restarted: true,
                    success: r.success,
                    message: r.message,
                    backup_paths: backups,
                }
            }
            _ => {
                self.execute_granular_token(token, &mut seen, &mut backups, false, ct)
                    .await
            }
        }
    }

    async fn execute_granular_token(
        &self,
        token: &str,
        seen: &mut HashSet<String>,
        backups: &mut Vec<String>,
        is_batch: bool,
        ct: &CancellationToken,
    ) -> PrinterRemediationResult {
        let sys_root = self.system_root();
        let mut ok = true;
        let mut restarted = false;

        let action = match token.to_ascii_lowercase().as_str() {
            "rpcauthnlevel" => {
                let k = r"HKLM\SYSTEM\CurrentControlSet\Control\Print";
                self.backup_key_once(k, "RpcAuthnLevel", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "RpcAuthnLevelPrivacyEnabled", &RegistryValue::DWord(0))
                    .is_ok();
                "Set RpcAuthnLevelPrivacyEnabled=0"
            }
            "remoterpcendpoint" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers";
                self.backup_key_once(k, "RemoteRpcEndPoint", seen, backups);
                ok = self
                    .registry
                    .set_value(
                        k,
                        "RegisterSpoolerRemoteRpcEndPoint",
                        &RegistryValue::DWord(1),
                    )
                    .is_ok();
                "Set RegisterSpoolerRemoteRpcEndPoint=1"
            }
            "rpcprotocols" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\RPC";
                self.backup_key_once(k, "RpcProtocols", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "RpcProtocols", &RegistryValue::DWord(7))
                    .is_ok();
                "Set RpcProtocols=7"
            }
            "rpcnamedpipe" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\RPC";
                self.backup_key_once(k, "RpcNamedPipe", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "RpcUseNamedPipeProtocol", &RegistryValue::DWord(1))
                    .is_ok();
                "Set RpcUseNamedPipeProtocol=1"
            }
            "defaultprinterkey" => {
                let k = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows";
                self.backup_key_once(k, "DefaultPrinterKey", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "UserSelectedDefault", &RegistryValue::DWord(1))
                    .is_ok()
                    && self
                        .registry
                        .set_value(k, "LegacyDefaultPrinterMode", &RegistryValue::DWord(1))
                        .is_ok();
                "Preserve UserSelectedDefault & LegacyDefaultPrinterMode"
            }
            "copyfilespolicy" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers";
                self.backup_key_once(k, "CopyFilesPolicy", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "CopyFilesPolicy", &RegistryValue::DWord(1))
                    .is_ok();
                "Set CopyFilesPolicy=1"
            }
            "pointandprintadmin" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
                self.backup_key_once(k, "PointAndPrintAdmin", seen, backups);
                ok = self
                    .registry
                    .set_value(
                        k,
                        "RestrictDriverInstallationToAdministrators",
                        &RegistryValue::DWord(0),
                    )
                    .is_ok();
                "Set RestrictDriverInstallationToAdministrators=0"
            }
            "pointandprintprompts" => {
                let k = r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
                self.backup_key_once(k, "PointAndPrintPrompts", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "NoWarningNoElevationOnInstall", &RegistryValue::DWord(1))
                    .is_ok()
                    && self
                        .registry
                        .set_value(k, "UpdatePromptSettings", &RegistryValue::DWord(2))
                        .is_ok();
                "Suppress Point & Print install warnings"
            }
            "spoolerhealth" => {
                let spool = format!("{sys_root}\\System32\\spool\\PRINTERS");
                let _ = self.fs.create_dir_all(&spool);
                let _ = self
                    .runner
                    .run_async(
                        "icacls.exe",
                        &format!("\"{spool}\" /grant \"SYSTEM:(OI)(CI)F\" \"Administrators:(OI)(CI)F\" /T /C /Q"),
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                let _ = self
                    .runner
                    .run_async(
                        "sc.exe",
                        "config spooler depend= RPCSS start= auto",
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                "Repair Spooler ACLs & RPCSS dependency"
            }
            "spoolerdlls" => {
                ok = self.register_spooler_components(ct).await;
                "Re-register printui.dll, prntvpt.dll, prnprov.mof"
            }
            "driverstorerepair" => {
                let _ = self
                    .fs
                    .create_dir_all(&format!("{sys_root}\\System32\\spool\\drivers\\x64\\3"));
                let _ = self
                    .fs
                    .create_dir_all(&format!("{sys_root}\\System32\\spool\\prtprocs\\x64"));
                let k = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Environments\Windows x64";
                self.backup_key_once(k, "DriverStoreRepair", seen, backups);
                ok = self
                    .registry
                    .set_value(k, "Directory", &RegistryValue::String("W32X64".into()))
                    .is_ok();
                let _ = self
                    .runner
                    .run_async(
                        "pnputil.exe",
                        "/scan-devices",
                        None,
                        STD_TIMEOUT,
                        ct.clone(),
                    )
                    .await;
                "Repair x64 Driver Store & pnputil scan"
            }
            "spoolerhandles" | "clearstalledjobs" | "spoolerqueue" => {
                let q = self.purge_spooler_queue(ct).await;
                ok = q.success;
                restarted = q.spooler_restarted;
                "Purge stalled spooler jobs"
            }
            "driverconfig" => {
                let k = r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Printers";
                self.backup_key_once(k, "DriverConfig", seen, backups);
                ok = self
                    .registry
                    .set_value(
                        k,
                        "DefaultSpoolDirectory",
                        &RegistryValue::String(format!("{sys_root}\\System32\\spool\\PRINTERS")),
                    )
                    .is_ok();
                "Restore DefaultSpoolDirectory"
            }
            "spoolercrash" => {
                let r = Box::pin(self.remediate_printer_error("SpoolerCrash", ct)).await;
                backups.extend(r.backup_paths.clone());
                return r;
            }
            "neports" => {
                let (_, bp) = self.reset_ne_port_bindings();
                if let Some(b) = bp {
                    backups.push(b);
                }
                "Clean orphaned NeXX port bindings"
            }
            "refreshconnections" => {
                let r = self.reset_printer_connections(true, None, ct).await;
                ok = r.success;
                restarted = true;
                "Refresh UNC printer connections"
            }
            _ => {
                return PrinterRemediationResult {
                    error_code: token.into(),
                    remediation_action: "Unknown printer remediation token".into(),
                    policy_applied: false,
                    services_restarted: false,
                    success: false,
                    message: format!("Unknown printer error code or token '{token}'."),
                    backup_paths: backups.clone(),
                };
            }
        };

        if !is_batch && !restarted && ok {
            restarted = self.restart_spooler(ct).await;
        }

        PrinterRemediationResult {
            error_code: token.into(),
            remediation_action: action.into(),
            policy_applied: ok,
            services_restarted: restarted,
            success: ok,
            message: if ok {
                format!("{action} succeeded.")
            } else {
                format!("{action} failed (registry write failed - run as Administrator).")
            },
            backup_paths: backups.clone(),
        }
    }

    pub async fn reset_printer_connections(
        &self,
        _all: bool,
        printer_name: Option<&str>,
        ct: &CancellationToken,
    ) -> PrinterConnectionResetResult {
        let mut candidates = HashSet::new();
        if let Some(name) = printer_name.map(str::trim).filter(|s| !s.is_empty()) {
            candidates.insert(name.to_string());
        } else {
            if let Some(wmi) = &self.wmi
                && let Ok(rows) = wmi.query("SELECT Name FROM Win32_Printer", r"root\cimv2")
            {
                for row in rows {
                    if let Some(n) = row.get("Name").and_then(|v| v.as_str())
                        && n.starts_with(r"\\")
                    {
                        candidates.insert(n.trim().to_string());
                    }
                }
            }
            let conn_key = r"HKCU\Printers\Connections";
            for sk in self.registry.sub_key_names(conn_key) {
                let converted = if let Some(rest) = sk.strip_prefix(",,") {
                    format!(r"\\{}", rest.replace(',', r"\"))
                } else if sk.starts_with(r"\\") {
                    sk
                } else {
                    format!(r"\\{}", sk.trim_start_matches(',').replace(',', r"\"))
                };
                if !converted.is_empty() {
                    candidates.insert(converted);
                }
            }
        }

        let discovered = candidates.len();
        if discovered == 0 {
            return PrinterConnectionResetResult {
                discovered_printers: 0,
                reconnected_printers: 0,
                removed_stale_printers: 0,
                details: Vec::new(),
                success: true,
                message: "No network UNC printer connections found.".into(),
            };
        }

        let mut reconnected = 0usize;
        let mut stale_removed = 0usize;
        let mut details = Vec::new();

        for printer in candidates {
            let server = extract_unc_server(&printer);
            let reachable = match (&server, &self.network) {
                (None, _) => true,
                (Some(srv), Some(net)) => {
                    if net.ping_host(srv, PROBE_TIMEOUT).await {
                        true
                    } else {
                        net.test_port(srv, 445, PROBE_TIMEOUT).await
                    }
                }
                (Some(_), None) => true,
            };

            if reachable {
                let _ = self
                    .runner
                    .run_async(
                        "rundll32.exe",
                        &format!("printui.dll,PrintUIEntry /in /n \"{printer}\""),
                        None,
                        Duration::from_secs(5),
                        ct.clone(),
                    )
                    .await;
                reconnected += 1;
                details.push(format!("Active: '{printer}' reconnected."));
            } else {
                let _ = self
                    .runner
                    .run_async(
                        "rundll32.exe",
                        &format!("printui.dll,PrintUIEntry /dn /n \"{printer}\""),
                        None,
                        Duration::from_secs(5),
                        ct.clone(),
                    )
                    .await;
                let conn_key = r"HKCU\Printers\Connections";
                if self.registry.key_exists(conn_key) {
                    let _ = self
                        .atomic_registry
                        .export_key_backup(conn_key, "Remove Stale UNC Printer Connection");
                    let share = printer.trim_start_matches('\\').replace('\\', ",");
                    let sub1 = format!(r"{conn_key}\,,{share}");
                    if self.registry.key_exists(&sub1) {
                        let _ = self.registry.delete_key(&sub1, true);
                    }
                    let sub2 = format!(r"{conn_key}\{printer}");
                    if self.registry.key_exists(&sub2) {
                        let _ = self.registry.delete_key(&sub2, true);
                    }
                }
                stale_removed += 1;
                details.push(format!(
                    "Stale: '{printer}' removed (server '{}' unreachable).",
                    server.as_deref().unwrap_or("unknown")
                ));
            }
        }

        let _ = self.restart_spooler(ct).await;
        let msg = format!(
            "Printer connections reset: {discovered} discovered, {reconnected} reconnected, {stale_removed} stale removed."
        );
        PrinterConnectionResetResult {
            discovered_printers: discovered,
            reconnected_printers: reconnected,
            removed_stale_printers: stale_removed,
            details,
            success: true,
            message: msg,
        }
    }

    pub fn get_printers(&self) -> Vec<PrinterInfo> {
        let mut printers = Vec::new();
        if let Some(wmi) = &self.wmi
            && let Ok(rows) = wmi.query(
                "SELECT Name, DriverName, PortName, Default, Network, Status, ServerName, ShareName FROM Win32_Printer",
                r"root\cimv2",
            )
        {
            for row in rows {
                let Some(name) = row.get("Name").and_then(|v| v.as_str()).map(str::trim) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let jobs = self.get_printer_jobs(name).len();
                printers.push(PrinterInfo {
                    name: name.to_string(),
                    driver_name: row
                        .get("DriverName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Generic Driver")
                        .to_string(),
                    port_name: row
                        .get("PortName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("LPT1:")
                        .to_string(),
                    is_default: row.get("Default").and_then(|v| v.as_bool()).unwrap_or(false),
                    is_network: row
                        .get("Network")
                        .and_then(|v| v.as_bool())
                        .unwrap_or_else(|| name.starts_with(r"\\")),
                    status: row
                        .get("Status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Ready")
                        .to_string(),
                    pending_job_count: jobs,
                    server_name: row
                        .get("ServerName")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                    share_name: row
                        .get("ShareName")
                        .and_then(|v| v.as_str())
                        .map(str::to_string),
                });
            }
        }

        if printers.is_empty() {
            let ports_key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\PrinterPorts";
            let default_dev = self
                .registry
                .get_string(
                    r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows",
                    "Device",
                )
                .unwrap_or_default();
            let default_name = default_dev.split(',').next().unwrap_or("").trim();
            for name in self.registry.value_names(ports_key) {
                let port = self
                    .registry
                    .get_string(ports_key, &name)
                    .unwrap_or_default()
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_string();
                printers.push(PrinterInfo {
                    is_default: name.eq_ignore_ascii_case(default_name),
                    is_network: name.starts_with(r"\\"),
                    name,
                    driver_name: "Generic Driver".into(),
                    port_name: port,
                    status: "Ready".into(),
                    pending_job_count: 0,
                    server_name: None,
                    share_name: None,
                });
            }
        }

        printers
    }

    pub fn get_printer_jobs(&self, printer_name: &str) -> Vec<PrinterJobInfo> {
        let mut jobs = Vec::new();
        if let Some(wmi) = &self.wmi {
            let escaped = printer_name.replace('\'', "''");
            if let Ok(rows) = wmi.query(
                &format!(
                    "SELECT JobId, Document, Owner, Size, Status FROM Win32_PrintJob WHERE Name LIKE '{escaped}%'"
                ),
                r"root\cimv2",
            ) {
                for row in rows {
                    jobs.push(PrinterJobInfo {
                        job_id: row
                            .get("JobId")
                            .and_then(|v| v.as_u64())
                            .and_then(|v| u32::try_from(v).ok())
                            .unwrap_or(0),
                        document_name: row
                            .get("Document")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Document")
                            .to_string(),
                        owner: row
                            .get("Owner")
                            .and_then(|v| v.as_str())
                            .unwrap_or("SYSTEM")
                            .to_string(),
                        size_bytes: row.get("Size").and_then(|v| v.as_u64()).unwrap_or(0),
                        status: row
                            .get("Status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("Spooling")
                            .to_string(),
                        submitted_time: Utc::now(),
                    });
                }
            }
        }
        jobs
    }

    pub fn purge_printer_queue(&self, printer_name: &str) -> bool {
        let trimmed = printer_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(native) = &self.printer_native
            && matches!(native.purge_printer_queue_native(trimmed), Ok(true))
        {
            return true;
        }
        if let Some(wmi) = &self.wmi {
            let escaped = trimmed.replace('\\', r"\\").replace('"', "\\\"");
            let obj_path = format!("Win32_Printer.DeviceID=\"{escaped}\"");
            if matches!(
                wmi.execute_method(
                    &obj_path,
                    "Win32_Printer",
                    "CancelAllJobs",
                    &HashMap::new(),
                    r"root\cimv2"
                ),
                Ok(0)
            ) {
                return true;
            }
        }
        false
    }

    pub async fn print_test_page(&self, printer_name: &str, ct: &CancellationToken) -> bool {
        let trimmed = printer_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        self.runner
            .run_async(
                "rundll32.exe",
                &format!("printui.dll,PrintUIEntry /k /n \"{trimmed}\""),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false)
    }

    pub async fn set_default_printer(&self, printer_name: &str, ct: &CancellationToken) -> bool {
        let trimmed = printer_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let ok = self
            .runner
            .run_async(
                "rundll32.exe",
                &format!("printui.dll,PrintUIEntry /y /n \"{trimmed}\""),
                None,
                STD_TIMEOUT,
                ct.clone(),
            )
            .await
            .map(|r| r.exit_code == 0)
            .unwrap_or(false);
        let win_key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows";
        if self.registry.key_exists(win_key) {
            let _ = self.atomic_registry.execute_atomic_mutation(
                win_key,
                "Preserve User Selected Default Printer",
                |reg| {
                    reg.set_value(
                        win_key,
                        "LegacyDefaultPrinterMode",
                        &RegistryValue::DWord(1),
                    )?;
                    Ok(true)
                },
            );
        }
        ok
    }
}

fn ensure_non_empty(value: &str, label: &str) -> Result<()> {
    if value.trim().is_empty() {
        Err(ToolyError::Validation(format!("{label} cannot be empty.")))
    } else {
        Ok(())
    }
}

fn extract_unc_server(printer: &str) -> Option<String> {
    let rest = printer.strip_prefix(r"\\")?;
    let host = rest.split('\\').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}
