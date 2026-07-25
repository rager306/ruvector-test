//! CheckSpec — a single capability claim loaded from the registry (R001).
//!
//! `CheckSpec` is the static description of what is being tested. The dynamic
//! outcome lives in [`crate::domain::RunResult`]. Keeping verdict off the
//! claim prevents confusion between "what we test" and "what we observed".

use serde::{Deserialize, Serialize};

use crate::domain::env_req::EnvRequirements;

/// Kind of check. `Unit` covers M001's nine legacy checks; `Infra` is reserved
/// for environment/registry/log probes; `Composite` is reserved for later waves
/// (R012 defers composites).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    Unit,
    Infra,
    Composite,
}

/// A registry claim. `id` must be stable across releases (e.g. `U-RVF-01`)
/// so run history stays comparable (R005).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckSpec {
    /// Stable check identifier (registry key, history key).
    pub id: String,
    /// Unit / infra / composite.
    pub kind: CheckKind,
    /// Short human-readable title (Markdown-friendly).
    pub title: String,
    /// Longer description of what is being proven.
    pub description: String,
    /// Environment requirements; env gate reads these in S02.
    #[serde(default)]
    pub env_requirements: EnvRequirements,
    /// Legacy verify.rs label (e.g. "#1 RVF create") for migration traceability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_label: Option<String>,
}

impl CheckSpec {
    pub fn new(id: impl Into<String>, kind: CheckKind, title: impl Into<String>) -> Self {
        CheckSpec {
            id: id.into(),
            kind,
            title: title.into(),
            description: String::new(),
            env_requirements: EnvRequirements::none(),
            legacy_label: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_check_spec_serde_roundtrip_unit() {
        let spec = CheckSpec {
            id: "U-RVF-01".to_string(),
            kind: CheckKind::Unit,
            title: "RVF store create (1024d, RvText, Cosine)".to_string(),
            description: "Create RvfStore with dimension 1024, Cosine, RvText".to_string(),
            env_requirements: EnvRequirements::none(),
            legacy_label: Some("#1 RVF create".to_string()),
        };
        let json = serde_json::to_string_pretty(&spec).expect("serialize spec");
        let back: CheckSpec = serde_json::from_str(&json).expect("deserialize spec");
        assert_eq!(back, spec);
        assert_eq!(back.kind, CheckKind::Unit);
    }

    #[test]
    fn domain_check_spec_serde_kind_snake_case() {
        let json = serde_json::to_string(&CheckKind::Unit).expect("serialize kind");
        assert_eq!(json, "\"unit\"");
        let json = serde_json::to_string(&CheckKind::Infra).expect("serialize kind");
        assert_eq!(json, "\"infra\"");
        let json = serde_json::to_string(&CheckKind::Composite).expect("serialize kind");
        assert_eq!(json, "\"composite\"");
    }

    #[test]
    fn domain_check_spec_serde_default_env_requirements() {
        // Claim JSON without env_requirements must still deserialize (serde default).
        let json = r#"{
            "id": "U-EMB-PATH",
            "kind": "unit",
            "title": "Embedder path",
            "description": "HashEmbedding + VectorDB insert"
        }"#;
        let back: CheckSpec = serde_json::from_str(json).expect("deserialize spec");
        assert_eq!(back.env_requirements, EnvRequirements::none());
        assert_eq!(back.legacy_label, None);
    }
}
