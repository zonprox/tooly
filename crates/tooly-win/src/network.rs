use crate::process::WinProcessRunner;
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;
use tooly_core::models::{AdapterDnsConfig, AdapterIpConfig, NetworkAdapterInfo};
use tooly_core::traits::{NetworkService, ProcessRunner};
use tooly_core::{BoxFuture, Result, ToolyError};
use windows::Win32::Foundation::ERROR_BUFFER_OVERFLOW;
use windows::Win32::NetworkManagement::Dns::{
    DNS_QUERY_STANDARD, DNS_RECORDW, DNS_TYPE_SRV, DnsFree, DnsFreeRecordList, DnsQuery_W,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_INCLUDE_PREFIX, GetAdaptersAddresses, ICMP_ECHO_REPLY,
    IP_ADAPTER_ADDRESSES_LH, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
};
use windows::Win32::Networking::WinSock::{
    AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6,
};
use windows::core::PCWSTR;

const STD_TIMEOUT: Duration = Duration::from_secs(60);

const HIDDEN_ADAPTER_PATTERNS: &[&str] = &[
    "wi-fi direct virtual",
    "hosted network virtual",
    "software loopback",
    "kernel debug",
    "wan miniport",
    "teredo",
    "isatap",
    "6to4",
    "npcap loopback",
    "filter",
    "packet scheduler",
    "wfp",
    "lightweight",
];

/// Native Windows network layer combining Win32 ICMP (`IcmpSendEcho`), DNS SRV (`DnsQuery_W`),
/// `GetAdaptersAddresses`, full per-adapter controls, and streaming `reqwest` downloads.
pub struct WinNetworkService {
    runner: Arc<WinProcessRunner>,
    http_text: reqwest::Client,
    http_download: reqwest::Client,
}

impl Default for WinNetworkService {
    fn default() -> Self {
        Self::new(Arc::new(WinProcessRunner::new()))
    }
}

impl WinNetworkService {
    pub fn new(runner: Arc<WinProcessRunner>) -> Self {
        let http_text = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(60))
            .user_agent(concat!(
                "Tooly/",
                env!("CARGO_PKG_VERSION"),
                " (Windows NT 10.0; Win64; x64)"
            ))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        // Streaming installer downloads use connect + per-chunk read timeouts instead of a
        // short total request timeout so large binaries (100+ MB) do not fail mid-transfer.
        let http_download = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(30))
            .read_timeout(Duration::from_secs(60))
            .user_agent(concat!(
                "Tooly/",
                env!("CARGO_PKG_VERSION"),
                " (Windows NT 10.0; Win64; x64)"
            ))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            runner,
            http_text,
            http_download,
        }
    }
}

impl NetworkService for WinNetworkService {
    fn ping_host<'a>(&'a self, host: &'a str, timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let trimmed = host.trim().to_string();
            if trimmed.is_empty() {
                return false;
            }
            let ipv4 = if let Ok(ip) = trimmed.parse::<Ipv4Addr>() {
                Some(ip)
            } else {
                tokio::net::lookup_host((trimmed.as_str(), 0))
                    .await
                    .ok()
                    .and_then(|addrs| {
                        addrs.into_iter().find_map(|sa| match sa.ip() {
                            IpAddr::V4(v4) => Some(v4),
                            _ => None,
                        })
                    })
            };

            let Some(dest_ip) = ipv4 else {
                return false;
            };
            let timeout_ms = u32::try_from(timeout.as_millis()).unwrap_or(2000).max(100);
            tokio::task::spawn_blocking(move || send_icmp_echo_v4(dest_ip, timeout_ms))
                .await
                .unwrap_or(false)
        })
    }

    fn test_port<'a>(&'a self, host: &'a str, port: u16, timeout: Duration) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let trimmed = host.trim();
            if trimmed.is_empty() || port == 0 {
                return false;
            }
            matches!(
                tokio::time::timeout(timeout, TcpStream::connect((trimmed, port))).await,
                Ok(Ok(_))
            )
        })
    }

    fn resolve_srv_records<'a>(&'a self, query: &'a str) -> BoxFuture<'a, Vec<String>> {
        Box::pin(async move {
            let q = query.trim().to_string();
            if q.is_empty() {
                return Vec::new();
            }
            tokio::task::spawn_blocking(move || query_dns_srv(&q))
                .await
                .unwrap_or_default()
        })
    }

    fn get_adapters(&self) -> Vec<NetworkAdapterInfo> {
        enumerate_adapters_native()
    }

    fn restart_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let d = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!("interface set interface \"{adapter_name}\" disable"),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            let e = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!("interface set interface \"{adapter_name}\" enable"),
                    None,
                    STD_TIMEOUT,
                    ct,
                )
                .await?;
            Ok(d.exit_code == 0 && e.exit_code == 0)
        })
    }

    fn enable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let res = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!("interface set interface \"{adapter_name}\" enable"),
                    None,
                    STD_TIMEOUT,
                    ct,
                )
                .await?;
            Ok(res.exit_code == 0)
        })
    }

    fn disable_adapter<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let res = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!("interface set interface \"{adapter_name}\" disable"),
                    None,
                    STD_TIMEOUT,
                    ct,
                )
                .await?;
            Ok(res.exit_code == 0)
        })
    }

    fn release_renew_adapter_dhcp<'a>(
        &'a self,
        adapter_name: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let _ = self
                .runner
                .run_async(
                    "ipconfig.exe",
                    &format!("/release \"{adapter_name}\""),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            let r = self
                .runner
                .run_async(
                    "ipconfig.exe",
                    &format!("/renew \"{adapter_name}\""),
                    None,
                    STD_TIMEOUT,
                    ct,
                )
                .await?;
            Ok(r.exit_code == 0)
        })
    }

    fn set_adapter_ip<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterIpConfig,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let args = if config.use_dhcp {
                format!("interface ipv4 set address \"{adapter_name}\" dhcp")
            } else {
                let ip = config.ip_address.as_deref().unwrap_or("");
                let mask = config.subnet_mask.as_deref().unwrap_or("");
                if let Some(gw) = config
                    .default_gateway
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    format!("interface ipv4 set address \"{adapter_name}\" static {ip} {mask} {gw}")
                } else {
                    format!("interface ipv4 set address \"{adapter_name}\" static {ip} {mask}")
                }
            };
            let r = self
                .runner
                .run_async("netsh.exe", &args, None, STD_TIMEOUT, ct)
                .await?;
            Ok(r.exit_code == 0)
        })
    }

    fn set_adapter_dns<'a>(
        &'a self,
        adapter_name: &'a str,
        config: &'a AdapterDnsConfig,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            if config.use_dhcp {
                let r = self
                    .runner
                    .run_async(
                        "netsh.exe",
                        &format!("interface ipv4 set dnsservers \"{adapter_name}\" dhcp"),
                        None,
                        STD_TIMEOUT,
                        ct,
                    )
                    .await?;
                return Ok(r.exit_code == 0);
            }

            let primary = config.preferred_dns.as_deref().unwrap_or("");
            let r1 = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!(
                        "interface ipv4 set dnsservers \"{adapter_name}\" static {primary} primary"
                    ),
                    None,
                    STD_TIMEOUT,
                    ct.clone(),
                )
                .await?;
            if let Some(alt) = config
                .alternate_dns
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let _ = self
                    .runner
                    .run_async(
                        "netsh.exe",
                        &format!("interface ipv4 add dnsservers \"{adapter_name}\" {alt} index=2"),
                        None,
                        STD_TIMEOUT,
                        ct,
                    )
                    .await;
            }
            Ok(r1.exit_code == 0)
        })
    }

    fn set_adapter_mtu<'a>(
        &'a self,
        adapter_name: &'a str,
        mtu: u32,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let r = self
                .runner
                .run_async(
                    "netsh.exe",
                    &format!(
                        "interface ipv4 set subinterface \"{adapter_name}\" mtu={mtu} store=persistent"
                    ),
                    None,
                    STD_TIMEOUT,
                    ct,
                )
                .await?;
            Ok(r.exit_code == 0)
        })
    }

    fn flush_dns<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.runner
                .run_async("ipconfig.exe", "/flushdns", None, STD_TIMEOUT, ct)
                .await
                .map(|r| r.exit_code == 0)
                .unwrap_or(false)
        })
    }

    fn reset_winsock<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.runner
                .run_async("netsh.exe", "winsock reset", None, STD_TIMEOUT, ct)
                .await
                .map(|r| r.exit_code == 0)
                .unwrap_or(false)
        })
    }

    fn reset_tcp_ip<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            self.runner
                .run_async("netsh.exe", "int ip reset", None, STD_TIMEOUT, ct)
                .await
                .map(|r| r.exit_code == 0)
                .unwrap_or(false)
        })
    }

    fn release_renew_dhcp<'a>(&'a self, ct: CancellationToken) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let _ = self
                .runner
                .run_async("ipconfig.exe", "/release", None, STD_TIMEOUT, ct.clone())
                .await;
            self.runner
                .run_async("ipconfig.exe", "/renew", None, STD_TIMEOUT, ct)
                .await
                .map(|r| r.exit_code == 0)
                .unwrap_or(false)
        })
    }

    fn download_file<'a>(
        &'a self,
        url: &'a str,
        destination_path: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(parent) = Path::new(destination_path).parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let mut resp = tokio::select! {
                _ = ct.cancelled() => return Err(ToolyError::Cancelled),
                r = self.http_download.get(url).send() => r.map_err(|e| ToolyError::Network(e.to_string()))?,
            };
            if !resp.status().is_success() {
                return Err(ToolyError::Network(format!(
                    "HTTP {} downloading '{url}'",
                    resp.status()
                )));
            }

            let expects_binary = matches!(
                Path::new(destination_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .as_deref(),
                Some("exe" | "msi" | "zip")
            );
            if expects_binary
                && resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|ct_hdr| ct_hdr.to_ascii_lowercase().contains("text/html"))
            {
                return Err(ToolyError::Network(format!(
                    "Server returned HTML content instead of an installer/archive for '{url}'"
                )));
            }

            let mut file = tokio::fs::File::create(destination_path).await?;
            let mut checked_header = false;
            while let Some(chunk) = tokio::select! {
                _ = ct.cancelled() => return Err(ToolyError::Cancelled),
                c = resp.chunk() => c.map_err(|e| ToolyError::Network(e.to_string()))?,
            } {
                if !checked_header && !chunk.is_empty() {
                    checked_header = true;
                    if expects_binary && looks_like_html_bytes(&chunk) {
                        drop(file);
                        let _ = tokio::fs::remove_file(destination_path).await;
                        return Err(ToolyError::Network(format!(
                            "Downloaded payload from '{url}' is an HTML document instead of an installer/archive"
                        )));
                    }
                }
                file.write_all(&chunk).await?;
            }
            file.flush().await?;
            Ok(())
        })
    }

    fn download_string<'a>(
        &'a self,
        url: &'a str,
        ct: CancellationToken,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let resp = tokio::select! {
                _ = ct.cancelled() => return Err(ToolyError::Cancelled),
                r = self.http_text.get(url).send() => r.map_err(|e| ToolyError::Network(e.to_string()))?,
            };
            if !resp.status().is_success() {
                return Err(ToolyError::Network(format!(
                    "HTTP {} fetching '{url}'",
                    resp.status()
                )));
            }
            let text = tokio::select! {
                _ = ct.cancelled() => return Err(ToolyError::Cancelled),
                t = resp.text() => t.map_err(|e| ToolyError::Network(e.to_string()))?,
            };
            Ok(text)
        })
    }
}

fn looks_like_html_bytes(bytes: &[u8]) -> bool {
    let prefix = std::str::from_utf8(&bytes[..bytes.len().min(512)]).unwrap_or("");
    let trimmed = prefix.trim_start_matches(['\u{FEFF}', ' ', '\t', '\r', '\n']);
    let low = trimmed.to_ascii_lowercase();
    low.starts_with("<!doctype html") || low.starts_with("<html") || low.starts_with("<head")
}

fn send_icmp_echo_v4(ip: Ipv4Addr, timeout_ms: u32) -> bool {
    // SAFETY: Win32 IcmpCreateFile / IcmpSendEcho / IcmpCloseHandle with stack reply buffer.
    unsafe {
        let Ok(handle) = IcmpCreateFile() else {
            return false;
        };
        let payload = *b"tooly-ping-echo!";
        let mut reply_buf = vec![0u8; std::mem::size_of::<ICMP_ECHO_REPLY>() + payload.len() + 16];
        let dest = u32::from_ne_bytes(ip.octets());
        let count = IcmpSendEcho(
            handle,
            dest,
            payload.as_ptr() as *const c_void,
            payload.len() as u16,
            None,
            reply_buf.as_mut_ptr() as *mut c_void,
            reply_buf.len() as u32,
            timeout_ms,
        );
        let _ = IcmpCloseHandle(handle);
        if count > 0 {
            let reply = &*(reply_buf.as_ptr() as *const ICMP_ECHO_REPLY);
            reply.Status == 0
        } else {
            false
        }
    }
}

fn query_dns_srv(query: &str) -> Vec<String> {
    let wide: Vec<u16> = query.encode_utf16().chain(std::iter::once(0)).collect();
    let mut results = Vec::new();
    // SAFETY: Standard DnsQuery_W + DnsFree(DnsFreeRecordList).
    unsafe {
        let mut ptr: *mut DNS_RECORDW = std::ptr::null_mut();
        let status = DnsQuery_W(
            PCWSTR(wide.as_ptr()),
            DNS_TYPE_SRV,
            DNS_QUERY_STANDARD,
            None,
            (&raw mut ptr).cast(),
            None,
        );
        if status.0 == 0 && !ptr.is_null() {
            let mut curr = ptr;
            while !curr.is_null() {
                if (*curr).wType == DNS_TYPE_SRV.0 {
                    let target_ptr = (*curr).Data.SRV.pNameTarget;
                    if !target_ptr.is_null()
                        && let Ok(host) = target_ptr.to_string()
                        && !host.trim().is_empty()
                    {
                        results.push(host);
                    }
                }
                curr = (*curr).pNext;
            }
            DnsFree(Some(ptr as *const c_void), DnsFreeRecordList);
        }
    }
    results
}

fn enumerate_adapters_native() -> Vec<NetworkAdapterInfo> {
    let mut adapters = Vec::new();
    let flags = GAA_FLAG_INCLUDE_PREFIX | GAA_FLAG_INCLUDE_GATEWAYS;
    let mut buf_len = 32_768u32;

    // SAFETY: Two-call GetAdaptersAddresses with owned Vec<u8> buffer.
    unsafe {
        let mut buf = vec![0u8; buf_len as usize];
        let mut ret = GetAdaptersAddresses(
            AF_UNSPEC.0 as u32,
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut buf_len,
        );
        if ret == ERROR_BUFFER_OVERFLOW.0 {
            buf.resize(buf_len as usize, 0);
            ret = GetAdaptersAddresses(
                AF_UNSPEC.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            );
        }
        if ret != 0 {
            return adapters;
        }

        let mut curr = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !curr.is_null() {
            let a = &*curr;
            // Skip Loopback (24), Tunnel (131), and NotPresent (6)
            if a.IfType == 24 || a.IfType == 131 || a.OperStatus.0 == 6 {
                curr = a.Next;
                continue;
            }

            let name = a.FriendlyName.to_string().unwrap_or_default();
            let desc = a.Description.to_string().unwrap_or_default();
            let id = a.AdapterName.to_string().unwrap_or_else(|_| name.clone());

            if is_hidden_adapter(&name, &desc) {
                curr = a.Next;
                continue;
            }

            let status = match a.OperStatus.0 {
                1 => "Up",
                2 => "Down",
                5 => "Dormant",
                _ => "Unknown",
            }
            .to_string();

            let mac = if a.PhysicalAddressLength > 0 {
                a.PhysicalAddress[..(a.PhysicalAddressLength as usize).min(8)]
                    .iter()
                    .map(|b| format!("{b:02X}"))
                    .collect::<Vec<_>>()
                    .join(":")
            } else {
                String::new()
            };

            let mut v4_ips = Vec::new();
            let mut v6_ips = Vec::new();
            let mut subnet_mask = None;
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                if let Some(ip) = extract_ip((*u).Address.lpSockaddr) {
                    match ip {
                        IpAddr::V4(v4) => {
                            if subnet_mask.is_none() {
                                subnet_mask = Some(prefix_len_to_mask((*u).OnLinkPrefixLength));
                            }
                            v4_ips.push(v4.to_string());
                        }
                        IpAddr::V6(v6) => v6_ips.push(v6.to_string()),
                    }
                }
                u = (*u).Next;
            }
            let mut ips = v4_ips;
            ips.extend(v6_ips);

            let mut gateway = None;
            let mut gw = a.FirstGatewayAddress;
            while !gw.is_null() {
                if let Some(IpAddr::V4(v4)) = extract_ip((*gw).Address.lpSockaddr)
                    && !v4.is_unspecified()
                {
                    gateway = Some(v4.to_string());
                    break;
                }
                gw = (*gw).Next;
            }

            let mut dns_servers = Vec::new();
            let mut d = a.FirstDnsServerAddress;
            while !d.is_null() {
                if let Some(IpAddr::V4(v4)) = extract_ip((*d).Address.lpSockaddr) {
                    dns_servers.push(v4.to_string());
                }
                d = (*d).Next;
            }

            let dhcp_enabled = (a.Anonymous2.Flags & 0x0004) != 0; // IP_ADAPTER_DHCP_ENABLED
            let mtu = if a.Mtu > 0 { Some(a.Mtu) } else { None };
            let speed = a.TransmitLinkSpeed.min(u64::MAX / 2);

            adapters.push(NetworkAdapterInfo {
                id,
                name,
                description: desc,
                mac_address: mac,
                status,
                ip_addresses: ips,
                dhcp_enabled,
                subnet_mask,
                default_gateway: gateway,
                dns_servers,
                mtu,
                speed_bps: speed,
                is_physical: !a.PhysicalAddress.is_empty(),
            });
            curr = a.Next;
        }
    }

    // Remove filter sub-entries whose name starts with `{other.name}-`
    let names: Vec<String> = adapters.iter().map(|a| a.name.clone()).collect();
    adapters.retain(|a| {
        !names.iter().any(|other| {
            other.len() < a.name.len()
                && a.name
                    .to_ascii_lowercase()
                    .starts_with(&format!("{}-", other.to_ascii_lowercase()))
        })
    });

    adapters.sort_by(|a, b| {
        let a_up = a.status.eq_ignore_ascii_case("Up");
        let b_up = b.status.eq_ignore_ascii_case("Up");
        b_up.cmp(&a_up).then_with(|| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        })
    });
    adapters
}

fn is_hidden_adapter(name: &str, desc: &str) -> bool {
    let n_low = name.to_ascii_lowercase();
    let d_low = desc.to_ascii_lowercase();
    if n_low.starts_with("local area connection*") || n_low.contains("loopback") {
        return true;
    }
    HIDDEN_ADAPTER_PATTERNS
        .iter()
        .any(|pat| d_low.contains(pat))
}

unsafe fn extract_ip(
    sockaddr: *const windows::Win32::Networking::WinSock::SOCKADDR,
) -> Option<IpAddr> {
    if sockaddr.is_null() {
        return None;
    }
    // SAFETY: Caller passes non-null Windows SOCKADDR from IP Helper API.
    let family = unsafe { (*sockaddr).sa_family };
    if family == AF_INET {
        let sin = unsafe { &*(sockaddr as *const SOCKADDR_IN) };
        let octets = unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes();
        Some(IpAddr::V4(Ipv4Addr::from(octets)))
    } else if family == AF_INET6 {
        let sin6 = unsafe { &*(sockaddr as *const SOCKADDR_IN6) };
        let octets = unsafe { sin6.sin6_addr.u.Byte };
        Some(IpAddr::V6(Ipv6Addr::from(octets)))
    } else {
        None
    }
}

fn prefix_len_to_mask(prefix: u8) -> String {
    let mask = if prefix == 0 {
        0u32
    } else if prefix >= 32 {
        u32::MAX
    } else {
        u32::MAX << (32 - prefix)
    };
    Ipv4Addr::from(mask).to_string()
}
