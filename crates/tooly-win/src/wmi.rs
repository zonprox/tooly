use std::collections::HashMap;
use tooly_core::traits::{WmiRow, WmiService, WmiValue};
use tooly_core::{Result, ToolyError};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator,
};
use windows::core::{BSTR, PCWSTR};
use wmi::{Variant, WMIConnection};

struct MtaGuard(bool);

impl MtaGuard {
    fn init() -> Self {
        // SAFETY: Initializes COM MTA on current thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for MtaGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Balances successful CoInitializeEx on same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Native COM WMI service supporting WQL queries (`wmi` crate) and instance-scoped `ExecMethod`.
pub struct WinWmiService;

impl Default for WinWmiService {
    fn default() -> Self {
        Self::new()
    }
}

impl WinWmiService {
    pub fn new() -> Self {
        Self
    }
}

impl WmiService for WinWmiService {
    fn query(&self, wql: &str, namespace: &str) -> Result<Vec<WmiRow>> {
        let conn = WMIConnection::with_namespace_path(namespace)
            .map_err(|e| ToolyError::Wmi(format!("WMIConnection('{namespace}') failed: {e}")))?;
        let raw_rows: Vec<HashMap<String, Variant>> = conn
            .raw_query(wql)
            .map_err(|e| ToolyError::Wmi(format!("WMI query failed: {e}")))?;

        let mut rows = Vec::with_capacity(raw_rows.len());
        for raw in raw_rows {
            let mut row = WmiRow::with_capacity(raw.len());
            for (k, v) in raw {
                row.insert(k, map_wmi_variant(v));
            }
            rows.push(row);
        }
        Ok(rows)
    }

    fn execute_method(
        &self,
        object_path: &str,
        class_name: &str,
        method_name: &str,
        in_params: &HashMap<String, WmiValue>,
        namespace: &str,
    ) -> Result<i32> {
        let _mta = MtaGuard::init();

        // SAFETY: Standard WMI IWbemLocator -> IWbemServices::ExecMethod sequence.
        unsafe {
            let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| ToolyError::Wmi(format!("CoCreateInstance(WbemLocator): {e}")))?;

            let ns_bstr = BSTR::from(namespace);
            let services = locator
                .ConnectServer(
                    &ns_bstr,
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .map_err(|e| ToolyError::Wmi(format!("ConnectServer('{namespace}'): {e}")))?;

            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );

            let class_bstr = BSTR::from(class_name);
            let mut class_obj: Option<IWbemClassObject> = None;
            services
                .GetObject(
                    &class_bstr,
                    WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                    Some(&mut class_obj),
                    None,
                )
                .map_err(|e| ToolyError::Wmi(format!("GetObject('{class_name}'): {e}")))?;
            let class_obj = class_obj
                .ok_or_else(|| ToolyError::Wmi(format!("WMI class '{class_name}' not found.")))?;

            let method_wide: Vec<u16> = method_name
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let mut in_sig: Option<IWbemClassObject> = None;
            class_obj
                .GetMethod(
                    PCWSTR(method_wide.as_ptr()),
                    0,
                    &mut in_sig,
                    std::ptr::null_mut(),
                )
                .map_err(|e| ToolyError::Wmi(format!("GetMethod('{method_name}'): {e}")))?;

            let in_instance = if let Some(sig) = in_sig {
                let inst = sig
                    .SpawnInstance(0)
                    .map_err(|e| ToolyError::Wmi(format!("SpawnInstance: {e}")))?;
                for (name, val) in in_params {
                    if *val == WmiValue::Null {
                        continue;
                    }
                    let pname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
                    let var = to_com_variant(val);
                    let _ = inst.Put(PCWSTR(pname.as_ptr()), 0, &var, 0);
                }
                Some(inst)
            } else {
                None
            };

            let obj_bstr = BSTR::from(object_path);
            let meth_bstr = BSTR::from(method_name);
            let mut out_params: Option<IWbemClassObject> = None;
            services
                .ExecMethod(
                    &obj_bstr,
                    &meth_bstr,
                    Default::default(),
                    None,
                    in_instance.as_ref(),
                    Some(&mut out_params),
                    None,
                )
                .map_err(|e| {
                    ToolyError::Wmi(format!("ExecMethod('{object_path}.{method_name}'): {e}"))
                })?;

            if let Some(out) = out_params {
                let ret_name: Vec<u16> = "ReturnValue"
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let mut val = VARIANT::default();
                if out
                    .Get(PCWSTR(ret_name.as_ptr()), 0, &mut val, None, None)
                    .is_ok()
                {
                    if let Ok(code) = i32::try_from(&val) {
                        return Ok(code);
                    }
                    if let Ok(code) = u32::try_from(&val) {
                        return Ok(code as i32);
                    }
                }
            }
            Ok(0)
        }
    }
}

fn map_wmi_variant(v: Variant) -> WmiValue {
    match v {
        Variant::String(s) => WmiValue::String(s),
        Variant::Bool(b) => WmiValue::Bool(b),
        Variant::I1(n) => WmiValue::I64(n as i64),
        Variant::I2(n) => WmiValue::I64(n as i64),
        Variant::I4(n) => WmiValue::I64(n as i64),
        Variant::I8(n) => WmiValue::I64(n),
        Variant::UI1(n) => WmiValue::U64(n as u64),
        Variant::UI2(n) => WmiValue::U64(n as u64),
        Variant::UI4(n) => WmiValue::U64(n as u64),
        Variant::UI8(n) => WmiValue::U64(n),
        Variant::Null | Variant::Empty => WmiValue::Null,
        other => WmiValue::String(format!("{other:?}")),
    }
}

fn to_com_variant(v: &WmiValue) -> VARIANT {
    match v {
        WmiValue::String(s) => VARIANT::from(BSTR::from(s.as_str())),
        WmiValue::Bool(b) => VARIANT::from(*b),
        WmiValue::I64(n) => VARIANT::from(*n as i32),
        WmiValue::U64(n) => VARIANT::from(*n as u32),
        WmiValue::Null => VARIANT::default(),
    }
}
