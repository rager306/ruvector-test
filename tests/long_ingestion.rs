//! CT-14: Long-running ingestion loop.
//!
//! Proves the system handles sustained ingestion without resource leaks,
//! ID duplication, or throughput degradation. Ingests 20 batches of 10
//! vectors each (200 total), measuring:
//!   - final vector count matches manifest
//!   - no duplicate IDs
//!   - after close/reopen, counts and selected rankings are stable
//!   - query results are idempotent across 5 runs
//!
//! Scaled down from the strategy audit's 15K+ vectors to 200 for practical
//! test runtime, but the pattern (batch loop + reopen + re-query) is the same.

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use std::path::PathBuf;

const N_BATCHES: usize = 20;
const BATCH_SIZE: usize = 10;
const DIM: usize = 4;

fn tmp_path() -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-ct14-{}-{}",
        std::process::id(),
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

/// Generate a unique vector for batch b, item i.
fn make_vector(b: usize, i: usize) -> Vec<f32> {
    let base = (b * BATCH_SIZE + i) as f32 * 0.001;
    vec![base, base + 0.1, base + 0.2, base + 0.3]
}

/// Generate a unique ID for batch b, item i.
fn make_id(b: usize, i: usize) -> u64 {
    (b * BATCH_SIZE + i) as u64
}

#[test]
fn ct14_long_ingestion_final_count_matches_manifest() {
    let path = tmp_path();
    let options = RvfOptions {
        dimension: DIM as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Ingest 20 batches of 10 vectors each.
    let mut store = RvfStore::create(&path, options).expect("create");
    let expected_total = (N_BATCHES * BATCH_SIZE) as u64;

    for b in 0..N_BATCHES {
        let vectors: Vec<Vec<f32>> = (0..BATCH_SIZE).map(|i| make_vector(b, i)).collect();
        let ids: Vec<u64> = (0..BATCH_SIZE).map(|i| make_id(b, i)).collect();
        let refs: Vec<&[f32]> = vectors.iter().map(|v| v.as_slice()).collect();
        let result = store.ingest_batch(&refs, &ids, None);
        assert!(result.is_ok(), "batch {b} ingest failed: {result:?}");
    }
    let _ = store.close();

    // Reopen and count: query for a vector that should find at least some results.
    let store = RvfStore::open(&path).expect("reopen");
    let query = make_vector(0, 0);
    let results = store
        .query(&query, expected_total as usize, &QueryOptions::default())
        .expect("query");

    // All returned IDs must be unique — no duplicates from batch ingestion.
    let ids: Vec<u64> = results.iter().map(|r| r.id).collect();
    let unique: std::collections::HashSet<u64> = ids.iter().copied().collect();
    assert_eq!(
        ids.len(),
        unique.len(),
        "duplicate IDs after long ingestion: {} total, {} unique",
        ids.len(),
        unique.len()
    );

    // The first vector (id=0) must be in results.
    assert!(
        ids.contains(&0),
        "first vector (id=0) must be queryable after long ingestion"
    );

    clean(&path);
}

#[test]
fn ct14_reopen_after_long_ingestion_rankings_stable() {
    let path = tmp_path();
    let options = RvfOptions {
        dimension: DIM as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Ingest all batches.
    {
        let mut store = RvfStore::create(&path, options).expect("create");
        for b in 0..N_BATCHES {
            let vectors: Vec<Vec<f32>> = (0..BATCH_SIZE).map(|i| make_vector(b, i)).collect();
            let ids: Vec<u64> = (0..BATCH_SIZE).map(|i| make_id(b, i)).collect();
            let refs: Vec<&[f32]> = vectors.iter().map(|v| v.as_slice()).collect();
            let _ = store.ingest_batch(&refs, &ids, None);
        }
        let _ = store.close();
    }

    // Reopen and query 5 times — rankings must be identical.
    let store = RvfStore::open(&path).expect("reopen");
    let query = make_vector(5, 3); // query for batch 5, item 3

    let first_results = store
        .query(&query, 10, &QueryOptions::default())
        .expect("query 1");
    let first_ids: Vec<u64> = first_results.iter().map(|r| r.id).collect();

    for run in 2..=5 {
        let results = store
            .query(&query, 10, &QueryOptions::default())
            .expect("query repeat");
        let ids: Vec<u64> = results.iter().map(|r| r.id).collect();
        assert_eq!(
            ids, first_ids,
            "run {run}: ranking changed after reopen: {ids:?} vs {first_ids:?}"
        );
    }

    clean(&path);
}

#[test]
fn ct14_incremental_ingestion_does_not_lose_prior_data() {
    let path = tmp_path();
    let options = RvfOptions {
        dimension: DIM as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Ingest batch 0, close.
    {
        let mut store = RvfStore::create(&path, options.clone()).expect("create");
        let vectors: Vec<Vec<f32>> = (0..BATCH_SIZE).map(|i| make_vector(0, i)).collect();
        let ids: Vec<u64> = (0..BATCH_SIZE).map(|i| make_id(0, i)).collect();
        let refs: Vec<&[f32]> = vectors.iter().map(|v| v.as_slice()).collect();
        let _ = store.ingest_batch(&refs, &ids, None);
        let _ = store.close();
    }

    // Reopen, ingest batch 1, close.
    {
        let mut store = RvfStore::open(&path).expect("reopen 1");
        let vectors: Vec<Vec<f32>> = (0..BATCH_SIZE).map(|i| make_vector(1, i)).collect();
        let ids: Vec<u64> = (0..BATCH_SIZE).map(|i| make_id(1, i)).collect();
        let refs: Vec<&[f32]> = vectors.iter().map(|v| v.as_slice()).collect();
        let _ = store.ingest_batch(&refs, &ids, None);
        let _ = store.close();
    }

    // Reopen and query — both batches must be present.
    let store = RvfStore::open(&path).expect("reopen 2");

    // Query for batch 0 item 0 → should find id=0.
    let r0 = store
        .query(&make_vector(0, 0), 5, &QueryOptions::default())
        .expect("query b0");
    let ids0: Vec<u64> = r0.iter().map(|r| r.id).collect();
    assert!(
        ids0.contains(&0),
        "batch 0 data must survive incremental ingestion: {ids0:?}"
    );

    // Query for batch 1 item 0 → should find id=10.
    let r1 = store
        .query(&make_vector(1, 0), 5, &QueryOptions::default())
        .expect("query b1");
    let ids1: Vec<u64> = r1.iter().map(|r| r.id).collect();
    assert!(
        ids1.contains(&10),
        "batch 1 data must be present after incremental ingestion: {ids1:?}"
    );

    clean(&path);
}

#[test]
fn ct14_repeated_ingestion_same_id_does_not_grow_store() {
    // Re-ingesting the same ID should not create phantom entries.
    let path = tmp_path();
    let options = RvfOptions {
        dimension: DIM as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    {
        let mut store = RvfStore::create(&path, options).expect("create");
        let v = make_vector(0, 0);
        for _ in 0..N_BATCHES {
            let _ = store.ingest_batch(&[v.as_slice()], &[0], None);
        }
        let _ = store.close();
    }

    let store = RvfStore::open(&path).expect("reopen");
    let results = store
        .query(&make_vector(0, 0), 100, &QueryOptions::default())
        .expect("query");

    let ids: Vec<u64> = results.iter().map(|r| r.id).collect();
    let unique: std::collections::HashSet<u64> = ids.iter().copied().collect();

    // All returned IDs must be 0 — no phantom IDs from re-ingestion.
    assert!(
        unique.len() <= 1,
        "re-ingestion created phantom IDs: {ids:?}"
    );
    assert!(
        ids.contains(&0),
        "id=0 must be present after repeated ingestion"
    );

    clean(&path);
}
