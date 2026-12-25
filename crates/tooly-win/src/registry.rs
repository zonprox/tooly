use tooly_core::traits::{RegistryService, RegistryValue};
use tooly_core::utilities::registry_path::RegistryPathNormalizer;
use tooly_core::{Result, ToolyError};
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_CONFIG, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    HKEY_USERS, KEY_CREATE_SUB_KEY, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, KEY_SET_VALUE,
    KEY_WOW64_64KEY, KEY_WRITE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ,
    REG_OPTION_NON_VOLATILE, REG_QWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
};
use windows::core::{PCWSTR, PWSTR};

struct OwnedHkey(HKEY);

impl Drop for OwnedHkey {
    fn drop(&mut self) {
        // SAFETY: self.0 is a valid handle returned by RegOpenKeyExW/RegCreateKeyExW.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Native 64-bit (`KEY_WOW64_64KEY`) Windows Registry implementation.
pub struct WinRegistryService;

impl WinRegistryService {
    pub fn new() -> Self {
        Self
    }

    fn root_hive(hive_name: &str) -> Result<HKEY> {
        match hive_name {
            "HKEY_LOCAL_MACHINE" => Ok(HKEY_LOCAL_MACHINE),
            "HKEY_CURRENT_USER" => Ok(HKEY_CURRENT_USER),
            "HKEY_CLASSES_ROOT" => Ok(HKEY_CLASSES_ROOT),
            "HKEY_USERS" => Ok(HKEY_USERS),
            "HKEY_CURRENT_CONFIG" => Ok(HKEY_CURRENT_CONFIG),
            other => Err(ToolyError::Registry(format!(
                "Unsupported registry hive '{other}'"
            ))),
        }
    }

    fn open_key(&self, key_path: &str, access: u32) -> Result<OwnedHkey> {
        let (hive_name, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(key_path)?;
        let root = Self::root_hive(&hive_name)?;
        let wide = to_wide(&sub_key);
        let mut hkey = HKEY::default();
        // SAFETY: `wide` is null-terminated UTF-16 and `hkey` receives the opened handle.
        let status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                windows::Win32::System::Registry::REG_SAM_FLAGS(access | KEY_WOW64_64KEY.0),
                &mut hkey,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(OwnedHkey(hkey))
        } else {
            Err(ToolyError::Registry(format!(
                "RegOpenKeyExW('{key_path}') failed with Win32 error {}",
                status.0
            )))
        }
    }

    fn create_or_open_key(&self, key_path: &str, access: u32) -> Result<OwnedHkey> {
        let (hive_name, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(key_path)?;
        let root = Self::root_hive(&hive_name)?;
        let wide = to_wide(&sub_key);
        let mut hkey = HKEY::default();
        // SAFETY: `wide` is null-terminated UTF-16 and `hkey` receives the handle.
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                windows::Win32::System::Registry::REG_SAM_FLAGS(access | KEY_WOW64_64KEY.0),
                None,
                &mut hkey,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(OwnedHkey(hkey))
        } else {
            Err(ToolyError::Registry(format!(
                "RegCreateKeyExW('{key_path}') failed with Win32 error {}",
                status.0
            )))
        }
    }
}

impl Default for WinRegistryService {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryService for WinRegistryService {
    fn key_exists(&self, key_path: &str) -> bool {
        self.open_key(key_path, KEY_QUERY_VALUE.0).is_ok()
    }

    fn value_exists(&self, key_path: &str, value_name: &str) -> bool {
        self.get_value(key_path, value_name).is_some()
    }

    fn get_value(&self, key_path: &str, value_name: &str) -> Option<RegistryValue> {
        let key = self.open_key(key_path, KEY_QUERY_VALUE.0).ok()?;
        let wide_name = to_wide(value_name);
        let mut val_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;

        // SAFETY: First call queries byte length and value type.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut val_type),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            return None;
        }

        let mut buf = vec![0u8; size as usize];
        // SAFETY: `buf` is allocated to exact `size` returned by first call.
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                PCWSTR(wide_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(size as usize);

        match val_type {
            REG_SZ => Some(RegistryValue::String(decode_utf16_bytes(&buf))),
            REG_EXPAND_SZ => Some(RegistryValue::ExpandString(decode_utf16_bytes(&buf))),
            REG_MULTI_SZ => {
                let raw = decode_utf16_raw(&buf);
                let items = raw
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
                Some(RegistryValue::MultiString(items))
            }
            REG_DWORD if buf.len() >= 4 => Some(RegistryValue::DWord(u32::from_le_bytes([
                buf[0], buf[1], buf[2], buf[3],
            ]))),
            REG_QWORD if buf.len() >= 8 => Some(RegistryValue::QWord(u64::from_le_bytes([
                buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7],
            ]))),
            _ => Some(RegistryValue::Binary(buf)),
        }
    }

    fn set_value(&self, key_path: &str, value_name: &str, value: &RegistryValue) -> Result<()> {
        let key = self.create_or_open_key(key_path, KEY_SET_VALUE.0 | KEY_CREATE_SUB_KEY.0)?;
        let wide_name = to_wide(value_name);

        let (reg_type, data): (REG_VALUE_TYPE, Vec<u8>) = match value {
            RegistryValue::String(s) => (REG_SZ, encode_utf16_bytes(s)),
            RegistryValue::ExpandString(s) => (REG_EXPAND_SZ, encode_utf16_bytes(s)),
            RegistryValue::MultiString(items) => {
                let mut bytes = Vec::new();
                for item in items {
                    for u in item.encode_utf16().chain(std::iter::once(0u16)) {
                        bytes.extend_from_slice(&u.to_le_bytes());
                    }
                }
                bytes.extend_from_slice(&0u16.to_le_bytes());
                (REG_MULTI_SZ, bytes)
            }
            RegistryValue::DWord(v) => (REG_DWORD, v.to_le_bytes().to_vec()),
            RegistryValue::QWord(v) => (REG_QWORD, v.to_le_bytes().to_vec()),
            RegistryValue::Binary(b) => (REG_BINARY, b.clone()),
        };

        // SAFETY: `wide_name` is null-terminated and `data` slice stays alive during call.
        let status = unsafe {
            RegSetValueExW(
                key.0,
                PCWSTR(wide_name.as_ptr()),
                Some(0),
                reg_type,
                Some(&data),
            )
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(ToolyError::Registry(format!(
                "RegSetValueExW('{key_path}', '{value_name}') failed with Win32 error {}",
                status.0
            )))
        }
    }

    fn delete_value(&self, key_path: &str, value_name: &str) -> Result<()> {
        let key = self.open_key(key_path, KEY_SET_VALUE.0)?;
        let wide_name = to_wide(value_name);
        // SAFETY: `wide_name` is null-terminated UTF-16.
        let status = unsafe { RegDeleteValueW(key.0, PCWSTR(wide_name.as_ptr())) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(ToolyError::Registry(format!(
                "RegDeleteValueW('{key_path}', '{value_name}') failed with Win32 error {}",
                status.0
            )))
        }
    }

    fn create_key(&self, key_path: &str) -> Result<()> {
        let _ = self.create_or_open_key(key_path, KEY_WRITE.0)?;
        Ok(())
    }

    fn delete_key(&self, key_path: &str, recursive: bool) -> Result<()> {
        let (hive_name, sub_key) = RegistryPathNormalizer::split_hive_and_subkey(key_path)?;
        if sub_key.is_empty() {
            return Err(ToolyError::Registry(
                "Refusing to delete a registry root hive.".into(),
            ));
        }
        let root = Self::root_hive(&hive_name)?;
        let wide_sub = to_wide(&sub_key);

        if recursive {
            // SAFETY: Deletes subkey tree under 64-bit view after deleting child tree.
            let status = unsafe { RegDeleteTreeW(root, PCWSTR(wide_sub.as_ptr())) };
            if status != ERROR_SUCCESS {
                return Err(ToolyError::Registry(format!(
                    "RegDeleteTreeW('{key_path}') failed with Win32 error {}",
                    status.0
                )));
            }
            // SAFETY: Ensures target key itself is removed in 64-bit view.
            let _ = unsafe {
                RegDeleteKeyExW(root, PCWSTR(wide_sub.as_ptr()), KEY_WOW64_64KEY.0, Some(0))
            };
            Ok(())
        } else {
            // SAFETY: Deletes empty subkey in 64-bit view.
            let status = unsafe {
                RegDeleteKeyExW(root, PCWSTR(wide_sub.as_ptr()), KEY_WOW64_64KEY.0, Some(0))
            };
            if status == ERROR_SUCCESS {
                Ok(())
            } else {
                Err(ToolyError::Registry(format!(
                    "RegDeleteKeyExW('{key_path}') failed with Win32 error {}",
                    status.0
                )))
            }
        }
    }

    fn sub_key_names(&self, key_path: &str) -> Vec<String> {
        let Ok(key) = self.open_key(key_path, KEY_ENUMERATE_SUB_KEYS.0) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        let mut idx = 0u32;
        let mut buf = vec![0u16; 512];
        loop {
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` UTF-16 code units.
            let status = unsafe {
                RegEnumKeyExW(
                    key.0,
                    idx,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status == ERROR_SUCCESS {
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            idx += 1;
        }
        names
    }

    fn value_names(&self, key_path: &str) -> Vec<String> {
        let Ok(key) = self.open_key(key_path, KEY_QUERY_VALUE.0) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        let mut idx = 0u32;
        let mut buf = vec![0u16; 1024];
        loop {
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` UTF-16 code units.
            let status = unsafe {
                RegEnumValueW(
                    key.0,
                    idx,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status == ERROR_SUCCESS {
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
            }
            idx += 1;
        }
        names
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0u16)).collect()
}

fn encode_utf16_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for u in s.encode_utf16().chain(std::iter::once(0u16)) {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn decode_utf16_raw(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

fn decode_utf16_bytes(bytes: &[u8]) -> String {
    decode_utf16_raw(bytes).trim_end_matches('\0').to_string()
}
