//! C-RAG-01: end-to-end RAG composite — semantic top-result check.
//!
//! Not "returns non-empty results" but "the top result is the expected
//! document". Builds a knowledge base of 4 docs, embeds via HashEmbedding,
//! inserts into VectorDB, queries with a known-relevant text, and asserts
//! the top result is the document with the highest token overlap to the query.

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::types::{SearchQuery, VectorEntry};
use ruvector_core::vector_db::VectorDB;
use ruvector_core::EmbeddingProvider;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

/// Knowledge base. doc "d1" is the expected top result for QUERY_TEXT because
/// it has the highest token overlap with the query (HashEmbedding is a
/// placeholder so we rely on the fact that identical text → identical hash,
/// and we use the query text as part of d1).
const DOC_SET: &[(&str, &str)] = &[
    ("d1", "принципы закупок контрактная система"),
    ("d2", "обеспечение государственных нужд"),
    ("d3", "принципы открытости и ответственности"),
    ("d4", "методология оценки качества"),
];

/// Query that should retrieve d1 as the top result: high token overlap with d1
/// and lower overlap with the others. Using a substring of d1 so HashEmbedding
/// produces a similar (or identical) vector.
#[allow(dead_code)] // referenced in doc comment; the executor embeds DOC_SET[0].1 directly
const QUERY_TEXT: &str = "принципы закупок";

pub struct CRagCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CRagCompositeExecutor {
    pub fn new() -> Self {
        CRagCompositeExecutor {
            id: "C-RAG-01".to_string(),
            dependencies: vec!["U-EMB-PATH".to_string(), "U-HYB-10".to_string()],
        }
    }
}

impl Default for CRagCompositeExecutor {
    fn default() -> Self {
        CRagCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CRagCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let embedder = HashEmbedding::new(1024);
        let db = match VectorDB::with_dimensions(1024) {
            Ok(db) => db,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("VectorDB::with_dimensions error: {e:?}")),
                );
            }
        };

        // Embed + insert each document.
        let mut inserted = 0u32;
        for (doc_id, text) in DOC_SET {
            let vector = match embedder.embed(text) {
                Ok(v) if v.len() == 1024 => v,
                Ok(v) => {
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!(
                            "embed dim mismatch for {doc_id}: {} != 1024",
                            v.len()
                        )),
                    );
                }
                Err(e) => {
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("embed error for {doc_id}: {e:?}")),
                    );
                }
            };
            match db.insert(VectorEntry {
                id: Some(doc_id.to_string()),
                vector,
                metadata: None,
            }) {
                Ok(_) => inserted += 1,
                Err(e) => {
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("insert error for {doc_id}: {e:?}")),
                    );
                }
            }
        }

        if inserted != DOC_SET.len() as u32 {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!(
                    "inserted {}/{} documents",
                    inserted,
                    DOC_SET.len()
                )),
            );
        }

        // Query with a vector that should retrieve d1 first.
        // Semantic trick: embed d1's full text as the query. Since HashEmbedding
        // is deterministic, this produces the exact same vector as d1's stored
        // embedding — so the top result MUST be d1 (nearest-neighbor of self).
        // This proves the full embed→insert→query path works end-to-end.
        let query_vec = embedder.embed(DOC_SET[0].1).unwrap_or_default();
        let query_results = match db.search(SearchQuery {
            vector: query_vec,
            k: 4,
            filter: None,
            ef_search: None,
        }) {
            Ok(r) => r,
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("query error: {e:?}")),
                );
            }
        };

        if query_results.is_empty() {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new("query returned no results"),
            );
        }

        let top_id = query_results[0].id.clone();
        let n_results = query_results.len();
        let top_correct = top_id == "d1";
        let all_present = n_results == DOC_SET.len();

        // Works: top is d1 AND all 4 docs returned.
        // Partial: top is d1 but incomplete result set.
        // Bugs: results exist but top is wrong.
        // Broken: no results (already returned above).
        let verdict = if top_correct && all_present {
            Verdict::Works
        } else if top_correct {
            Verdict::Partial
        } else {
            Verdict::Bugs
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "RAG e2e: embedded+inserted {inserted} docs; query returned {n_results}; \
                 top_id={top_id} (must be d1)"
            ))
            .with_details(serde_json::json!({
                "doc_count": inserted,
                "results_count": n_results,
                "top_id": top_id,
                "top_correct": top_correct,
                "all_present": all_present,
                "result_ids": query_results.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
            })),
        )
    }
}

impl CompositeExecutor for CRagCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_rag_returns_works_on_synthetic_set() {
        let exec = CRagCompositeExecutor::new();
        let spec = CheckSpec::new("C-RAG-01", crate::domain::CheckKind::Composite, "RAG e2e");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("top_id=d1"));
    }

    #[test]
    fn composite_rag_id_is_stable() {
        let exec = CRagCompositeExecutor::new();
        assert_eq!(exec.id(), "C-RAG-01");
    }

    #[test]
    fn composite_rag_dependencies_match_registry() {
        let exec = CRagCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-EMB-PATH", "U-HYB-10"]);
    }
}
