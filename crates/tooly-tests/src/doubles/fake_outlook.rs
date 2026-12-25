use parking_lot::Mutex;
use std::sync::Arc;
use tooly_core::Result;
use tooly_core::traits::{FileSystemService, OutlookComService};

pub struct FakeOutlookCom {
    fs: Option<Arc<dyn FileSystemService>>,
    available: Mutex<bool>,
    folders_cloned: Mutex<usize>,
    rules_migrated: Mutex<usize>,
    is_default: Mutex<bool>,
    scanpst_path: Mutex<Option<String>>,
    create_target_on_clone: Mutex<bool>,
}

impl Default for FakeOutlookCom {
    fn default() -> Self {
        Self::new(None)
    }
}

impl FakeOutlookCom {
    pub fn new(fs: Option<Arc<dyn FileSystemService>>) -> Self {
        Self {
            fs,
            available: Mutex::new(true),
            folders_cloned: Mutex::new(3),
            rules_migrated: Mutex::new(2),
            is_default: Mutex::new(true),
            scanpst_path: Mutex::new(Some(
                "C:\\Program Files\\Microsoft Office\\root\\Office16\\SCANPST.EXE".into(),
            )),
            create_target_on_clone: Mutex::new(true),
        }
    }

    pub fn set_create_target_on_clone(&self, val: bool) {
        *self.create_target_on_clone.lock() = val;
    }

    pub fn set_default_store_match(&self, val: bool) {
        *self.is_default.lock() = val;
    }

    pub fn set_scanpst_path(&self, path: Option<&str>) {
        *self.scanpst_path.lock() = path.map(str::to_string);
    }
}

impl OutlookComService for FakeOutlookCom {
    fn is_outlook_available(&self) -> bool {
        *self.available.lock()
    }

    fn get_store_folders(&self, _pst_path: &str) -> Result<Vec<String>> {
        Ok(vec!["Inbox".into(), "Projects".into(), "Archive".into()])
    }

    fn clone_folder_hierarchy(
        &self,
        _source_pst_path: &str,
        target_pst_path: &str,
        _excluded_folders: &[&str],
    ) -> Result<usize> {
        if *self.create_target_on_clone.lock()
            && let Some(fs) = &self.fs
        {
            let mut header = vec![0u8; 512];
            header[..4].copy_from_slice(b"!BDN");
            let _ = fs.write_bytes(target_pst_path, &header);
        }
        Ok(*self.folders_cloned.lock())
    }

    fn migrate_rules(&self, _source_pst_path: &str, _target_pst_path: &str) -> Result<usize> {
        Ok(*self.rules_migrated.lock())
    }

    fn check_default_delivery_store(&self, _pst_path: &str) -> Result<bool> {
        Ok(*self.is_default.lock())
    }

    fn find_scanpst_path(&self) -> Option<String> {
        self.scanpst_path.lock().clone()
    }
}
