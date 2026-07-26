//! Verdict — the four-state plus env-skip outcome of a capability check (R002).
//!
//! Wire format is snake_case so JSON claims and results stay LLM-friendly.
//! The human phrase `skip(env)` is reserved for generated Markdown summaries;
//! on the wire and in JSON logs we use `skip_env` to keep schema and parsers
//! simple.

use serde::{Deserialize, Serialize};

/// Capability verdict. Ordering reflects severity for exit-code aggregation
/// in later slices (worst verdict wins). `Works` is the only passing state;
/// every other variant is a failure of some kind, with `SkipEnv` treated as
/// a non-failure skip during env-gated runs (S02/S03 decide the policy).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Capability behaves as advertised with real implementation and evidence.
    Works,
    /// Implementation present but produces wrong/empty/panic results.
    Broken,
    /// Fake or placeholder implementation (empty `Ok(Vec::new())`, dummy scores).
    Stub,
    /// Real implementation but with observable defects (some correct, some wrong).
    Bugs,
    /// Environment insufficient (no SIMD, no LLM, no disk) — not a capability failure.
    SkipEnv,
    /// Partially complete — subset of expected behavior works, rest missing.
    Partial,
    /// Real implementation ran but degraded ranking quality (e.g. GNN reranker
    /// lowered NDCG below the pre-rerank baseline). Distinct from Bugs: the
    /// API works and produces results, but the results are worse than not
    /// running the component at all.
    QualityRegression,
}

impl Verdict {
    /// Human-readable label suitable for generated Markdown summaries.
    pub fn as_human_label(&self) -> &'static str {
        match self {
            Verdict::Works => "works",
            Verdict::Broken => "broken",
            Verdict::Stub => "stub",
            Verdict::Bugs => "bugs",
            Verdict::SkipEnv => "skip(env)",
            Verdict::Partial => "partial",
            Verdict::QualityRegression => "quality_regression",
        }
    }

    /// True when the verdict indicates the capability genuinely works.
    pub fn is_pass(&self) -> bool {
        matches!(self, Verdict::Works)
    }

    /// True when the verdict is an environment-driven skip, not a failure.
    pub fn is_env_skip(&self) -> bool {
        matches!(self, Verdict::SkipEnv)
    }

    /// True when the verdict indicates a quality regression (component ran but
    /// made results worse). Used by the exit-code aggregator to flag
    /// non-fatal-but-concerning outcomes.
    pub fn is_quality_regression(&self) -> bool {
        matches!(self, Verdict::QualityRegression)
    }
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_human_label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_verdict_serde_roundtrip_works() {
        let json = serde_json::to_string(&Verdict::Works).expect("serialize Works");
        assert_eq!(json, "\"works\"");
        let back: Verdict = serde_json::from_str(&json).expect("deserialize Works");
        assert_eq!(back, Verdict::Works);
    }

    #[test]
    fn domain_verdict_serde_roundtrip_skip_env() {
        // Wire form must be snake_case `skip_env`, not the human `skip(env)`.
        let json = serde_json::to_string(&Verdict::SkipEnv).expect("serialize SkipEnv");
        assert_eq!(json, "\"skip_env\"");
        let back: Verdict = serde_json::from_str("\"skip_env\"").expect("deserialize skip_env");
        assert_eq!(back, Verdict::SkipEnv);
    }

    #[test]
    fn domain_verdict_serde_all_variants() {
        for v in [
            Verdict::Works,
            Verdict::Broken,
            Verdict::Stub,
            Verdict::Bugs,
            Verdict::SkipEnv,
            Verdict::Partial,
            Verdict::QualityRegression,
        ] {
            let json = serde_json::to_string(&v).expect("serialize variant");
            let back: Verdict = serde_json::from_str(&json).expect("deserialize variant");
            assert_eq!(back, v, "roundtrip failed for {json}");
        }
    }

    #[test]
    fn domain_verdict_human_label_uses_skip_env_phrase() {
        // Markdown summaries use the human phrase with parentheses.
        assert_eq!(Verdict::SkipEnv.as_human_label(), "skip(env)");
        assert_eq!(Verdict::Works.as_human_label(), "works");
    }

    #[test]
    fn domain_verdict_is_pass_and_is_env_skip() {
        assert!(Verdict::Works.is_pass());
        assert!(!Verdict::Stub.is_pass());
        assert!(Verdict::SkipEnv.is_env_skip());
        assert!(!Verdict::Broken.is_env_skip());
        assert!(Verdict::QualityRegression.is_quality_regression());
        assert!(!Verdict::Works.is_quality_regression());
    }
}
