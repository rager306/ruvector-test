//! C-MATH-01: composite chaining spherical geometry with the Neumann-series
//! solver (R015 wave 2, R012 composite pattern).
//!
//! Builds 4 unit vectors on the 3-sphere, computes the pairwise great-circle
//! distance matrix via `ruvector_math::spherical::SphericalSpace`, converts it
//! into a strictly-diagonally-dominant linear system by adding a diagonal
//! shift, hands it to `ruvector_solver::neumann::NeumannSolver`, and asserts
//! convergence. Proves the math and solver crates compose correctly.

use ruvector_math::spherical::SphericalSpace;
use ruvector_solver::neumann::NeumannSolver;
use ruvector_solver::types::CsrMatrix;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct CMathCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CMathCompositeExecutor {
    pub fn new() -> Self {
        CMathCompositeExecutor {
            id: "C-MATH-01".to_string(),
            dependencies: vec!["U-MATH-01".to_string(), "U-SOLVER-01".to_string()],
        }
    }
}

impl Default for CMathCompositeExecutor {
    fn default() -> Self {
        CMathCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CMathCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // Four canonical unit vectors on S^2 in R^3 (north, two equator
        // points, south pole of the first axis).
        let vectors: Vec<Vec<f64>> = vec![
            vec![1.0, 0.0, 0.0],
            vec![0.0, 1.0, 0.0],
            vec![0.0, 0.0, 1.0],
            vec![-1.0, 0.0, 0.0],
        ];
        let n = vectors.len();

        let space = SphericalSpace::new(3);

        // Pairwise great-circle distance matrix, made strictly diagonally
        // dominant by adding a large diagonal shift. The worst-case row sum
        // of off-diagonals is ~3*pi (when one vector is antipodal to another
        // and orthogonal to the rest); diagonal=10 keeps every row strictly
        // diagonally dominant (10 > ~9.42).
        let diagonal_shift: f32 = 10.0;
        let mut entries: Vec<(usize, usize, f32)> = Vec::with_capacity(n * n);
        for i in 0..n {
            for j in 0..n {
                let value: f32 = if i == j {
                    diagonal_shift
                } else {
                    match space.distance(&vectors[i], &vectors[j]) {
                        Ok(d) => d as f32,
                        Err(e) => {
                            return RunResult::new(
                                self.id.clone(),
                                Verdict::Broken,
                                Evidence::new(format!(
                                    "spherical distance error at ({i},{j}): {e:?}"
                                )),
                            );
                        }
                    }
                };
                entries.push((i, j, value));
            }
        }

        let matrix: CsrMatrix<f32> = CsrMatrix::<f32>::from_coo(n, n, entries);

        // Pick rhs so the exact solution is x_i = 1 for all i: row sum of L
        // (diagonal shift + sum of pairwise distances) for each row.
        let mut rhs: Vec<f32> = vec![0.0; n];
        for i in 0..n {
            let mut row_sum: f32 = diagonal_shift;
            for j in 0..n {
                if i != j {
                    if let Ok(d) = space.distance(&vectors[i], &vectors[j]) {
                        row_sum += d as f32;
                    }
                }
            }
            rhs[i] = row_sum;
        }

        let solver = NeumannSolver::new(1e-6_f64, 200);
        match solver.solve(&matrix, &rhs) {
            Ok(result) => {
                let residual = result.residual_norm;
                let iters = result.iterations;
                let x = &result.solution;
                let max_dev = x
                    .iter()
                    .map(|v| (v - 1.0).abs())
                    .fold(0.0_f32, f32::max);
                let verdict = if residual < 1e-3 && max_dev < 1e-2 {
                    Verdict::Works
                } else if residual < 1.0 {
                    Verdict::Partial
                } else {
                    Verdict::Bugs
                };
                RunResult::new(
                    self.id.clone(),
                    verdict,
                    Evidence::new(format!(
                        "composite math+solver: {n} spherical vectors, {iters} iters, residual={residual:.2e}, max|x-1|={max_dev:.2e}"
                    ))
                    .with_details(serde_json::json!({
                        "vector_count": n,
                        "matrix_dim": n,
                        "iterations": iters,
                        "residual_norm": residual,
                        "max_deviation_from_one": max_dev,
                        "solution": x.iter().map(|v| (*v as f64)).collect::<Vec<_>>(),
                    })),
                )
            }
            Err(e) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("composite solver error: {e:?}")),
            ),
        }
    }
}

impl CompositeExecutor for CMathCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_math_returns_works_on_spherical_system() {
        let exec = CMathCompositeExecutor::new();
        let spec = CheckSpec::new("C-MATH-01", crate::domain::CheckKind::Composite, "math");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("composite math+solver"));
    }

    #[test]
    fn composite_math_id_is_stable() {
        let exec = CMathCompositeExecutor::new();
        assert_eq!(exec.id(), "C-MATH-01");
    }

    #[test]
    fn composite_math_dependencies_match_registry() {
        let exec = CMathCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-MATH-01", "U-SOLVER-01"]);
    }
}
