//! U-HYB-10: BM25 hybrid search via RRF fusion.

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
        let texts = [
            "контрактная система принципы закупок",
            "обеспечение государственных нужд",
            "принципы открытости и ответственности",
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

        let query_tokens: Vec<&str> = "принципы закупок".split_whitespace().collect();
        let query_vec = embedder.embed("принципы закупок").unwrap_or_default();

        let bm25_results = bm25.search(&query_tokens, 3);
        let dense_results = dense.search(&query_vec, 3);
        let hybrid_results = rrf.search(&query_tokens, &query_vec, 3);

        let ok = !bm25_results.is_empty()
            && !dense_results.is_empty()
            && !hybrid_results.is_empty();

        let evidence = format!(
            "BM25={}, dense={}, hybrid={} results",
            bm25_results.len(),
            dense_results.len(),
            hybrid_results.len()
        );

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}
