use crate::models::{AdapterDnsConfig, AdapterIpConfig, NetworkAdapterInfo};
use crate::{BoxFuture, Result};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub trait NetworkService: Send + Sync {
    fn ping_host<'a>(&'a self, host: &'a str, timeout: Duration) -> BoxFuture<'a, bool>;
    fn test_port<'a>(&'a self, host: &'a str, port: u16, timeout: Duration) -> BoxFuture<'a, bool>;
    fn resolve_srv_records<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Vec<String>>;
    fn get_adapters(&self) -> Vec<NetworkAdapterInfo>;
    fn restart_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn enable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn disable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn release_renew_adapter_dhcp<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn set_adapter_ip<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterIpConfig,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn set_adapter_dns<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterDnsConfig,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn set_adapter_mtu<'a>(
        &'a self,
        adapter_name: &'a str,
        mtu: u32,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>>;
    fn flush_dns<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool>;
    fn reset_winsock<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool>;
    fn reset_tcp_ip<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool>;
    fn release_renew_dhcp<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool>;
    fn download_file<'a>(
        &'a self,
        url: &'a str,
        destination_path: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<()>>;
    fn download_string<'a>(
        &'a self,
        url: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<String>>;
}
