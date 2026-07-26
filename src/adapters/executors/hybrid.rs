//! U-HYB-10: BM25 hybrid search — semantic ranking quality check.
//!
//! Not "returns non-empty results" but "ranks the relevant document above
//! distractors". Three docs: one clearly relevant to the query (high token
//! overlap), two distractors. Assert the top result is the relevant doc.

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::EmbeddingProvider;
use ruvector_hybrid::{
    Bm25Index, Document, DenseSearch, FlatDenseIndex, HybridSearch, RrfHybridIndex, SparseSearch,
};

pub struct Bm25HybridExecutor {
    id: String,
}

impl Bm25HybridExecutor {
    pub fn new() -> Self {
        Bm25HybridExecutor {
            id: "U-HYB-10".to_string(),
        }
    }
}

impl Default for Bm25HybridExecutor {
    fn default() -> Self {
        Bm25HybridExecutor::new()
    }
}

impl CapabilityExecutor for Bm25HybridExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let embedder = HashEmbedding::new(16);

        // Three documents with known relevance to the query
        // "принципы закупок" (procurement principles):
        //   doc 0 — high token overlap (contains both "принципы" and "закупок")
        //   doc 1 — partial overlap (contains "принципы" only)
        //   doc 2 — no overlap (completely different topic)
        // BM25 must rank doc 0 above the others.
        let texts = [
            "контрактная система принципы закупок",  // relevant
            "принципы открытости и ответственности", // partial
            "обеспечение государственных нужд",       // distractor
        ];
        let docs: Vec<Document> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| Document {
                id: i,
                tokens: t.split_whitespace().map(String::from).collect(),
                vector: embedder.embed(t).unwrap_or_default(),
            })
            .collect();

        let bm25 = Bm25Index::build(&docs);
        let dense = FlatDenseIndex::build(&docs);
        let rrf = RrfHybridIndex::build(&docs);

        let query = "принципы закупок";
        let query_tokens: Vec<&str> = query.split_whitespace().collect();
        let query_vec = embedder.embed(query).unwrap_or_default();

        let bm25_results = bm25.search(&query_tokens, 3);
        let dense_results = dense.search(&query_vec, 3);
        let hybrid_results = rrf.search(&query_tokens, &query_vec, 3);

        // Semantic assertion: BM25 top result must be doc 0 (the relevant one).
        // Hybrid top result should also be doc 0 (RRF preserves BM25 ranking
        // when dense is weak, which HashEmbedding is).
        let bm25_top = bm25_results.first().map(|r| r.id);
        let hybrid_top = hybrid_results.first().map(|r| r.id);
        let bm25_correct = bm25_top == Some(0);
        let hybrid_correct = hybrid_top == Some(0);
        let all_nonempty = !bm25_results.is_empty()
            && !dense_results.is_empty()
            && !hybrid_results.is_empty();

        let verdict = if bm25_correct && hybrid_correct {
            Verdict::Works
        } else if bm25_correct && all_nonempty {
            Verdict::Partial // BM25 correct but hybrid ranking off
        } else if all_nonempty {
            Verdict::Bugs // results exist but ranking is wrong
        } else {
            Verdict::Broken
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "BM25 top={bm25_top:?} (must be 0), hybrid top={hybrid_top:?} (must be 0); \
                 BM25={}, dense={}, hybrid={} results",
                bm25_results.len(),
                dense_results.len(),
                hybrid_results.len()
            ))
            .with_details(serde_json::json!({
                "query": query,
                "bm25_top": bm25_top,
                "hybrid_top": hybrid_top,
                "bm25_correct": bm25_correct,
                "hybrid_correct": hybrid_correct,
                "bm25_ids": bm25_results.iter().map(|r| r.id).collect::<Vec<_>>(),
                "hybrid_ids": hybrid_results.iter().map(|r| r.id).collect::<Vec<_>>(),
            })),
        )
    }
}
