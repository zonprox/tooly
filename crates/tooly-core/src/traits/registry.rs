use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryValue {
    String(String),
    ExpandString(String),
    MultiString(Vec<String>),
    DWord(u32),
    QWord(u64),
    Binary(Vec<u8>),
}

impl RegistryValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::ExpandString(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::DWord(v) => Some(*v),
            Self::QWord(v) => u32::try_from(*v).ok(),
            Self::String(s) => s.trim().parse::<u32>().ok(),
            _ => None,
        }
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Binary(b) => Some(b.as_slice()),
            _ => None,
        }
    }
}

pub trait RegistryService: Send + Sync {
    fn key_exists(&self, key_path: &str) -> bool;
    fn value_exists(&self, key_path: &str, value_name: &str) -> bool;
    fn get_value(&self, key_path: &str, value_name: &str) -> Option<RegistryValue>;
    fn set_value(&self, key_path: &str, value_name: &str, value: &RegistryValue) -> Result<()>;
    fn delete_value(&self, key_path: &str, value_name: &str) -> Result<()>;
    fn create_key(&self, key_path: &str) -> Result<()>;
    fn delete_key(&self, key_path: &str, recursive: bool) -> Result<()>;
    fn sub_key_names(&self, key_path: &str) -> Vec<String>;
    fn value_names(&self, key_path: &str) -> Vec<String>;

    fn get_string(&self, key_path: &str, value_name: &str) -> Option<String> {
        self.get_value(key_path, value_name)
            .and_then(|v| v.as_str().map(str::to_string))
    }

    fn get_u32(&self, key_path: &str, value_name: &str) -> Option<u32> {
        self.get_value(key_path, value_name)
            .and_then(|v| v.as_u32())
    }
}
