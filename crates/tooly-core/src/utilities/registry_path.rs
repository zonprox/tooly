use crate::{Result, ToolyError};

/// Normalizes Windows registry key paths into canonical `HKEY_*` format and validates subkey splits.
pub struct RegistryPathNormalizer;

impl RegistryPathNormalizer {
    /// Converts shorthand or slash-delimited registry paths (e.g., `HKLM:\Software/Foo`)
    /// into canonical `HKEY_LOCAL_MACHINE\Software\Foo` format.
    pub fn to_standard_format(key_path: &str) -> Result<String> {
        let trimmed = key_path.trim();
        if trimmed.is_empty() {
            return Err(ToolyError::Validation(
                "Registry key path cannot be empty.".into(),
            ));
        }

        let cleaned = trimmed.replace('/', "\\");
        let (raw_root, raw_sub) = match cleaned.find('\\') {
            Some(idx) => (&cleaned[..idx], Some(&cleaned[idx + 1..])),
            None => (cleaned.as_str(), None),
        };

        let standard_hive = Self::map_hive(raw_root);
        let sub_key = raw_sub
            .map(|s| s.trim_matches('\\'))
            .filter(|s| !s.is_empty());

        match (standard_hive, sub_key) {
            (Some(hive), Some(sub)) => Ok(format!("{hive}\\{sub}")),
            (Some(hive), None) => Ok(hive.to_string()),
            (None, _) => Ok(cleaned.trim_end_matches('\\').to_string()),
        }
    }

    /// Splits a path into `(canonical_hive, subkey)`. Fails if the root hive is unrecognized.
    pub fn split_hive_and_subkey(key_path: &str) -> Result<(String, String)> {
        let standard = Self::to_standard_format(key_path)?;
        let (root, sub) = match standard.find('\\') {
            Some(idx) => (&standard[..idx], standard[idx + 1..].trim_matches('\\')),
            None => (standard.as_str(), ""),
        };

        match Self::map_hive(root) {
            Some(hive) => Ok((hive.to_string(), sub.to_string())),
            None => Err(ToolyError::Registry(format!(
                "Unsupported registry hive in path '{key_path}'"
            ))),
        }
    }

    /// Produces a filesystem-safe slug for `.reg` backup filenames.
    pub fn to_safe_filename_slug(key_path: &str) -> String {
        let base = Self::to_standard_format(key_path).unwrap_or_else(|_| key_path.to_string());
        let mut slug = String::with_capacity(base.len());
        let mut last_underscore = false;

        for ch in base.chars() {
            let invalid = matches!(
                ch,
                '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | ' '
            ) || !ch.is_ascii_graphic();
            if invalid {
                if !last_underscore {
                    slug.push('_');
                    last_underscore = true;
                }
            } else {
                slug.push(ch);
                last_underscore = false;
            }
        }

        slug.trim_matches('_').to_string()
    }

    fn map_hive(raw: &str) -> Option<&'static str> {
        let upper = raw.trim().trim_end_matches(':').to_ascii_uppercase();
        match upper.as_str() {
            "HKLM" | "HKEY_LOCAL_MACHINE" => Some("HKEY_LOCAL_MACHINE"),
            "HKCU" | "HKEY_CURRENT_USER" => Some("HKEY_CURRENT_USER"),
            "HKCR" | "HKEY_CLASSES_ROOT" => Some("HKEY_CLASSES_ROOT"),
            "HKU" | "HKEY_USERS" => Some("HKEY_USERS"),
            "HKCC" | "HKEY_CURRENT_CONFIG" => Some("HKEY_CURRENT_CONFIG"),
            _ => None,
        }
    }
}
