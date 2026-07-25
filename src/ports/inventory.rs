//! InventoryPort — queries a code-graph inventory source (R013).
//!
//! The concrete adapter (GitNexusInventoryAdapter) lives in the adapter ring.
//! Domain stays free of MCP/gitnexus-specific imports.

use serde::{Deserialize, Serialize};

use std::fmt;

/// Snapshot of the code-graph inventory at a point in time. Fields with
/// `#[serde(default)]` keep older snapshots comparable across releases (R005).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InventorySnapshot {
    /// Total nodes in the code graph.
    #[serde(default)]
    pub node_count: u64,
    /// Total edges in the code graph.
    #[serde(default)]
    pub edge_count: u64,
    /// Capability surfaces discovered (struct/function/module names matching
    /// a capability pattern, e.g. Executor|Store|Embedder|Probe).
    #[serde(default)]
    pub capability_surfaces: Vec<String>,
    /// Compact ISO-8601-ish timestamp of when the snapshot was taken.
    #[serde(default)]
    pub queried_at: String,
    /// True when the inventory source (GitNexus MCP / CLI) responded.
    #[serde(default)]
    pub gitnexus_available: bool,
}

/// Errors an inventory implementation may surface.
#[derive(Debug)]
pub enum InventoryError {
    /// Inventory source not running or not on PATH.
    Unavailable,
    /// Inventory source returned an error or could not be parsed.
    QueryFailed(String),
}

impl fmt::Display for InventoryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InventoryError::Unavailable => write!(f, "inventory source unavailable"),
            InventoryError::QueryFailed(msg) => write!(f, "inventory query failed: {msg}"),
        }
    }
}

impl std::error::Error for InventoryError {}

/// Port: query the code-graph inventory.
pub trait InventoryPort {
    fn query_inventory(&self) -> Result<InventorySnapshot, InventoryError>;
}
