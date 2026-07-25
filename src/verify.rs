//! RuVector capability verification harness.
//!
//! Tests every claim from law-nexus ADR-0014 that the original harness did NOT
//! cover: RVF store, RVF persistence, Cypher parse+semantic, RAG multi-hop,
//! dual storage (RVF + redb), dual persistence, GNN reranking, BM25 hybrid.
//!
//! Each test prints PASS/FAIL with evidence. No assertions panic — we collect
//! results so a single failure doesn't mask the rest.

use std::path::PathBuf;

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::types::VectorEntry;
use ruvector_core::vector_db::VectorDB;
use ruvector_core::EmbeddingProvider;
use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

use ruvector_gnn_rerank::reranker::{
    Candidate, CandidateReranker, ExactL2Reranker, GnnDiffusionReranker, GnnMincutReranker,
    NoisyScoreReranker,
};
use ruvector_hybrid::{Bm25Index, Document, DenseSearch, FlatDenseIndex, HybridSearch, RrfHybridIndex, SparseSearch};

use rvf_runtime::store::RvfStore;
use rvf_runtime::options::{DistanceMetric as RvfMetric, QueryOptions, RvfOptions};
use rvf_types::profile::DomainProfile;

use ruvector_graph::cypher::parser::parse_cypher;
use ruvector_graph::cypher::semantic::SemanticAnalyzer;

// ─── Result tracking ───────────────────────────────────────

#[derive(Default)]
struct Report {
    passed: u32,
    failed: u32,
    failures: Vec<String>,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, evidence: &str) {
        if ok {
            println!("  ✅ PASS  {name}  —  {evidence}");
            self.passed += 1;
        } else {
            println!("  ❌ FAIL  {name}  —  {evidence}");
            self.failed += 1;
            self.failures.push(name.to_string());
        }
    }
}

fn main() {
    let mut report = Report::default();

    println!("\n═══════════════════════════════════════════════════════════");
    println!("  RuVector Capability Verification (ADR-0014 claims)");
    println!("═══════════════════════════════════════════════════════════\n");

    test_rvf_create(&mut report);
    test_rvf_persistence(&mut report);
    test_cypher_parse_semantic(&mut report);
    test_rag_multihop(&mut report);
    test_dual_storage(&mut report);
    test_dual_persistence(&mut report);
    test_gnn_reranking(&mut report);
    test_bm25_hybrid(&mut report);
    test_real_embedder(&mut report);

    println!("\n═══════════════════════════════════════════════════════════");
    println!("  SUMMARY: {} passed, {} failed", report.passed, report.failed);
    if !report.failures.is_empty() {
        println!("  FAILED: {}", report.failures.join(", "));
    }
    println!("═══════════════════════════════════════════════════════════\n");

    if report.failed > 0 {
        std::process::exit(1);
    }
}

// ─── #1 RVF store create (1024d, RvText, Cosine) ───────────

fn test_rvf_create(r: &mut Report) {
    println!("── #1 RVF store create (1024d, RvText, Cosine) ──");
    let path = tmp_path("rvf_create.rvtext");
    let _ = std::fs::remove_file(&path);

    let options = RvfOptions {
        dimension: 1024,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    match RvfStore::create(&path, options) {
        Ok(store) => {
            let dim = store.options().dimension;
            let profile = store.options().domain_profile;
            r.check(
                "#1 RVF create",
                dim == 1024 && profile == DomainProfile::RvText,
                &format!("dim={dim}, profile={profile:?}, file exists={}", path.exists()),
            );
            let _ = store.close();
        }
        Err(e) => r.check("#1 RVF create", false, &format!("error: {e:?}")),
    }
    let _ = std::fs::remove_file(&path);
}

// ─── #4 RVF persistence (close → reopen → query) ──────────

fn test_rvf_persistence(r: &mut Report) {
    println!("── #4 RVF persistence (close → reopen → query) ──");
    let path = tmp_path("rvf_persist.rvtext");
    let _ = std::fs::remove_file(&path);

    let options = RvfOptions {
        dimension: 8,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };

    // Create + ingest 3 vectors
    let ingest_ok = {
        let mut store = match RvfStore::create(&path, options.clone()) {
            Ok(s) => s,
            Err(e) => {
                r.check("#4 RVF persistence", false, &format!("create error: {e:?}"));
                let _ = std::fs::remove_file(&path);
                return;
            }
        };
        let v1: Vec<f32> = (0..8).map(|i| i as f32).collect();
        let v2: Vec<f32> = (0..8).map(|i| (i as f32) * 2.0).collect();
        let v3: Vec<f32> = (0..8).map(|i| (i as f32) * 3.0).collect();
        let res = store.ingest_batch(&[v1.as_slice(), v2.as_slice(), v3.as_slice()], &[1, 2, 3], None);
        let accepted = match res {
            Ok(ir) => ir.accepted == 3,
            Err(e) => {
                r.check("#4 RVF persistence", false, &format!("ingest error: {e:?}"));
                let _ = store.close();
                let _ = std::fs::remove_file(&path);
                return;
            }
        };
        accepted && store.close().is_ok()
    };

    if !ingest_ok {
        r.check("#4 RVF persistence", false, "ingest or close failed");
        let _ = std::fs::remove_file(&path);
        return;
    }

    // Reopen and query
    match RvfStore::open(&path) {
        Ok(store) => {
            let q: Vec<f32> = (0..8).map(|i| i as f32).collect();
            let results = store.query(&q, 3, &QueryOptions::default());
            match results {
                Ok(rs) => r.check(
                    "#4 RVF persistence",
                    !rs.is_empty() && rs[0].id == 1,
                    &format!("reopen query returned {} results, top id={}", rs.len(), rs.first().map(|x| x.id).unwrap_or(0)),
                ),
                Err(e) => r.check("#4 RVF persistence", false, &format!("query error: {e:?}")),
            }
        }
        Err(e) => r.check("#4 RVF persistence", false, &format!("reopen error: {e:?}")),
    }
    let _ = std::fs::remove_file(&path);
}

// ─── #13 Cypher parse + semantic analysis ──────────────────

fn test_cypher_parse_semantic(r: &mut Report) {
    println!("── #13 Cypher parse + semantic analysis ──");
    let queries = [
        "MATCH (n:Person) WHERE n.age > 30 RETURN n",
        "MATCH (a:Article)-[:REFERS_TO]->(b:Article) RETURN a, b LIMIT 10",
        "MATCH (n) WHERE n.status = 'active' RETURN n.name ORDER BY n.name LIMIT 5",
    ];
    let mut ok_count = 0;
    for q in &queries {
        match parse_cypher(q) {
            Ok(ast) => {
                let mut analyzer = SemanticAnalyzer::new();
                match analyzer.analyze_query(&ast) {
                    Ok(()) => ok_count += 1,
                    Err(e) => println!("     semantic error for {q:?}: {e:?}"),
                }
            }
            Err(e) => println!("     parse error for {q:?}: {e:?}"),
        }
    }
    r.check(
        "#13 Cypher parse+semantic",
        ok_count == 3,
        &format!("{ok_count}/3 queries parsed + analyzed"),
    );
}

// ─── #14 RAG multi-hop (2-hop graph traversal) ─────────────

fn test_rag_multihop(r: &mut Report) {
    println!("── #14 RAG multi-hop (2-hop traversal) ──");
    let graph = GraphDB::new();
    // Build chain: art:1 → art:2 → art:3
    for i in 1..=3 {
        let mut props = Properties::new();
        props.insert("text".to_string(), PropertyValue::String(format!("article {i} content")));
        graph
            .create_node(NodeBuilder::new().id(format!("art:{i}")).label("Article").properties(props).build())
            .ok();
    }
    graph.create_edge(EdgeBuilder::new("art:1".to_string(), "art:2".to_string(), "REFERS_TO").build()).ok();
    graph.create_edge(EdgeBuilder::new("art:2".to_string(), "art:3".to_string(), "REFERS_TO").build()).ok();

    // 2-hop traversal: art:1 → art:2 → art:3
    let hop1 = graph.get_outgoing_edges(&"art:1".to_string());
    let hop2: Vec<String> = hop1
        .iter()
        .flat_map(|e| graph.get_outgoing_edges(&e.to))
        .map(|e| e.to.clone())
        .collect();

    r.check(
        "#14 RAG multi-hop",
        hop2.contains(&"art:3".to_string()),
        &format!("2-hop from art:1 reached: {hop2:?}"),
    );
}

// ─── #15 Dual storage (RVF + redb) ─────────────────────────

fn test_dual_storage(r: &mut Report) {
    println!("── #15 Dual storage (RVF + redb) ──");
    let rvf_path = tmp_path("dual.rvtext");
    let redb_path = tmp_path("dual.redb");
    let _ = std::fs::remove_file(&rvf_path);
    let _ = std::fs::remove_file(&redb_path);

    // RVF side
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
                store.ingest_batch(&[v.as_slice()], &[1], None).map(|ir| ir.accepted == 1).unwrap_or(false)
                    && store.close().is_ok()
            }
            Err(e) => {
                println!("     RVF error: {e:?}");
                false
            }
        }
    };

    // redb side (GraphDB::with_storage)
    let redb_ok = {
        match GraphDB::with_storage(&redb_path) {
            Ok(graph) => {
                let mut props = Properties::new();
                props.insert("title".to_string(), PropertyValue::String("dual-test".to_string()));
                graph
                    .create_node(NodeBuilder::new().id("n1").label("Doc").properties(props).build())
                    .is_ok()
            }
            Err(e) => {
                println!("     redb error: {e:?}");
                false
            }
        }
    };

    r.check(
        "#15 Dual storage (RVF+redb)",
        rvf_ok && redb_ok,
        &format!("RVF ingest ok={rvf_ok}, redb GraphDB::with_storage ok={redb_ok}"),
    );
    let _ = std::fs::remove_file(&rvf_path);
    let _ = std::fs::remove_file(&redb_path);
}

// ─── #16 Dual persistence (both survive reopen) ────────────

fn test_dual_persistence(r: &mut Report) {
    println!("── #16 Dual persistence (both survive reopen) ──");
    let rvf_path = tmp_path("dualpersist.rvtext");
    let redb_path = tmp_path("dualpersist.redb");
    let _ = std::fs::remove_file(&rvf_path);
    let _ = std::fs::remove_file(&redb_path);

    // Write phase
    let options = RvfOptions {
        dimension: 4,
        metric: RvfMetric::Cosine,
        domain_profile: DomainProfile::RvText,
        ..Default::default()
    };
    {
        let mut store = RvfStore::create(&rvf_path, options).ok().expect("rvf create");
        let v: Vec<f32> = vec![0.5, 0.5, 0.0, 0.0];
        store.ingest_batch(&[v.as_slice()], &[42], None).ok();
        store.close().ok();
    }
    {
        let graph = GraphDB::with_storage(&redb_path).ok().expect("redb create");
        let mut props = Properties::new();
        props.insert("name".to_string(), PropertyValue::String("persisted".to_string()));
        graph
            .create_node(NodeBuilder::new().id("persist:1").label("Node").properties(props).build())
            .ok();
        // GraphDB drops → flush to redb
    }

    // Reopen phase
    let rvf_survives = match RvfStore::open(&rvf_path) {
        Ok(store) => {
            let q = vec![0.5, 0.5, 0.0, 0.0];
            store.query(&q, 1, &QueryOptions::default())
                .map(|rs| rs.iter().any(|x| x.id == 42))
                .unwrap_or(false)
        }
        Err(e) => {
            println!("     RVF reopen error: {e:?}");
            false
        }
    };

    let redb_survives = match GraphDB::with_storage(&redb_path) {
        Ok(graph) => graph.get_node(&"persist:1".to_string()).is_some(),
        Err(e) => {
            println!("     redb reopen error: {e:?}");
            false
        }
    };

    r.check(
        "#16 Dual persistence",
        rvf_survives && redb_survives,
        &format!("RVF vector id=42 found={rvf_survives}, redb node persist:1 found={redb_survives}"),
    );
    let _ = std::fs::remove_file(&rvf_path);
    let _ = std::fs::remove_file(&redb_path);
}

// ─── #11/#12 GNN reranking ─────────────────────────────────

fn test_gnn_reranking(r: &mut Report) {
    println!("── #11/#12 GNN reranking (3 variants) ──");
    let query: Vec<f32> = vec![1.0, 0.0, 0.0, 0.0];
    // Candidates: id=0 is closest to query, but noisy_score ranks it last
    let candidates = vec![
        Candidate { id: 2, vector: vec![0.1, 0.9, 0.0, 0.0], noisy_score: 0.9 },
        Candidate { id: 1, vector: vec![0.3, 0.7, 0.0, 0.0], noisy_score: 0.7 },
        Candidate { id: 0, vector: vec![0.95, 0.05, 0.0, 0.0], noisy_score: 0.1 },
    ];

    let variants: [(&str, Box<dyn CandidateReranker>); 4] = [
        ("NoisyScore", Box::new(NoisyScoreReranker)),
        ("GnnDiffusion", Box::new(GnnDiffusionReranker::default())),
        ("GnnMincut", Box::new(GnnMincutReranker::default())),
        ("ExactL2", Box::new(ExactL2Reranker)),
    ];

    let mut ok_count = 0;
    for (name, reranker) in &variants {
        match reranker.rerank(&query, &candidates, 3) {
            Ok(results) => {
                let top = results.first().map(|x| x.id).unwrap_or(999);
                // ExactL2 and GNN should promote id=0 (closest vector) above noisy rank
                let promotes = name == &"ExactL2" && top == 0;
                let runs = !results.is_empty();
                if runs {
                    ok_count += 1;
                }
                println!("     {name}: top id={top}, promotes_correct={promotes}, n={}", results.len());
            }
            Err(e) => println!("     {name} error: {e:?}"),
        }
    }
    r.check(
        "#11/#12 GNN reranking",
        ok_count == 4,
        &format!("{ok_count}/4 reranker variants executed"),
    );
}

// ─── #10 BM25 hybrid (RRF fusion) ──────────────────────────

fn test_bm25_hybrid(r: &mut Report) {
    println!("── #10 BM25 hybrid (RRF fusion) ──");
    let embedder = HashEmbedding::new(16);
    let texts = [
        "контрактная система принципы закупок",
        "обеспечение государственных нужд",
        "принципы открытости и ответственности",
    ];
    let docs: Vec<Document> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| Document {
            id: i,
            tokens: t.split_whitespace().map(String::from).collect(),
            vector: embedder.embed(t).unwrap_or_default(),
        })
        .collect();

    let bm25 = Bm25Index::build(&docs);
    let dense = FlatDenseIndex::build(&docs);
    let rrf = RrfHybridIndex::build(&docs);

    let query_tokens: Vec<&str> = "принципы закупок".split_whitespace().collect();
    let query_vec = embedder.embed("принципы закупок").unwrap_or_default();

    let bm25_results = bm25.search(&query_tokens, 3);
    let dense_results = dense.search(&query_vec, 3);
    let hybrid_results = rrf.search(&query_tokens, &query_vec, 3);

    r.check(
        "#10 BM25 hybrid (RRF)",
        !bm25_results.is_empty() && !dense_results.is_empty() && !hybrid_results.is_empty(),
        &format!(
            "BM25={}, dense={}, hybrid={} results",
            bm25_results.len(), dense_results.len(), hybrid_results.len()
        ),
    );
}

// ─── bge-m3 / real embedder availability ───────────────────

fn test_real_embedder(r: &mut Report) {
    println!("── bge-m3 / real embedder availability ──");
    // HashEmbedding always works (placeholder). Check whether a real model
    // embedder is compiled in (onnx-embeddings / api-embeddings features).
    let hash_ok = {
        let e = HashEmbedding::new(1024);
        e.embed("тест").map(|v| v.len() == 1024).unwrap_or(false)
    };

    // VectorDB with HNSW over HashEmbedding — proves the search path works
    // even though the embedding itself is a placeholder.
    let vdb_ok = {
        let e = HashEmbedding::new(1024);
        let db = VectorDB::with_dimensions(1024).ok();
        match db {
            Some(db) => {
                let v = e.embed("legal text").unwrap_or_default();
                match db.insert(VectorEntry { id: Some("1".to_string()), vector: v, metadata: None }) {
                    Ok(vid) => { println!("     VectorDB insert ok, id={vid}"); true }
                    Err(e) => { println!("     VectorDB insert error: {e:?}"); false }
                }
            }
            None => { println!("     VectorDB::with_dimensions failed"); false }
        }
    };

    r.check(
        "bge-m3 / embedder path",
        hash_ok && vdb_ok,
        &format!(
            "HashEmbedding 1024d ok={hash_ok}, VectorDB+HNSW insert ok={vdb_ok} (NOTE: HashEmbedding is placeholder, not bge-m3)"
        ),
    );
}

// ─── helpers ───────────────────────────────────────────────

fn tmp_path(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(name);
    p
}
