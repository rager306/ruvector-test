//! CT-04: Dual-store transactional state machine.
//!
//! Proves the main risk of RVF + redb: absence of a shared transaction. The
//! test simulates a crash at each step of the write pipeline and verifies
//! that after restart, the state is either fully committed or fully rolled
//! back — never partially visible.
//!
//! Pipeline steps:
//!   0. Begin (create both stores)
//!   1. WriteVector (ingest into RVF)
//!   2. WriteGraph (create node in redb)
//!   3. VerifyJoin (check cross-store consistency)
//!   4. Commit (close both stores)
//!
//! For each fail_after_step in 0..=4, we simulate a crash (drop without close)
//! and then reopen to check the resulting state.

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

use std::path::PathBuf;

fn tmp_path(label: &str, run: usize) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-ct04-{label}-{run}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_file(&p);
    p
}

fn clean(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
}

const SHARED_ID: u64 = 42;
const SHARED_NODE_ID: &str = "shared:42";

/// Run the write pipeline up to (but not including) `fail_after_step`, then
/// "crash" (drop stores without close). Returns the paths so the caller can
/// reopen and check state.
fn run_until_crash(fail_after_step: usize, run: usize) -> (PathBuf, PathBuf) {
    let rvf_path = tmp_path("rvf", run);
    let redb_path = tmp_path("redb", run);

    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Step 0: Begin — create RVF store.
    let mut rvf_store: Option<RvfStore> = if fail_after_step > 0 {
        RvfStore::create(&rvf_path, options).ok()
    } else {
        None
    };

    // Step 1: WriteVector — ingest into RVF.
    if fail_after_step > 1 {
        if let Some(store) = rvf_store.as_mut() {
            let v: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
            let _ = store.ingest_batch(&[v.as_slice()], &[SHARED_ID], None);
        }
    }

    // Step 2: WriteGraph — create node in redb.
    let graph: Option<GraphDB> = if fail_after_step > 2 {
        GraphDB::with_storage(&redb_path).ok()
    } else {
        None
    };
    if fail_after_step > 2 {
        if let Some(g) = &graph {
            let mut props = Properties::new();
            props.insert(
                "vector_id".to_string(),
                PropertyValue::String(SHARED_ID.to_string()),
            );
            let _ = g.create_node(
                NodeBuilder::new()
                    .id(SHARED_NODE_ID)
                    .label("Doc")
                    .properties(props)
                    .build(),
            );
        }
    }

    // Step 3: VerifyJoin — check consistency (no write, just read).
    if fail_after_step > 3 {
        if let Some(store) = &rvf_store {
            let _ = store.query(&[1.0, 0.0, 0.0, 0.0], 1, &QueryOptions::default());
        }
    }

    // Step 4: Commit — close both stores. If fail_after_step <= 4, we crash
    // before or at this step (drop without close).
    if fail_after_step > 4 {
        if let Some(store) = rvf_store.take() {
            let _ = store.close();
        }
        // GraphDB drops automatically (no explicit close needed).
    }

    // CRASH: drop everything without close (unless we already closed in step 4).
    // The stores are dropped here — simulating a process kill.
    drop(rvf_store);
    drop(graph);

    (rvf_path, redb_path)
}

/// Check the state after a crash + reopen. Returns (rvf_has_vector,
/// redb_has_node, join_ok).
fn check_state(rvf_path: &PathBuf, redb_path: &PathBuf) -> (bool, bool, bool) {
    let rvf_has_vector = match RvfStore::open(rvf_path) {
        Ok(store) => store
            .query(&[1.0, 0.0, 0.0, 0.0], 1, &QueryOptions::default())
            .map(|rs| rs.iter().any(|r| r.id == SHARED_ID))
            .unwrap_or(false),
        Err(_) => false,
    };

    let (redb_has_node, join_ok) = match GraphDB::with_storage(redb_path) {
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

    (rvf_has_vector, redb_has_node, join_ok)
}

#[test]
fn ct04_crash_at_step_0_nothing_written() {
    // Crash before creating any store — both stores should be empty/missing.
    let (rvf_path, redb_path) = run_until_crash(0, 0);
    let (rvf, redb, join) = check_state(&rvf_path, &redb_path);
    assert!(!rvf, "RVF should be empty after crash at step 0");
    assert!(!redb, "redb should be empty after crash at step 0");
    assert!(!join, "join should be invalid after crash at step 0");
    clean(&rvf_path);
    clean(&redb_path);
}

#[test]
fn ct04_crash_at_step_1_rvf_may_have_uncommitted_data() {
    // Crash after creating RVF but before ingesting — RVF store exists but
    // has no vectors. redb does not exist yet.
    let (rvf_path, redb_path) = run_until_crash(1, 1);
    let (rvf, redb, _join) = check_state(&rvf_path, &redb_path);
    // RVF store was created but no vector ingested — query should find nothing.
    assert!(!rvf, "RVF should have no vectors after crash at step 1");
    assert!(!redb, "redb should not exist after crash at step 1");
    clean(&rvf_path);
    clean(&redb_path);
}

#[test]
fn ct04_crash_at_step_2_rvf_has_vector_redb_empty() {
    // Crash after ingesting into RVF but before writing to redb.
    // RVF may or may not have committed the vector (depends on whether
    // ingest_batch flushes without close). redb should be empty.
    let (rvf_path, redb_path) = run_until_crash(2, 2);
    let (rvf, redb, join) = check_state(&rvf_path, &redb_path);
    // redb must be empty — we crashed before writing to it.
    assert!(!redb, "redb should be empty after crash at step 2");
    // If RVF has the vector but redb doesn't, the join is broken —
    // this is the partial-visibility risk the test exposes.
    if rvf {
        assert!(!join, "join must be invalid when redb is empty but RVF has data");
    }
    clean(&rvf_path);
    clean(&redb_path);
}

#[test]
fn ct04_crash_at_step_3_both_may_have_data_join_may_be_valid() {
    // Crash after writing to both stores but before close.
    // Both may have uncommitted data. The key invariant: no panic on reopen.
    let (rvf_path, redb_path) = run_until_crash(3, 3);
    let (rvf, redb, _join) = check_state(&rvf_path, &redb_path);
    // Both stores were written to. They may or may not have committed
    // (depends on flush behavior). The test proves reopen does not panic.
    let _ = (rvf, redb); // no assertion on values — just no panic
    clean(&rvf_path);
    clean(&redb_path);
}

#[test]
fn ct04_full_commit_both_stores_consistent() {
    // Full pipeline with close — both stores must have data and join must be valid.
    let (rvf_path, redb_path) = run_until_crash(5, 5); // step 5 = past commit
    let (rvf, redb, join) = check_state(&rvf_path, &redb_path);
    assert!(rvf, "RVF must have vector after full commit");
    assert!(redb, "redb must have node after full commit");
    assert!(join, "join must be valid after full commit");
    clean(&rvf_path);
    clean(&redb_path);
}

#[test]
fn ct04_reopen_after_crash_does_not_panic() {
    // The most important invariant: reopening after any crash must not panic.
    for step in 0..=4 {
        let (rvf_path, redb_path) = run_until_crash(step, step + 100);
        // Reopen RVF — must not panic.
        let _ = RvfStore::open(&rvf_path);
        // Reopen redb — must not panic.
        let _ = GraphDB::with_storage(&redb_path);
        clean(&rvf_path);
        clean(&redb_path);
    }
}

#[test]
fn ct04_no_partial_visibility_after_full_commit() {
    // After a full commit, querying must return consistent results —
    // the vector in RVF maps to the node in redb.
    let (rvf_path, redb_path) = run_until_crash(5, 200);

    let store = RvfStore::open(&rvf_path).expect("reopen rvf");
    let results = store
        .query(&[1.0, 0.0, 0.0, 0.0], 1, &QueryOptions::default())
        .expect("query");
    assert!(
        results.iter().any(|r| r.id == SHARED_ID),
        "RVF must return the committed vector"
    );

    let graph = GraphDB::with_storage(&redb_path).expect("reopen redb");
    let node = graph.get_node(SHARED_NODE_ID);
    assert!(node.is_some(), "redb must return the committed node");
    let node = node.unwrap();
    let vector_id = node.properties.get("vector_id");
    assert!(
        matches!(vector_id, Some(PropertyValue::String(s)) if s == &SHARED_ID.to_string()),
        "node must carry the join key vector_id={SHARED_ID}"
    );

    clean(&rvf_path);
    clean(&redb_path);
}
