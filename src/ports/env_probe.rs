//! EnvProbe port — captures environment signals (R003, used in S02).
//!
//! In S01 the port plus a minimal EnvSnapshot placeholder exist so downstream
//! types can name them. The actual probe implementation lands in S02.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Snapshot of the environment used by the env gate to decide skip vs run.
/// Fields will grow in S02 (vendor git sha, CPU SIMD features, OS, LLM
/// endpoint availability, disk). Keep all new fields `#[serde(default)]` so
/// historical snapshots remain comparable across releases (R005).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvSnapshot {
    /// True when at least one SIMD extension is detected.
    #[serde(default)]
    pub simd_available: bool,
    /// True when the LLM endpoint responded to a TCP liveness probe (legacy).
    #[serde(default)]
    pub llm_available: bool,
    /// True when the LLM endpoint responded to /v1/models with at least one model.
    /// Stronger signal than llm_available — implies the API actually serves.
    #[serde(default)]
    pub llm_api_available: bool,
    /// Model ids reported by /v1/models (empty when endpoint unavailable).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub llm_models: Vec<String>,
    /// LLM endpoint URL used by the probe (e.g. http://127.0.0.1:20128/v1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_endpoint: Option<String>,
    /// Free-form vendor revision pin (e.g. git sha of ruVector).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruvector_git_sha: Option<String>,
}

/// Errors an EnvProbe implementation may surface.
#[derive(Debug)]
pub enum ProbeError {
    Io(String),
    Command(String),
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProbeError::Io(msg) => write!(f, "probe io failed: {msg}"),
            ProbeError::Command(msg) => write!(f, "probe command failed: {msg}"),
        }
    }
}

impl std::error::Error for ProbeError {}

/// Port: produce an EnvSnapshot used by the env gate.
pub trait EnvProbe {
    fn probe(&self) -> Result<EnvSnapshot, ProbeError>;
}
