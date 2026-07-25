//! ruvector-test — capability verification harness.
//!
//! Hexagonal / onion layout (decision D001):
//! - [`domain`] — pure types: Verdict, Evidence, CheckSpec, EnvRequirements, RunResult
//! - [`application`] — orchestration entry points (slice S03 fills this in)
//! - [`ports`] — trait boundaries: FeatureRegistry, EnvProbe, CapabilityExecutor
//! - [`adapters`] — concrete implementations: JSON registry, env probe, executors, sinks
//!
//! Domain and ports stay free of vendor crate imports so the contract remains
//! stable across ruVector releases (R005).

pub mod adapters;
pub mod application;
pub mod domain;
pub mod ports;
