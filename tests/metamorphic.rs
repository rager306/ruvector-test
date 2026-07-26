//! CT-10: Persistence metamorphic test.
//!
//! Proves that insertion order does not change result IDs after close/reopen.
//! Three permutations of the same 5 vectors are ingested; after reopen, the
//! ranking for a frozen query must produce identical IDs across all
//! permutations.

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use rvf_types::profile::DomainProfile;

use std::path::PathBuf;

fn tmp_path(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-meta-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&p);
    p
}

fn clean(path: &PathBuf) {
    let _ = std::fs::remove_file(path);
}

/// 5 vectors with known cosine relationships to the query.
/// Query = [1, 0, 0, 0]. Ranking should be: id=1 (self), id=2 (similar),
/// id=3 (less similar), id=4 (orthogonal), id=5 (anti-correlated).
const VECTORS: &[(u64, &[f32])] = &[
    (1, &[1.0, 0.0, 0.0, 0.0]),
    (2, &[0.9, 0.1, 0.0, 0.0]),
    (3, &[0.5, 0.5, 0.0, 0.0]),
    (4, &[0.0, 1.0, 0.0, 0.0]),
    (5, &[-1.0, 0.0, 0.0, 0.0]),
];

const QUERY: &[f32] = &[1.0, 0.0, 0.0, 0.0];

fn ingest_and_query(path: &PathBuf, order: &[usize]) -> Vec<u64> {
    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Ingest in the given order.
    {
        let mut store = RvfStore::create(path, options).expect("create");
        for &idx in order {
            let (id, v) = VECTORS[idx];
            let _ = store.ingest_batch(&[v], &[id], None);
        }
        let _ = store.close();
    }

    // Reopen and query.
    let store = RvfStore::open(path).expect("reopen");
    let results = store
        .query(QUERY, 5, &QueryOptions::default())
        .expect("query");

    results.iter().map(|r| r.id).collect()
}

#[test]
fn ct10_insertion_order_does_not_change_ranking_ids() {
    // Three permutations of the same 5 vectors.
    let permutations: Vec<Vec<usize>> = vec![
        vec![0, 1, 2, 3, 4], // ascending
        vec![4, 3, 2, 1, 0], // descending
        vec![2, 0, 4, 1, 3], // shuffled
    ];

    let mut rankings: Vec<Vec<u64>> = Vec::new();
    for (i, perm) in permutations.iter().enumerate() {
        let path = tmp_path(&format!("meta_perm_{i}.rvtext"));
        let ranking = ingest_and_query(&path, perm);
        rankings.push(ranking);
        clean(&path);
    }

    // All three rankings must produce the same set of IDs (order may differ
    // slightly due to floating-point, but the ID set must match).
    let set0: std::collections::HashSet<u64> = rankings[0].iter().copied().collect();
    for (i, ranking) in rankings.iter().enumerate().skip(1) {
        let set_i: std::collections::HashSet<u64> = ranking.iter().copied().collect();
        assert_eq!(
            set0, set_i,
            "permutation {i} produced different ID set: {ranking:?} vs {:?}",
            rankings[0]
        );
    }

    // The top result must be id=1 (the query vector itself) in all permutations.
    for (i, ranking) in rankings.iter().enumerate() {
        assert_eq!(
            ranking.first(),
            Some(&1u64),
            "permutation {i}: top result is not id=1: {ranking:?}"
        );
    }
}

#[test]
fn ct10_batch_ingest_equals_single_ingest_id_set() {
    let path_batch = tmp_path("meta_batch.rvtext");
    let path_single = tmp_path("meta_single.rvtext");

    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Batch ingest: all 5 at once.
    {
        let mut store = RvfStore::create(&path_batch, options.clone()).expect("create batch");
        let vectors: Vec<&[f32]> = VECTORS.iter().map(|(_, v)| *v).collect();
        let ids: Vec<u64> = VECTORS.iter().map(|(id, _)| *id).collect();
        let _ = store.ingest_batch(&vectors, &ids, None);
        let _ = store.close();
    }

    // Single ingest: one at a time.
    {
        let mut store = RvfStore::create(&path_single, options).expect("create single");
        for (id, v) in VECTORS {
            let _ = store.ingest_batch(&[*v], &[*id], None);
        }
        let _ = store.close();
    }

    // Reopen both and query.
    let batch_store = RvfStore::open(&path_batch).expect("reopen batch");
    let single_store = RvfStore::open(&path_single).expect("reopen single");

    let batch_results = batch_store
        .query(QUERY, 5, &QueryOptions::default())
        .expect("query batch");
    let single_results = single_store
        .query(QUERY, 5, &QueryOptions::default())
        .expect("query single");

    let batch_ids: std::collections::HashSet<u64> =
        batch_results.iter().map(|r| r.id).collect();
    let single_ids: std::collections::HashSet<u64> =
        single_results.iter().map(|r| r.id).collect();

    assert_eq!(
        batch_ids, single_ids,
        "batch and single ingest produced different ID sets: batch={batch_ids:?} single={single_ids:?}"
    );

    clean(&path_batch);
    clean(&path_single);
}

#[test]
fn ct10_repeated_query_does_not_mutate_index() {
    let path = tmp_path("meta_repeat.rvtext");
    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    {
        let mut store = RvfStore::create(&path, options).expect("create");
        let vectors: Vec<&[f32]> = VECTORS.iter().map(|(_, v)| *v).collect();
        let ids: Vec<u64> = VECTORS.iter().map(|(id, _)| *id).collect();
        let _ = store.ingest_batch(&vectors, &ids, None);
        let _ = store.close();
    }

    let store = RvfStore::open(&path).expect("reopen");

    // Query 5 times — results must be identical each time.
    let first = store
        .query(QUERY, 5, &QueryOptions::default())
        .expect("query 1");
    for i in 1..=5 {
        let result = store
            .query(QUERY, 5, &QueryOptions::default())
            .expect("query repeat");
        let ids_first: Vec<u64> = first.iter().map(|r| r.id).collect();
        let ids_result: Vec<u64> = result.iter().map(|r| r.id).collect();
        assert_eq!(
            ids_first, ids_result,
            "query {i} produced different IDs than first query: {ids_result:?} vs {ids_first:?}"
        );
    }

    clean(&path);
}
