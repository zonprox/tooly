use std::ffi::c_void;
use tooly_core::traits::{ElevationService, HostIdentityProvider};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::NetworkManagement::NetManagement::{
    LOCALGROUP_MEMBERS_INFO_1, NetApiBufferFree, NetLocalGroupGetMembers,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    AllocateAndInitializeSid, CheckTokenMembership, FreeSid, LookupAccountNameW, LookupAccountSidW,
    PSID, SID_IDENTIFIER_AUTHORITY, SID_NAME_USE,
};
use windows::Win32::System::SystemServices::{
    DOMAIN_ALIAS_RID_ADMINS, SECURITY_BUILTIN_DOMAIN_RID,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

const SECURITY_NT_AUTHORITY_BYTES: [u8; 6] = [0, 0, 0, 0, 0, 5];

/// Native Administrator token check via Win32 `CheckTokenMembership`.
pub struct WinElevationService;

impl Default for WinElevationService {
    fn default() -> Self {
        Self::new()
    }
}

impl WinElevationService {
    pub fn new() -> Self {
        Self
    }
}

impl ElevationService for WinElevationService {
    fn is_elevated(&self) -> bool {
        // SAFETY: Allocates built-in Administrators SID, checks token membership, then frees SID.
        unsafe {
            let authority = SID_IDENTIFIER_AUTHORITY {
                Value: SECURITY_NT_AUTHORITY_BYTES,
            };
            let mut admin_sid = PSID::default();
            if AllocateAndInitializeSid(
                &authority,
                2,
                SECURITY_BUILTIN_DOMAIN_RID as u32,
                DOMAIN_ALIAS_RID_ADMINS as u32,
                0,
                0,
                0,
                0,
                0,
                0,
                &mut admin_sid,
            )
            .is_err()
            {
                return false;
            }
            let mut is_member = BOOL(0);
            let ok = CheckTokenMembership(None, admin_sid, &mut is_member).is_ok();
            FreeSid(admin_sid);
            ok && is_member.as_bool()
        }
    }
}

/// Native Windows identity provider resolving local Administrators group membership
/// language-agnostically by well-known SID `S-1-5-32-544`.
pub struct WinHostIdentityProvider;

impl Default for WinHostIdentityProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl WinHostIdentityProvider {
    pub fn new() -> Self {
        Self
    }

    fn resolve_administrators_group_name() -> String {
        // SAFETY: Allocates S-1-5-32-544 and translates it via LookupAccountSidW.
        unsafe {
            let authority = SID_IDENTIFIER_AUTHORITY {
                Value: SECURITY_NT_AUTHORITY_BYTES,
            };
            let mut sid = PSID::default();
            if AllocateAndInitializeSid(
                &authority,
                2,
                SECURITY_BUILTIN_DOMAIN_RID as u32,
                DOMAIN_ALIAS_RID_ADMINS as u32,
                0,
                0,
                0,
                0,
                0,
                0,
                &mut sid,
            )
            .is_err()
            {
                return "Administrators".into();
            }

            let mut name_buf = vec![0u16; 256];
            let mut dom_buf = vec![0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let mut dom_len = dom_buf.len() as u32;
            let mut sid_use = SID_NAME_USE::default();

            let res = LookupAccountSidW(
                PCWSTR::null(),
                sid,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                Some(PWSTR(dom_buf.as_mut_ptr())),
                &mut dom_len,
                &mut sid_use,
            );
            FreeSid(sid);
            if res.is_ok() && name_len > 0 {
                String::from_utf16_lossy(&name_buf[..name_len as usize])
            } else {
                "Administrators".into()
            }
        }
    }
}

impl HostIdentityProvider for WinHostIdentityProvider {
    fn local_administrators_members(&self) -> Vec<String> {
        let group_name = Self::resolve_administrators_group_name();
        let wide_group: Vec<u16> = group_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut members = Vec::new();

        // SAFETY: Queries level-1 localgroup members and frees NetApi buffer before returning.
        unsafe {
            let mut buf: *mut u8 = std::ptr::null_mut();
            let mut entries_read = 0u32;
            let mut total_entries = 0u32;
            let status = NetLocalGroupGetMembers(
                PCWSTR::null(),
                PCWSTR(wide_group.as_ptr()),
                1,
                &mut buf,
                u32::MAX,
                &mut entries_read,
                &mut total_entries,
                None,
            );
            if status == 0 && !buf.is_null() {
                let slice = std::slice::from_raw_parts(
                    buf as *const LOCALGROUP_MEMBERS_INFO_1,
                    entries_read as usize,
                );
                for item in slice {
                    if !item.lgrmi1_name.is_null()
                        && let Ok(name) = item.lgrmi1_name.to_string()
                    {
                        members.push(name);
                    }
                }
                let _ = NetApiBufferFree(Some(buf as *const c_void));
            }
        }
        members
    }

    fn current_username(&self) -> String {
        std::env::var("USERNAME").unwrap_or_else(|_| "Unknown".into())
    }

    fn current_user_sid(&self) -> Option<String> {
        let user = self.current_username();
        self.translate_account_to_sid(&user)
    }

    fn translate_account_to_sid(&self, account_name: &str) -> Option<String> {
        let wide: Vec<u16> = account_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Two-call LookupAccountNameW + ConvertSidToStringSidW with LocalFree.
        unsafe {
            let mut sid_len = 0u32;
            let mut dom_len = 0u32;
            let mut sid_use = SID_NAME_USE::default();
            let _ = LookupAccountNameW(
                PCWSTR::null(),
                PCWSTR(wide.as_ptr()),
                None,
                &mut sid_len,
                None,
                &mut dom_len,
                &mut sid_use,
            );
            if sid_len == 0 {
                return None;
            }
            let mut sid_buf = vec![0u8; sid_len as usize];
            let mut dom_buf = vec![0u16; dom_len as usize];
            LookupAccountNameW(
                PCWSTR::null(),
                PCWSTR(wide.as_ptr()),
                Some(PSID(sid_buf.as_mut_ptr() as *mut c_void)),
                &mut sid_len,
                Some(PWSTR(dom_buf.as_mut_ptr())),
                &mut dom_len,
                &mut sid_use,
            )
            .ok()?;

            let mut str_ptr = PWSTR::null();
            ConvertSidToStringSidW(PSID(sid_buf.as_mut_ptr() as *mut c_void), &mut str_ptr).ok()?;
            let result = str_ptr.to_string().ok();
            if !str_ptr.is_null() {
                let _ = LocalFree(Some(HLOCAL(str_ptr.0 as *mut c_void)));
            }
            result
        }
    }
}
