//! Clean-room core domain logic, platform traits, safety engines, and smart diagnostics for Tooly.

pub mod diagnostics;
pub mod domains;
pub mod error;
pub mod models;
pub mod safety;
pub mod traits;
pub mod utilities;

pub use error::{BoxFuture, Result, ToolyError};
