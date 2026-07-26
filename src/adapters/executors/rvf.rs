//! RVF store executors (U-RVF-01 create+search, U-RVF-04 persistence).
//!
//! Semantic checks: not "store exists" but "store retrieves the correct
//! nearest neighbor". Both executors insert known vectors with known
//! similarity relationships, query, and assert ranking order.

use std::path::PathBuf;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use super::{clean_path, tmp_path};

/// U-RVF-01: create a store, insert 3 vectors with known cosine relationships,
/// query with the first vector, and assert the nearest neighbor is the query
/// itself (id=1) and the second-nearest is the most similar remaining vector
/// (id=2, not id=3). This proves the store does similarity search, not just
/// storage.
pub struct RvfCreateExecutor {
    id: String,
}

impl RvfCreateExecutor {
    pub fn new() -> Self {
        RvfCreateExecutor {
            id: "U-RVF-01".to_string(),
        }
    }
}

impl Default for RvfCreateExecutor {
    fn default() -> Self {
        RvfCreateExecutor::new()
    }
}

impl CapabilityExecutor for RvfCreateExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let path: PathBuf = tmp_path("rvf_create.rvtext");
        clean_path(&path);

        // Use a small dimension so the test is fast and the vectors are
        // hand-constructible with known cosine relationships.
        //
        // v1 = [1, 0, 0, 0]  (query)
        // v2 = [0.9, 0.1, 0, 0]  (very similar to v1 — should be 2nd nearest)
        // v3 = [0, 1, 0, 0]  (orthogonal to v1 — should be 3rd)
        // Cosine(v1, v1) = 1.0, Cosine(v1, v2) ≈ 0.99, Cosine(v1, v3) = 0.0
        let dim = 4usize;
        let options = RvfOptions {
            dimension: dim as u16,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };

        let result = match RvfStore::create(&path, options) {
            Ok(mut store) => {
                let v1: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
                let v2: Vec<f32> = vec![0.9, 0.1, 0.0, 0.0];
                let v3: Vec<f32> = vec![0.0, 1.0, 0.0, 0.0];
                let ingest = store.ingest_batch(
                    &[v1.as_slice(), v2.as_slice(), v3.as_slice()],
                    &[1, 2, 3],
                    None,
                );
                match ingest {
                    Ok(ir) if ir.accepted == 3 => {
                        // Query with v1 — nearest should be id=1, second id=2.
                        match store.query(&v1, 3, &QueryOptions::default()) {
                            Ok(rs) if rs.len() >= 2 => {
                                let top_id = rs[0].id;
                                let second_id = rs[1].id;
                                let top_correct = top_id == 1;
                                let second_correct = second_id == 2;
                                let verdict = if top_correct && second_correct {
                                    Verdict::Works
                                } else if top_correct {
                                    Verdict::Partial
                                } else {
                                    Verdict::Bugs
                                };
                                let _ = store.close();
                                RunResult::new(
                                    self.id.clone(),
                                    verdict,
                                    Evidence::new(format!(
                                        "similarity search: top_id={top_id} (must be 1), second_id={second_id} (must be 2), n={}",
                                        rs.len()
                                    ))
                                    .with_details(serde_json::json!({
                                        "dim": dim,
                                        "ingested": 3,
                                        "top_id": top_id,
                                        "second_id": second_id,
                                        "top_correct": top_correct,
                                        "second_correct": second_correct,
                                        "results": rs.iter().map(|r| {
                                            serde_json::json!({"id": r.id, "distance": r.distance})
                                        }).collect::<Vec<_>>(),
                                    })),
                                )
                            }
                            Ok(rs) => {
                                let _ = store.close();
                                RunResult::new(
                                    self.id.clone(),
                                    Verdict::Broken,
                                    Evidence::new(format!(
                                        "query returned {} results, expected >=2",
                                        rs.len()
                                    )),
                                )
                            }
                            Err(e) => {
                                let _ = store.close();
                                RunResult::new(
                                    self.id.clone(),
                                    Verdict::Broken,
                                    Evidence::new(format!("query error: {e:?}")),
                                )
                            }
                        }
                    }
                    Ok(ir) => {
                        let _ = store.close();
                        RunResult::new(
                            self.id.clone(),
                            Verdict::Broken,
                            Evidence::new(format!(
                                "ingest accepted {} of 3 vectors",
                                ir.accepted
                            )),
                        )
                    }
                    Err(e) => {
                        let _ = store.close();
                        RunResult::new(
                            self.id.clone(),
                            Verdict::Broken,
                            Evidence::new(format!("ingest error: {e:?}")),
                        )
                    }
                }
            }
            Err(e) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("create error: {e:?}")),
            ),
        };
        clean_path(&path);
        result
    }
}

/// U-RVF-04: ingest 3 vectors, close, reopen, confirm ranking is preserved
/// after persistence. Semantic: not just "top id=1" but "the full ranking
/// order (1, 2, 3) survives close/reopen".
pub struct RvfPersistenceExecutor {
    id: String,
}

impl RvfPersistenceExecutor {
    pub fn new() -> Self {
        RvfPersistenceExecutor {
            id: "U-RVF-04".to_string(),
        }
    }
}

impl Default for RvfPersistenceExecutor {
    fn default() -> Self {
        RvfPersistenceExecutor::new()
    }
}

impl CapabilityExecutor for RvfPersistenceExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let path: PathBuf = tmp_path("rvf_persist.rvtext");
        clean_path(&path);

        let options = RvfOptions {
            dimension: 4,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };

        // v1 = [1,0,0,0], v2 = [0.9,0.1,0,0], v3 = [0,1,0,0]
        // Ranking for query v1: 1 (self), 2 (similar), 3 (orthogonal)
        let v1: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
        let v2: Vec<f32> = vec![0.9, 0.1, 0.0, 0.0];
        let v3: Vec<f32> = vec![0.0, 1.0, 0.0, 0.0];

        // Ingest phase.
        {
            let mut store = match RvfStore::create(&path, options) {
                Ok(s) => s,
                Err(e) => {
                    clean_path(&path);
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("create error: {e:?}")),
                    );
                }
            };
            let res = store.ingest_batch(
                &[v1.as_slice(), v2.as_slice(), v3.as_slice()],
                &[1, 2, 3],
                None,
            );
            match res {
                Ok(ir) if ir.accepted == 3 => {
                    if store.close().is_err() {
                        clean_path(&path);
                        return RunResult::new(
                            self.id.clone(),
                            Verdict::Broken,
                            Evidence::new("close failed"),
                        );
                    }
                }
                Ok(ir) => {
                    let _ = store.close();
                    clean_path(&path);
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("ingest accepted {} of 3", ir.accepted)),
                    );
                }
                Err(e) => {
                    let _ = store.close();
                    clean_path(&path);
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("ingest error: {e:?}")),
                    );
                }
            }
        }

        // Reopen + query: ranking must be [1, 2, 3].
        let result = match RvfStore::open(&path) {
            Ok(store) => match store.query(&v1, 3, &QueryOptions::default()) {
                Ok(rs) if rs.len() >= 3 => {
                    let ids: Vec<u64> = rs.iter().map(|r| r.id).collect();
                    let ranking_correct = ids[0] == 1 && ids[1] == 2 && ids[2] == 3;
                    let top_correct = ids[0] == 1;
                    let verdict = if ranking_correct {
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
                            "persistence ranking after reopen: ids={ids:?} (must be [1,2,3])"
                        ))
                        .with_details(serde_json::json!({
                            "ids": ids,
                            "ranking_correct": ranking_correct,
                            "top_correct": top_correct,
                        })),
                    )
                }
                Ok(rs) => RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!(
                        "reopen query returned {} results, expected 3",
                        rs.len()
                    )),
                ),
                Err(e) => RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new(format!("reopen query error: {e:?}")),
                ),
            },
            Err(e) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("reopen error: {e:?}")),
            ),
        };
        clean_path(&path);
        result
    }
}
