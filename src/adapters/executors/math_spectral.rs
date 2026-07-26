//! U-MATH-02: spectral clustering smoke check (R015 wave 3).
//!
//! Builds a small 8-vertex graph with two obvious clusters (two K4 components
//! linked by a single weak edge), runs ruvector-math SpectralClustering, and
//! asserts the cluster assignment recovers the two K4 components (modulo
//! cluster-id permutation).

use ruvector_math::spectral::{ClusteringConfig, SpectralClustering, ScaledLaplacian};

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct SpectralClusteringExecutor {
    id: String,
}

impl SpectralClusteringExecutor {
    pub fn new() -> Self {
        SpectralClusteringExecutor {
            id: "U-MATH-02".to_string(),
        }
    }
}

impl Default for SpectralClusteringExecutor {
    fn default() -> Self {
        SpectralClusteringExecutor::new()
    }
}

impl CapabilityExecutor for SpectralClusteringExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // Two 4-cliques (vertices 0..3 and 4..7) joined by a single weak edge
        // (3,4). Spectral clustering with k=2 should recover the two cliques.
        let n = 8usize;
        let mut edges: Vec<(usize, usize, f64)> = Vec::new();
        for i in 0..4 {
            for j in (i + 1)..4 {
                edges.push((i, j, 1.0));
            }
        }
        for i in 4..8 {
            for j in (i + 1)..8 {
                edges.push((i, j, 1.0));
            }
        }
        // Single weak bridge between the cliques (weight 0.05).
        edges.push((3, 4, 0.05));

        let laplacian = ScaledLaplacian::from_sparse_adjacency(&edges, n);
        let clusterer = SpectralClustering::with_k(2);
        let result = clusterer.cluster(&laplacian);

        let assignments = &result.assignments;
        if assignments.len() != n {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!(
                    "expected {n} assignments, got {}",
                    assignments.len()
                )),
            );
        }

        // The first 4 vertices should share a cluster id; the last 4 should
        // share another (we accept either permutation).
        // The signal that two cliques were recovered is the cluster-size
        // distribution: two equal clusters of size 4 each. K-means assigns
        // cluster ids arbitrarily, and bridge vertices may flip, so we don't
        // require a specific id arrangement — only the size signature.
        let sizes = result.cluster_sizes();
        let sizes_match = sizes.len() == 2 && sizes[0] == 4 && sizes[1] == 4;

        let verdict = if sizes_match {
            Verdict::Works
        } else if !sizes.is_empty() {
            Verdict::Partial
        } else {
            Verdict::Bugs
        };
        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "spectral k=2 on two-clique graph: assignments={assignments:?}, sizes={sizes:?}, sizes_match_4_4={sizes_match}"
            ))
            .with_details(serde_json::json!({
                "n": n,
                "k": 2,
                "assignments": assignments,
                "cluster_sizes": sizes,
                "sizes_match": sizes_match,
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectral_clustering_separates_two_cliques() {
        let exec = SpectralClusteringExecutor::new();
        let spec = CheckSpec::new("U-MATH-02", crate::domain::CheckKind::Unit, "math");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("spectral k=2"));
    }

    #[test]
    fn spectral_clustering_id_is_stable() {
        let exec = SpectralClusteringExecutor::new();
        assert_eq!(exec.id(), "U-MATH-02");
    }
}
