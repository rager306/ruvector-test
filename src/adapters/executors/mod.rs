//! Capability executors migrated from the legacy `verify.rs` binary.
//!
//! Each executor implements [`crate::ports::CapabilityExecutor`] and carries a
//! stable id matching a [`crate::domain::CheckSpec`] in the registry. The
//! orchestrator dispatches by id; isolation (catch_unwind) is handled by the
//! orchestrator, so executors may freely panic without affecting siblings.

pub mod composite;
pub mod composite_dual;
pub mod composite_graph;
pub mod composite_llm;
pub mod composite_llm_rag;
pub mod composite_math;
pub mod composite_rag;
pub mod composite_solver;
pub mod cypher;
pub mod dual_storage;
pub mod embedder;
pub mod gnn;
pub mod graph;
pub mod hybrid;
pub mod math_ot;
pub mod math_spectral;
pub mod math_spherical;
pub mod math_tensor;
pub mod math_tropical;
pub mod rvf;
pub mod solver;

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
        Box::new(solver::SolverNeumannExecutor::new()),
        Box::new(math_spherical::SphericalDistanceExecutor::new()),
        Box::new(math_spectral::SpectralClusteringExecutor::new()),
        Box::new(math_tropical::TropicalMatrixExecutor::new()),
        Box::new(math_tensor::TensorCpExecutor::new()),
        Box::new(math_ot::SinkhornExecutor::new()),
    ]
}

/// Build the full set of executors including composites (M004). Returns both
/// unit executors (in registry id order) and composite executors. The verify
/// bin uses this so the orchestrator can dispatch composites alongside units.
pub fn all_executors() -> Vec<Box<dyn crate::ports::CapabilityExecutor>> {
    let mut all = all_legacy_executors();
    all.push(Box::new(composite_rag::CRagCompositeExecutor::new()));
    all.push(Box::new(composite_dual::CDualCompositeExecutor::new()));
    all.push(Box::new(composite_graph::CGraphCompositeExecutor::new()));
    all.push(Box::new(composite_llm::CLlmSmokeCompositeExecutor::new()));
    all.push(Box::new(composite_llm_rag::CLlmRagCompositeExecutor::new()));
    all.push(Box::new(composite_solver::CSolverCompositeExecutor::new()));
    all.push(Box::new(composite_math::CMathCompositeExecutor::new()));
    all
}

/// Return only the composite executors (M004 + M005 + M006 + M007). Used by dispatchers that need
/// to gate composites on prior unit results.
pub fn all_composite_executors() -> Vec<Box<dyn crate::ports::CapabilityExecutor>> {
    vec![
        Box::new(composite_rag::CRagCompositeExecutor::new()),
        Box::new(composite_dual::CDualCompositeExecutor::new()),
        Box::new(composite_graph::CGraphCompositeExecutor::new()),
        Box::new(composite_llm::CLlmSmokeCompositeExecutor::new()),
        Box::new(composite_llm_rag::CLlmRagCompositeExecutor::new()),
        Box::new(composite_solver::CSolverCompositeExecutor::new()),
        Box::new(composite_math::CMathCompositeExecutor::new()),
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
