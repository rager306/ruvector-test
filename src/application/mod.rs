//! Application ring — orchestration entry points.

pub mod cypher_engine;
pub mod dod;
pub mod env_gate;
pub mod logs;
pub mod orchestrator;
pub mod preflight;

pub use dod::{evaluate_dod, DodCheck, DodReport};
pub use logs::{generate_run_id, LogsLayout};
pub use orchestrator::{SuiteOrchestrator, SuiteRun};
