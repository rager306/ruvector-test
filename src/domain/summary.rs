//! SummaryRecord — aggregated view of a suite run for summary.json (R009).
//!
//! Built from a Vec<RunResult> so the summary cannot drift from suite.jsonl —
//! both derive from the same source records.

use serde::{Deserialize, Serialize};

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;

/// Counts per verdict. Used both for the summary envelope and for DoD checks.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictCounts {
    pub works: u32,
    pub broken: u32,
    pub stub: u32,
    pub bugs: u32,
    pub skip_env: u32,
    pub partial: u32,
    pub quality_regression: u32,
}

impl VerdictCounts {
    pub fn from_results(results: &[RunResult]) -> Self {
        let mut counts = VerdictCounts::default();
        for r in results {
            match r.verdict {
                Verdict::Works => counts.works += 1,
                Verdict::Broken => counts.broken += 1,
                Verdict::Stub => counts.stub += 1,
                Verdict::Bugs => counts.bugs += 1,
                Verdict::SkipEnv => counts.skip_env += 1,
                Verdict::Partial => counts.partial += 1,
                Verdict::QualityRegression => counts.quality_regression += 1,
            }
        }
        counts
    }

    pub fn total(&self) -> u32 {
        self.works
            + self.broken
            + self.stub
            + self.bugs
            + self.skip_env
            + self.partial
            + self.quality_regression
    }
}

/// Summary envelope written to logs/<run_id>/summary.json.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SummaryRecord {
    pub run_id: String,
    pub probed_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruvector_git_sha: Option<String>,
    pub total_checks: u32,
    pub counts: VerdictCounts,
    pub results: Vec<RunResult>,
}

impl SummaryRecord {
    pub fn new(
        run_id: impl Into<String>,
        probed_at: impl Into<String>,
        ruvector_git_sha: Option<String>,
        results: Vec<RunResult>,
    ) -> Self {
        let counts = VerdictCounts::from_results(&results);
        let total_checks = counts.total();
        SummaryRecord {
            run_id: run_id.into(),
            probed_at: probed_at.into(),
            ruvector_git_sha,
            total_checks,
            counts,
            results,
        }
    }

    /// Build from a results slice plus the env metadata captured by preflight.
    pub fn from_results(
        run_id: impl Into<String>,
        probed_at: impl Into<String>,
        ruvector_git_sha: Option<String>,
        results: &[RunResult],
    ) -> Self {
        Self::new(run_id, probed_at, ruvector_git_sha, results.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence::Evidence;

    fn sample_results() -> Vec<RunResult> {
        vec![
            RunResult::works("U-A", "ok"),
            RunResult::works("U-B", "ok"),
            RunResult::new(
                "U-C",
                Verdict::SkipEnv,
                Evidence::new("simd unavailable"),
            ),
            RunResult::new("U-D", Verdict::Broken, Evidence::new("injected")),
            RunResult::new("U-E", Verdict::Stub, Evidence::new("placeholder")),
        ]
    }

    #[test]
    fn summary_record_counts_per_verdict() {
        let record = SummaryRecord::from_results("rid", "now", None, &sample_results());
        assert_eq!(record.counts.works, 2);
        assert_eq!(record.counts.skip_env, 1);
        assert_eq!(record.counts.broken, 1);
        assert_eq!(record.counts.stub, 1);
        assert_eq!(record.counts.bugs, 0);
        assert_eq!(record.counts.partial, 0);
        assert_eq!(record.total_checks, 5);
        assert_eq!(record.counts.total(), 5);
    }

    #[test]
    fn summary_record_serde_roundtrip() {
        let record = SummaryRecord::from_results(
            "rid",
            "20260725T2146Z",
            Some("abc123def456".to_string()),
            &sample_results(),
        );
        let json = serde_json::to_string_pretty(&record).expect("serialize");
        let back: SummaryRecord = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, record);
    }

    #[test]
    fn summary_record_handles_null_sha() {
        let record = SummaryRecord::from_results("rid", "now", None, &[]);
        let json = serde_json::to_string(&record).expect("serialize");
        assert!(!json.contains("ruvector_git_sha"));
        let back: SummaryRecord = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.ruvector_git_sha, None);
        assert_eq!(back.total_checks, 0);
    }

    #[test]
    fn verdict_counts_total_sums_all() {
        let counts = VerdictCounts {
            works: 3,
            broken: 1,
            stub: 2,
            bugs: 0,
            skip_env: 4,
            partial: 1,
            quality_regression: 0,
        };
        assert_eq!(counts.total(), 11);
    }

    #[test]
    fn verdict_counts_from_results_matches_iter() {
        let counts = VerdictCounts::from_results(&sample_results());
        assert_eq!(counts.total(), sample_results().len() as u32);
    }
}
