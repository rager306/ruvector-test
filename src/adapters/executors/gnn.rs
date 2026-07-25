//! U-GNN-11-12: four CandidateReranker implementations.

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use ruvector_gnn_rerank::reranker::{
    Candidate, CandidateReranker, ExactL2Reranker, GnnDiffusionReranker, GnnMincutReranker,
    NoisyScoreReranker,
};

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
        let query: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
        let candidates = vec![
            Candidate {
                id: 2,
                vector: vec![0.1, 0.9, 0.0, 0.0],
                noisy_score: 0.9,
            },
            Candidate {
                id: 1,
                vector: vec![0.3, 0.7, 0.0, 0.0],
                noisy_score: 0.7,
            },
            Candidate {
                id: 0,
                vector: vec![0.95, 0.05, 0.0, 0.0],
                noisy_score: 0.1,
            },
        ];

        let variants: [(&str, Box<dyn CandidateReranker>); 4] = [
            ("NoisyScore", Box::new(NoisyScoreReranker)),
            ("GnnDiffusion", Box::new(GnnDiffusionReranker::default())),
            ("GnnMincut", Box::new(GnnMincutReranker::default())),
            ("ExactL2", Box::new(ExactL2Reranker)),
        ];

        let mut ok_count = 0;
        let mut detail_lines: Vec<String> = Vec::new();
        for (name, reranker) in &variants {
            match reranker.rerank(&query, &candidates, 3) {
                Ok(results) => {
                    let top = results.first().map(|x| x.id).unwrap_or(999);
                    let runs = !results.is_empty();
                    if runs {
                        ok_count += 1;
                    }
                    detail_lines.push(format!(
                        "{name}: top id={top}, n={}",
                        results.len()
                    ));
                }
                Err(e) => detail_lines.push(format!("{name} error: {e:?}")),
            }
        }

        let evidence = format!(
            "{ok_count}/4 reranker variants executed; {}",
            detail_lines.join("; ")
        );

        RunResult::new(
            self.id.clone(),
            if ok_count == 4 { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}
