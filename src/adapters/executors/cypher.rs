//! U-CYPHER-13: parse + semantic analysis over three representative queries.

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use ruvector_graph::cypher::parser::parse_cypher;
use ruvector_graph::cypher::semantic::SemanticAnalyzer;

pub struct CypherParseSemanticExecutor {
    id: String,
}

impl CypherParseSemanticExecutor {
    pub fn new() -> Self {
        CypherParseSemanticExecutor {
            id: "U-CYPHER-13".to_string(),
        }
    }
}

impl Default for CypherParseSemanticExecutor {
    fn default() -> Self {
        CypherParseSemanticExecutor::new()
    }
}

impl CapabilityExecutor for CypherParseSemanticExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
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
                    if analyzer.analyze_query(&ast).is_ok() {
                        ok_count += 1;
                    }
                }
                Err(_) => {}
            }
        }

        let evidence = format!("{ok_count}/3 queries parsed + analyzed");
        RunResult::new(
            self.id.clone(),
            if ok_count == 3 { Verdict::Works } else { Verdict::Broken },
            Evidence::new(evidence),
        )
    }
}
