//! Capability executors migrated from the legacy `verify.rs` binary.
//!
//! Each executor implements [`crate::ports::CapabilityExecutor`] and carries a
//! stable id matching a [`crate::domain::CheckSpec`] in the registry. The
//! orchestrator dispatches by id; isolation (catch_unwind) is handled by the
//! orchestrator, so executors may freely panic without affecting siblings.

pub mod cypher;
pub mod dual_storage;
pub mod embedder;
pub mod gnn;
pub mod graph;
pub mod hybrid;
pub mod rvf;

use std::path::PathBuf;

/// Build the full set of nine M001 executors in registry id order. The bin
/// and integration tests use this to avoid hand-listing each one.
pub fn all_legacy_executors() -> Vec<Box<dyn crate::ports::CapabilityExecutor>> {
    vec![
        Box::new(rvf::RvfCreateExecutor::new()),
        Box::new(rvf::RvfPersistenceExecutor::new()),
        Box::new(hybrid::Bm25HybridExecutor::new()),
        Box::new(gnn::GnnRerankExecutor::new()),
        Box::new(cypher::CypherParseSemanticExecutor::new()),
        Box::new(graph::RagMultihopExecutor::new()),
        Box::new(dual_storage::DualStorageExecutor::new()),
        Box::new(dual_storage::DualPersistenceExecutor::new()),
        Box::new(embedder::EmbedderPathExecutor::new()),
    ]
}

/// Unique temporary path under std::env::temp_dir with a per-process prefix
/// to avoid collisions between concurrent test runs. Mirrors the legacy
/// `tmp_path` helper in `src/verify.rs`.
pub(crate) fn tmp_path(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-verify-{}-{name}",
        std::process::id()
    ));
    p
}

/// Remove a file if it exists; ignore errors (cleanup helper).
pub(crate) fn clean_path(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}
