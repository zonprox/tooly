use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;
use tooly_core::traits::OutlookComService;
use tooly_core::{Result, ToolyError};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CLSIDFromProgID, COINIT_APARTMENTTHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT,
    DISPATCH_PROPERTYPUTREF, DISPPARAMS, IDispatch,
};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, GUID, PCWSTR};

const STA_TIMEOUT: Duration = Duration::from_secs(25);
const LOCALE_USER_DEFAULT: u32 = 0x0400;

/// Isolated STA COM automation bridge for `Outlook.Application` (`IDispatch`)
/// plus Microsoft Inbox Repair Tool (`SCANPST.EXE`) discovery.
pub struct WinOutlookComService;

impl Default for WinOutlookComService {
    fn default() -> Self {
        Self::new()
    }
}

impl WinOutlookComService {
    pub fn new() -> Self {
        Self
    }

    fn run_on_sta<T, F>(f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("tooly-outlook-sta".into())
            .spawn(move || {
                // SAFETY: Initializes STA apartment on dedicated thread and balances with CoUninitialize.
                let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let result = f();
                if hr.is_ok() {
                    unsafe {
                        CoUninitialize();
                    }
                }
                let _ = tx.send(result);
            })
            .map_err(|e| ToolyError::Com(format!("Failed to spawn Outlook STA thread: {e}")))?;

        rx.recv_timeout(STA_TIMEOUT)
            .map_err(|_| ToolyError::Com("Outlook COM operation timed out after 25s.".into()))?
    }
}

impl OutlookComService for WinOutlookComService {
    fn is_outlook_available(&self) -> bool {
        let wide: Vec<u16> = "Outlook.Application"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: Checks ProgID registration in registry via CLSIDFromProgID.
        unsafe { CLSIDFromProgID(PCWSTR(wide.as_ptr())).is_ok() }
    }

    fn get_store_folders(&self, pst_path: &str) -> Result<Vec<String>> {
        let path = pst_path.to_string();
        Self::run_on_sta(move || {
            let app = create_outlook_app()?;
            let ns = dispatch_call_dispatch(
                &app,
                "GetNamespace",
                &mut [VARIANT::from(BSTR::from("MAPI"))],
            )?;
            let _ = dispatch_call_void(
                &ns,
                "AddStoreEx",
                &mut [
                    VARIANT::from(1i32),
                    VARIANT::from(BSTR::from(path.as_str())),
                ],
            );
            let store = find_store_by_path(&ns, &path)?;
            let root = dispatch_call_dispatch(&store, "GetRootFolder", &mut [])?;
            let mut names = Vec::new();
            collect_folder_names(&root, "", &mut names);
            Ok(names)
        })
    }

    fn clone_folder_hierarchy(
        &self,
        source_pst_path: &str,
        target_pst_path: &str,
        excluded_folders: &[&str],
    ) -> Result<usize> {
        let src = source_pst_path.to_string();
        let dst = target_pst_path.to_string();
        let excluded: Vec<String> = excluded_folders
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();

        Self::run_on_sta(move || {
            let app = create_outlook_app()?;
            let ns = dispatch_call_dispatch(
                &app,
                "GetNamespace",
                &mut [VARIANT::from(BSTR::from("MAPI"))],
            )?;
            let _ = dispatch_call_void(
                &ns,
                "AddStoreEx",
                &mut [VARIANT::from(1i32), VARIANT::from(BSTR::from(src.as_str()))],
            );
            let _ = dispatch_call_void(
                &ns,
                "AddStoreEx",
                &mut [VARIANT::from(1i32), VARIANT::from(BSTR::from(dst.as_str()))],
            );
            let src_store = find_store_by_path(&ns, &src)?;
            let dst_store = find_store_by_path(&ns, &dst)?;
            let src_root = dispatch_call_dispatch(&src_store, "GetRootFolder", &mut [])?;
            let dst_root = dispatch_call_dispatch(&dst_store, "GetRootFolder", &mut [])?;
            Ok(clone_folders_recursive(
                &src_root, &dst_root, &excluded, true,
            ))
        })
    }

    fn migrate_rules(&self, source_pst_path: &str, target_pst_path: &str) -> Result<usize> {
        let src = source_pst_path.to_string();
        let dst = target_pst_path.to_string();

        Self::run_on_sta(move || {
            let app = create_outlook_app()?;
            let ns = dispatch_call_dispatch(
                &app,
                "GetNamespace",
                &mut [VARIANT::from(BSTR::from("MAPI"))],
            )?;
            let default_store = dispatch_get_dispatch(&ns, "DefaultStore")?;
            let dst_store = find_store_by_path(&ns, &dst)?;
            let dst_root = dispatch_call_dispatch(&dst_store, "GetRootFolder", &mut [])?;
            let rules = dispatch_call_dispatch(&default_store, "GetRules", &mut [])?;
            let count = dispatch_get_i32(&rules, "Count").unwrap_or(0);
            let mut migrated = 0usize;

            for idx in 1..=count {
                let Ok(rule) = dispatch_call_dispatch(&rules, "Item", &mut [VARIANT::from(idx)])
                else {
                    continue;
                };
                let Ok(actions) = dispatch_get_dispatch(&rule, "Actions") else {
                    continue;
                };
                for prop in ["MoveToFolder", "CopyToFolder"] {
                    if let Ok(action) = dispatch_get_dispatch(&actions, prop)
                        && dispatch_get_bool(&action, "Enabled").unwrap_or(false)
                        && let Ok(folder) = dispatch_get_dispatch(&action, "Folder")
                        && let Ok(f_store) = dispatch_get_dispatch(&folder, "Store")
                        && let Ok(f_path) = dispatch_get_string(&f_store, "FilePath")
                        && f_path.eq_ignore_ascii_case(&src)
                        && let Ok(folder_name) = dispatch_get_string(&folder, "Name")
                        && let Some(target_folder) = find_subfolder_by_name(&dst_root, &folder_name)
                        && dispatch_set_dispatch(&action, "Folder", &target_folder).is_ok()
                    {
                        migrated += 1;
                    }
                }
            }

            if migrated > 0 {
                let _ = dispatch_call_void(&rules, "Save", &mut [VARIANT::from(false)]);
            }
            Ok(migrated)
        })
    }

    fn check_default_delivery_store(&self, pst_path: &str) -> Result<bool> {
        let target = pst_path.to_string();
        Self::run_on_sta(move || {
            let app = create_outlook_app()?;
            let ns = dispatch_call_dispatch(
                &app,
                "GetNamespace",
                &mut [VARIANT::from(BSTR::from("MAPI"))],
            )?;
            let default_store = dispatch_get_dispatch(&ns, "DefaultStore")?;
            let cur_path = dispatch_get_string(&default_store, "FilePath")?;
            Ok(cur_path.eq_ignore_ascii_case(&target))
        })
    }

    fn find_scanpst_path(&self) -> Option<String> {
        let candidates = [
            r"C:\Program Files\Microsoft Office\root\Office16\SCANPST.EXE",
            r"C:\Program Files (x86)\Microsoft Office\root\Office16\SCANPST.EXE",
            r"C:\Program Files\Microsoft Office\Office16\SCANPST.EXE",
            r"C:\Program Files (x86)\Microsoft Office\Office16\SCANPST.EXE",
            r"C:\Program Files\Microsoft Office\Office15\SCANPST.EXE",
            r"C:\Program Files (x86)\Microsoft Office\Office15\SCANPST.EXE",
        ];
        candidates
            .iter()
            .find(|p| Path::new(p).is_file())
            .map(|p| (*p).to_string())
    }
}

fn create_outlook_app() -> Result<IDispatch> {
    let wide: Vec<u16> = "Outlook.Application"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: Instantiates out-of-process Outlook COM Automation server.
    unsafe {
        let clsid = CLSIDFromProgID(PCWSTR(wide.as_ptr()))
            .map_err(|e| ToolyError::Com(format!("Outlook.Application ProgID unavailable: {e}")))?;
        CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)
            .map_err(|e| ToolyError::Com(format!("CoCreateInstance(Outlook.Application): {e}")))
    }
}

fn get_dispid(disp: &IDispatch, name: &str) -> Result<i32> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let ptr = PCWSTR(wide.as_ptr());
    let mut dispid = 0i32;
    // SAFETY: Queries single member DISPID on valid IDispatch pointer.
    unsafe {
        disp.GetIDsOfNames(&GUID::zeroed(), &ptr, 1, LOCALE_USER_DEFAULT, &mut dispid)
            .map_err(|e| ToolyError::Com(format!("GetIDsOfNames('{name}'): {e}")))?;
    }
    Ok(dispid)
}

fn dispatch_invoke(
    disp: &IDispatch,
    name: &str,
    flags: windows::Win32::System::Com::DISPATCH_FLAGS,
    args_reversed: &mut [VARIANT],
) -> Result<VARIANT> {
    let dispid = get_dispid(disp, name)?;
    let params = DISPPARAMS {
        rgvarg: if args_reversed.is_empty() {
            std::ptr::null_mut()
        } else {
            args_reversed.as_mut_ptr()
        },
        rgdispidNamedArgs: std::ptr::null_mut(),
        cArgs: args_reversed.len() as u32,
        cNamedArgs: 0,
    };
    let mut result = VARIANT::default();
    // SAFETY: `params` references valid `args_reversed` slice for duration of Invoke.
    unsafe {
        disp.Invoke(
            dispid,
            &GUID::zeroed(),
            LOCALE_USER_DEFAULT,
            flags,
            &params,
            Some(&mut result),
            None,
            None,
        )
        .map_err(|e| ToolyError::Com(format!("IDispatch::Invoke('{name}'): {e}")))?;
    }
    Ok(result)
}

fn dispatch_call_void(disp: &IDispatch, name: &str, args_reversed: &mut [VARIANT]) -> Result<()> {
    let _ = dispatch_invoke(disp, name, DISPATCH_METHOD, args_reversed)?;
    Ok(())
}

fn dispatch_call_dispatch(
    disp: &IDispatch,
    name: &str,
    args_reversed: &mut [VARIANT],
) -> Result<IDispatch> {
    let v = dispatch_invoke(
        disp,
        name,
        DISPATCH_METHOD | DISPATCH_PROPERTYGET,
        args_reversed,
    )?;
    IDispatch::try_from(&v)
        .map_err(|e| ToolyError::Com(format!("Expected IDispatch from '{name}': {e}")))
}

fn dispatch_get_dispatch(disp: &IDispatch, name: &str) -> Result<IDispatch> {
    let v = dispatch_invoke(disp, name, DISPATCH_PROPERTYGET, &mut [])?;
    IDispatch::try_from(&v)
        .map_err(|e| ToolyError::Com(format!("Expected IDispatch prop '{name}': {e}")))
}

fn dispatch_get_string(disp: &IDispatch, name: &str) -> Result<String> {
    let v = dispatch_invoke(disp, name, DISPATCH_PROPERTYGET, &mut [])?;
    BSTR::try_from(&v)
        .map(|b| String::from_utf16_lossy(&b))
        .map_err(|e| ToolyError::Com(format!("Expected BSTR prop '{name}': {e}")))
}

fn dispatch_get_i32(disp: &IDispatch, name: &str) -> Result<i32> {
    let v = dispatch_invoke(disp, name, DISPATCH_PROPERTYGET, &mut [])?;
    i32::try_from(&v).map_err(|e| ToolyError::Com(format!("Expected i32 prop '{name}': {e}")))
}

fn dispatch_get_bool(disp: &IDispatch, name: &str) -> Result<bool> {
    let v = dispatch_invoke(disp, name, DISPATCH_PROPERTYGET, &mut [])?;
    bool::try_from(&v).map_err(|e| ToolyError::Com(format!("Expected bool prop '{name}': {e}")))
}

fn dispatch_set_dispatch(disp: &IDispatch, name: &str, value: &IDispatch) -> Result<()> {
    let dispid = get_dispid(disp, name)?;
    let mut arg = VARIANT::from(value.clone());
    let mut named_arg = DISPID_PROPERTYPUT;
    let params = DISPPARAMS {
        rgvarg: &mut arg,
        rgdispidNamedArgs: &mut named_arg,
        cArgs: 1,
        cNamedArgs: 1,
    };
    // SAFETY: Standard COM DISPATCH_PROPERTYPUTREF with DISPID_PROPERTYPUT (-3).
    unsafe {
        disp.Invoke(
            dispid,
            &GUID::zeroed(),
            LOCALE_USER_DEFAULT,
            DISPATCH_PROPERTYPUT | DISPATCH_PROPERTYPUTREF,
            &params,
            None,
            None,
            None,
        )
        .map_err(|e| ToolyError::Com(format!("Set property '{name}' failed: {e}")))?;
    }
    Ok(())
}

fn find_store_by_path(ns: &IDispatch, path: &str) -> Result<IDispatch> {
    let stores = dispatch_get_dispatch(ns, "Stores")?;
    let count = dispatch_get_i32(&stores, "Count").unwrap_or(0);
    for idx in 1..=count {
        if let Ok(store) = dispatch_call_dispatch(&stores, "Item", &mut [VARIANT::from(idx)])
            && let Ok(fp) = dispatch_get_string(&store, "FilePath")
            && fp.eq_ignore_ascii_case(path)
        {
            return Ok(store);
        }
    }
    Err(ToolyError::NotFound(format!(
        "Outlook store '{path}' not mounted."
    )))
}

fn collect_folder_names(folder: &IDispatch, prefix: &str, out: &mut Vec<String>) {
    let Ok(subfolders) = dispatch_get_dispatch(folder, "Folders") else {
        return;
    };
    let count = dispatch_get_i32(&subfolders, "Count").unwrap_or(0);
    for idx in 1..=count {
        if let Ok(child) = dispatch_call_dispatch(&subfolders, "Item", &mut [VARIANT::from(idx)])
            && let Ok(name) = dispatch_get_string(&child, "Name")
        {
            let full = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            out.push(full.clone());
            collect_folder_names(&child, &full, out);
        }
    }
}

fn find_subfolder_by_name(parent: &IDispatch, name: &str) -> Option<IDispatch> {
    let subfolders = dispatch_get_dispatch(parent, "Folders").ok()?;
    let count = dispatch_get_i32(&subfolders, "Count").ok()?;
    for idx in 1..=count {
        if let Ok(child) = dispatch_call_dispatch(&subfolders, "Item", &mut [VARIANT::from(idx)])
            && let Ok(cname) = dispatch_get_string(&child, "Name")
        {
            if cname.eq_ignore_ascii_case(name) {
                return Some(child);
            }
            if let Some(found) = find_subfolder_by_name(&child, name) {
                return Some(found);
            }
        }
    }
    None
}

fn clone_folders_recursive(
    src_parent: &IDispatch,
    dst_parent: &IDispatch,
    excluded: &[String],
    is_root: bool,
) -> usize {
    let Ok(src_subs) = dispatch_get_dispatch(src_parent, "Folders") else {
        return 0;
    };
    let Ok(dst_subs) = dispatch_get_dispatch(dst_parent, "Folders") else {
        return 0;
    };
    let count = dispatch_get_i32(&src_subs, "Count").unwrap_or(0);
    let mut cloned = 0usize;

    for idx in 1..=count {
        let Ok(src_child) = dispatch_call_dispatch(&src_subs, "Item", &mut [VARIANT::from(idx)])
        else {
            continue;
        };
        let Ok(name) = dispatch_get_string(&src_child, "Name") else {
            continue;
        };
        let low = name.to_ascii_lowercase();
        if low == "search folders"
            || low == "conversation action settings"
            || low == "quick step settings"
        {
            continue;
        }

        let target_child = if is_root && excluded.contains(&low) {
            find_subfolder_by_name(dst_parent, &name)
        } else if let Some(existing) = find_subfolder_by_name(dst_parent, &name) {
            Some(existing)
        } else if let Ok(created) = dispatch_call_dispatch(
            &dst_subs,
            "Add",
            &mut [VARIANT::from(BSTR::from(name.as_str()))],
        ) {
            cloned += 1;
            Some(created)
        } else {
            None
        };

        if let Some(dst_child) = target_child {
            cloned += clone_folders_recursive(&src_child, &dst_child, excluded, false);
        }
    }
    cloned
}
