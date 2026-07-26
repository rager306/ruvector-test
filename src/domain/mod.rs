//! Pure domain types for the verification harness.
//!
//! These types form the deep module (decision D001): a small set of enums and
//! structs that every later slice composes around. No vendor imports here.

pub mod check_spec;
pub mod env_req;
pub mod evidence;
pub mod quality_flags;
pub mod result;
pub mod summary;
pub mod verdict;

pub use check_spec::{CheckKind, CheckSpec};
pub use env_req::EnvRequirements;
pub use evidence::Evidence;
pub use quality_flags::QualityFlags;
pub use result::RunResult;
pub use summary::{SummaryRecord, VerdictCounts};
pub use verdict::Verdict;
