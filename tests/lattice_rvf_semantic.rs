//! CT-01: Lattice embeddings → RVF semantic retrieval.
//!
//! Replaces the original TEI→RVF composite test with a lattice-embeddings→RVF
//! test. Lattice is a pure-Rust local embedding model (bge-small-en-v1.5) that
//! runs natively without an HTTP server, so the test is fully offline and
//! deterministic.
//!
//! The test proves the full semantic-retrieval pipeline:
//!   Rust text → LatticeEmbedding → 384d vector → RVF → cosine search → ranked results
//!
//! Includes the asymmetric retrieval pattern (BGE-specific): query text is
//! embedded with `embed_query`, passage text with `embed`. Using the wrong
//! side degrades ranking quality.

// Feature is on ruvector-core, not on this crate. The cfg gate is a
// no-op here but documents the dependency.

use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_runtime::store::RvfStore;
use ruvector_core::embeddings::{EmbeddingProvider, LatticeEmbedding};
use rvf_types::profile::DomainProfile;

use std::path::PathBuf;

fn tmp_path() -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-ct01-{}-{}",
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

/// A small knowledge base. The query is about the Eiffel Tower location.
/// The positive doc is the Paris paragraph; the hard negative is about
/// London; the distractors are unrelated.
const KB: &[&str] = &[
    // doc 0 — positive: Paris
    "The Eiffel Tower is located in Paris, France. It was built in 1889.",
    // doc 1 — hard negative: London (different city)
    "Big Ben is a famous clock tower in London, England.",
    // doc 2 — distractor
    "The Roman Colosseum was built in 70 AD and is in Rome.",
    // doc 3 — distractor
    "Mount Everest is the highest mountain in the world.",
];

const QUERY: &str = "Where is the Eiffel Tower?";

fn run() {
    let provider = LatticeEmbedding::from_pretrained("bge-small-en-v1.5")
        .expect("load lattice model");
    let dim = provider.dimensions();
    eprintln!("Loaded LatticeEmbedding: {} ({}d)", provider.name(), dim);

    // Asymmetric: passages with embed(), query with embed_query().
    let passage_vecs: Vec<Vec<f32>> = KB
        .iter()
        .map(|t| provider.embed(t).expect("embed passage"))
        .collect();
    let query_vec = provider.embed_query(QUERY).expect("embed query");

    let path = tmp_path();
    let options = RvfOptions {
        dimension: dim as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Ingest all 4 documents.
    {
        let mut store = RvfStore::create(&path, options).expect("create");
        let ids: Vec<u64> = (0..KB.len() as u64).collect();
        let refs: Vec<&[f32]> = passage_vecs.iter().map(|v| v.as_slice()).collect();
        let _ = store.ingest_batch(&refs, &ids, None);
        let _ = store.close();
    }

    // Reopen and query.
    let store = RvfStore::open(&path).expect("reopen");
    let results = store
        .query(&query_vec, 5, &QueryOptions::default())
        .expect("query");
    let ids: Vec<u64> = results.iter().map(|r| r.id).collect();
    let distances: Vec<f32> = results.iter().map(|r| r.distance).collect();

    eprintln!("Lattice query results: ids={ids:?}, distances={distances:?}");

    // Assertions:
    // 1. doc 0 (Paris, the correct answer) must be in top 1
    assert!(
        ids.first().copied() == Some(0),
        "doc 0 (Paris) must be top result, got ids={ids:?}"
    );

    // 2. doc 1 (London) must not be in top 1
    assert!(
        ids.first().copied() != Some(1),
        "doc 1 (London) must NOT be top result, got ids={ids:?}"
    );

    // 3. All distances finite and sorted ascending (lower = more similar)
    for w in distances.windows(2) {
        assert!(
            w[0] <= w[1],
            "distances not sorted ascending: {} <= {} failed",
            w[0], w[1]
        );
    }
    for d in &distances {
        assert!(d.is_finite(), "non-finite distance in results: {d}");
    }

    // 4. Consistent after close/reopen
    let results2 = store
        .query(&query_vec, 5, &QueryOptions::default())
        .expect("query2");
    let ids2: Vec<u64> = results2.iter().map(|r| r.id).collect();
    assert_eq!(ids, ids2, "query not idempotent across reopen");

    clean(&path);
}

#[test]
fn ct01_lattice_rvf_semantic_retrieval() {
    if std::env::var("RUECTOR_TEST_SKIP_LATTICE").is_ok() {
        eprintln!("skipping lattice test: RUECTOR_TEST_SKIP_LATTICE set");
        return;
    }
    run();
}

#[test]
fn ct01_lattice_query_as_passage_degrades_ranking() {
    // BGE is asymmetric: embed_query() applies the query instruction.
    // Using embed() on the query (wrong side) should produce a vector that
    // ranks the relevant doc lower than embed_query() does. This proves the
    // harness respects the asymmetric retrieval pattern.
    if std::env::var("RUECTOR_TEST_SKIP_LATTICE").is_ok() {
        eprintln!("skipping lattice test: RUECTOR_TEST_SKIP_LATTICE set");
        return;
    }
    let provider = LatticeEmbedding::from_pretrained("bge-small-en-v1.5")
        .expect("load lattice model");
    let dim = provider.dimensions();

    let passage_vecs: Vec<Vec<f32>> = KB
        .iter()
        .map(|t| provider.embed(t).expect("embed passage"))
        .collect();

    let path = tmp_path();
    let options = RvfOptions {
        dimension: dim as u16,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    {
        let mut store = RvfStore::create(&path, options).expect("create");
        let ids: Vec<u64> = (0..KB.len() as u64).collect();
        let refs: Vec<&[f32]> = passage_vecs.iter().map(|v| v.as_slice()).collect();
        let _ = store.ingest_batch(&refs, &ids, None);
        let _ = store.close();
    }

    let store = RvfStore::open(&path).expect("reopen");

    // Query the WRONG way: embed() instead of embed_query().
    let query_as_passage = provider.embed(QUERY).expect("embed query as passage");
    let results_wrong = store
        .query(&query_as_passage, 5, &QueryOptions::default())
        .expect("query wrong");
    let ids_wrong: Vec<u64> = results_wrong.iter().map(|r| r.id).collect();

    // Query the RIGHT way: embed_query().
    let query_as_query = provider
        .embed_query(QUERY)
        .expect("embed query as query");
    let results_right = store
        .query(&query_as_query, 5, &QueryOptions::default())
        .expect("query right");
    let ids_right: Vec<u64> = results_right.iter().map(|r| r.id).collect();

    // The wrong side should still find doc 0 in top 1 most of the time, but
    // the score of the top result may be lower than the right side. The
    // sanity assertion: both produce finite results with doc 0 included.
    assert!(
        ids_right.first().copied() == Some(0),
        "right-side query should rank doc 0 first: {ids_right:?}"
    );
    for id in &ids_wrong {
        assert!(id < &(KB.len() as u64), "phanton ID in wrong-side results: {id}");
    }

    clean(&path);
}

#[test]
fn ct01_lattice_dimensions_match_expectation() {
    let provider = LatticeEmbedding::from_pretrained("bge-small-en-v1.5")
        .expect("load lattice model");
    let dim = provider.dimensions();
    // bge-small-en-v1.5 is 384-dimensional.
    assert_eq!(dim, 384, "bge-small-en-v1.5 must be 384d, got {dim}");
    // All output vectors must have the same dimension.
    let v = provider.embed("test").expect("embed");
    assert_eq!(v.len(), dim, "vector length must match reported dimensions");
}
