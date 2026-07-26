//! U-DUAL-15 / U-DUAL-16: dual storage — semantic cross-store consistency.
//!
//! Not just "both accept writes" but "the vector id written to RVF maps to a
//! metadata node written to redb, and the join survives close/reopen".

use std::path::PathBuf;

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

/// Shared external id used as both RVF vector id and GraphDB node id.
const SHARED_ID: u64 = 42;
const SHARED_NODE_ID: &str = "shared:42";

/// U-DUAL-15: create RVF + redb, write a vector and a linked metadata node,
/// query both immediately (no reopen), assert the join is consistent.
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

        let options = RvfOptions {
            dimension: 4,
            metric: RvfMetric::Cosine,
            domain_profile: DomainProfile::RvText,
            ..Default::default()
        };

        // Write vector to RVF with id=SHARED_ID.
        let rvf_ok = {
            match RvfStore::create(&rvf_path, options) {
                Ok(mut store) => {
                    let v: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
                    let accepted = store
                        .ingest_batch(&[v.as_slice()], &[SHARED_ID], None)
                        .map(|ir| ir.accepted == 1)
                        .unwrap_or(false);
                    // Immediate query: top result must be SHARED_ID.
                    let query_ok = store
                        .query(&[1.0, 0.0, 0.0, 0.0], 1, &QueryOptions::default())
                        .map(|rs| rs.first().map(|r| r.id) == Some(SHARED_ID))
                        .unwrap_or(false);
                    let closed = store.close().is_ok();
                    accepted && query_ok && closed
                }
                Err(_) => false,
            }
        };

        // Write metadata node to redb with id=SHARED_NODE_ID and property
        // vector_id=SHARED_ID (the join key).
        let redb_ok = match GraphDB::with_storage(&redb_path) {
            Ok(graph) => {
                let mut props = Properties::new();
                props.insert(
                    "vector_id".to_string(),
                    PropertyValue::String(SHARED_ID.to_string()),
                );
                props.insert(
                    "title".to_string(),
                    PropertyValue::String("dual-test".to_string()),
                );
                let created = graph
                    .create_node(
                        NodeBuilder::new()
                            .id(SHARED_NODE_ID)
                            .label("Doc")
                            .properties(props)
                            .build(),
                    )
                    .is_ok();
                // Immediate readback: node must exist and carry the join key.
                let node_ok = graph
                    .get_node(SHARED_NODE_ID)
                    .and_then(|n| n.properties.get("vector_id").cloned())
                    .map(|v| matches!(v, PropertyValue::String(s) if s == SHARED_ID.to_string()))
                    .unwrap_or(false);
                created && node_ok
            }
            Err(_) => false,
        };

        let ok = rvf_ok && redb_ok;
        clean_path(&rvf_path);
        clean_path(&redb_path);

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(format!(
                "dual create+join: RVF write+query ok={rvf_ok}, redb write+readback ok={redb_ok}, \
                 join_key={SHARED_ID}"
            ))
            .with_details(serde_json::json!({
                "rvf_ok": rvf_ok,
                "redb_ok": redb_ok,
                "join_key": SHARED_ID,
            })),
        )
    }
}

/// U-DUAL-16: write to both stores, close, reopen, assert the cross-store join
/// survives. Semantic: not just "both reopen" but "the join key is consistent
/// after reopen" (RVF vector id maps to redb node property).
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

        // Write phase.
        {
            if let Ok(mut store) = RvfStore::create(&rvf_path, options) {
                let v: Vec<f32> = vec![0.5, 0.5, 0.0, 0.0];
                let _ = store.ingest_batch(&[v.as_slice()], &[SHARED_ID], None);
                let _ = store.close();
            }
        }
        {
            if let Ok(graph) = GraphDB::with_storage(&redb_path) {
                let mut props = Properties::new();
                props.insert(
                    "vector_id".to_string(),
                    PropertyValue::String(SHARED_ID.to_string()),
                );
                props.insert(
                    "name".to_string(),
                    PropertyValue::String("persisted".to_string()),
                );
                let _ = graph.create_node(
                    NodeBuilder::new()
                        .id(SHARED_NODE_ID)
                        .label("Node")
                        .properties(props)
                        .build(),
                );
            }
        }

        // Reopen + cross-store join.
        let rvf_found = match RvfStore::open(&rvf_path) {
            Ok(store) => store
                .query(&[0.5, 0.5, 0.0, 0.0], 1, &QueryOptions::default())
                .map(|rs| rs.iter().any(|x| x.id == SHARED_ID))
                .unwrap_or(false),
            Err(_) => false,
        };

        let (redb_found, join_ok) = match GraphDB::with_storage(&redb_path) {
            Ok(graph) => {
                let node = graph.get_node(SHARED_NODE_ID);
                let found = node.is_some();
                let join = node
                    .as_ref()
                    .and_then(|n| n.properties.get("vector_id"))
                    .and_then(|v| match v {
                        PropertyValue::String(s) => Some(s.clone()),
                        _ => None,
                    })
                    .map(|s| s == SHARED_ID.to_string())
                    .unwrap_or(false);
                (found, join)
            }
            Err(_) => (false, false),
        };

        let ok = rvf_found && redb_found && join_ok;
        clean_path(&rvf_path);
        clean_path(&redb_path);

        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(format!(
                "dual persistence: RVF id={SHARED_ID} found={rvf_found}, \
                 redb node={SHARED_NODE_ID} found={redb_found}, join_ok={join_ok}"
            ))
            .with_details(serde_json::json!({
                "rvf_found": rvf_found,
                "redb_found": redb_found,
                "join_ok": join_ok,
                "vector_id": SHARED_ID,
                "node_id": SHARED_NODE_ID,
            })),
        )
    }
}
