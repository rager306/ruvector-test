//! CapabilityExecutor port — runs one capability check and returns a RunResult.
//!
//! Executors live in the adapter ring (S03 migrates the nine legacy checks
//! behind this trait). The trait is intentionally minimal: `id` ties an
//! executor to a CheckSpec, `execute` produces one result.

use crate::domain::{CheckSpec, RunResult};

/// Port: execute one capability check.
pub trait CapabilityExecutor {
    /// Stable id matching a [`CheckSpec::id`] this executor handles.
    fn id(&self) -> &str;

    /// Run the check against the given spec and return a structured result.
    fn execute(&self, spec: &CheckSpec) -> RunResult;
}
