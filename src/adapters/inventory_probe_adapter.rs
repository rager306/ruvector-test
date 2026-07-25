//! Inventory probe adapter — composes GitNexusInventoryAdapter and writes the
//! resulting snapshot to `logs/<run_id>/inventory.json` (R013).
//!
//! Kept separate from GitNexusInventoryAdapter so the JSON envelope can evolve
//! independently of the binary query.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::adapters::gitnexus_inventory::GitNexusInventoryAdapter;
use crate::application::logs::LogsLayout;
use crate::ports::inventory::{InventoryError, InventoryPort, InventorySnapshot};

/// Canonical inventory.json payload. Adds repo and binary metadata to the raw
/// snapshot for downstream diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryProbePayload {
    pub queried_at: String,
    pub gitnexus_available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub node_count: u64,
    pub edge_count: u64,
    pub capability_surfaces: Vec<String>,
    /// Populated only when gitnexus_available=false; carries the error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl InventoryProbePayload {
    /// Build from a successful snapshot.
    pub fn from_snapshot(snapshot: InventorySnapshot, repo: Option<String>) -> Self {
        InventoryProbePayload {
            queried_at: snapshot.queried_at.clone(),
            gitnexus_available: snapshot.gitnexus_available,
            repo,
            node_count: snapshot.node_count,
            edge_count: snapshot.edge_count,
            capability_surfaces: snapshot.capability_surfaces,
            error: None,
        }
    }

    /// Build for the unavailable case — no snapshot, just an error.
    pub fn unavailable(error_msg: impl Into<String>, queried_at: impl Into<String>) -> Self {
        InventoryProbePayload {
            queried_at: queried_at.into(),
            gitnexus_available: false,
            repo: None,
            node_count: 0,
            edge_count: 0,
            capability_surfaces: Vec::new(),
            error: Some(error_msg.into()),
        }
    }
}

/// Run the inventory adapter and write the payload to logs/<run_id>/inventory.json.
/// Never fails — on adapter error, writes an "unavailable" payload so the file
/// always exists for DoD checks.
pub fn write_inventory_snapshot(
    layout: &LogsLayout,
    adapter: &GitNexusInventoryAdapter,
) -> std::io::Result<InventoryProbePayload> {
    let payload = match adapter.query_inventory() {
        Ok(snapshot) => InventoryProbePayload::from_snapshot(
            snapshot,
            // We don't expose repo on adapter yet; default kicks in inside.
            None,
        ),
        Err(InventoryError::Unavailable) => InventoryProbePayload::unavailable(
            "gitnexus unavailable",
            crate::application::logs::generate_run_id(),
        ),
        Err(InventoryError::QueryFailed(msg)) => InventoryProbePayload::unavailable(
            format!("gitnexus query failed: {msg}"),
            crate::application::logs::generate_run_id(),
        ),
    };

    let path = layout.inventory_json_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(&payload).map_err(|e| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, format!("serialize: {e}"))
    })?;
    std::fs::write(&path, json)?;
    Ok(payload)
}

/// Extension trait so LogsLayout can produce the inventory.json path.
pub trait LogsLayoutInventoryExt {
    fn inventory_json_path(&self) -> std::path::PathBuf;
}

impl LogsLayoutInventoryExt for LogsLayout {
    fn inventory_json_path(&self) -> std::path::PathBuf {
        self.run_dir().join("inventory.json")
    }
}

/// Read an InventoryProbePayload back from a path. Used by DoD checks.
pub fn read_inventory_payload(path: &Path) -> std::io::Result<InventoryProbePayload> {
    let raw = std::fs::read_to_string(path)?;
    serde_json::from_str(&raw)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("parse: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::gitnexus_inventory::GitNexusInventoryAdapter;
    use std::fs;
    use std::path::PathBuf;

    fn tempdir(label: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-invprobe-{}-{}-{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn write_inventory_snapshot_writes_unavailable_payload_when_binary_missing() {
        let root = tempdir("unavailable");
        let layout = LogsLayout::new_for_run("rid_inv").with_root(&root);
        layout.ensure_dirs().expect("ensure");

        let adapter = GitNexusInventoryAdapter::new().with_binary("definitely-not-on-path-xyz");
        let payload = write_inventory_snapshot(&layout, &adapter).expect("write");

        let path = layout.inventory_json_path();
        assert!(path.exists(), "inventory.json must exist even on unavailable");
        assert!(!payload.gitnexus_available);
        assert!(payload.error.is_some());

        let back = read_inventory_payload(&path).expect("read back");
        assert_eq!(back, payload);
    }

    #[test]
    fn inventory_payload_round_trips() {
        let payload = InventoryProbePayload::from_snapshot(
            InventorySnapshot {
                node_count: 100,
                edge_count: 200,
                capability_surfaces: vec!["RvfStore".to_string()],
                queried_at: "20260725T2146Z".to_string(),
                gitnexus_available: true,
            },
            Some("ruvector".to_string()),
        );
        let json = serde_json::to_string(&payload).expect("serialize");
        let back: InventoryProbePayload = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, payload);
    }

    #[test]
    fn unavailable_payload_omits_repo_field() {
        let payload =
            InventoryProbePayload::unavailable("gitnexus unavailable", "20260725T2146Z");
        let json = serde_json::to_string(&payload).expect("serialize");
        // repo field is None and must be skipped.
        assert!(!json.contains("\"repo\""));
        assert!(json.contains("\"gitnexus_available\":false"));
    }
}
