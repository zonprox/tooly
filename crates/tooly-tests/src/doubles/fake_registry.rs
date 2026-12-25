use parking_lot::RwLock;
use std::collections::{BTreeMap, BTreeSet};
use tooly_core::traits::{RegistryService, RegistryValue};
use tooly_core::utilities::registry_path::RegistryPathNormalizer;
use tooly_core::{Result, ToolyError};

/// Case-insensitive in-memory Windows Registry double with fault injection support.
#[derive(Default)]
pub struct FakeRegistry {
    state: RwLock<FakeRegistryState>,
}

type RegistryValuesMap = BTreeMap<String, (String, RegistryValue)>;
type RegistryKeyEntry = (String, RegistryValuesMap);

#[derive(Default)]
struct FakeRegistryState {
    /// Map of lowercase canonical key path -> (original casing key path, values map lowercase -> (name, value))
    keys: BTreeMap<String, RegistryKeyEntry>,
    fail_writes_on_prefix: Option<String>,
}

impl FakeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_fail_writes_on_prefix(&self, prefix: Option<&str>) {
        let mut guard = self.state.write();
        guard.fail_writes_on_prefix = prefix.map(|p| {
            RegistryPathNormalizer::to_standard_format(p)
                .unwrap_or_else(|_| p.to_string())
                .to_ascii_lowercase()
        });
    }

    fn norm(path: &str) -> Result<String> {
        RegistryPathNormalizer::to_standard_format(path)
    }

    fn ensure_parents(state: &mut FakeRegistryState, std_path: &str) {
        let mut accum = String::new();
        for (i, part) in std_path.split('\\').enumerate() {
            if i == 0 {
                accum.push_str(part);
            } else {
                accum.push('\\');
                accum.push_str(part);
            }
            let low = accum.to_ascii_lowercase();
            state
                .keys
                .entry(low)
                .or_insert_with(|| (accum.clone(), BTreeMap::new()));
        }
    }
}

impl RegistryService for FakeRegistry {
    fn key_exists(&self, key_path: &str) -> bool {
        let Ok(std_path) = Self::norm(key_path) else {
            return false;
        };
        self.state
            .read()
            .keys
            .contains_key(&std_path.to_ascii_lowercase())
    }

    fn value_exists(&self, key_path: &str, value_name: &str) -> bool {
        self.get_value(key_path, value_name).is_some()
    }

    fn get_value(&self, key_path: &str, value_name: &str) -> Option<RegistryValue> {
        let std_path = Self::norm(key_path).ok()?;
        let guard = self.state.read();
        let (_, values) = guard.keys.get(&std_path.to_ascii_lowercase())?;
        values
            .get(&value_name.to_ascii_lowercase())
            .map(|(_, v)| v.clone())
    }

    fn set_value(&self, key_path: &str, value_name: &str, value: &RegistryValue) -> Result<()> {
        let std_path = Self::norm(key_path)?;
        let low = std_path.to_ascii_lowercase();
        let mut guard = self.state.write();
        if let Some(fail_prefix) = &guard.fail_writes_on_prefix
            && low.starts_with(fail_prefix)
        {
            return Err(ToolyError::Registry(format!(
                "Simulated write failure on '{std_path}'"
            )));
        }
        Self::ensure_parents(&mut guard, &std_path);
        let (_, values) = guard
            .keys
            .entry(low)
            .or_insert_with(|| (std_path, BTreeMap::new()));
        values.insert(
            value_name.to_ascii_lowercase(),
            (value_name.to_string(), value.clone()),
        );
        Ok(())
    }

    fn delete_value(&self, key_path: &str, value_name: &str) -> Result<()> {
        let std_path = Self::norm(key_path)?;
        let mut guard = self.state.write();
        if let Some((_, values)) = guard.keys.get_mut(&std_path.to_ascii_lowercase()) {
            values.remove(&value_name.to_ascii_lowercase());
        }
        Ok(())
    }

    fn create_key(&self, key_path: &str) -> Result<()> {
        let std_path = Self::norm(key_path)?;
        let low = std_path.to_ascii_lowercase();
        let mut guard = self.state.write();
        if let Some(fail_prefix) = &guard.fail_writes_on_prefix
            && low.starts_with(fail_prefix)
        {
            return Err(ToolyError::Registry(format!(
                "Simulated create_key failure on '{std_path}'"
            )));
        }
        Self::ensure_parents(&mut guard, &std_path);
        Ok(())
    }

    fn delete_key(&self, key_path: &str, recursive: bool) -> Result<()> {
        let (hive, sub) = RegistryPathNormalizer::split_hive_and_subkey(key_path)?;
        if sub.is_empty() {
            return Err(ToolyError::Registry(
                "Refusing to delete registry root hive.".into(),
            ));
        }
        let std_path = format!("{hive}\\{sub}");
        let low = std_path.to_ascii_lowercase();
        let prefix = format!("{low}\\");
        let mut guard = self.state.write();
        if !recursive {
            let has_children = guard.keys.keys().any(|k| k.starts_with(&prefix));
            if has_children {
                return Err(ToolyError::Registry(format!(
                    "Key '{std_path}' has subkeys and recursive=false"
                )));
            }
            guard.keys.remove(&low);
        } else {
            guard
                .keys
                .retain(|k, _| k != &low && !k.starts_with(&prefix));
        }
        Ok(())
    }

    fn sub_key_names(&self, key_path: &str) -> Vec<String> {
        let Ok(std_path) = Self::norm(key_path) else {
            return Vec::new();
        };
        let low_prefix = format!("{}\\", std_path.to_ascii_lowercase());
        let guard = self.state.read();
        let mut names = BTreeSet::new();
        for (k_low, (orig, _)) in &guard.keys {
            if let Some(rest_low) = k_low.strip_prefix(&low_prefix)
                && !rest_low.contains('\\')
                && !rest_low.is_empty()
            {
                let sub = &orig[low_prefix.len()..];
                names.insert(sub.to_string());
            }
        }
        names.into_iter().collect()
    }

    fn value_names(&self, key_path: &str) -> Vec<String> {
        let Ok(std_path) = Self::norm(key_path) else {
            return Vec::new();
        };
        let guard = self.state.read();
        guard
            .keys
            .get(&std_path.to_ascii_lowercase())
            .map(|(_, vals)| vals.values().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default()
    }
}
