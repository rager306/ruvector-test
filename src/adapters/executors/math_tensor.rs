//! U-MATH-04: tensor network contraction — semantic correctness check.
//!
//! Not "contract_all returns a number" but "the contraction of two matrices
//! over a shared leg produces the correct matrix product". Build a 2-node
//! network (A: 2x3, B: 3x2) with a shared "k" leg, contract, and assert the
//! resulting 2x2 tensor matches the hand-computed A·B matrix product.

use ruvector_math::tensor_networks::TensorNetwork;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct TensorCpExecutor {
    id: String,
}

impl TensorCpExecutor {
    pub fn new() -> Self {
        TensorCpExecutor {
            id: "U-MATH-04".to_string(),
        }
    }
}

impl Default for TensorCpExecutor {
    fn default() -> Self {
        TensorCpExecutor::new()
    }
}

impl CapabilityExecutor for TensorCpExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // A is 2x3 (legs: "i" open, "k" contracted), row-major.
        //   A = [[1, 2, 3],
        //        [4, 5, 6]]
        // B is 3x2 (legs: "k" contracted, "j" open), row-major.
        //   B = [[7,  8],
        //        [9,  10],
        //        [11, 12]]
        // C = A·B is 2x2:
        //   C[0][0] = 1*7 + 2*9 + 3*11  = 58
        //   C[0][1] = 1*8 + 2*10 + 3*12 = 64
        //   C[1][0] = 4*7 + 5*9 + 6*11  = 139
        //   C[1][1] = 4*8 + 5*10 + 6*12 = 154
        let a_data = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let b_data = vec![7.0, 8.0, 9.0, 10.0, 11.0, 12.0];
        let expected = vec![58.0, 64.0, 139.0, 154.0];

        let mut net = TensorNetwork::new();
        let id_a = net.add_node(
            a_data,
            vec![2, 3],
            vec!["i".to_string(), "k".to_string()],
        );
        let id_b = net.add_node(
            b_data,
            vec![3, 2],
            vec!["k".to_string(), "j".to_string()],
        );

        // Contract A and B over the shared "k" leg → 2x2 result.
        let result_id = match net.contract(id_a, id_b) {
            Some(id) => id,
            None => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new("contract returned None (no matching leg found)"),
                );
            }
        };

        let result_node = match net.get_node(result_id) {
            Some(n) => n,
            None => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new("result node not found after contraction"),
                );
            }
        };

        let actual = &result_node.data;
        if actual.len() != expected.len() {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!(
                    "contracted tensor has {} entries, expected {}",
                    actual.len(),
                    expected.len()
                )),
            );
        }

        let mut max_err = 0.0_f64;
        let mut mismatches = 0usize;
        for (_i, (&got, &exp)) in actual.iter().zip(expected.iter()).enumerate() {
            let err = (got - exp).abs();
            if err > 1e-9 {
                mismatches += 1;
            }
            if err > max_err {
                max_err = err;
            }
        }

        // Semantic verdict:
        // Works: contraction matches hand-computed A·B exactly (mismatches=0)
        // Bugs: result has right shape but wrong values
        // Broken: contraction failed or wrong shape
        let verdict = if mismatches == 0 {
            Verdict::Works
        } else {
            Verdict::Bugs
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "tensor network contraction A(2x3)·B(3x2): mismatches={mismatches}, max_err={max_err:.2e}; \
                 result={actual:?}, expected={expected:?}"
            ))
            .with_details(serde_json::json!({
                "a_shape": [2, 3],
                "b_shape": [3, 2],
                "result_shape": result_node.leg_dims,
                "result": actual,
                "expected": expected,
                "mismatches": mismatches,
                "max_error": max_err,
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tensor_contraction_matches_matrix_product() {
        let exec = TensorCpExecutor::new();
        let spec = CheckSpec::new("U-MATH-04", crate::domain::CheckKind::Unit, "tensor");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("mismatches=0"));
    }

    #[test]
    fn tensor_cp_id_is_stable() {
        let exec = TensorCpExecutor::new();
        assert_eq!(exec.id(), "U-MATH-04");
    }
}
