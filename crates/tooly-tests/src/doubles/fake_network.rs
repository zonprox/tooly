use parking_lot::RwLock;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{AdapterDnsConfig, AdapterIpConfig, NetworkAdapterInfo};
use tooly_core::traits::{FileSystemService, NetworkService};
use tooly_core::{BoxFuture, Result, ToolyError};

pub struct FakeNetwork {
    fs: Option<Arc<dyn FileSystemService>>,
    state: RwLock<FakeNetworkState>,
}

#[derive(Default)]
struct FakeNetworkState {
    reachable_hosts: HashSet<String>,
    open_ports: HashSet<(String, u16)>,
    srv_records: HashMap<String, Vec<String>>,
    adapters: Vec<NetworkAdapterInfo>,
    downloads: HashMap<String, Vec<u8>>,
    calls: Vec<String>,
    default_ping_ok: bool,
}

impl Default for FakeNetwork {
    fn default() -> Self {
        Self::new(None)
    }
}

impl FakeNetwork {
    pub fn new(fs: Option<Arc<dyn FileSystemService>>) -> Self {
        Self {
            fs,
            state: RwLock::new(FakeNetworkState {
                default_ping_ok: true,
                ..Default::default()
            }),
        }
    }

    pub fn set_default_ping_ok(&self, val: bool) {
        self.state.write().default_ping_ok = val;
    }

    pub fn set_host_reachable(&self, host: &str) {
        self.state
            .write()
            .reachable_hosts
            .insert(host.to_ascii_lowercase());
    }

    pub fn set_port_open(&self, host: &str, port: u16) {
        self.state
            .write()
            .open_ports
            .insert((host.to_ascii_lowercase(), port));
    }

    pub fn set_srv_records(&self, query: &str, targets: Vec<String>) {
        self.state
            .write()
            .srv_records
            .insert(query.to_ascii_lowercase(), targets);
    }

    pub fn set_adapters(&self, adapters: Vec<NetworkAdapterInfo>) {
        self.state.write().adapters = adapters;
    }

    pub fn set_download_payload(&self, url: &str, bytes: Vec<u8>) {
        self.state.write().downloads.insert(url.to_string(), bytes);
    }

    pub fn calls(&self) -> Vec<String> {
        self.state.read().calls.clone()
    }
}

impl NetworkService for FakeNetwork {
    fn ping_host<'a>(&'a self, host: &'a str, _timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let guard = self.state.read();
            guard.reachable_hosts.contains(&host.to_ascii_lowercase()) || guard.default_ping_ok
        })
    }

    fn test_port<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        _timeout: Duration,
    ) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.state
                .read()
                .open_ports
                .contains(&(host.to_ascii_lowercase(), port))
        })
    }

    fn resolve_srv_records<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            self.state
                .read()
                .srv_records
                .get(&query.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default()
        })
    }

    fn get_adapters(&self) -> Vec<NetworkAdapterInfo> {
        self.state.read().adapters.clone()
    }

    fn restart_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("restart_adapter:{adapter_name}"));
            Ok(true)
        })
    }

    fn enable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("enable_adapter:{adapter_name}"));
            Ok(true)
        })
    }

    fn disable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("disable_adapter:{adapter_name}"));
            Ok(true)
        })
    }

    fn release_renew_adapter_dhcp<'a>(
        &'a self,
        adapter_name: &'a str,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("dhcp_adapter:{adapter_name}"));
            Ok(true)
        })
    }

    fn set_adapter_ip<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterIpConfig,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("set_ip:{adapter_name}:dhcp={}", config.use_dhcp));
            Ok(true)
        })
    }

    fn set_adapter_dns<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterDnsConfig,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("set_dns:{adapter_name}:dhcp={}", config.use_dhcp));
            Ok(true)
        })
    }

    fn set_adapter_mtu<'a>(
        &'a self,
        adapter_name: &'a str,
        mtu: u32,
        _ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.state
                .write()
                .calls
                .push(format!("set_mtu:{adapter_name}:{mtu}"));
            Ok(true)
        })
    }

    fn flush_dns<'a>(&'a self, _ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.state.write().calls.push("flush_dns".into());
            true
        })
    }

    fn reset_winsock<'a>(&'a self, _ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.state.write().calls.push("reset_winsock".into());
            true
        })
    }

    fn reset_tcp_ip<'a>(&'a self, _ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.state.write().calls.push("reset_tcp_ip".into());
            true
        })
    }

    fn release_renew_dhcp<'a>(&'a self, _ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.state.write().calls.push("release_renew_dhcp".into());
            true
        })
    }

    fn download_file<'a>(
        &'a self,
        url: &'a str,
        destination_path: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            let data = self
                .state
                .read()
                .downloads
                .get(url)
                .cloned()
                .unwrap_or_else(|| b"FAKE_BINARY_PAYLOAD".to_vec());
            if let Some(fs) = &self.fs {
                fs.write_bytes(destination_path, &data)?;
            }
            self.state
                .write()
                .calls
                .push(format!("download_file:{url}"));
            Ok(())
        })
    }

    fn download_string<'a>(
        &'a self,
        url: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if ct.is_cancelled() {
                return Err(ToolyError::Cancelled);
            }
            self.state
                .write()
                .calls
                .push(format!("download_string:{url}"));
            let bytes = self
                .state
                .read()
                .downloads
                .get(url)
                .cloned()
                .ok_or_else(|| ToolyError::Network(format!("No fake response for {url}")))?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        })
    }
}
