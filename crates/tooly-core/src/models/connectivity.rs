use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkAdapterInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mac_address: String,
    pub status: String,
    pub ip_addresses: Vec<String>,
    pub dhcp_enabled: bool,
    pub subnet_mask: Option<String>,
    pub default_gateway: Option<String>,
    pub dns_servers: Vec<String>,
    pub mtu: Option<u32>,
    pub speed_bps: u64,
    pub is_physical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterIpConfig {
    pub use_dhcp: bool,
    pub ip_address: Option<String>,
    pub subnet_mask: Option<String>,
    pub default_gateway: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterDnsConfig {
    pub use_dhcp: bool,
    pub preferred_dns: Option<String>,
    pub alternate_dns: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkRemediationResult {
    pub dns_flushed: bool,
    pub dhcp_renewed: bool,
    pub arp_cleared: bool,
    pub winsock_reset: bool,
    pub tcp_ip_reset: bool,
    pub nla_reset: bool,
    pub proxy_reset: bool,
    pub success: bool,
    pub requires_reboot: bool,
    pub backup_paths: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmbConfigResult {
    pub firewall_rules_configured: bool,
    pub services_started: bool,
    pub insecure_guest_auth_enabled: bool,
    pub netbios_enabled: bool,
    pub success: bool,
    pub backup_paths: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterPortDiagnosticResult {
    pub host: String,
    pub is_ping_successful: bool,
    pub is_smb_port_open: bool,
    pub is_rpc_port_open: bool,
    pub is_raw_port_open: bool,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PointAndPrintPreset {
    StrictAdminOnly,
    Compatibility,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrinterRemediationRole {
    Client,
    Server,
    Both,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpoolerQueueResult {
    pub spooler_stopped: bool,
    pub spool_files_purged: bool,
    pub spooler_restarted: bool,
    pub purged_files_count: usize,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterRemediationResult {
    pub error_code: String,
    pub remediation_action: String,
    pub policy_applied: bool,
    pub services_restarted: bool,
    pub success: bool,
    pub message: String,
    pub backup_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchPrinterRemediationResult {
    pub role: PrinterRemediationRole,
    pub actions_executed: usize,
    pub results: Vec<PrinterRemediationResult>,
    pub backup_paths: Vec<String>,
    pub spooler_restarted: bool,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointAndPrintPolicyAuditResult {
    pub rpc_authn_level_privacy_enabled: bool,
    pub restrict_driver_install_to_admins: bool,
    pub no_warning_no_elevation_on_install: bool,
    pub update_prompt_settings: u32,
    pub is_vulnerable_to_cve_2021_1678: bool,
    pub posture_description: String,
    pub recommendations: Vec<String>,
}

impl PointAndPrintPolicyAuditResult {
    pub fn is_vulnerable(&self) -> bool {
        self.is_vulnerable_to_cve_2021_1678 || !self.restrict_driver_install_to_admins
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpoolerServiceStatus {
    pub is_running: bool,
    pub service_status: String,
    pub spool_directory: String,
    pub pending_job_file_count: usize,
    pub total_queue_size_bytes: u64,
    pub has_stalled_jobs: bool,
    pub pid: Option<u32>,
    pub startup_type: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterConnectionResetResult {
    pub discovered_printers: usize,
    pub reconnected_printers: usize,
    pub removed_stale_printers: usize,
    pub details: Vec<String>,
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub driver_name: String,
    pub port_name: String,
    pub is_default: bool,
    pub is_network: bool,
    pub status: String,
    pub pending_job_count: usize,
    pub server_name: Option<String>,
    pub share_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterJobInfo {
    pub job_id: u32,
    pub document_name: String,
    pub owner: String,
    pub size_bytes: u64,
    pub status: String,
    pub submitted_time: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy)]
pub struct PrinterErrorCatalogEntry {
    pub code: &'static str,
    pub role: PrinterRemediationRole,
    pub symptom: &'static str,
    pub summary: &'static str,
}
