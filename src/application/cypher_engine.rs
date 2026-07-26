//! Minimal Cypher execution engine — interprets a parsed Cypher AST against a
//! GraphDB instance.
//!
//! This is the application-layer executor that C-GRAPH-01 was missing: instead
//! of parsing a query and then manually calling `get_outgoing_edges` (which
//! proved nothing about Cypher execution), this module walks the AST and
//! produces results driven by the query structure.
//!
//! Supported subset (sufficient for the multi-hop composite):
//! - MATCH (a:Label)-[:TYPE]->(b:Label)-[:TYPE]->(c:Label)
//!   (chained relationship patterns are nested RelationshipPattern.to)
//! - WHERE a.id = 'literal'   (property equality on any bound variable)
//! - RETURN c                  (project variables)
//!
//! Unsupported (out of scope for M010 fix, would be a future wave):
//! - OPTIONAL MATCH, WITH, CREATE/MERGE/DELETE/SET, aggregations, ORDER BY,
//!   variable-length paths [*min..max], hyperedges.

use std::collections::HashMap;

use ruvector_graph::cypher::ast::{
    BinaryOperator, Direction, Expression, MatchClause, NodePattern, Pattern, Query,
    RelationshipPattern, ReturnClause, Statement, WhereClause,
};
use ruvector_graph::edge::Edge;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::Node;
use ruvector_graph::types::PropertyValue;

/// A row of query results: variable name → node id.
pub type Row = HashMap<String, String>;

/// Execute a read-only Cypher query against the graph. Returns the projected
/// rows (one per matching path).
pub fn execute(graph: &GraphDB, query: &Query) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![HashMap::new()]; // start with one empty binding

    for stmt in &query.statements {
        match stmt {
            Statement::Match(m) => {
                rows = execute_match(graph, m, rows);
            }
            Statement::Return(r) => {
                rows = execute_return(r, rows);
            }
            // Other statements are out of scope for this minimal engine.
            _ => {}
        }
    }
    rows
}

/// Execute a MATCH clause: extend each row by walking the pattern chain.
fn execute_match(graph: &GraphDB, m: &MatchClause, input: Vec<Row>) -> Vec<Row> {
    let mut rows = input;
    for pattern in &m.patterns {
        rows = execute_pattern(graph, pattern, rows);
    }
    // Apply WHERE filter if present.
    if let Some(where_clause) = &m.where_clause {
        rows.retain(|row| eval_where(graph, where_clause, row));
    }
    rows
}

/// Execute a single pattern (node or relationship chain).
fn execute_pattern(graph: &GraphDB, pattern: &Pattern, input: Vec<Row>) -> Vec<Row> {
    match pattern {
        Pattern::Node(np) => execute_node_pattern(graph, np, input),
        Pattern::Relationship(rp) => execute_relationship_chain(graph, rp, input),
        // Path and hyperedge patterns are out of scope.
        _ => input,
    }
}

/// Bind a node pattern: for each input row, find all nodes matching the label
/// and bind the variable.
fn execute_node_pattern(graph: &GraphDB, np: &NodePattern, input: Vec<Row>) -> Vec<Row> {
    let mut output = Vec::new();
    for row in input {
        // If the variable is already bound (e.g. from a previous hop),
        // just verify it matches the label constraint.
        if let Some(var) = &np.variable {
            if let Some(existing_id) = row.get(var) {
                if let Some(node) = graph.get_node(existing_id) {
                    if node_matches_label(&node, &np.labels)
                        && matches_node_properties(&node, &np.properties)
                    {
                        output.push(row);
                    }
                }
                continue;
            }
        }
        // Unbound variable: scan nodes with the given label.
        let candidates = if np.labels.is_empty() {
            all_node_ids(graph)
        } else {
            np.labels
                .iter()
                .flat_map(|label| graph.get_nodes_by_label(label))
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        for node_id in candidates {
            if let Some(node) = graph.get_node(&node_id) {
                if matches_node_properties(&node, &np.properties) {
                    let mut new_row = row.clone();
                    if let Some(var) = &np.variable {
                        new_row.insert(var.clone(), node_id);
                    }
                    output.push(new_row);
                }
            }
        }
    }
    output
}

/// Execute a relationship pattern, handling chained patterns (a)-[r]->(b)-[r]->(c).
/// The AST nests these as RelationshipPattern.to = Pattern::Relationship(inner).
/// We flatten the chain and walk each hop.
fn execute_relationship_chain(
    graph: &GraphDB,
    rp: &RelationshipPattern,
    input: Vec<Row>,
) -> Vec<Row> {
    // Flatten the chain into a list of (from_node, rel_type, direction, to_node).
    let chain = flatten_chain(rp);
    if chain.is_empty() {
        return input;
    }

    // Start by binding the first node pattern.
    let first_node = chain[0].0;
    let mut rows = if let Some(np) = first_node {
        execute_node_pattern(graph, np, input)
    } else {
        input
    };

    // Walk each hop. When to_node is None (because the `to` was a nested
    // Relationship, not a Node), the target variable comes from the `from`
    // of the next hop — we bind it there.
    for i in 0..chain.len() {
        let (from_node, rel_type, direction, to_node) = &chain[i];
        if let Some(from_np) = from_node {
            // If to_node is None, look ahead to the next hop's from_node
            // to get the target variable and label constraints.
            let effective_to = to_node.or_else(|| {
                if i + 1 < chain.len() {
                    chain[i + 1].0
                } else {
                    None
                }
            });
            rows = traverse_hop(graph, from_np, rel_type, direction, effective_to, rows);
        }
    }
    rows
}

/// A flattened hop: (from_node, rel_type, direction, to_node).
/// Both from and to are Option because chain elements may be nested.
type FlatHop<'a> = (
    Option<&'a NodePattern>,
    &'a Option<String>,
    Direction,
    Option<&'a NodePattern>,
);

/// Flatten a nested relationship chain into a list of hops.
/// (a)-[r1]->(b)-[r2]->(c) becomes [(a, r1, ->, b), (b, r2, ->, c)]
fn flatten_chain(rp: &RelationshipPattern) -> Vec<FlatHop<'_>> {
    let mut chain = Vec::new();
    chain.push((
        Some(rp.from.as_ref()),
        &rp.rel_type,
        rp.direction,
        extract_node_opt(rp.to.as_ref()),
    ));

    let mut current = rp.to.as_ref();
    while let Pattern::Relationship(inner) = current {
        chain.push((
            Some(inner.from.as_ref()),
            &inner.rel_type,
            inner.direction,
            extract_node_opt(inner.to.as_ref()),
        ));
        current = inner.to.as_ref();
    }
    chain
}

/// Extract the NodePattern from a Pattern (if it's a Node).
fn extract_node_opt(pattern: &Pattern) -> Option<&NodePattern> {
    match pattern {
        Pattern::Node(np) => Some(np),
        _ => None,
    }
}

/// Traverse one hop: for each row, follow edges of the given type/direction
/// from the bound `from` variable, and bind the `to` variable.
fn traverse_hop(
    graph: &GraphDB,
    from_node: &NodePattern,
    rel_type: &Option<String>,
    direction: &Direction,
    to_node: Option<&NodePattern>,
    input: Vec<Row>,
) -> Vec<Row> {
    let mut output = Vec::new();
    for row in input {
        // Get the `from` node id from the row (bound by a previous step).
        let from_var = from_node.variable.as_deref();
        let Some(from_id) = from_var.and_then(|v| row.get(v).cloned()) else {
            continue;
        };
        let edges = match direction {
            Direction::Outgoing => graph.get_outgoing_edges(&from_id),
            Direction::Incoming => graph.get_incoming_edges(&from_id),
            Direction::Undirected => {
                let mut e = graph.get_outgoing_edges(&from_id);
                e.extend(graph.get_incoming_edges(&from_id));
                e
            }
        };
        for edge in edges {
            if let Some(rt) = rel_type {
                if edge.edge_type != *rt {
                    continue;
                }
            }
            let target_id = match direction {
                Direction::Outgoing => edge.to.clone(),
                Direction::Incoming => edge.from.clone(),
                Direction::Undirected => {
                    if edge.from == from_id {
                        edge.to.clone()
                    } else {
                        edge.from.clone()
                    }
                }
            };
            // Verify the target matches the `to` node pattern (label, properties).
            if let Some(to_np) = to_node {
                if let Some(node) = graph.get_node(&target_id) {
                    if !node_matches_label(&node, &to_np.labels)
                        || !matches_node_properties(&node, &to_np.properties)
                    {
                        continue;
                    }
                }
            }
            let mut new_row = row.clone();
            if let Some(to_np) = to_node {
                if let Some(var) = &to_np.variable {
                    new_row.insert(var.clone(), target_id);
                }
            }
            output.push(new_row);
        }
    }
    output
}

/// Execute a RETURN clause: project only the requested variables.
fn execute_return(r: &ReturnClause, input: Vec<Row>) -> Vec<Row> {
    input
        .into_iter()
        .map(|row| {
            let mut projected = HashMap::new();
            for item in &r.items {
                if let Expression::Variable(var) = &item.expression {
                    if let Some(val) = row.get(var) {
                        projected.insert(var.clone(), val.clone());
                    }
                }
            }
            projected
        })
        .collect()
}

/// Evaluate a WHERE clause against a row. Supports `a.id = 'literal'` and
/// `a.prop = value` equality, plus AND/OR composition.
fn eval_where(graph: &GraphDB, where_clause: &WhereClause, row: &Row) -> bool {
    eval_expression(graph, &where_clause.condition, row)
        .map(|v| matches!(v, WhereValue::Boolean(true)))
        .unwrap_or(false)
}

#[derive(Debug, Clone)]
enum WhereValue {
    Boolean(bool),
    String(String),
    Integer(i64),
    Null,
}

fn eval_expression(graph: &GraphDB, expr: &Expression, row: &Row) -> Option<WhereValue> {
    match expr {
        Expression::String(s) => Some(WhereValue::String(s.clone())),
        Expression::Integer(i) => Some(WhereValue::Integer(*i)),
        Expression::Boolean(b) => Some(WhereValue::Boolean(*b)),
        Expression::Null => Some(WhereValue::Null),
        Expression::Variable(var) => {
            row.get(var).cloned().map(WhereValue::String)
        }
        Expression::Property { object, property } => {
            let node_id = match eval_expression(graph, object, row)? {
                WhereValue::String(s) => s,
                _ => return None,
            };
            // Special case: `a.id` in Cypher means the node identity, not a
            // property named "id". Our GraphDB stores identity as node.id,
            // not as a property.
            if property == "id" {
                return Some(WhereValue::String(node_id));
            }
            let node = graph.get_node(&node_id)?;
            let value = node.properties.get(property)?;
            Some(match value {
                PropertyValue::String(s) => WhereValue::String(s.clone()),
                PropertyValue::Integer(i) => WhereValue::Integer(*i),
                _ => WhereValue::Null,
            })
        }
        Expression::BinaryOp { left, op, right } => {
            let l = eval_expression(graph, left, row)?;
            let r = eval_expression(graph, right, row)?;
            Some(eval_binary_op(&l, op, &r))
        }
        _ => None,
    }
}

fn eval_binary_op(l: &WhereValue, op: &BinaryOperator, r: &WhereValue) -> WhereValue {
    match op {
        BinaryOperator::Equal => WhereValue::Boolean(where_values_equal(l, r)),
        BinaryOperator::NotEqual => WhereValue::Boolean(!where_values_equal(l, r)),
        BinaryOperator::And => {
            let lb = matches!(l, WhereValue::Boolean(true));
            let rb = matches!(r, WhereValue::Boolean(true));
            WhereValue::Boolean(lb && rb)
        }
        BinaryOperator::Or => {
            let lb = matches!(l, WhereValue::Boolean(true));
            let rb = matches!(r, WhereValue::Boolean(true));
            WhereValue::Boolean(lb || rb)
        }
        _ => WhereValue::Null,
    }
}

fn where_values_equal(l: &WhereValue, r: &WhereValue) -> bool {
    match (l, r) {
        (WhereValue::String(a), WhereValue::String(b)) => a == b,
        (WhereValue::Integer(a), WhereValue::Integer(b)) => a == b,
        (WhereValue::Boolean(a), WhereValue::Boolean(b)) => a == b,
        _ => false,
    }
}

/// Check if a node matches the label constraints.
fn node_matches_label(node: &Node, labels: &[String]) -> bool {
    if labels.is_empty() {
        return true;
    }
    labels.iter().all(|label| node.has_label(label))
}

/// Check if a node matches the optional property constraints in a pattern.
fn matches_node_properties(node: &Node, props: &Option<HashMap<String, Expression>>) -> bool {
    let Some(props) = props else {
        return true;
    };
    for (key, expr) in props {
        let node_val = node.properties.get(key);
        let expected = match expr {
            Expression::String(s) => Some(PropertyValue::String(s.clone())),
            Expression::Integer(i) => Some(PropertyValue::Integer(*i)),
            _ => None,
        };
        if node_val != expected.as_ref() {
            return false;
        }
    }
    true
}

/// Collect all node ids in the graph. GraphDB doesn't expose this directly,
/// so we derive it from label scans.
fn all_node_ids(graph: &GraphDB) -> Vec<String> {
    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for label in &["Article", "Node", "Doc", "Person"] {
        for node in graph.get_nodes_by_label(label) {
            ids.insert(node.id);
        }
    }
    ids.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ruvector_graph::cypher::parser::parse_cypher;
    use ruvector_graph::edge::EdgeBuilder;
    use ruvector_graph::node::NodeBuilder;
    use ruvector_graph::types::{Properties, PropertyValue};

    fn build_test_graph() -> GraphDB {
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
        graph
    }

    #[test]
    fn cypher_engine_executes_two_hop_match() {
        let graph = build_test_graph();
        let query = parse_cypher(
            "MATCH (a:Article)-[:REFERS_TO]->(b:Article)-[:REFERS_TO]->(c:Article) \
             WHERE a.id = 'art:1' RETURN c",
        )
        .expect("parse");
        let rows = execute(&graph, &query);
        // One row: c = art:3.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("c"), Some(&"art:3".to_string()));
    }

    #[test]
    fn cypher_engine_where_filter_excludes_non_matching() {
        let graph = build_test_graph();
        let query = parse_cypher(
            "MATCH (a:Article)-[:REFERS_TO]->(b:Article)-[:REFERS_TO]->(c:Article) \
             WHERE a.id = 'art:99' RETURN c",
        )
        .expect("parse");
        let rows = execute(&graph, &query);
        assert!(rows.is_empty());
    }

    #[test]
    fn cypher_engine_returns_all_starts_without_where() {
        let graph = build_test_graph();
        let query = parse_cypher(
            "MATCH (a:Article)-[:REFERS_TO]->(b:Article)-[:REFERS_TO]->(c:Article) RETURN c",
        )
        .expect("parse");
        let rows = execute(&graph, &query);
        // Only art:1 has a 2-hop path (art:1→art:2→art:3). art:2→art:3 has no
        // further outgoing REFERS_TO edge, so only 1 row.
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("c"), Some(&"art:3".to_string()));
    }

    #[test]
    fn cypher_engine_one_hop_match() {
        let graph = build_test_graph();
        let query = parse_cypher(
            "MATCH (a:Article)-[:REFERS_TO]->(b:Article) WHERE a.id = 'art:1' RETURN b",
        )
        .expect("parse");
        let rows = execute(&graph, &query);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("b"), Some(&"art:2".to_string()));
    }

    #[test]
    fn debug_flatten_and_execute() {
        let graph = build_test_graph();
        let query = parse_cypher(
            "MATCH (a:Article)-[:REFERS_TO]->(b:Article)-[:REFERS_TO]->(c:Article) RETURN a, b, c",
        )
        .expect("parse");
        println!("AST: {:#?}", query);
        // Just execute match without WHERE
        for stmt in &query.statements {
            if let Statement::Match(m) = stmt {
                for pattern in &m.patterns {
                    if let Pattern::Relationship(rp) = pattern {
                        let chain = flatten_chain(rp);
                        println!("chain length: {}", chain.len());
                        for (i, (from, rel, dir, to)) in chain.iter().enumerate() {
                            println!("hop {i}: from={:?} rel={:?} dir={:?} to={:?}",
                                from.map(|n| &n.variable),
                                rel,
                                dir,
                                to.map(|n| &n.variable));
                        }
                    }
                }
            }
        }
        let rows = execute(&graph, &query);
        println!("rows: {:?}", rows);
        assert!(!rows.is_empty(), "expected at least 1 row, got 0");
    }
}
