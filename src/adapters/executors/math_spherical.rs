//! U-MATH-01: ruvector-math spherical geodesic distance smoke check
//! (R015 wave 2).
//!
//! Constructs two unit vectors on the 3-sphere with a known angular separation
//! (north pole vs a point on the equator = pi/2 radians) and asserts the
//! geodesic distance computed by `ruvector_math::spherical::SphericalSpace`
//! matches the analytical value within a tight tolerance. Proves the math
//! crate compiles into the harness and the spherical surface API is correct.

use ruvector_math::spherical::SphericalSpace;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct SphericalDistanceExecutor {
    id: String,
}

impl SphericalDistanceExecutor {
    pub fn new() -> Self {
        SphericalDistanceExecutor {
            id: "U-MATH-01".to_string(),
        }
    }
}

impl Default for SphericalDistanceExecutor {
    fn default() -> Self {
        SphericalDistanceExecutor::new()
    }
}

impl CapabilityExecutor for SphericalDistanceExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // Embedding in R^3; S^2 (the familiar 2-sphere). North pole = [1, 0, 0]
        // (the math crate's project() returns north pole for zero vectors, so
        // we mirror that convention: first axis is "up"). A point on the
        // equator at right angles is [0, 1, 0]. The great-circle distance
        // between orthogonal unit vectors is pi/2.
        let space = SphericalSpace::new(3);
        let north: Vec<f64> = vec![1.0, 0.0, 0.0];
        let equator: Vec<f64> = vec![0.0, 1.0, 0.0];

        // Sanity: both points must lie on the unit sphere.
        if !space.is_on_sphere(&north) || !space.is_on_sphere(&equator) {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new("input vectors are not on the unit sphere"),
            );
        }

        let expected = std::f64::consts::FRAC_PI_2; // pi/2
        match space.distance(&north, &equator) {
            Ok(computed) => {
                let abs_err = (computed - expected).abs();
                let verdict = if abs_err < 1e-9 {
                    Verdict::Works
                } else if abs_err < 1e-3 {
                    Verdict::Partial
                } else {
                    Verdict::Bugs
                };
                RunResult::new(
                    self.id.clone(),
                    verdict,
                    Evidence::new(format!(
                        "geodesic distance north<->equator = {computed:.6} rad (expected pi/2 = {expected:.6}); |err| = {abs_err:.2e}"
                    ))
                    .with_details(serde_json::json!({
                        "ambient_dim": 3,
                        "computed_distance": computed,
                        "expected_distance": expected,
                        "absolute_error": abs_err,
                    })),
                )
            }
            Err(e) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("SphericalSpace::distance error: {e:?}")),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spherical_distance_returns_works_for_orthogonal_unit_vectors() {
        let exec = SphericalDistanceExecutor::new();
        let spec = CheckSpec::new("U-MATH-01", crate::domain::CheckKind::Unit, "math");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("geodesic distance"));
    }

    #[test]
    fn spherical_distance_id_is_stable() {
        let exec = SphericalDistanceExecutor::new();
        assert_eq!(exec.id(), "U-MATH-01");
    }
}
