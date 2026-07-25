//! U-RAG-14: 2-hop graph traversal.

use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

pub struct RagMultihopExecutor {
    id: String,
}

impl RagMultihopExecutor {
    pub fn new() -> Self {
        RagMultihopExecutor {
            id: "U-RAG-14".to_string(),
        }
    }
}

impl Default for RagMultihopExecutor {
    fn default() -> Self {
        RagMultihopExecutor::new()
    }
}

impl CapabilityExecutor for RagMultihopExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let graph = GraphDB::new();
        for i in 1..=3 {
            let mut props = Properties::new();
            props.insert(
                "text".to_string(),
                PropertyValue::String(format!("article {i} content")),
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

        let hop1 = graph.get_outgoing_edges(&"art:1".to_string());
        let hop2: Vec<String> = hop1
            .iter()
            .flat_map(|e| graph.get_outgoing_edges(&e.to))
            .map(|e| e.to.clone())
            .collect();

        let ok = hop2.contains(&"art:3".to_string());
        RunResult::new(
            self.id.clone(),
            if ok { Verdict::Works } else { Verdict::Broken },
            Evidence::new(format!("2-hop from art:1 reached: {hop2:?}")),
        )
    }
}
