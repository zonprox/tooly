use crate::traits::ElevationService;
use std::sync::Arc;

/// Guards administrative operations with optional test simulation override (`TOOLY_SIMULATE_ADMIN`).
pub struct ElevationGuard {
    underlying: Option<Arc<dyn ElevationService>>,
}

impl ElevationGuard {
    pub fn new(underlying: Option<Arc<dyn ElevationService>>) -> Self {
        Self { underlying }
    }
}

impl ElevationService for ElevationGuard {
    fn is_elevated(&self) -> bool {
        if let Ok(val) = std::env::var("TOOLY_SIMULATE_ADMIN") {
            let trimmed = val.trim();
            if trimmed == "1" || trimmed.eq_ignore_ascii_case("true") {
                return true;
            }
            if trimmed == "0" || trimmed.eq_ignore_ascii_case("false") {
                return false;
            }
        }

        if let Some(inner) = &self.underlying {
            return inner.is_elevated();
        }

        false
    }
}
