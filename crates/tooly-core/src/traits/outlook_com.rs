use crate::Result;

pub trait OutlookComService: Send + Sync {
    fn is_outlook_available(&self) -> bool;
    fn get_store_folders(&self, pst_path: &str) -> Result<Vec<String>>;
    fn clone_folder_hierarchy(
        &self,
        source_pst_path: &str,
        target_pst_path: &str,
        excluded_folders: &[&str],
    ) -> Result<usize>;
    fn migrate_rules(&self, source_pst_path: &str, target_pst_path: &str) -> Result<usize>;
    /// Verifies whether `pst_path` is already the default delivery store.
    /// Outlook COM cannot reassign an account's default store programmatically.
    fn check_default_delivery_store(&self, pst_path: &str) -> Result<bool>;
    fn find_scanpst_path(&self) -> Option<String>;
}
