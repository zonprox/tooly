use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub os_description: String,
    pub os_build: String,
    pub is_elevated: bool,
    pub cpu_usage_percent: f64,
    pub memory_used_bytes: u64,
    pub memory_total_bytes: u64,
    pub system_drive_free_bytes: u64,
    pub system_drive_total_bytes: u64,
    pub network_connected: bool,
    pub active_task: String,
    // Extended workstation metadata
    pub computer_name: Option<String>,
    pub domain_or_workgroup: Option<String>,
    pub part_of_domain: bool,
    pub current_user: Option<String>,
    pub user_profile_path: Option<String>,
    pub system_uptime: Option<String>,
    pub os_architecture: Option<String>,
    pub cpu_model_name: Option<String>,
    pub system_manufacturer_model: Option<String>,
    pub gpu_model_name: Option<String>,
    pub bios_and_serial: Option<String>,
    pub all_drives_summary: Option<String>,
    pub primary_network_adapter: Option<String>,
    pub ipv4_address: Option<String>,
    pub default_gateway: Option<String>,
    pub dns_servers: Option<String>,
    pub mac_address: Option<String>,
}

impl TelemetrySnapshot {
    pub fn memory_usage_percent(&self) -> f64 {
        if self.memory_total_bytes == 0 {
            return 0.0;
        }
        ((self.memory_used_bytes as f64 / self.memory_total_bytes as f64) * 100.0).clamp(0.0, 100.0)
    }

    pub fn system_drive_free_percent(&self) -> f64 {
        if self.system_drive_total_bytes == 0 {
            return 0.0;
        }
        ((self.system_drive_free_bytes as f64 / self.system_drive_total_bytes as f64) * 100.0)
            .clamp(0.0, 100.0)
    }
}
