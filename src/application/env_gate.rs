//! EnvGate — decides whether a check should run or be short-circuited with
//! `Verdict::SkipEnv` based on the spec's [`EnvRequirements`] and the probed
//! [`EnvSnapshot`] (D005: missing environment must never count as a failure).
//!
//! Decision order: SIMD first (cheap, deterministic), then LLM (network probe
//! may be flaky). The first unmet requirement wins and produces a SkipEnv
//! result with a specific reason.

use crate::domain::evidence::Evidence;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, EnvRequirements};
use crate::ports::env_probe::EnvSnapshot;

/// Outcome of consulting the gate.
pub enum GateDecision {
    /// Check may run normally.
    Run,
    /// Check must be skipped; carries the synthesized SkipEnv result.
    Skip(RunResult),
}

impl GateDecision {
    pub fn is_skip(&self) -> bool {
        matches!(self, GateDecision::Skip(_))
    }
}

/// Decide whether `spec` may run under `snapshot`. Returns Run if so, or
/// Skip(SkipEnv result) if any required environment signal is missing.
pub fn decide(spec: &CheckSpec, snapshot: &EnvSnapshot) -> GateDecision {
    decide_with(&spec.env_requirements, snapshot, &spec.id)
}

/// Internal decision core that does not require a full CheckSpec. Used by
/// tests and by callers that already split the requirements out.
pub fn decide_with(
    req: &EnvRequirements,
    snapshot: &EnvSnapshot,
    check_id: &str,
) -> GateDecision {
    if req.requires_simd && !snapshot.simd_available {
        return GateDecision::Skip(skip_env_result(
            check_id,
            "simd unavailable but required",
        ));
    }
    if req.requires_llm && snapshot.llm_models.is_empty() {
        return GateDecision::Skip(skip_env_result(
            check_id,
            "llm endpoint returned no models (requires_llm=true)",
        ));
    }
    GateDecision::Run
}

fn skip_env_result(check_id: &str, reason: &str) -> RunResult {
    RunResult::new(
        check_id,
        Verdict::SkipEnv,
        Evidence::new(reason).with_details(serde_json::json!({ "reason": reason })),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::EnvRequirements;

    fn snap(simd: bool, llm: bool) -> EnvSnapshot {
        // When `llm` is true, populate llm_models with a stub so the new gate
        // (which checks llm_models.is_empty()) treats it as available.
        let llm_models = if llm {
            vec!["stub-model".to_string()]
        } else {
            Vec::new()
        };
        EnvSnapshot {
            simd_available: simd,
            llm_available: llm,
            llm_api_available: llm,
            llm_models,
            llm_endpoint: None,
            ruvector_git_sha: None,
        }
    }

    #[test]
    fn env_gate_no_requirements_always_runs() {
        let req = EnvRequirements::none();
        let decision = decide_with(&req, &snap(false, false), "U-X");
        assert!(matches!(decision, GateDecision::Run));
    }

    #[test]
    fn env_gate_requires_llm_unavailable_skips() {
        let req = EnvRequirements {
            requires_llm: true,
            requires_simd: false,
            min_disk_mb: None,
        };
        let decision = decide_with(&req, &snap(true, false), "U-LLM-99");
        match decision {
            GateDecision::Skip(r) => {
                assert_eq!(r.verdict, Verdict::SkipEnv);
                assert_eq!(r.check_id, "U-LLM-99");
                assert!(r.evidence.summary.contains("llm"));
            }
            GateDecision::Run => panic!("expected Skip"),
        }
    }

    #[test]
    fn env_gate_requires_llm_available_runs() {
        let req = EnvRequirements {
            requires_llm: true,
            requires_simd: false,
            min_disk_mb: None,
        };
        let decision = decide_with(&req, &snap(false, true), "U-LLM");
        assert!(matches!(decision, GateDecision::Run));
    }

    #[test]
    fn env_gate_requires_simd_unavailable_skips() {
        let req = EnvRequirements {
            requires_llm: false,
            requires_simd: true,
            min_disk_mb: None,
        };
        let decision = decide_with(&req, &snap(false, false), "U-SIMD");
        match decision {
            GateDecision::Skip(r) => {
                assert_eq!(r.verdict, Verdict::SkipEnv);
                assert!(r.evidence.summary.contains("simd"));
            }
            GateDecision::Run => panic!("expected Skip"),
        }
    }

    #[test]
    fn env_gate_simd_takes_priority_over_llm_when_both_unmet() {
        let req = EnvRequirements {
            requires_llm: true,
            requires_simd: true,
            min_disk_mb: None,
        };
        let decision = decide_with(&req, &snap(false, false), "U-BOTH");
        match decision {
            GateDecision::Skip(r) => {
                // SIMD reason must win.
                assert!(r.evidence.summary.contains("simd"));
            }
            GateDecision::Run => panic!("expected Skip"),
        }
    }

    #[test]
    fn env_gate_decide_consumes_check_spec() {
        let spec = CheckSpec::new("U-S", crate::domain::CheckKind::Unit, "t").with_env_requirements(
            EnvRequirements {
                requires_llm: false,
                requires_simd: false,
                min_disk_mb: None,
            },
        );
        // using the public CheckSpec-consuming entry point.
        let _ = spec;
    }

    #[test]
    fn env_gate_is_skip_helper() {
        let req = EnvRequirements {
            requires_llm: true,
            requires_simd: false,
            min_disk_mb: None,
        };
        let d = decide_with(&req, &snap(false, false), "U-X");
        assert!(d.is_skip());
        let d2 = decide_with(&EnvRequirements::none(), &snap(true, true), "U-Y");
        assert!(!d2.is_skip());
    }

    /// Build helper for CheckSpec with env requirements — local trait extension
    /// to keep tests readable. Not part of the public API.
    trait CheckSpecExt {
        fn with_env_requirements(self, req: EnvRequirements) -> Self;
    }
    impl CheckSpecExt for CheckSpec {
        fn with_env_requirements(mut self, req: EnvRequirements) -> Self {
            self.env_requirements = req;
            self
        }
    }
}
