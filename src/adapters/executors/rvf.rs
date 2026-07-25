//! RVF store executors (U-RVF-01 create, U-RVF-04 persistence).
//!
//! Bodies migrated verbatim from `src/verify.rs`; only the result type changed
//! from `Report::check(bool, evidence)` to `RunResult` with explicit Verdict.

use std::path::PathBuf;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use super::{clean_path, tmp_path};

/// U-RVF-01: create an RvfStore at 1024d / Cosine / RvText.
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

        let options = RvfOptions {
            dimension: 1024,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };

        let result = match RvfStore::create(&path, options) {
            Ok(store) => {
                let dim = store.options().dimension;
                let profile = store.options().domain_profile;
                let _ = store.close();
                if dim == 1024 && profile == DomainProfile::RvText {
                    RunResult::new(
                        self.id.clone(),
                        Verdict::Works,
                        Evidence::new(format!(
                            "dim={dim}, profile={profile:?}, file exists={}",
                            path.exists()
                        )),
                    )
                } else {
                    RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!(
                            "unexpected store config: dim={dim}, profile={profile:?}"
                        )),
                    )
                }
            }
            Err(e) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("error: {e:?}")),
            ),
        };
        clean_path(&path);
        result
    }
}

/// U-RVF-04: ingest 3 vectors, close, reopen, confirm top result id.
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
            dimension: 8,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };

        // Ingest phase.
        let ingest_ok = {
            let mut store = match RvfStore::create(&path, options.clone()) {
                Ok(s) => s,
                Err(e) => {
                    let result = RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("create error: {e:?}")),
                    );
                    clean_path(&path);
                    return result;
                }
            };
            let v1: Vec<f32> = (0..8).map(|i| i as f32).collect();
            let v2: Vec<f32> = (0..8).map(|i| (i as f32) * 2.0).collect();
            let v3: Vec<f32> = (0..8).map(|i| (i as f32) * 3.0).collect();
            let res = store.ingest_batch(
                &[v1.as_slice(), v2.as_slice(), v3.as_slice()],
                &[1, 2, 3],
                None,
            );
            let accepted = match res {
                Ok(ir) => ir.accepted == 3,
                Err(e) => {
                    let result = RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("ingest error: {e:?}")),
                    );
                    let _ = store.close();
                    clean_path(&path);
                    return result;
                }
            };
            accepted && store.close().is_ok()
        };

        if !ingest_ok {
            let result = RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new("ingest or close failed"),
            );
            clean_path(&path);
            return result;
        }

        // Reopen + query.
        let result = match RvfStore::open(&path) {
            Ok(store) => {
                let q: Vec<f32> = (0..8).map(|i| i as f32).collect();
                match store.query(&q, 3, &QueryOptions::default()) {
                    Ok(rs) => {
                        let top = rs.first().map(|x| x.id).unwrap_or(0);
                        if !rs.is_empty() && rs[0].id == 1 {
                            RunResult::new(
                                self.id.clone(),
                                Verdict::Works,
                                Evidence::new(format!(
                                    "reopen query returned {} results, top id={top}",
                                    rs.len()
                                )),
                            )
                        } else {
                            RunResult::new(
                                self.id.clone(),
                                Verdict::Broken,
                                Evidence::new(format!(
                                    "unexpected top id={top} (expected 1), n={}",
                                    rs.len()
                                )),
                            )
                        }
                    }
                    Err(e) => RunResult::new(
                        self.id.clone(),
                        Verdict::Broken,
                        Evidence::new(format!("query error: {e:?}")),
                    ),
                }
            }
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
