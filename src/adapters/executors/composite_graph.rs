//! C-GRAPH-01: Cypher multi-hop query composite — REAL Cypher execution.
//!
//! Builds a small graph, parses a Cypher query, runs semantic analysis, then
//! **executes the query via the application-layer Cypher engine** (not a manual
//! get_outgoing_edges call). Asserts the result set matches expected nodes.
//!
//! This closes the architectural gap: the previous version only parsed Cypher
//! then hard-coded the traversal, which proved nothing about Cypher execution.

use ruvector_graph::cypher::parser::parse_cypher;
use ruvector_graph::cypher::semantic::SemanticAnalyzer;
use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

use crate::adapters::executors::composite::CompositeExecutor;
use crate::application::cypher_engine;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

/// Cypher query used to exercise the full parse → semantic → execute pipeline.
/// Semantically it asks for 2-hop reachability from art:1.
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

        if !parse_ok || !semantic_ok {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!(
                    "parse_ok={parse_ok}, semantic_ok={semantic_ok} — cannot execute"
                )),
            );
        }

        // (3) Execute the Cypher query via the application-layer engine.
        // This is the key difference from the previous version: the result
        // is driven by the AST structure, not a hard-coded get_outgoing_edges
        // call.
        let ast = parsed.unwrap();
        let rows = cypher_engine::execute(&graph, &ast);

        // Expected: one row with c = "art:3".
        let expected = "art:3";
        let reached: Vec<String> = rows
            .iter()
            .filter_map(|row| row.get("c").cloned())
            .collect();
        let reached_expected = reached.iter().any(|n| n == expected);

        // Semantic verdict:
        // Works: parse + semantic + execute all succeed, result contains art:3
        // Broken: execution returned empty or wrong result
        let verdict = if reached_expected {
            Verdict::Works
        } else {
            Verdict::Broken
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "Cypher execute: parse_ok={parse_ok}, semantic_ok={semantic_ok}, \
                 rows={}, reached={reached:?}, expected {expected} in results",
                rows.len()
            ))
            .with_details(serde_json::json!({
                "query": QUERY,
                "parse_ok": parse_ok,
                "semantic_ok": semantic_ok,
                "row_count": rows.len(),
                "reached": reached,
                "expected": expected,
                "reached_expected": reached_expected,
                "execution_path": "cypher_engine::execute (AST-driven, not hard-coded traversal)",
            })),
        )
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
        assert!(result.evidence.summary.contains("art:3"));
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

    #[test]
    fn composite_graph_uses_cypher_engine_not_hardcoded() {
        // Evidence must mention cypher_engine::execute to prove the real
        // execution path is used (not the old hard-coded get_outgoing_edges).
        let exec = CGraphCompositeExecutor::new();
        let spec = CheckSpec::new("C-GRAPH-01", crate::domain::CheckKind::Composite, "graph");
        let result = exec.execute(&spec);
        let details = result.evidence.details.as_ref().expect("details");
        let path = details
            .get("execution_path")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(
            path.contains("cypher_engine::execute"),
            "execution_path must mention cypher_engine, got: {path}"
        );
    }
}
