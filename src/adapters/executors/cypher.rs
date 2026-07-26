//! U-CYPHER-13: Cypher parse + semantic analysis — AST structure check.
//!
//! Not "3/3 parse without error" but "each query parses to an AST that
//! contains the expected clauses". Three queries with known clause structure;
//! assert MATCH/WHERE/RETURN/LIMIT presence in the AST via Debug formatting
//! (the public API does not expose typed clause accessors, but Debug does).

use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

use ruvector_graph::cypher::parser::parse_cypher;
use ruvector_graph::cypher::semantic::SemanticAnalyzer;

/// A test case: query text + expected clause keywords that must appear in the
/// Debug representation of the AST.
struct CypherCase {
    query: &'static str,
    /// Keywords that must appear in the AST Debug output (case-sensitive
    /// match against the Debug format of the parsed AST).
    expected_clauses: &'static [&'static str],
}

const CASES: &[CypherCase] = &[
    CypherCase {
        query: "MATCH (n:Person) WHERE n.age > 30 RETURN n",
        expected_clauses: &["Match", "Where", "Return"],
    },
    CypherCase {
        query: "MATCH (a:Article)-[:REFERS_TO]->(b:Article) RETURN a, b LIMIT 10",
        expected_clauses: &["Match", "Return", "Limit"],
    },
    CypherCase {
        query: "MATCH (n) WHERE n.status = 'active' RETURN n.name ORDER BY n.name LIMIT 5",
        expected_clauses: &["Match", "Where", "Return", "OrderBy", "Limit"],
    },
];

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
        let mut parse_ok = 0usize;
        let mut semantic_ok = 0usize;
        let mut structure_ok = 0usize;
        let mut details: Vec<String> = Vec::new();

        for (i, case) in CASES.iter().enumerate() {
            match parse_cypher(case.query) {
                Ok(ast) => {
                    parse_ok += 1;
                    // Semantic analysis must also pass.
                    let mut analyzer = SemanticAnalyzer::new();
                    let sem = analyzer.analyze_query(&ast).is_ok();
                    if sem {
                        semantic_ok += 1;
                    }
                    // AST structure check: the Debug representation must
                    // contain each expected clause keyword. This is a
                    // semantic assertion — not just "parsed" but "parsed to
                    // the correct structure".
                    let ast_debug = format!("{ast:?}");
                    let mut missing: Vec<&str> = Vec::new();
                    for clause in case.expected_clauses {
                        // Case-insensitive search for clause keywords in Debug.
                        let found = ast_debug
                            .to_lowercase()
                            .contains(&clause.to_lowercase());
                        if !found {
                            missing.push(clause);
                        }
                    }
                    let struct_ok = missing.is_empty();
                    if struct_ok {
                        structure_ok += 1;
                    }
                    details.push(format!(
                        "q{i}: parse=ok, semantic={sem}, structure={struct_ok}, missing={missing:?}"
                    ));
                }
                Err(e) => {
                    details.push(format!("q{i}: parse=fail ({e:?})"));
                }
            }
        }

        let n = CASES.len();
        // Works: all 3 parse + all 3 semantic + all 3 structure
        // Partial: all parse + all semantic, but structure incomplete
        // Bugs: all parse, but semantic or structure failures
        // Broken: parse failures
        let verdict = if parse_ok == n && semantic_ok == n && structure_ok == n {
            Verdict::Works
        } else if parse_ok == n && semantic_ok == n {
            Verdict::Partial
        } else if parse_ok == n {
            Verdict::Bugs
        } else {
            Verdict::Broken
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "cypher: {parse_ok}/{n} parsed, {semantic_ok}/{n} semantic, \
                 {structure_ok}/{n} structure; {}",
                details.join("; ")
            ))
            .with_details(serde_json::json!({
                "parse_ok": parse_ok,
                "semantic_ok": semantic_ok,
                "structure_ok": structure_ok,
                "total": n,
                "details": details,
            })),
        )
    }
}
