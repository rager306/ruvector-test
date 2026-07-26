//! U-MATH-03: tropical matrix multiplication smoke check (R015 wave 3).
//!
//! Builds two small tropical matrices (max-plus algebra: a ⊗ b = max(a + b),
//! the crate's default convention), multiplies via ruvector-math
//! tropical::matrix, and asserts the product matches the hand-computed
//! tropical matrix product. Proves the tropical algebra surface compiles
//! and returns correct answers.

use ruvector_math::tropical::TropicalMatrix;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct TropicalMatrixExecutor {
    id: String,
}

impl TropicalMatrixExecutor {
    pub fn new() -> Self {
        TropicalMatrixExecutor {
            id: "U-MATH-03".to_string(),
        }
    }
}

impl Default for TropicalMatrixExecutor {
    fn default() -> Self {
        TropicalMatrixExecutor::new()
    }
}

impl CapabilityExecutor for TropicalMatrixExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // Two 3x3 tropical matrices. Tropical product (min-plus) is:
        //   (A ⊗ B)[i][j] = min_k (A[i][k] + B[k][j])
        let a = TropicalMatrix::from_rows(vec![
            vec![1.0, 2.0, 3.0],
            vec![4.0, 5.0, 6.0],
            vec![7.0, 8.0, 9.0],
        ]);
        let b = TropicalMatrix::from_rows(vec![
            vec![0.0, 1.0, 2.0],
            vec![3.0, 4.0, 5.0],
            vec![6.0, 7.0, 8.0],
        ]);

        let product = a.mul(&b);
        let (rows, cols) = product.dims();

        // Hand-computed max-plus product for these matrices:
        // (A ⊗ B)[i][j] = max_k (A[i][k] + B[k][j])
        // (A ⊗ B)[0][0] = max(1+0, 2+3, 3+6) = max(1, 5, 9) = 9
        // (A ⊗ B)[0][1] = max(1+1, 2+4, 3+7) = max(2, 6, 10) = 10
        // (A ⊗ B)[0][2] = max(1+2, 2+5, 3+8) = max(3, 7, 11) = 11
        // (A ⊗ B)[1][0] = max(4+0, 5+3, 6+6) = max(4, 8, 12) = 12
        // (A ⊗ B)[1][1] = max(4+1, 5+4, 6+7) = max(5, 9, 13) = 13
        // (A ⊗ B)[1][2] = max(4+2, 5+5, 6+8) = max(6, 10, 14) = 14
        // (A ⊗ B)[2][0] = max(7+0, 8+3, 9+6) = max(7, 11, 15) = 15
        // (A ⊗ B)[2][1] = max(7+1, 8+4, 9+7) = max(8, 12, 16) = 16
        // (A ⊗ B)[2][2] = max(7+2, 8+5, 9+8) = max(9, 13, 17) = 17
        let expected = vec![
            vec![9.0, 10.0, 11.0],
            vec![12.0, 13.0, 14.0],
            vec![15.0, 16.0, 17.0],
        ];

        let mut actual: Vec<Vec<f64>> = Vec::with_capacity(rows);
        for i in 0..rows {
            let mut row = Vec::with_capacity(cols);
            for j in 0..cols {
                row.push(product.get(i, j));
            }
            actual.push(row);
        }

        let mut max_err: f64 = 0.0;
        let mut mismatches = 0usize;
        for i in 0..rows {
            for j in 0..cols {
                let err = (actual[i][j] - expected[i][j]).abs();
                if err > 1e-9 {
                    mismatches += 1;
                }
                if err > max_err {
                    max_err = err;
                }
            }
        }

        let verdict = if mismatches == 0 {
            Verdict::Works
        } else if max_err < 1e-3 {
            Verdict::Partial
        } else {
            Verdict::Bugs
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "tropical 3x3 product computed; mismatches={mismatches}, max_err={max_err:.2e}"
            ))
            .with_details(serde_json::json!({
                "rows": rows,
                "cols": cols,
                "mismatches": mismatches,
                "max_error": max_err,
                "actual": actual,
                "expected": expected,
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tropical_matrix_product_matches_hand_computed() {
        let exec = TropicalMatrixExecutor::new();
        let spec = CheckSpec::new("U-MATH-03", crate::domain::CheckKind::Unit, "math");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("tropical 3x3 product"));
    }

    #[test]
    fn tropical_matrix_id_is_stable() {
        let exec = TropicalMatrixExecutor::new();
        assert_eq!(exec.id(), "U-MATH-03");
    }
}
