use crate::Result;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WmiValue {
    String(String),
    Bool(bool),
    I64(i64),
    U64(u64),
    Null,
}

impl WmiValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::U64(v) => Some(*v),
            Self::I64(v) => u64::try_from(*v).ok(),
            Self::String(s) => s.trim().parse::<u64>().ok(),
            _ => None,
        }
    }
}

pub type WmiRow = HashMap<String, WmiValue>;

pub trait WmiService: Send + Sync {
    fn query(&self, wql: &str, namespace: &str) -> Result<Vec<WmiRow>>;

    fn query_first(&self, wql: &str, namespace: &str) -> Result<Option<WmiRow>> {
        Ok(self.query(wql, namespace)?.into_iter().next())
    }

    /// Invokes a WMI method against a concrete instance path (e.g., `Win32_ComputerSystem.Name='HOST'`)
    /// or class path when `object_path` equals `class_name`.
    fn execute_method(
        &self,
        object_path: &str,
        class_name: &str,
        method_name: &str,
        in_params: &HashMap<String, WmiValue>,
        namespace: &str,
    ) -> Result<i32>;
}
