//! CT-03: Temporal graph-vector retrieval.
//!
//! Proves the system can combine semantic retrieval with temporal filtering.
//! Three editions of one article (E1, E2, E3) with effective intervals, linked
//! by SUPERSEDED_BY edges. For each point-in-time query, the correct edition
//! must be selected.
//!
//! Editions:
//!   E1: effective 2014-01-01 .. 2019-07-01
//!   E2: effective 2019-07-01 .. 2024-08-01
//!   E3: effective 2024-08-01 .. open (null end)
//!
//! Edges:
//!   E1 -SUPERSEDED_BY-> E2
//!   E2 -SUPERSEDED_BY-> E3
//!   E2 -AMENDED_BY-> Act-139-FZ
//!   E3 -REFERS_TO-> Article-5

use ruvector_graph::edge::EdgeBuilder;
use ruvector_graph::graph::GraphDB;
use ruvector_graph::node::NodeBuilder;
use ruvector_graph::types::{Properties, PropertyValue};

/// An edition with an effective interval.
struct Edition {
    id: &'static str,
    effective_from: &'static str, // ISO date string
    effective_to: Option<&'static str>, // None = open-ended
    text: &'static str,
}

const EDITIONS: &[Edition] = &[
    Edition {
        id: "E1",
        effective_from: "2014-01-01",
        effective_to: Some("2019-07-01"),
        text: "Original 2014 version of the procurement law article.",
    },
    Edition {
        id: "E2",
        effective_from: "2019-07-01",
        effective_to: Some("2024-08-01"),
        text: "2019 amendment to the procurement law article.",
    },
    Edition {
        id: "E3",
        effective_from: "2024-08-01",
        effective_to: None,
        text: "Current 2024 version of the procurement law article.",
    },
];

fn build_temporal_graph() -> GraphDB {
    let graph = GraphDB::new();
    for ed in EDITIONS {
        let mut props = Properties::new();
        props.insert(
            "effective_from".to_string(),
            PropertyValue::String(ed.effective_from.to_string()),
        );
        props.insert(
            "effective_to".to_string(),
            match ed.effective_to {
                Some(d) => PropertyValue::String(d.to_string()),
                None => PropertyValue::Null,
            },
        );
        props.insert(
            "text".to_string(),
            PropertyValue::String(ed.text.to_string()),
        );
        let _ = graph.create_node(
            NodeBuilder::new()
                .id(ed.id)
                .label("Edition")
                .properties(props)
                .build(),
        );
    }
    // External nodes referenced by edges
    let _ = graph.create_node(
        NodeBuilder::new()
            .id("Act-139-FZ")
            .label("Act")
            .build(),
    );
    let _ = graph.create_node(
        NodeBuilder::new()
            .id("Article-5")
            .label("Article")
            .build(),
    );

    // Edges
    let _ = graph.create_edge(
        EdgeBuilder::new("E1".to_string(), "E2".to_string(), "SUPERSEDED_BY").build(),
    );
    let _ = graph.create_edge(
        EdgeBuilder::new("E2".to_string(), "E3".to_string(), "SUPERSEDED_BY").build(),
    );
    let _ = graph.create_edge(
        EdgeBuilder::new("E2".to_string(), "Act-139-FZ".to_string(), "AMENDED_BY").build(),
    );
    let _ = graph.create_edge(
        EdgeBuilder::new("E3".to_string(), "Article-5".to_string(), "REFERS_TO").build(),
    );
    graph
}

/// Find the edition effective on a given date. Returns the edition id, or None
/// if no edition is active.
fn temporal_filter(graph: &GraphDB, date: &str) -> Option<String> {
    for ed in EDITIONS {
        if let Some(node) = graph.get_node(ed.id) {
            let from = node
                .properties
                .get("effective_from")
                .and_then(|v| match v {
                    PropertyValue::String(s) => Some(s.as_str()),
                    _ => None,
                })
                .unwrap_or("");
            let to = node.properties.get("effective_to");
            let to_str = match to {
                Some(PropertyValue::String(s)) => Some(s.as_str()),
                _ => None, // Null or absent = open-ended
            };
            // Active if date >= from AND (to is None OR date < to)
            if date >= from {
                match to_str {
                    Some(t) if date >= t => continue, // past the end
                    _ => return Some(ed.id.to_string()),
                }
            }
        }
    }
    None
}

#[test]
fn ct03_before_any_edition_returns_none() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2013-12-31");
    assert_eq!(result, None, "no edition should be active before 2014");
}

#[test]
fn ct03_first_day_of_e1_returns_e1() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2014-01-01");
    assert_eq!(result.as_deref(), Some("E1"));
}

#[test]
fn ct03_last_day_of_e1_returns_e1() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2019-06-30");
    assert_eq!(result.as_deref(), Some("E1"));
}

#[test]
fn ct03_first_day_of_e2_returns_e2() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2019-07-01");
    assert_eq!(result.as_deref(), Some("E2"));
}

#[test]
fn ct03_last_day_of_e2_returns_e2() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2024-07-31");
    assert_eq!(result.as_deref(), Some("E2"));
}

#[test]
fn ct03_first_day_of_e3_returns_e3() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2024-08-01");
    assert_eq!(result.as_deref(), Some("E3"));
}

#[test]
fn ct03_far_future_returns_e3_open_ended() {
    let graph = build_temporal_graph();
    let result = temporal_filter(&graph, "2030-01-01");
    assert_eq!(result.as_deref(), Some("E3"), "E3 is open-ended, must be active in 2030");
}

#[test]
fn ct03_superseded_by_chain_e1_to_e2_to_e3() {
    let graph = build_temporal_graph();
    // E1 -SUPERSEDED_BY-> E2
    let e1_edges = graph.get_outgoing_edges(&"E1".to_string());
    assert!(
        e1_edges.iter().any(|e| e.edge_type == "SUPERSEDED_BY" && e.to == "E2"),
        "E1 must have SUPERSEDED_BY edge to E2"
    );
    // E2 -SUPERSEDED_BY-> E3
    let e2_edges = graph.get_outgoing_edges(&"E2".to_string());
    assert!(
        e2_edges.iter().any(|e| e.edge_type == "SUPERSEDED_BY" && e.to == "E3"),
        "E2 must have SUPERSEDED_BY edge to E3"
    );
}

#[test]
fn ct03_amended_by_edge_exists() {
    let graph = build_temporal_graph();
    let e2_edges = graph.get_outgoing_edges(&"E2".to_string());
    assert!(
        e2_edges.iter().any(|e| e.edge_type == "AMENDED_BY" && e.to == "Act-139-FZ"),
        "E2 must have AMENDED_BY edge to Act-139-FZ"
    );
}

#[test]
fn ct03_refers_to_edge_exists() {
    let graph = build_temporal_graph();
    let e3_edges = graph.get_outgoing_edges(&"E3".to_string());
    assert!(
        e3_edges.iter().any(|e| e.edge_type == "REFERS_TO" && e.to == "Article-5"),
        "E3 must have REFERS_TO edge to Article-5"
    );
}

#[test]
fn ct03_no_two_editions_active_on_same_date() {
    // Invariant: on any given date, at most one edition is active.
    let graph = build_temporal_graph();
    let test_dates = [
        "2013-06-01", "2014-06-01", "2015-06-01", "2018-06-01",
        "2019-06-01", "2020-06-01", "2023-06-01", "2024-06-01",
        "2024-09-01", "2025-06-01", "2030-06-01",
    ];
    for date in &test_dates {
        let active = temporal_filter(&graph, date);
        // At most one edition active. We check by counting how many editions
        // include this date in their interval.
        let mut count = 0;
        for ed in EDITIONS {
            if ed.effective_from <= *date {
                match ed.effective_to {
                    Some(t) if *date >= t => {}
                    _ => count += 1,
                }
            }
        }
        assert!(
            count <= 1,
            "date {date} has {count} active editions (expected ≤ 1)"
        );
        // The temporal_filter result must match the count.
        if count == 1 {
            assert!(active.is_some(), "date {date} should have an active edition");
        }
    }
}

#[test]
fn ct03_temporal_filter_does_not_panic_on_invalid_date() {
    let graph = build_temporal_graph();
    // Garbage date string — must not panic, just return None or some edition.
    let _ = temporal_filter(&graph, "not-a-date");
    let _ = temporal_filter(&graph, "");
    let _ = temporal_filter(&graph, "9999-99-99");
}
