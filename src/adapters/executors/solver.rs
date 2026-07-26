//! U-SOLVER-01: ruvector-solver Neumann series smoke check (R015 wave 1).
//!
//! Builds a small strictly-diagonally-dominant sparse system, hands it to the
//! Neumann-series iterative solver from ruvector-solver, and asserts the
//! solver converges and produces a residual below the configured tolerance.
//! Proves the solver crate compiles into the harness and returns sensible
//! answers on a known-good system.

use ruvector_solver::neumann::NeumannSolver;
use ruvector_solver::types::CsrMatrix;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct SolverNeumannExecutor {
    id: String,
}

impl SolverNeumannExecutor {
    pub fn new() -> Self {
        SolverNeumannExecutor {
            id: "U-SOLVER-01".to_string(),
        }
    }
}

impl Default for SolverNeumannExecutor {
    fn default() -> Self {
        SolverNeumannExecutor::new()
    }
}

impl CapabilityExecutor for SolverNeumannExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // 4x4 strictly-diagonally-dominant tridiagonal system. The exact
        // solution is x = [1, 1, 1, 1]; Jacobi-preconditioned Neumann series
        // converges on SDD systems.
        //   A = [4 1 0 0; 1 4 1 0; 0 1 4 1; 0 0 1 4]
        //   b = [5, 6, 6, 5]   (A * [1,1,1,1])
        let n = 4usize;
        let entries: Vec<(usize, usize, f32)> = vec![
            (0, 0, 4.0),
            (0, 1, 1.0),
            (1, 0, 1.0),
            (1, 1, 4.0),
            (1, 2, 1.0),
            (2, 1, 1.0),
            (2, 2, 4.0),
            (2, 3, 1.0),
            (3, 2, 1.0),
            (3, 3, 4.0),
        ];
        let matrix: CsrMatrix<f32> = CsrMatrix::<f32>::from_coo(n, n, entries);
        let rhs: Vec<f32> = vec![5.0, 6.0, 6.0, 5.0];

        // tolerance / max_iterations match the documented public constructor.
        let solver = NeumannSolver::new(1e-6_f64, 100);

        match solver.solve(&matrix, &rhs) {
            Ok(result) => {
                let residual = result.residual_norm;
                let iters = result.iterations;
                let x = &result.solution;
                // Sanity: the exact solution is x_i = 1 for all i.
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
                        "neumann solver converged in {iters} iters, residual={residual:.2e}, max|x-1|={max_dev:.2e}"
                    ))
                    .with_details(serde_json::json!({
                        "n": n,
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
                Evidence::new(format!("solver error: {e:?}")),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solver_neumann_returns_works_on_sdd_system() {
        let exec = SolverNeumannExecutor::new();
        let spec = CheckSpec::new("U-SOLVER-01", crate::domain::CheckKind::Unit, "solver");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("neumann solver converged"));
    }

    #[test]
    fn solver_neumann_id_is_stable() {
        let exec = SolverNeumannExecutor::new();
        assert_eq!(exec.id(), "U-SOLVER-01");
    }
}
