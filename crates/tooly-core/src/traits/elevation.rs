use crate::Result;

pub trait ElevationService: Send + Sync {
    fn is_elevated(&self) -> bool;

    fn assert_elevated(&self, operation_name: &str) -> Result<()> {
        if operation_name.trim().is_empty() {
            return Err(crate::ToolyError::Validation(
                "Operation name cannot be empty.".into(),
            ));
        }
        if self.is_elevated() {
            Ok(())
        } else {
            Err(crate::ToolyError::ElevationRequired(
                operation_name.to_string(),
            ))
        }
    }
}
