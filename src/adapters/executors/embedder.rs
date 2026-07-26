//! U-EMB-PATH: HashEmbedding + VectorDB — semantic property check.
//!
//! Not "dim=1024 and insert ok" but three properties that prove the embedding
//! path actually works:
//! 1. Determinism: same input → same output (embed twice, assert identical).
//! 2. Sensitivity: different inputs → different outputs.
//! 3. Search: insert both embeddings into VectorDB, query with the first,
//!    assert the top result is the first vector itself.

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::types::{SearchQuery, VectorEntry};
use ruvector_core::vector_db::VectorDB;
use ruvector_core::EmbeddingProvider;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct EmbedderPathExecutor {
    id: String,
}

impl EmbedderPathExecutor {
    pub fn new() -> Self {
        EmbedderPathExecutor {
            id: "U-EMB-PATH".to_string(),
        }
    }
}

impl Default for EmbedderPathExecutor {
    fn default() -> Self {
        EmbedderPathExecutor::new()
    }
}

impl CapabilityExecutor for EmbedderPathExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let dim = 1024usize;
        let embedder = HashEmbedding::new(dim);

        // (1) Determinism: embed the same text twice → identical vectors.
        let text_a = "legal contract text for embedding test";
        let text_b = "completely different topic about quantum physics";
        let emb_a1 = match embedder.embed(text_a) {
            Ok(v) if v.len() == dim => v,
            Ok(v) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("embed dim mismatch: {} != {dim}", v.len())),
                );
            }
            Err(e) => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("embed error: {e:?}")),
                );
            }
        };
        let emb_a2 = embedder.embed(text_a).unwrap_or_default();
        let deterministic = emb_a1 == emb_a2;

        // (2) Sensitivity: different texts → different vectors.
        let emb_b = embedder.embed(text_b).unwrap_or_default();
        let sensitive = emb_a1 != emb_b;

        // (3) Search: insert both into VectorDB, query with emb_a1, top must
        // be the first vector (id="a").
        let search_ok = match VectorDB::with_dimensions(dim) {
            Ok(db) => {
                let insert_a = db.insert(VectorEntry {
                    id: Some("a".to_string()),
                    vector: emb_a1.clone(),
                    metadata: None,
                });
                let insert_b = db.insert(VectorEntry {
                    id: Some("b".to_string()),
                    vector: emb_b.clone(),
                    metadata: None,
                });
                match (insert_a, insert_b) {
                    (Ok(_), Ok(_)) => {
                        match db.search(SearchQuery {
                            vector: emb_a1.clone(),
                            k: 2,
                            filter: None,
                            ef_search: None,
                        }) {
                            Ok(results) if !results.is_empty() => {
                                results[0].id == "a"
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                }
            }
            Err(_) => false,
        };

        // Works: all three properties hold.
        // Partial: determinism + sensitivity but search fails.
        // Bugs: determinism fails (embedding is broken at the core).
        // Broken: embed failed (already returned above).
        let verdict = if deterministic && sensitive && search_ok {
            Verdict::Works
        } else if deterministic && sensitive {
            Verdict::Partial
        } else if deterministic {
            Verdict::Bugs // deterministic but not sensitive — constant embedding
        } else {
            Verdict::Broken // non-deterministic — broken embedder
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "embedder properties: deterministic={deterministic}, \
                 sensitive={sensitive}, search_top_is_self={search_ok} \
                 (NOTE: HashEmbedding is placeholder, not bge-m3)"
            ))
            .with_details(serde_json::json!({
                "dim": dim,
                "deterministic": deterministic,
                "sensitive": sensitive,
                "search_ok": search_ok,
            })),
        )
    }
}
