//! U-DUAL-15 / U-DUAL-16: RVF + redb dual storage and persistence.

use std::path::PathBuf;

use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};
use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use super::{clean_path, tmp_path};

/// U-DUAL-15: create RVF + redb and confirm both accept writes.
pub struct DualStorageExecutor {
    id: String,
}

impl DualStorageExecutor {
    pub fn new() -> Self {
        DualStorageExecutor {
            id: "U-DUAL-15".to_string(),
        }
    }
}

impl Default for DualStorageExecutor {
    fn default() -> Self {
        DualStorageExecutor::new()
    }
}

impl CapabilityExecutor for DualStorageExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let rvf_path: PathBuf = tmp_path("dual.rvtext");
        let redb_path: PathBuf = tmp_path("dual.redb");
        clean_path(&rvf_path);
        clean_path(&redb_path);

        let rvf_ok = {
            let options = RvfOptions {
                dimension: 4,
                metric: RvfMetric::Cosine,
                domain_profile: DomainProfile::RvText,
                ..Default::default()
            };
            match RvfStore::create(&rvf_path, options) {
                Ok(mut store) => {
                    let v: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
                    let accepted = store
                        .ingest_batch(&[v.as_slice()], &[1], None)
                        .map(|ir| ir.accepted == 1)
                        .unwrap_or(false);
                    let closed = store.close().is_ok();
                    accepted && closed
                }
                Err(_) => false,
            }
        };

        let redb_ok = match GraphDB::with_storage(&redb_path) {
            Ok(graph) => {
                let mut props = Properties::new();
                props.insert(
                    "title".to_string(),
                    PropertyValue::String("dual-test".to_string()),
                );
                graph
                    .create_node(
                        NodeBuilder::new()
                            .id("n1")
                            .label("Doc")
                            .properties(props)
                            .build(),
                    )
                    .is_ok()
            }
            Err(_) => false,
        };

        let ok = rvf_ok && redb_ok;
        let evidence = format!(
            "RVF ingest ok={rvf_ok}, redb GraphDB::with_storage ok={redb_ok}"
        );

        clean_path(&rvf_path);
        clean_path(&redb_path);

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}

/// U-DUAL-16: both RVF and redb survive close/reopen.
pub struct DualPersistenceExecutor {
    id: String,
}

impl DualPersistenceExecutor {
    pub fn new() -> Self {
        DualPersistenceExecutor {
            id: "U-DUAL-16".to_string(),
        }
    }
}

impl Default for DualPersistenceExecutor {
    fn default() -> Self {
        DualPersistenceExecutor::new()
    }
}

impl CapabilityExecutor for DualPersistenceExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let rvf_path: PathBuf = tmp_path("dualpersist.rvtext");
        let redb_path: PathBuf = tmp_path("dualpersist.redb");
        clean_path(&rvf_path);
        clean_path(&redb_path);

        let options = RvfOptions {
            dimension: 4,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };
        {
            if let Ok(mut store) = RvfStore::create(&rvf_path, options) {
                let v: Vec<f32> = vec![0.5, 0.5, 0.0, 0.0];
                let _ = store.ingest_batch(&[v.as_slice()], &[42], None);
                let _ = store.close();
            }
        }
        {
            if let Ok(graph) = GraphDB::with_storage(&redb_path) {
                let mut props = Properties::new();
                props.insert(
                    "name".to_string(),
                    PropertyValue::String("persisted".to_string()),
                );
                let _ = graph.create_node(
                    NodeBuilder::new()
                        .id("persist:1")
                        .label("Node")
                        .properties(props)
                        .build(),
                );
            }
        }

        let rvf_survives = match RvfStore::open(&rvf_path) {
            Ok(store) => store
                .query(&[0.5, 0.5, 0.0, 0.0], 1, &QueryOptions::default())
                .map(|rs| rs.iter().any(|x| x.id == 42))
                .unwrap_or(false),
            Err(_) => false,
        };

        let redb_survives = match GraphDB::with_storage(&redb_path) {
            Ok(graph) => graph.get_node(&"persist:1".to_string()).is_some(),
            Err(_) => false,
        };

        let ok = rvf_survives && redb_survives;
        let evidence = format!(
            "RVF vector id=42 found={rvf_survives}, redb node persist:1 found={redb_survives}"
        );

        clean_path(&rvf_path);
        clean_path(&redb_path);

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}

// keep EdgeBuilder import warnings silent if not used in some build configs
#[allow(dead_code)]
fn _edge_link() -> EdgeBuilder {
    EdgeBuilder::new("a".to_string(), "b".to_string(), "T")
}
