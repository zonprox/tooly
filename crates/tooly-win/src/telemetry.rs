use crate::network::WinNetworkService;
use crate::registry::WinRegistryService;
use crate::security::WinElevationService;
use crate::wmi::WinWmiService;
use parking_lot::Mutex;
use std::sync::{Arc, OnceLock};
use sysinfo::Disks;
use tokio_util::sync::CancellationToken;
use tooly_core::BoxFuture;
use tooly_core::models::TelemetrySnapshot;
use tooly_core::traits::{
    ElevationService, NetworkService, RegistryService, SystemTelemetryService, WmiService,
};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Clone)]
struct StaticHostInfo {
    os_description: String,
    os_build: String,
    os_arch: String,
    computer_name: String,
    domain_or_workgroup: String,
    part_of_domain: bool,
    current_user: String,
    user_profile_path: String,
    cpu_model: String,
    manufacturer_model: String,
    gpu_model: String,
    bios_serial: String,
}

#[derive(Default)]
struct CpuSampleState {
    initialized: bool,
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
}

/// Real-time Windows telemetry service using `GetSystemTimes`, `GlobalMemoryStatusEx`,
/// cached Registry/WMI hardware info, `sysinfo::Disks`, and `WinNetworkService`.
pub struct WinTelemetryService {
    network: Arc<WinNetworkService>,
    elevation: WinElevationService,
    cpu_state: Mutex<CpuSampleState>,
    static_info: OnceLock<StaticHostInfo>,
}

impl WinTelemetryService {
    pub fn new(network: Arc<WinNetworkService>) -> Self {
        Self {
            network,
            elevation: WinElevationService::new(),
            cpu_state: Mutex::new(CpuSampleState::default()),
            static_info: OnceLock::new(),
        }
    }

    fn host_info(&self) -> &StaticHostInfo {
        self.static_info.get_or_init(collect_static_host_info)
    }

    fn sample_cpu_percent(&self) -> f64 {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: Output pointers point to valid stack FILETIMEs.
        let ok =
            unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok();
        if !ok {
            return 0.0;
        }
        let idle_u = filetime_to_u64(idle);
        let kernel_u = filetime_to_u64(kernel);
        let user_u = filetime_to_u64(user);

        let mut st = self.cpu_state.lock();
        if !st.initialized {
            st.initialized = true;
            st.prev_idle = idle_u;
            st.prev_kernel = kernel_u;
            st.prev_user = user_u;
            return 0.0;
        }
        let d_idle = idle_u.saturating_sub(st.prev_idle);
        let d_kernel = kernel_u.saturating_sub(st.prev_kernel);
        let d_user = user_u.saturating_sub(st.prev_user);
        st.prev_idle = idle_u;
        st.prev_kernel = kernel_u;
        st.prev_user = user_u;

        let total = d_kernel.saturating_add(d_user);
        if total == 0 {
            return 0.0;
        }
        let busy = total.saturating_sub(d_idle);
        ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    }

    fn sample_memory() -> (u64, u64) {
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: `dwLength` initialized to exact struct size.
        if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() && mem.ullTotalPhys > 0 {
            let used = mem.ullTotalPhys.saturating_sub(mem.ullAvailPhys);
            return (used, mem.ullTotalPhys);
        }
        (4 * 1024 * 1024 * 1024, 16 * 1024 * 1024 * 1024)
    }

    fn sample_uptime() -> String {
        // SAFETY: GetTickCount64 has no invariants.
        let ms = unsafe { GetTickCount64() };
        let secs = ms / 1000;
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3600;
        let mins = (secs % 3600) / 60;
        if days > 0 {
            format!("{days}d {hours}h {mins}m")
        } else {
            format!("{hours}h {mins}m")
        }
    }

    pub fn get_snapshot_sync(&self) -> TelemetrySnapshot {
        let info = self.host_info();
        let cpu = self.sample_cpu_percent();
        let (mem_used, mem_total) = Self::sample_memory();

        let mut c_free = 0u64;
        let mut c_total = 0u64;
        let mut drive_parts = Vec::new();
        if let Ok(disks) = Disks::new_with_refreshed_list() {
            for d in disks.iter() {
                let mount = d.mount_point().to_string_lossy();
                let free = d.available_space();
                let total = d.total_space();
                if total == 0 {
                    continue;
                }
                if mount.to_ascii_uppercase().starts_with("C:") {
                    c_free = free;
                    c_total = total;
                }
                let free_gb = free as f64 / (1024.0 * 1024.0 * 1024.0);
                let total_gb = total as f64 / (1024.0 * 1024.0 * 1024.0);
                drive_parts.push(format!(
                    "{} {:.0}/{:.0} GB free",
                    mount.trim_end_matches('\\'),
                    free_gb,
                    total_gb
                ));
            }
        }

        let adapters = self.network.get_adapters();
        let primary = adapters
            .iter()
            .find(|a| a.status.eq_ignore_ascii_case("Up") && a.default_gateway.is_some())
            .or_else(|| {
                adapters
                    .iter()
                    .find(|a| a.status.eq_ignore_ascii_case("Up"))
            });
        let net_connected = primary.is_some();

        TelemetrySnapshot {
            os_description: info.os_description.clone(),
            os_build: info.os_build.clone(),
            is_elevated: self.elevation.is_elevated(),
            cpu_usage_percent: cpu,
            memory_used_bytes: mem_used,
            memory_total_bytes: mem_total,
            system_drive_free_bytes: c_free,
            system_drive_total_bytes: c_total,
            network_connected: net_connected,
            active_task: "Ready".into(),
            computer_name: Some(info.computer_name.clone()),
            domain_or_workgroup: Some(info.domain_or_workgroup.clone()),
            part_of_domain: info.part_of_domain,
            current_user: Some(info.current_user.clone()),
            user_profile_path: Some(info.user_profile_path.clone()),
            system_uptime: Some(Self::sample_uptime()),
            os_architecture: Some(info.os_arch.clone()),
            cpu_model_name: Some(info.cpu_model.clone()),
            system_manufacturer_model: Some(info.manufacturer_model.clone()),
            gpu_model_name: Some(info.gpu_model.clone()),
            bios_and_serial: Some(info.bios_serial.clone()),
            all_drives_summary: Some(drive_parts.join(" | ")),
            primary_network_adapter: primary.map(|a| a.name.clone()),
            ipv4_address: primary.and_then(|a| a.ip_addresses.first().cloned()),
            default_gateway: primary.and_then(|a| a.default_gateway.clone()),
            dns_servers: primary.map(|a| {
                a.dns_servers
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            }),
            mac_address: primary.map(|a| a.mac_address.clone()),
        }
    }
}

impl SystemTelemetryService for WinTelemetryService {
    fn get_snapshot_async<'a>(
        &'a self,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, TelemetrySnapshot> {
        Box::pin(async move { self.get_snapshot_sync() })
    }
}

fn collect_static_host_info() -> StaticHostInfo {
    let reg = WinRegistryService::new();
    let cv_key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut prod = reg
        .get_string(cv_key, "ProductName")
        .unwrap_or_else(|| "Windows".into());
    let display_ver = reg.get_string(cv_key, "DisplayVersion").unwrap_or_default();
    let build = reg.get_string(cv_key, "CurrentBuild").unwrap_or_default();
    let ubr = reg.get_u32(cv_key, "UBR").unwrap_or(0);
    if build.parse::<u32>().unwrap_or(0) >= 22000 && prod.contains("Windows 10") {
        prod = prod.replace("Windows 10", "Windows 11");
    }
    let os_desc = if display_ver.is_empty() {
        prod
    } else {
        format!("{prod} {display_ver}")
    };
    let os_build = if build.is_empty() {
        "Unknown".into()
    } else {
        format!("{build}.{ubr}")
    };

    let mut cpu_model = reg
        .get_string(
            r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| "x64 Processor".into())
        .trim()
        .to_string();

    let mut manuf_model = format!(
        "{} {}",
        reg.get_string(
            r"HKLM\HARDWARE\DESCRIPTION\System\BIOS",
            "SystemManufacturer"
        )
        .unwrap_or_default(),
        reg.get_string(
            r"HKLM\HARDWARE\DESCRIPTION\System\BIOS",
            "SystemProductName"
        )
        .unwrap_or_default()
    )
    .trim()
    .to_string();

    let mut domain_or_wg = "WORKGROUP".to_string();
    let mut part_of_domain = false;
    let mut gpu_model = "Standard Display Adapter".to_string();
    let mut bios_serial = "N/A".to_string();

    let wmi = WinWmiService::new();
    if let Ok(Some(row)) = wmi.query_first(
        "SELECT Name, NumberOfCores, NumberOfLogicalProcessors FROM Win32_Processor",
        r"root\cimv2",
    ) && let Some(name) = row.get("Name").and_then(|v| v.as_str())
    {
        let cores = row
            .get("NumberOfCores")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let logical = row
            .get("NumberOfLogicalProcessors")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        cpu_model = if cores > 0 {
            format!("{} ({cores}C/{logical}T)", name.trim())
        } else {
            name.trim().to_string()
        };
    }

    if let Ok(Some(row)) = wmi.query_first(
        "SELECT Manufacturer, Model, Domain, PartOfDomain, Workgroup FROM Win32_ComputerSystem",
        r"root\cimv2",
    ) {
        let m = row
            .get("Manufacturer")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let mdl = row
            .get("Model")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !m.is_empty() || !mdl.is_empty() {
            manuf_model = format!("{m} {mdl}").trim().to_string();
        }
        part_of_domain = row
            .get("PartOfDomain")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if part_of_domain {
            if let Some(d) = row.get("Domain").and_then(|v| v.as_str()) {
                domain_or_wg = format!("Domain: {d}");
            }
        } else if let Some(wg) = row.get("Workgroup").and_then(|v| v.as_str()) {
            domain_or_wg = format!("Workgroup: {wg}");
        }
    }

    if let Ok(Some(row)) = wmi.query_first(
        "SELECT SMBIOSBIOSVersion, SerialNumber FROM Win32_BIOS",
        r"root\cimv2",
    ) {
        let ver = row
            .get("SMBIOSBIOSVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("N/A")
            .trim();
        let sn = row
            .get("SerialNumber")
            .and_then(|v| v.as_str())
            .unwrap_or("N/A")
            .trim();
        bios_serial = format!("BIOS {ver} | S/N: {sn}");
    }

    if let Ok(rows) = wmi.query("SELECT Name FROM Win32_VideoController", r"root\cimv2") {
        let gpus: Vec<String> = rows
            .into_iter()
            .filter_map(|r| {
                r.get("Name")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| !s.is_empty())
            .collect();
        if !gpus.is_empty() {
            gpu_model = gpus.join(" / ");
        }
    }

    let computer_name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "WORKSTATION".into());
    let user_dom = std::env::var("USERDOMAIN").unwrap_or_default();
    let user_name = std::env::var("USERNAME").unwrap_or_else(|_| "Unknown".into());
    let current_user = if user_dom.is_empty() {
        user_name
    } else {
        format!("{user_dom}\\{user_name}")
    };
    let user_profile = std::env::var("USERPROFILE").unwrap_or_default();

    StaticHostInfo {
        os_description: os_desc,
        os_build,
        os_arch: std::env::consts::ARCH.to_ascii_uppercase(),
        computer_name,
        domain_or_workgroup: domain_or_wg,
        part_of_domain,
        current_user,
        user_profile_path: user_profile,
        cpu_model,
        manufacturer_model: manuf_model,
        gpu_model,
        bios_serial,
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}
