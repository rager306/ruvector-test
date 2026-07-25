//! RunResult — the dynamic outcome of executing a [`CheckSpec`].
//!
//! Executor implementations (S03) return this. In S01 the type exists so ports
//! can name it; orchestrator and sinks consume it later.

use serde::{Deserialize, Serialize};

use crate::domain::evidence::Evidence;
use crate::domain::verdict::Verdict;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunResult {
    /// Stable check identifier matching [`crate::domain::CheckSpec::id`].
    pub check_id: String,
    /// Outcome of this run.
    pub verdict: Verdict,
    /// Structured evidence (summary + optional details).
    pub evidence: Evidence,
}

impl RunResult {
    pub fn new(check_id: impl Into<String>, verdict: Verdict, evidence: Evidence) -> Self {
        RunResult {
            check_id: check_id.into(),
            verdict,
            evidence,
        }
    }

    /// Convenience: a passing result with a summary.
    pub fn works(check_id: impl Into<String>, summary: impl Into<String>) -> Self {
        RunResult::new(check_id, Verdict::Works, Evidence::new(summary))
    }

    /// Convenience: a broken result with a summary.
    pub fn broken(check_id: impl Into<String>, summary: impl Into<String>) -> Self {
        RunResult::new(check_id, Verdict::Broken, Evidence::new(summary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_run_result_serde_roundtrip_works() {
        let r = RunResult::works("U-RVF-01", "store created with dim=1024");
        let json = serde_json::to_string(&r).expect("serialize result");
        let back: RunResult = serde_json::from_str(&json).expect("deserialize result");
        assert_eq!(back, r);
        assert_eq!(back.verdict, Verdict::Works);
    }

    #[test]
    fn domain_run_result_serde_skip_env_carries_details() {
        let r = RunResult::new(
            "U-LLM-99",
            Verdict::SkipEnv,
            Evidence::new("llm endpoint unreachable").with_details(serde_json::json!({
                "endpoint": "http://127.0.0.1:20128/v1"
            })),
        );
        let json = serde_json::to_string(&r).expect("serialize result");
        let back: RunResult = serde_json::from_str(&json).expect("deserialize result");
        assert_eq!(back, r);
        assert!(back.verdict.is_env_skip());
    }
}
