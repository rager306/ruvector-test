//! U-EMB-PATH: HashEmbedding + VectorDB insert path.

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::types::VectorEntry;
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
        let hash_ok = {
            let e = HashEmbedding::new(1024);
            e.embed("тест").map(|v| v.len() == 1024).unwrap_or(false)
        };

        let vdb_ok = {
            let e = HashEmbedding::new(1024);
            let db = VectorDB::with_dimensions(1024).ok();
            match db {
                Some(db) => {
                    let v = e.embed("legal text").unwrap_or_default();
                    match db.insert(VectorEntry {
                        id: Some("1".to_string()),
                        vector: v,
                        metadata: None,
                    }) {
                        Ok(_vid) => true,
                        Err(_) => false,
                    }
                }
                None => false,
            }
        };

        let ok = hash_ok && vdb_ok;
        let evidence = format!(
            "HashEmbedding 1024d ok={hash_ok}, VectorDB+HNSW insert ok={vdb_ok} (NOTE: HashEmbedding is placeholder, not bge-m3)"
        );

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}
