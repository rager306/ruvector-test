//! C-SOLVER-01: composite that chains ruvector-solver's Neumann-series solver
//! with a graph-derived system (R015 wave 1, R012 composite pattern).
//!
//! Builds a small 4-node directed graph, constructs its Laplacian-like sparse
//! matrix, solves the resulting SDD system via NeumannSolver, and asserts the
//! stationary-like solution is uniform (each x_i ≈ 1.0). The composite proves
//! the solver composes with graph construction logic — a building block for
//! later spectral-graph scenarios.

use ruvector_solver::neumann::NeumannSolver;
use ruvector_solver::types::CsrMatrix;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct CSolverCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CSolverCompositeExecutor {
    pub fn new() -> Self {
        CSolverCompositeExecutor {
            id: "C-SOLVER-01".to_string(),
            dependencies: vec!["U-SOLVER-01".to_string(), "U-CYPHER-13".to_string()],
        }
    }
}

impl Default for CSolverCompositeExecutor {
    fn default() -> Self {
        CSolverCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CSolverCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // 4-node directed cycle: 0 -> 1 -> 2 -> 3 -> 0. Degree matrix D = 2*I,
        // adjacency A has 1 on each edge. Laplacian-like system: L x = b where
        // L = D + I (strictly diagonally dominant), b chosen so the exact
        // solution is x = [1, 1, 1, 1].
        let n = 4usize;
        // Build A from the cycle graph and add 2*I to make L SDD:
        //   L[i][i] = 2 + 1 = 3
        //   L[i][next] = 1, L[i][prev] = 1
        let mut entries: Vec<(usize, usize, f32)> = Vec::new();
        for i in 0..n {
            entries.push((i, i, 3.0));
            entries.push((i, (i + 1) % n, 1.0));
            entries.push((i, (i + n - 1) % n, 1.0));
        }
        let matrix: CsrMatrix<f32> = CsrMatrix::<f32>::from_coo(n, n, entries);

        // b such that L * [1,1,1,1] = b: each row sums to 5.
        let rhs: Vec<f32> = vec![5.0; n];

        let solver = NeumannSolver::new(1e-6_f64, 100);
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
                        "composite solver+graph: n={n}, {iters} iters, residual={residual:.2e}, max|x-1|={max_dev:.2e}"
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
                Evidence::new(format!("composite solver error: {e:?}")),
            ),
        }
    }
}

impl CompositeExecutor for CSolverCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_solver_returns_works_on_cycle_graph() {
        let exec = CSolverCompositeExecutor::new();
        let spec = CheckSpec::new("C-SOLVER-01", crate::domain::CheckKind::Composite, "solver");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("composite solver+graph"));
    }

    #[test]
    fn composite_solver_id_is_stable() {
        let exec = CSolverCompositeExecutor::new();
        assert_eq!(exec.id(), "C-SOLVER-01");
    }

    #[test]
    fn composite_solver_dependencies_match_registry() {
        let exec = CSolverCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-SOLVER-01", "U-CYPHER-13"]);
    }
}
