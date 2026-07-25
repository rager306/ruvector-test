//! Environment requirements attached to a capability claim.
//!
//! Consumed by the env gate in S02 to decide whether a check should run or
//! short-circuit with [`crate::domain::Verdict::SkipEnv`]. Fields here must
//! stay permissive: extend with `#[serde(default)]` so older registry JSON
//! keeps validating across releases (R005 continuity).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnvRequirements {
    /// True when the executor calls the optional LLM endpoint.
    #[serde(default)]
    pub requires_llm: bool,
    /// True when SIMD (AVX2/AVX-512/NEON) is required for correct behavior.
    #[serde(default)]
    pub requires_simd: bool,
    /// Minimum free disk in megabytes for persistence checks; None = no minimum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_disk_mb: Option<u64>,
}

impl Default for EnvRequirements {
    fn default() -> Self {
        EnvRequirements {
            requires_llm: false,
            requires_simd: false,
            min_disk_mb: None,
        }
    }
}

impl EnvRequirements {
    pub fn none() -> Self {
        EnvRequirements::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_env_requirements_default_is_empty() {
        let e = EnvRequirements::none();
        assert!(!e.requires_llm);
        assert!(!e.requires_simd);
        assert_eq!(e.min_disk_mb, None);
    }

    #[test]
    fn domain_env_requirements_serde_roundtrip_partial() {
        // Older claim JSON without env_requirements fields must still deserialize.
        let json = "{}";
        let back: EnvRequirements = serde_json::from_str(json).expect("empty env req");
        assert_eq!(back, EnvRequirements::none());
    }

    #[test]
    fn domain_env_requirements_serde_roundtrip_full() {
        let e = EnvRequirements {
            requires_llm: true,
            requires_simd: false,
            min_disk_mb: Some(512),
        };
        let json = serde_json::to_string(&e).expect("serialize env req");
        let back: EnvRequirements = serde_json::from_str(&json).expect("deserialize env req");
        assert_eq!(back, e);
    }
}
