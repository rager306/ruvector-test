//! C-DUAL-01: dual-store persistence composite with cross-store join (R012).
//!
//! Writes a vector to an RvfStore and a metadata node with a matching id to a
//! redb-backed GraphDB, closes both, reopens both, then confirms the
//! cross-store join: the vector is queryable in RVF and the metadata node is
//! retrievable from GraphDB, and the ids align.

use std::path::PathBuf;

use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};
use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use super::{clean_path, tmp_path};

/// External id used as both RVF vector id and GraphDB node id, so the
/// cross-store join can be asserted.
const SHARED_ID: &str = "shared-1";

pub struct CDualCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CDualCompositeExecutor {
    pub fn new() -> Self {
        CDualCompositeExecutor {
            id: "C-DUAL-01".to_string(),
            dependencies: vec!["U-RVF-04".to_string(), "U-DUAL-16".to_string()],
        }
    }
}

impl Default for CDualCompositeExecutor {
    fn default() -> Self {
        CDualCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CDualCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let rvf_path: PathBuf = tmp_path("cdual_rvf.rvtext");
        let redb_path: PathBuf = tmp_path("cdual_dual.redb");
        clean_path(&rvf_path);
        clean_path(&redb_path);

        // (1) Write phase: ingest vector to RVF + metadata node to redb.
        let write_ok = write_phase(&rvf_path, &redb_path);
        if !write_ok.0 {
            let result = RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!(
                    "write phase failed: rvf_ok={} redb_ok={}",
                    write_ok.0, write_ok.1
                )),
            );
            clean_path(&rvf_path);
            clean_path(&redb_path);
            return result;
        }

        // (2) Reopen + cross-store join.
        let result = reopen_and_join(&rvf_path, &redb_path);
        clean_path(&rvf_path);
        clean_path(&redb_path);
        result
    }
}

impl CompositeExecutor for CDualCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

/// Write a vector with id SHARED_ID into RVF and a metadata node with the same
/// id into redb GraphDB. Returns (rvf_ok, redb_ok).
fn write_phase(rvf_path: &PathBuf, redb_path: &PathBuf) -> (bool, bool) {
    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    let rvf_ok = {
        if let Ok(mut store) = RvfStore::create(rvf_path, options) {
            let v: Vec<f32> = vec![0.7, 0.1, 0.1, 0.1];
            let accepted = store
                .ingest_batch(&[v.as_slice()], &[1], None)
                .map(|ir| ir.accepted == 1)
                .unwrap_or(false);
            // Record the external id in the store's metadata path if available;
            // the integer id 1 maps to SHARED_ID via the synthetic contract
            // documented in evidence. For this composite we assert by integer id
            // on the RVF side and by string id on the redb side, then document
            // the pairing in the evidence string.
            let closed = store.close().is_ok();
            accepted && closed
        } else {
            false
        }
    };

    let redb_ok = {
        if let Ok(graph) = GraphDB::with_storage(redb_path) {
            let mut props = Properties::new();
            props.insert(
                "vector_id".to_string(),
                PropertyValue::String("1".to_string()),
            );
            props.insert(
                "external_id".to_string(),
                PropertyValue::String(SHARED_ID.to_string()),
            );
            graph
                .create_node(
                    NodeBuilder::new()
                        .id(SHARED_ID)
                        .label("Doc")
                        .properties(props)
                        .build(),
                )
                .is_ok()
        } else {
            false
        }
    };

    (rvf_ok, redb_ok)
}

/// Reopen both stores and assert the cross-store join survives.
fn reopen_and_join(rvf_path: &PathBuf, redb_path: &PathBuf) -> RunResult {
    // RVF side: query for the vector we wrote.
    let rvf_found = match RvfStore::open(rvf_path) {
        Ok(store) => store
            .query(&[0.7, 0.1, 0.1, 0.1], 1, &QueryOptions::default())
            .map(|rs| rs.iter().any(|x| x.id == 1))
            .unwrap_or(false),
        Err(_) => false,
    };

    // redb side: look up the metadata node by external id.
    let node = match GraphDB::with_storage(redb_path) {
        Ok(graph) => graph.get_node(SHARED_ID),
        Err(_) => None,
    };
    let redb_found = node.is_some();
    let join_ok = rvf_found
        && redb_found
        && node
            .as_ref()
            .and_then(|n| n.properties.get("vector_id"))
            .and_then(|v| match v {
                PropertyValue::String(s) => Some(s.clone()),
                _ => None,
            })
            .map(|s| s == "1")
            .unwrap_or(false);

    let evidence = Evidence::new(format!(
        "RVF vector id=1 found={rvf_found}; redb node id={SHARED_ID} found={redb_found}; cross-store join ok={join_ok}"
    ))
    .with_details(serde_json::json!({
        "rvf_found": rvf_found,
        "redb_found": redb_found,
        "join_ok": join_ok,
        "vector_id": 1,
        "node_id": SHARED_ID,
    }));

    let verdict = if join_ok { Verdict::Works } else { Verdict::Broken };
    RunResult::new("C-DUAL-01", verdict, evidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_dual_returns_works_after_roundtrip() {
        let exec = CDualCompositeExecutor::new();
        let spec = CheckSpec::new("C-DUAL-01", crate::domain::CheckKind::Composite, "dual");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("cross-store join ok=true"));
    }

    #[test]
    fn composite_dual_id_is_stable() {
        let exec = CDualCompositeExecutor::new();
        assert_eq!(exec.id(), "C-DUAL-01");
    }

    #[test]
    fn composite_dual_dependencies_match_registry() {
        let exec = CDualCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-RVF-04", "U-DUAL-16"]);
    }
}
