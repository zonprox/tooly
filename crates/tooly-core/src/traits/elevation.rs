use crate::Result;

/// Result of attempting to relaunch the current executable with Administrator privileges via UAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElevationRelaunchOutcome {
    /// Elevated child process was successfully spawned via Windows UAC (`runas`).
    Relaunched,
    /// User declined the Windows UAC consent prompt (`ERROR_CANCELLED`).
    CancelledByUser,
    /// Elevation could not be initiated due to an OS or configuration error.
    Failed(String),
}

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

    fn relaunch_elevated(&self, _args: &[String]) -> ElevationRelaunchOutcome {
        ElevationRelaunchOutcome::Failed(
            "Automatic elevation is not supported on this host.".into(),
        )
    }
}
