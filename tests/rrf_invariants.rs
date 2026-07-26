//! P0.1: RRF dedup invariant test.
//!
//! The strategy audit flagged that C-RAG-01 returned duplicate IDs ["d1","d1"]
//! from RRF fusion and the test still passed. This module tests the RRF
//! invariant directly on the hybrid crate's RrfHybridIndex, independent of
//! VectorDB.
//!
//! Invariants checked after every RRF search:
//! 1. Unique result IDs (no duplicate documents from sparse+dense merge).
//! 2. Scores are finite (no NaN/Inf).
//! 3. Scores are sorted descending (best match first).
//! 4. Result count ≤ k (never returns more than requested).

#[cfg(test)]
mod tests {
    use ruvector_core::embeddings::HashEmbedding;
    use ruvector_core::EmbeddingProvider;
    use ruvector_hybrid::{Document, HybridSearch, RrfHybridIndex};

    fn build_docs(n: usize) -> Vec<Document> {
        let embedder = HashEmbedding::new(16);
        (0..n)
            .map(|i| {
                let text = format!("document {i} about procurement contracts article {i}");
                Document {
                    id: i,
                    tokens: text.split_whitespace().map(String::from).collect(),
                    vector: embedder.embed(&text).unwrap_or_default(),
                }
            })
            .collect()
    }

    #[test]
    fn rrf_results_have_unique_ids() {
        let docs = build_docs(10);
        let rrf = RrfHybridIndex::build(&docs);
        let query_tokens: Vec<&str> = "procurement contracts".split_whitespace().collect();
        let query_vec = HashEmbedding::new(16).embed("procurement contracts").unwrap_or_default();

        let results = rrf.search(&query_tokens, &query_vec, 5);

        // Invariant 1: unique IDs.
        let ids: Vec<usize> = results.iter().map(|r| r.id).collect();
        let unique: std::collections::HashSet<usize> = ids.iter().copied().collect();
        assert_eq!(
            ids.len(),
            unique.len(),
            "RRF returned duplicate IDs: {ids:?}"
        );
    }

    #[test]
    fn rrf_scores_are_finite() {
        let docs = build_docs(10);
        let rrf = RrfHybridIndex::build(&docs);
        let qt: Vec<&str> = "document 0".split_whitespace().collect();
        let qv = HashEmbedding::new(16).embed("document 0").unwrap_or_default();

        let results = rrf.search(&qt, &qv, 5);

        // Invariant 2: all scores finite.
        for r in &results {
            assert!(
                r.score.is_finite(),
                "RRF returned non-finite score {} for id {}",
                r.score,
                r.id
            );
        }
    }

    #[test]
    fn rrf_results_are_sorted_descending() {
        let docs = build_docs(10);
        let rrf = RrfHybridIndex::build(&docs);
        let qt: Vec<&str> = "procurement".split_whitespace().collect();
        let qv = HashEmbedding::new(16).embed("procurement").unwrap_or_default();

        let results = rrf.search(&qt, &qv, 5);

        // Invariant 3: sorted descending by score (best first).
        for w in results.windows(2) {
            assert!(
                w[0].score >= w[1].score,
                "RRF results not sorted: {} before {}",
                w[0].score,
                w[1].score
            );
        }
    }

    #[test]
    fn rrf_result_count_does_not_exceed_k() {
        let docs = build_docs(10);
        let rrf = RrfHybridIndex::build(&docs);
        let qt: Vec<&str> = "procurement".split_whitespace().collect();
        let qv = HashEmbedding::new(16).embed("procurement").unwrap_or_default();

        let results = rrf.search(&qt, &qv, 3);

        // Invariant 4: never more than k results.
        assert!(
            results.len() <= 3,
            "RRF returned {} results, expected ≤ 3",
            results.len()
        );
    }

    #[test]
    fn rrf_works_when_sparse_and_dense_overlap_completely() {
        // Edge case: the same document is top in both sparse and dense.
        // RRF must not duplicate it.
        let docs = build_docs(3);
        let rrf = RrfHybridIndex::build(&docs);
        // Query that exactly matches doc 0 tokens.
        let qt: Vec<&str> = "document 0 about procurement".split_whitespace().collect();
        let qv = HashEmbedding::new(16)
            .embed("document 0 about procurement")
            .unwrap_or_default();

        let results = rrf.search(&qt, &qv, 3);

        let ids: Vec<usize> = results.iter().map(|r| r.id).collect();
        let unique: std::collections::HashSet<usize> = ids.iter().copied().collect();
        assert_eq!(ids.len(), unique.len(), "duplicate IDs even on full overlap: {ids:?}");
        // Doc 0 must be in results.
        assert!(ids.contains(&0), "doc 0 should be in results: {ids:?}");
    }

    #[test]
    fn rrf_works_with_empty_sparse_channel() {
        // Negative branch: sparse query has zero token overlap.
        let docs = build_docs(5);
        let rrf = RrfHybridIndex::build(&docs);
        let qt: Vec<&str> = "zzzznonexistent".split_whitespace().collect();
        let qv = HashEmbedding::new(16).embed("document 0").unwrap_or_default();

        let results = rrf.search(&qt, &qv, 3);

        // Dense channel should still return results; RRF must not crash.
        // Results may be fewer than k if sparse contributed nothing.
        let ids: Vec<usize> = results.iter().map(|r| r.id).collect();
        let unique: std::collections::HashSet<usize> = ids.iter().copied().collect();
        assert_eq!(ids.len(), unique.len(), "duplicate IDs on empty sparse: {ids:?}");
    }
}
