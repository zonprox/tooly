use std::ffi::c_void;
use std::fs;
use std::path::Path;
use tooly_core::models::{CertExportFormat, CertStoreLocation, CertificateBackupResult};
use tooly_core::traits::CertificateService;
use tooly_core::{Result, ToolyError};
use windows::Win32::Security::Cryptography::{
    CERT_OPEN_STORE_FLAGS, CERT_STORE_PROV_SYSTEM_W, CERT_SYSTEM_STORE_CURRENT_USER_ID,
    CERT_SYSTEM_STORE_LOCAL_MACHINE_ID, CERT_SYSTEM_STORE_LOCATION_SHIFT, CRYPT_INTEGER_BLOB,
    CertCloseStore, CertEnumCertificatesInStore, CertFreeCertificateContext, CertOpenStore,
    EXPORT_PRIVATE_KEYS, HCERTSTORE, PFXExportCertStoreEx,
};
use windows::core::PCWSTR;
use zeroize::Zeroizing;

struct OwnedCertStore(HCERTSTORE);

impl Drop for OwnedCertStore {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid HCERTSTORE opened by CertOpenStore.
            unsafe {
                let _ = CertCloseStore(Some(self.0), 0);
            }
        }
    }
}

/// Native Win32 Crypt32 certificate store exporter supporting both `CurrentUser` & `LocalMachine`
/// and both `.pfx` (encrypted PKCS#12) & `.cer` (public PEM/DER) formats.
pub struct WinCertificateStore;

impl Default for WinCertificateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WinCertificateStore {
    pub fn new() -> Self {
        Self
    }
}

impl CertificateService for WinCertificateStore {
    fn export_certificates(
        &self,
        store_name: &str,
        location: CertStoreLocation,
        format: CertExportFormat,
        destination_dir: &str,
        password: Option<&Zeroizing<String>>,
    ) -> Result<CertificateBackupResult> {
        let store_clean = if store_name.trim().is_empty() {
            "My"
        } else {
            store_name.trim()
        };
        let loc_flag = match location {
            CertStoreLocation::CurrentUser => {
                CERT_SYSTEM_STORE_CURRENT_USER_ID << CERT_SYSTEM_STORE_LOCATION_SHIFT
            }
            CertStoreLocation::LocalMachine => {
                CERT_SYSTEM_STORE_LOCAL_MACHINE_ID << CERT_SYSTEM_STORE_LOCATION_SHIFT
            }
        };

        let wide_store: Vec<u16> = store_clean
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Opens read-only system certificate store.
        let store = unsafe {
            let h = CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                windows::Win32::Security::Cryptography::CERT_QUERY_ENCODING_TYPE(0),
                None,
                CERT_OPEN_STORE_FLAGS(loc_flag | 0x0000_8000), // CERT_STORE_READONLY_FLAG
                Some(wide_store.as_ptr() as *const c_void),
            )
            .map_err(|e| ToolyError::Io(format!("CertOpenStore('{store_clean}'): {e}")))?;
            OwnedCertStore(h)
        };

        // Enumerate certificates to count & collect public DER bytes for `.cer`
        let mut cert_ders: Vec<Vec<u8>> = Vec::new();
        // SAFETY: Iterates store certificates; each previous pointer is freed by CertEnumCertificatesInStore.
        unsafe {
            let mut prev = std::ptr::null();
            loop {
                let ctx = CertEnumCertificatesInStore(store.0, Some(prev));
                if ctx.is_null() {
                    break;
                }
                let encoded =
                    std::slice::from_raw_parts((*ctx).pbCertEncoded, (*ctx).cbCertEncoded as usize);
                cert_ders.push(encoded.to_vec());
                prev = ctx;
            }
            if !prev.is_null() {
                let _ = CertFreeCertificateContext(Some(prev));
            }
        }

        let count = cert_ders.len();
        if count == 0 {
            return Ok(CertificateBackupResult {
                store_name: store_clean.to_string(),
                location,
                format,
                exported_count: 0,
                export_path: None,
                success: true,
                message: format!(
                    "No certificates found in {}\\{store_clean}; skipped empty file export.",
                    location.as_str()
                ),
            });
        }

        fs::create_dir_all(destination_dir)?;
        let ext = match format {
            CertExportFormat::Pfx => "pfx",
            CertExportFormat::Cer => "cer",
        };
        let out_path = Path::new(destination_dir).join(format!(
            "{}_{store_clean}_Certificates.{ext}",
            location.as_str()
        ));
        let out_str = out_path.to_string_lossy().into_owned();

        match format {
            CertExportFormat::Cer => {
                if count == 1 {
                    fs::write(&out_path, &cert_ders[0])?;
                } else {
                    let mut pem = String::new();
                    for der in &cert_ders {
                        pem.push_str("-----BEGIN CERTIFICATE-----\r\n");
                        pem.push_str(&encode_base64_lines(der));
                        pem.push_str("-----END CERTIFICATE-----\r\n");
                    }
                    fs::write(&out_path, pem.as_bytes())?;
                }
            }
            CertExportFormat::Pfx => {
                let wide_pass: Zeroizing<Vec<u16>> = Zeroizing::new(
                    password
                        .map(|p| p.as_str())
                        .unwrap_or("")
                        .encode_utf16()
                        .chain(std::iter::once(0))
                        .collect(),
                );
                // SAFETY: Two-call PFXExportCertStoreEx querying required buffer size then exporting.
                let pfx_bytes = unsafe {
                    let mut blob = CRYPT_INTEGER_BLOB::default();
                    PFXExportCertStoreEx(
                        store.0,
                        &mut blob,
                        PCWSTR(wide_pass.as_ptr()),
                        std::ptr::null(),
                        EXPORT_PRIVATE_KEYS,
                    )
                    .map_err(|e| ToolyError::Io(format!("PFXExportCertStoreEx(size): {e}")))?;

                    let mut data = vec![0u8; blob.cbData as usize];
                    blob.pbData = data.as_mut_ptr();
                    PFXExportCertStoreEx(
                        store.0,
                        &mut blob,
                        PCWSTR(wide_pass.as_ptr()),
                        std::ptr::null(),
                        EXPORT_PRIVATE_KEYS,
                    )
                    .map_err(|e| ToolyError::Io(format!("PFXExportCertStoreEx(export): {e}")))?;
                    data.truncate(blob.cbData as usize);
                    data
                };
                fs::write(&out_path, &pfx_bytes)?;
            }
        }

        Ok(CertificateBackupResult {
            store_name: store_clean.to_string(),
            location,
            format,
            exported_count: count,
            export_path: Some(out_str.clone()),
            success: true,
            message: format!(
                "Exported {count} certificate(s) from {}\\{store_clean} to '{out_str}'.",
                location.as_str()
            ),
        })
    }
}

fn encode_base64_lines(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut b64 = String::with_capacity((input.len() / 3 + 1) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        b64.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        b64.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            b64.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            b64.push('=');
        }
        if chunk.len() > 2 {
            b64.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            b64.push('=');
        }
    }
    let mut wrapped = String::with_capacity(b64.len() + b64.len() / 64 * 2 + 2);
    for line in b64.as_bytes().chunks(64) {
        wrapped.push_str(std::str::from_utf8(line).unwrap_or(""));
        wrapped.push_str("\r\n");
    }
    wrapped
}
