use crate::traits::{ElevationRelaunchOutcome, ElevationService};
use std::sync::Arc;

/// Sentinel CLI argument appended during automatic UAC relaunch to prevent infinite loops.
pub const ELEVATED_RELAUNCH_FLAG: &str = "--tooly-elevated-relaunch";

/// Startup decision produced by [`ElevationGuard::ensure_elevated_or_relaunch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupElevationDecision {
    /// Current process already holds an Administrator token; continue startup.
    Proceed,
    /// Elevated child instance was launched via Windows UAC; exit current process cleanly.
    Relaunched,
    /// User declined the Windows UAC prompt; exit current process without error dialog.
    CancelledByUser,
    /// Elevation was explicitly denied via `TOOLY_SIMULATE_ADMIN=0` test override.
    SimulatedDenied,
    /// Process was already relaunched with the sentinel flag and is still not elevated.
    LoopBlocked,
    /// Native UAC relaunch returned an OS error.
    Failed(String),
}

/// Guards administrative operations with optional test simulation override (`TOOLY_SIMULATE_ADMIN`).
pub struct ElevationGuard {
    underlying: Option<Arc<dyn ElevationService>>,
}

impl ElevationGuard {
    pub fn new(underlying: Option<Arc<dyn ElevationService>>) -> Self {
        Self { underlying }
    }

    fn simulated_override() -> Option<bool> {
        let val = std::env::var("TOOLY_SIMULATE_ADMIN").ok()?;
        let trimmed = val.trim();
        if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
            Some(true)
        } else if trimmed == "0" || trimmed.eq_ignore_ascii_case("false") {
            Some(false)
        } else {
            None
        }
    }

    /// Ensures the current process is elevated, automatically triggering Windows UAC relaunch
    /// once when launched non-elevated and guarding against infinite relaunch loops.
    pub fn ensure_elevated_or_relaunch(&self, raw_args: &[String]) -> StartupElevationDecision {
        if let Some(sim) = Self::simulated_override() {
            return if sim {
                StartupElevationDecision::Proceed
            } else {
                StartupElevationDecision::SimulatedDenied
            };
        }

        if self.is_elevated() {
            return StartupElevationDecision::Proceed;
        }

        if raw_args.iter().any(|arg| arg == ELEVATED_RELAUNCH_FLAG) {
            return StartupElevationDecision::LoopBlocked;
        }

        let mut relaunch_args: Vec<String> = raw_args
            .iter()
            .filter(|arg| arg.as_str() != ELEVATED_RELAUNCH_FLAG)
            .cloned()
            .collect();
        relaunch_args.push(ELEVATED_RELAUNCH_FLAG.to_string());

        match self.relaunch_elevated(&relaunch_args) {
            ElevationRelaunchOutcome::Relaunched => StartupElevationDecision::Relaunched,
            ElevationRelaunchOutcome::CancelledByUser => StartupElevationDecision::CancelledByUser,
            ElevationRelaunchOutcome::Failed(err) => StartupElevationDecision::Failed(err),
        }
    }
}

impl ElevationService for ElevationGuard {
    fn is_elevated(&self) -> bool {
        if let Some(sim) = Self::simulated_override() {
            return sim;
        }

        if let Some(inner) = &self.underlying {
            return inner.is_elevated();
        }

        false
    }

    fn relaunch_elevated(&self, args: &[String]) -> ElevationRelaunchOutcome {
        if let Some(inner) = &self.underlying {
            return inner.relaunch_elevated(args);
        }
        ElevationRelaunchOutcome::Failed("No native elevation provider configured.".into())
    }
}
