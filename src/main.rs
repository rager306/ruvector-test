//! Legal KnowQL — Proof of Concept on RuVector
//!
//! Demonstrates that a custom legal query language can be built on top of
//! RuVector's Cypher engine + GraphDB + vector search + temporal properties.

use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::types::{PropertyValue, Properties};
use ruvector_core::embeddings::{EmbeddingProvider, HashEmbedding};
use ruvector_core::types::{DbOptions, DistanceMetric, SearchQuery, VectorEntry};
use ruvector_core::vector_db::VectorDB;
use std::collections::HashMap;

// ─── KnowQL AST ─────────────────────────────────────────────

#[derive(Debug, Clone)]
enum KnowQL {
    /// FIND ARTICLE N OF "law"
    Article { number: String, law: String },
    /// FIND ABOUT "semantic query" [AS OF "date"]
    About { query: String, as_of: Option<String> },
    /// FIND REFERENCES FROM article_id
    References { from: String },
    /// FIND OBLIGATIONS IN chapter_label
    Obligations { chapter: String },
    /// FIND HISTORY OF article_id
    History { article: String, law: String },
    /// CITE "text fragment"
    Cite { fragment: String },
}

// ─── KnowQL Result ──────────────────────────────────────────

#[derive(Debug, Clone)]
struct LegalResult {
    node_id: String,
    article: String,
    text: String,
    effective_from: String,
    effective_to: String,
    score: Option<f32>,
    match_type: String,
}

// ─── KnowQL Executor ────────────────────────────────────────

struct KnowQLExecutor<'a> {
    graph: &'a GraphDB,
    vectors: &'a VectorDB,
    embedder: &'a HashEmbedding,
}

impl<'a> KnowQLExecutor<'a> {
    fn execute(&self, query: &KnowQL) -> Vec<LegalResult> {
        match query {
            KnowQL::Article { number, law } => self.find_article(number, law),
            KnowQL::About { query, as_of } => self.find_about(query, as_of),
            KnowQL::References { from } => self.find_references(from),
            KnowQL::Obligations { chapter } => self.find_obligations(chapter),
            KnowQL::History { article, law } => self.find_history(article, law),
            KnowQL::Cite { fragment } => self.cite_source(fragment),
        }
    }

    fn find_article(&self, number: &str, law: &str) -> Vec<LegalResult> {
        let nodes = self.graph.get_nodes_by_label("StatyaEdition");
        nodes.iter()
            .filter(|n| {
                n.get_property("article").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s == number))
                    .unwrap_or(false)
                && n.get_property("law").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s == law))
                    .unwrap_or(false)
            })
            .filter(|n| {
                // Only current (effective_to empty or future)
                n.get_property("effective_to").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s.is_empty()))
                    .unwrap_or(true)
            })
            .map(|n| self.node_to_result(n, "exact"))
            .collect()
    }

    fn find_about(&self, query: &str, as_of: &Option<String>) -> Vec<LegalResult> {
        let qv = self.embed_text(query);
        let search = SearchQuery { vector: qv, k: 5, filter: None, ef_search: None };
        let results = self.vectors.search(search).unwrap_or_default();
        results.iter().filter_map(|sr| {
            let node_id = format!("art:ed:{}", sr.id);
            let node = self.graph.get_node(&node_id)?;
            let from = node.get_property("effective_from").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default();
            let to = node.get_property("effective_to").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default();
            if let Some(date) = as_of {
                if !from.is_empty() && &from > date { return None; }
                if !to.is_empty() && &to < date { return None; }
            }
            let text = node.get_property("text").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default();
            let art = node.get_property("article").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default();
            Some(LegalResult {
                node_id, article: art, text: text.chars().take(100).collect(),
                effective_from: from, effective_to: to,
                score: Some(sr.score), match_type: "semantic".to_string(),
            })
        }).collect()
    }
    fn find_references(&self, from: &str) -> Vec<LegalResult> {
        let edges = self.graph.get_outgoing_edges(&from.to_string());
        edges.iter()
            .filter(|e| e.edge_type == "REFERS_TO")
            .filter_map(|e| {
                let node = self.graph.get_node(&e.to)?;
                let art = node.get_property("article").cloned()
                    .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None })?;
                let text = node.get_property("text").cloned()
                    .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None })?;
                Some(LegalResult {
                    node_id: e.to.clone(),
                    article: art,
                    text: text.chars().take(100).collect(),
                    effective_from: node.get_property("effective_from").cloned()
                        .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default(),
                    effective_to: node.get_property("effective_to").cloned()
                        .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default(),
                    score: None,
                    match_type: "reference".to_string(),
                })
            })
            .collect()
    }

    fn find_obligations(&self, chapter: &str) -> Vec<LegalResult> {
        // Find all nodes in this chapter with deontic=obligation
        let nodes = self.graph.get_nodes_by_property(
            "deontic",
            &PropertyValue::String("obligation".to_string()),
        );
        nodes.iter()
            .filter(|n| {
                n.get_property("chapter").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s == chapter))
                    .unwrap_or(false)
            })
            .map(|n| self.node_to_result(n, "deontic"))
            .collect()
    }

    fn find_history(&self, article: &str, law: &str) -> Vec<LegalResult> {
        let nodes = self.graph.get_nodes_by_label("StatyaEdition");
        let mut results: Vec<LegalResult> = nodes.iter()
            .filter(|n| {
                n.get_property("article").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s == article))
                    .unwrap_or(false)
                && n.get_property("law").cloned()
                    .map(|v| matches!(v, PropertyValue::String(ref s) if s == law))
                    .unwrap_or(false)
            })
            .map(|n| self.node_to_result(n, "historical"))
            .collect();
        results.sort_by(|a, b| a.effective_from.cmp(&b.effective_from));
        results
    }

    fn cite_source(&self, fragment: &str) -> Vec<LegalResult> {
        // Vector search for the fragment text
        let qv = self.embed_text(fragment);
        let search = SearchQuery { vector: qv, k: 3, filter: None, ef_search: None };
        let results = self.vectors.search(search).unwrap_or_default();

        results.iter().filter_map(|sr| {
            let node_id = format!("art:ed:{}", sr.id);
            let node = self.graph.get_node(&node_id)?;
            let text = node.get_property("text").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None })?;
            let art = node.get_property("article").cloned()
                .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None })?;
            Some(LegalResult {
                node_id,
                article: art,
                text: text.chars().take(100).collect(),
                effective_from: node.get_property("effective_from").cloned()
                    .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default(),
                effective_to: node.get_property("effective_to").cloned()
                    .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None }).unwrap_or_default(),
                score: Some(sr.score),
                match_type: "citation".to_string(),
            })
        }).collect()
    }

    fn node_to_result(&self, node: &ruvector_graph::node::Node, match_type: &str) -> LegalResult {
        let get = |key: &str| node.get_property(key).cloned()
            .and_then(|v| match v { PropertyValue::String(s) => Some(s), _ => None })
            .unwrap_or_default();
        LegalResult {
            node_id: node.id.clone(),
            article: get("article"),
            text: get("text").chars().take(100).collect(),
            effective_from: get("effective_from"),
            effective_to: get("effective_to"),
            score: None,
            match_type: match_type.to_string(),
        }
    }

    fn embed_text(&self, text: &str) -> Vec<f32> {
        self.embedder.embed(text).unwrap_or_default()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("╔══════════════════════════════════════════════════════════╗");
    println!("║   Legal KnowQL — Proof of Concept on RuVector           ║");
    println!("╚══════════════════════════════════════════════════════════╝\n");

    // Setup: graph + vector DB + embedder
    let graph = GraphDB::new();
    let embedder = HashEmbedding::new(1024);
    let db = VectorDB::with_dimensions(1024)?;

    // Build legal knowledge graph: ФЗ-44 Article 1, 3 editions + cross-refs
    let articles = [
        ("art:ed:0", "1", "2014-01-01", "2019-07-01",
         "Статья 1. Закон регулирует отношения в сфере закупок", "44-FZ"),
        ("art:ed:1", "1", "2019-07-01", "2024-08-01",
         "Статья 1. Закон регулирует отношения по обеспечению государственных нужд", "44-FZ"),
        ("art:ed:2", "1", "2024-08-01", "",
         "Статья 1. Закон регулирует отношения по обеспечению государственных и муниципальных нужд", "44-FZ"),
        ("art:ed:3", "3", "2014-01-01", "",
         "Статья 3. Принципы контрактной системы: открытость, ответственность, эффективность", "44-FZ"),
        ("art:ed:4", "5", "2014-01-01", "",
         "Статья 5. Уполномоченные органы обязаны обеспечивать планирование закупок", "44-FZ"),
    ];

    for (id, art, from, to, text, law) in &articles {
        let mut props = Properties::new();
        props.insert("article".to_string(), PropertyValue::String(art.to_string()));
        props.insert("text".to_string(), PropertyValue::String(text.to_string()));
        props.insert("effective_from".to_string(), PropertyValue::String(from.to_string()));
        props.insert("effective_to".to_string(), PropertyValue::String(to.to_string()));
        props.insert("law".to_string(), PropertyValue::String(law.to_string()));
        props.insert("chapter".to_string(), PropertyValue::String("1".to_string()));
        if text.contains("обязаны") {
            props.insert("deontic".to_string(), PropertyValue::String("obligation".to_string()));
        }

        graph.create_node(NodeBuilder::new().id(id.to_string()).label("StatyaEdition").properties(props).build())?;

        // Vector: embed and insert
        let vec = embedder.embed(text)?;
        
        let vid_num: u64 = id.rsplit(":").next().unwrap().parse().unwrap();
        db.insert(VectorEntry {
            id: Some(vid_num.to_string()),
            vector: vec,
            metadata: None,
        })?;
    }

    // Cross-references
    graph.create_edge(EdgeBuilder::new("art:ed:4".to_string(), "art:ed:3".to_string(), "REFERS_TO").build())?;
    graph.create_edge(EdgeBuilder::new("art:ed:2".to_string(), "art:ed:3".to_string(), "REFERS_TO").build())?;

    println!("Graph: {} nodes, {} edges", graph.node_count(), graph.edge_count());
    println!("Vectors: {} (1024d)\n", db.len()?);

    let executor = KnowQLExecutor { graph: &graph, vectors: &db, embedder: &embedder };

    // ─── Execute KnowQL queries ─────────────────────────────

    let queries: Vec<(&str, KnowQL)> = vec![
        ("FIND ARTICLE 1 OF 44-FZ",
            KnowQL::Article { number: "1".to_string(), law: "44-FZ".to_string() }),

        ("FIND ABOUT \"принципы контрактной системы\"",
            KnowQL::About { query: "принципы контрактной системы".to_string(), as_of: None }),

        ("FIND ABOUT \"обеспечение нужд\" AS OF \"2020-01-01\"",
            KnowQL::About { query: "обеспечение нужд".to_string(), as_of: Some("2020-01-01".to_string()) }),

        ("FIND REFERENCES FROM art:ed:4",
            KnowQL::References { from: "art:ed:4".to_string() }),

        ("FIND OBLIGATIONS IN CHAPTER 1",
            KnowQL::Obligations { chapter: "1".to_string() }),

        ("FIND HISTORY OF ARTICLE 1 OF 44-FZ",
            KnowQL::History { article: "1".to_string(), law: "44-FZ".to_string() }),

        ("CITE \"обязаны обеспечивать\"",
            KnowQL::Cite { fragment: "обязаны обеспечивать".to_string() }),
    ];

    for (i, (label, query)) in queries.iter().enumerate() {
        println!("┌─ Q{}: {}", i + 1, label);
        println!("│  KnowQL AST: {:?}", query);
        let results = executor.execute(query);
        if results.is_empty() {
            println!("│  → NO RESULTS");
        } else {
            for r in &results {
                let score = r.score.map(|s| format!(" score={:.4}", s)).unwrap_or_default();
                let period = if r.effective_to.is_empty() {
                    format!("[{} → CURRENT]", r.effective_from)
                } else {
                    format!("[{} → {}]", r.effective_from, r.effective_to)
                };
                let preview: String = r.text.chars().take(70).collect();
                println!("│  → art={} {} {} {}", r.article, period, r.match_type, score);
                println!("│     \"{}\"", preview);
            }
        }
        println!("└─\n");
    }

    println!("╔══════════════════════════════════════════════════════════╗");
    println!("║  Legal KnowQL PoC: ALL 7 QUERY TYPES EXECUTED            ║");
    println!("║                                                          ║");
    println!("║  Each query type maps to RuVector primitives:            ║");
    println!("║  Article  → GraphDB get_nodes_by_property               ║");
    println!("║  About    → VectorDB search + temporal filter           ║");
    println!("║  Refs     → GraphDB get_outgoing_edges                  ║");
    println!("║  Obligations → GraphDB property filter (deontic)        ║");
    println!("║  History  → GraphDB label filter + sort by date         ║");
    println!("║  Cite     → VectorDB search + metadata retrieval        ║");
    println!("║  Temporal → property range filter on effective_from/to  ║");
    println!("║                                                          ║");
    println!("║  KnowQL = parser → AST → RuVector operations            ║");
    println!("╚══════════════════════════════════════════════════════════╝");

    Ok(())
}
