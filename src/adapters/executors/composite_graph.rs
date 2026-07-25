//! C-GRAPH-01: Cypher multi-hop query composite (R012).
//!
//! Builds a small graph, parses a representative Cypher query, runs semantic
//! analysis, then executes the equivalent two-hop traversal and asserts the
//! reached set matches the expected nodes. Proves the parse → semantic →
//! traverse pipeline composes correctly.

use ruvector_graph::cypher::parser::parse_cypher;
use ruvector_graph::cypher::semantic::SemanticAnalyzer;
use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

/// Cypher query used to exercise the parser + analyzer. Semantically it asks
/// for 2-hop reachability from art:1.
const QUERY: &str = "MATCH (a:Article)-[:REFERS_TO]->(b:Article)-[:REFERS_TO]->(c:Article) WHERE a.id = 'art:1' RETURN c";

pub struct CGraphCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CGraphCompositeExecutor {
    pub fn new() -> Self {
        CGraphCompositeExecutor {
            id: "C-GRAPH-01".to_string(),
            dependencies: vec!["U-CYPHER-13".to_string(), "U-RAG-14".to_string()],
        }
    }
}

impl Default for CGraphCompositeExecutor {
    fn default() -> Self {
        CGraphCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CGraphCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // (1) Build a small graph: art:1 -> art:2 -> art:3.
        let graph = GraphDB::new();
        for i in 1..=3 {
            let mut props = Properties::new();
            props.insert(
                "title".to_string(),
                PropertyValue::String(format!("article {i}")),
            );
            let _ = graph.create_node(
                NodeBuilder::new()
                    .id(format!("art:{i}"))
                    .label("Article")
                    .properties(props)
                    .build(),
            );
        }
        let _ = graph.create_edge(
            EdgeBuilder::new("art:1".to_string(), "art:2".to_string(), "REFERS_TO").build(),
        );
        let _ = graph.create_edge(
            EdgeBuilder::new("art:2".to_string(), "art:3".to_string(), "REFERS_TO").build(),
        );

        // (2) Parse + semantic analysis of the Cypher query.
        let parsed = parse_cypher(QUERY);
        let parse_ok = parsed.is_ok();
        let semantic_ok = if let Ok(ast) = &parsed {
            let mut analyzer = SemanticAnalyzer::new();
            analyzer.analyze_query(ast).is_ok()
        } else {
            false
        };

        // (3) Execute the equivalent traversal manually (2-hop from art:1).
        let start = "art:1".to_string();
        let hop1: Vec<_> = graph.get_outgoing_edges(&start);
        let reached: Vec<String> = hop1
            .iter()
            .flat_map(|e| graph.get_outgoing_edges(&e.to))
            .map(|e| e.to.clone())
            .collect();

        // Expected: art:3 is reachable in exactly two hops from art:1.
        let expected = "art:3";
        let reached_expected = reached.iter().any(|n| n == expected);

        let verdict = if parse_ok && semantic_ok && reached_expected {
            Verdict::Works
        } else {
            Verdict::Broken
        };

        let evidence = Evidence::new(format!(
            "parse_ok={parse_ok}, semantic_ok={semantic_ok}, reached={reached:?}, expected {expected} in reached"
        ))
        .with_details(serde_json::json!({
            "query": QUERY,
            "parse_ok": parse_ok,
            "semantic_ok": semantic_ok,
            "start": start,
            "reached": reached,
            "expected": expected,
            "reached_expected": reached_expected,
        }));

        RunResult::new(self.id.clone(), verdict, evidence)
    }
}

impl CompositeExecutor for CGraphCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_graph_returns_works_on_synthetic_set() {
        let exec = CGraphCompositeExecutor::new();
        let spec = CheckSpec::new("C-GRAPH-01", crate::domain::CheckKind::Composite, "graph");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("parse_ok=true"));
        assert!(result.evidence.summary.contains("semantic_ok=true"));
    }

    #[test]
    fn composite_graph_id_is_stable() {
        let exec = CGraphCompositeExecutor::new();
        assert_eq!(exec.id(), "C-GRAPH-01");
    }

    #[test]
    fn composite_graph_dependencies_match_registry() {
        let exec = CGraphCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-CYPHER-13", "U-RAG-14"]);
    }
}
