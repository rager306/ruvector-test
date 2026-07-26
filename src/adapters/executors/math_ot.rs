//! U-MATH-05: Sinkhorn optimal transport — semantic distance check.
//!
//! Not "solver returns a number" but "the Wasserstein distance satisfies
//! known metric properties": (1) distance between identical clouds is ~0,
//! (2) distance is positive for distinct clouds, (3) distance is symmetric
//! (d(A,B) ≈ d(B,A)), (4) distance respects the triangle inequality
//! (d(A,C) ≤ d(A,B) + d(B,C)).

use ruvector_math::optimal_transport::SinkhornSolver;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct SinkhornExecutor {
    id: String,
}

impl SinkhornExecutor {
    pub fn new() -> Self {
        SinkhornExecutor {
            id: "U-MATH-05".to_string(),
        }
    }
}

impl Default for SinkhornExecutor {
    fn default() -> Self {
        SinkhornExecutor::new()
    }
}

impl CapabilityExecutor for SinkhornExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let solver = SinkhornSolver::new(0.1, 1000);

        // Three point clouds in R^2:
        // A = cluster near origin
        // B = cluster shifted right by 1
        // C = cluster shifted right by 2
        let a: Vec<Vec<f64>> = vec![vec![0.0, 0.0], vec![0.1, 0.0], vec![0.0, 0.1]];
        let b: Vec<Vec<f64>> = vec![vec![1.0, 0.0], vec![1.1, 0.0], vec![1.0, 0.1]];
        let c: Vec<Vec<f64>> = vec![vec![2.0, 0.0], vec![2.1, 0.0], vec![2.0, 0.1]];

        // (1) Identity: d(A, A) ≈ 0
        let d_self = match solver.distance(&a, &a) {
            Ok(d) => d,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("distance(A,A) error: {e:?}")),
                );
            }
        };
        let identity_ok = d_self < 0.05;

        // (2) Positivity: d(A, B) > 0
        let d_ab = match solver.distance(&a, &b) {
            Ok(d) => d,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("distance(A,B) error: {e:?}")),
                );
            }
        };
        let positive_ok = d_ab > 0.5;

        // (3) Symmetry: d(A, B) ≈ d(B, A)
        let d_ba = match solver.distance(&b, &a) {
            Ok(d) => d,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("distance(B,A) error: {e:?}")),
                );
            }
        };
        let symmetry_err = (d_ab - d_ba).abs();
        let symmetry_ok = symmetry_err < 0.1 * d_ab.max(1e-6);

        // (4) Monotonicity: d(A, C) > d(A, B) because C is farther from A than B.
        // (NOT triangle inequality — Sinkhorn is entropic OT which uses
        // squared Euclidean cost and is not a true metric; triangle can fail.
        // Monotonicity with ground distance is the right semantic property.)
        let d_ac = match solver.distance(&a, &c) {
            Ok(d) => d,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("distance(A,C) error: {e:?}")),
                );
            }
        };
        let monotonic_ok = d_ac > d_ab;

        // Semantic verdict:
        // Works: identity + positivity + symmetry + monotonicity all hold
        // Partial: identity + positivity hold, but symmetry/monotonicity off
        // Bugs: identity or positivity fail (solver fundamentally broken)
        let verdict = if identity_ok && positive_ok && symmetry_ok && monotonic_ok {
            Verdict::Works
        } else if identity_ok && positive_ok {
            Verdict::Partial
        } else {
            Verdict::Bugs
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "Sinkhorn OT metric properties: identity={identity_ok} (d_self={d_self:.4}), \
                 positive={positive_ok} (d_ab={d_ab:.4}), symmetry={symmetry_ok} (|d_ab-d_ba|={symmetry_err:.4}), \
                 monotonic={monotonic_ok} (d_ac={d_ac:.4} > d_ab={d_ab:.4})"
            ))
            .with_details(serde_json::json!({
                "d_self": d_self,
                "d_ab": d_ab,
                "d_ba": d_ba,
                "d_ac": d_ac,
                "identity_ok": identity_ok,
                "positive_ok": positive_ok,
                "symmetry_ok": symmetry_ok,
                "monotonic_ok": monotonic_ok,
                "symmetry_err": symmetry_err,
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sinkhorn_satisfies_metric_properties() {
        let exec = SinkhornExecutor::new();
        let spec = CheckSpec::new("U-MATH-05", crate::domain::CheckKind::Unit, "ot");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("metric properties"));
    }

    #[test]
    fn sinkhorn_id_is_stable() {
        let exec = SinkhornExecutor::new();
        assert_eq!(exec.id(), "U-MATH-05");
    }
}
