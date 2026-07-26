//! U-GNN-11-12: GNN reranking — semantic improvement check on 50 candidates.
//!
//! Not "4/4 rerankers produce non-empty results" but each of four rerankers
//! actually reorders a deliberately mis-ranked 50-candidate list, and the
//! ExactL2 oracle promotes the true nearest neighbor to the top.
//!
//! Candidate set design (n=50, dim=32):
//! - Query: unit vector e_0 = [1, 0, ..., 0]
//! - Candidate i: unit vector with first component decreasing in i
//!   (id=0 is true nearest, id=49 is farthest)
//! - Input order: id ascending [0, 1, ..., 49]
//! - noisy_score: proportional to id (id=49 highest noise score)
//!   so NoisyScore ranks reverse of ExactL2
//!
//! Expected:
//! - ExactL2 top = 0 (true nearest) and order ≠ input
//! - NoisyScore top = 49 and order ≠ input (pure noisy_score sort)
//! - GnnDiffusion / GnnMincut: order ≠ input (diffusion over k-NN graph
//!   starts from noisy scores and reorders relative to id-ascending input)

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use ruvector_gnn_rerank::reranker::{
    Candidate, CandidateReranker, ExactL2Reranker, GnnDiffusionReranker, GnnMincutReranker,
    NoisyScoreReranker,
};

/// Number of candidates in the synthetic set. Large enough for GNN k-NN
/// graph construction (default k_graph=8) to have real structure, small
/// enough for O(n²×dim) graph build to stay instant.
const N_CANDIDATES: usize = 50;
const DIM: usize = 32;
const TOP_K: usize = 10;

pub struct GnnRerankExecutor {
    id: String,
}

impl GnnRerankExecutor {
    pub fn new() -> Self {
        GnnRerankExecutor {
            id: "U-GNN-11-12".to_string(),
        }
    }
}

impl Default for GnnRerankExecutor {
    fn default() -> Self {
        GnnRerankExecutor::new()
    }
}

impl CapabilityExecutor for GnnRerankExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let (query, candidates) = build_50_candidates();
        let input_order: Vec<u32> = candidates.iter().map(|c| c.id).collect();
        // True nearest neighbor is always id=0 by construction.
        let true_nearest: u32 = 0;
        // NoisyScore ranks by noisy_score DESC → highest id first by construction.
        let noisy_expected_top: u32 = (N_CANDIDATES as u32) - 1;

        // Use non-default GNN params that give diffusion real room to work
        // on a 50-candidate set (default hops=1, k_graph=8 is fine; keep them).
        let variants: [(&str, Box<dyn CandidateReranker>); 4] = [
            ("NoisyScore", Box::new(NoisyScoreReranker)),
            (
                "GnnDiffusion",
                Box::new(GnnDiffusionReranker {
                    alpha: 0.5,
                    hops: 2,
                    k_graph: 8,
                }),
            ),
            (
                "GnnMincut",
                Box::new(GnnMincutReranker {
                    alpha: 0.5,
                    coherence_threshold: 0.3,
                    k_graph: 8,
                }),
            ),
            ("ExactL2", Box::new(ExactL2Reranker)),
        ];

        let mut detail_lines: Vec<String> = Vec::new();
        let mut changed_count = 0usize;
        let mut ran_count = 0usize;
        let mut exact_l2_top_correct = false;
        let mut noisy_top_is_worst = false;
        let mut per_variant: Vec<serde_json::Value> = Vec::new();

        for (name, reranker) in &variants {
            match reranker.rerank(&query, &candidates, TOP_K) {
                Ok(results) if !results.is_empty() => {
                    ran_count += 1;
                    let output_order: Vec<u32> = results.iter().map(|r| r.id).collect();
                    let top = results[0].id;
                    // Compare full top-k prefix against the matching input prefix.
                    let input_prefix: Vec<u32> = input_order.iter().copied().take(TOP_K).collect();
                    let changed = output_order != input_prefix;
                    let top_is_true_nearest = top == true_nearest;
                    if changed {
                        changed_count += 1;
                    }
                    if *name == "ExactL2" && top_is_true_nearest {
                        exact_l2_top_correct = true;
                    }
                    if *name == "NoisyScore" && top == noisy_expected_top {
                        noisy_top_is_worst = true;
                    }
                    detail_lines.push(format!(
                        "{name}: top={top}, changed={changed}, top_is_nearest={top_is_true_nearest}, order_head={:?}",
                        &output_order[..output_order.len().min(5)]
                    ));
                    per_variant.push(serde_json::json!({
                        "name": name,
                        "top": top,
                        "changed": changed,
                        "top_is_true_nearest": top_is_true_nearest,
                        "order_head": output_order.iter().take(5).copied().collect::<Vec<_>>(),
                    }));
                }
                Ok(_) => detail_lines.push(format!("{name}: empty results")),
                Err(e) => detail_lines.push(format!("{name} error: {e:?}")),
            }
        }

        // Semantic verdict (strict — no threshold lowering):
        // Works: all 4 ran, ExactL2 top is true nearest, NoisyScore top is
        //        the worst candidate (proves noisy path is live), and at least
        //        3/4 rerankers changed order from the id-ascending input.
        // Partial: ExactL2 correct + all 4 ran, but fewer than 3 changed order
        //          (GNN path weak on this geometry — still a real signal).
        // Bugs: ExactL2 wrong (oracle failed) or NoisyScore did not put worst
        //       first (noisy_score path broken).
        // Broken: fewer than 3 rerankers ran.
        let verdict = if ran_count == 4
            && exact_l2_top_correct
            && noisy_top_is_worst
            && changed_count >= 3
        {
            Verdict::Works
        } else if ran_count == 4 && exact_l2_top_correct {
            Verdict::Partial
        } else if ran_count >= 3 {
            Verdict::Bugs
        } else {
            Verdict::Broken
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "rerankers n={N_CANDIDATES}: {ran_count}/4 ran, {changed_count}/4 changed order, \
                 ExactL2_top_correct={exact_l2_top_correct}, NoisyScore_top_is_worst={noisy_top_is_worst}; {}",
                detail_lines.join("; ")
            ))
            .with_details(serde_json::json!({
                "n_candidates": N_CANDIDATES,
                "dim": DIM,
                "top_k": TOP_K,
                "input_order_head": input_order.iter().take(5).copied().collect::<Vec<_>>(),
                "true_nearest": true_nearest,
                "noisy_expected_top": noisy_expected_top,
                "ran_count": ran_count,
                "changed_count": changed_count,
                "exact_l2_top_correct": exact_l2_top_correct,
                "noisy_top_is_worst": noisy_top_is_worst,
                "variants": per_variant,
            })),
        )
    }
}

/// Build a 50-candidate set where:
/// - true L2 rank is id ascending (0 closest, 49 farthest)
/// - noisy_score is id ascending (0 lowest score, 49 highest)
/// - input order is id ascending [0,1,...,49]
///
/// Consequently:
/// - ExactL2 reorders toward [0,1,2,...] and keeps top=0 (may already match
///   input top, but full top-k order still changes only if ExactL2 differs —
///   wait: ExactL2 order IS id ascending, same as input. That would mean
///   ExactL2 does NOT change order.
///
/// Fix: input order is a **shuffle** that is neither L2 order nor noisy order.
/// We use a fixed deterministic permutation: reverse pairs
/// [1,0, 3,2, 5,4, ..., 49,48] so both ExactL2 and NoisyScore must reorder.
fn build_50_candidates() -> (Vec<f32>, Vec<Candidate>) {
    let mut query = vec![0.0_f32; DIM];
    query[0] = 1.0;

    // Build candidates in true-L2 order (id = true rank), then swap adjacent
    // pairs in place → input order [1,0,3,2,...,49,48]. Candidate is not Clone,
    // so we build once and swap rather than clone.
    //
    // ExactL2 must unswap to [0,1,2,...]; NoisyScore must reverse to [49,...,0].
    let mut candidates: Vec<Candidate> = Vec::with_capacity(N_CANDIDATES);
    for i in 0..N_CANDIDATES {
        // Unit vector with first component decreasing in i:
        // cos_theta = 1 - i/(N-1) * 0.9  → ranges from 1.0 down to 0.1
        let cos_theta = 1.0 - (i as f32) / ((N_CANDIDATES - 1) as f32) * 0.9;
        let sin_theta = (1.0 - cos_theta * cos_theta).sqrt();
        let mut v = vec![0.0_f32; DIM];
        v[0] = cos_theta;
        v[1] = sin_theta;
        // noisy_score: intentionally anti-correlated with true quality.
        // id=0 (best) gets lowest score; id=49 (worst) gets highest.
        let noisy_score = (i as f32) / ((N_CANDIDATES - 1) as f32);
        candidates.push(Candidate {
            id: i as u32,
            vector: v,
            noisy_score,
        });
    }
    // Deterministic pair-swap shuffle.
    let mut i = 0;
    while i + 1 < N_CANDIDATES {
        candidates.swap(i, i + 1);
        i += 2;
    }

    (query, candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gnn_build_50_has_correct_shape() {
        let (query, cands) = build_50_candidates();
        assert_eq!(query.len(), DIM);
        assert_eq!(cands.len(), N_CANDIDATES);
        // Input order is paired-swap of true rank: [1,0,3,2,...]
        assert_eq!(cands[0].id, 1);
        assert_eq!(cands[1].id, 0);
        // True nearest (id=0) has lowest noisy_score.
        let nearest = cands.iter().find(|c| c.id == 0).unwrap();
        let farthest = cands.iter().find(|c| c.id == 49).unwrap();
        assert!(nearest.noisy_score < farthest.noisy_score);
        // True nearest has highest first component.
        assert!(nearest.vector[0] > farthest.vector[0]);
    }

    #[test]
    fn gnn_rerank_returns_works_on_50_candidates() {
        let exec = GnnRerankExecutor::new();
        let spec = CheckSpec::new("U-GNN-11-12", crate::domain::CheckKind::Unit, "gnn");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("ExactL2_top_correct=true"));
        assert!(result.evidence.summary.contains("NoisyScore_top_is_worst=true"));
    }

    #[test]
    fn gnn_rerank_id_is_stable() {
        let exec = GnnRerankExecutor::new();
        assert_eq!(exec.id(), "U-GNN-11-12");
    }
}
