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
    /// Stable unit check ids that must pass (Works or SkipEnv) before this
    /// composite runs. Empty for unit/infra claims; required non-empty for
    /// kind=composite (R012). serde default keeps older registry JSON valid.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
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
            dependencies: Vec::new(),
        }
    }

    /// Read-only access to the dependencies array.
    pub fn dependencies(&self) -> &[String] {
        &self.dependencies
    }

    /// True when this claim is a composite (chains multiple units).
    pub fn is_composite(&self) -> bool {
        matches!(self.kind, CheckKind::Composite)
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
            dependencies: Vec::new(),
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
        assert!(back.dependencies.is_empty(), "unit without dependencies must default to empty");
    }

    #[test]
    fn domain_check_spec_composite_roundtrips_with_dependencies() {
        let spec = CheckSpec {
            id: "C-RAG-01".to_string(),
            kind: CheckKind::Composite,
            title: "RAG end-to-end".to_string(),
            description: "embed → insert → query → rerank".to_string(),
            env_requirements: EnvRequirements::none(),
            legacy_label: None,
            dependencies: vec!["U-EMB-PATH".to_string(), "U-HYB-10".to_string()],
        };
        let json = serde_json::to_string(&spec).expect("serialize composite spec");
        // dependencies must be present in serialized output.
        assert!(json.contains("U-EMB-PATH"));
        assert!(json.contains("U-HYB-10"));
        let back: CheckSpec = serde_json::from_str(&json).expect("deserialize composite spec");
        assert_eq!(back, spec);
        assert!(back.is_composite());
        assert_eq!(back.dependencies(), &["U-EMB-PATH", "U-HYB-10"]);
    }

    #[test]
    fn domain_check_spec_unit_skips_empty_dependencies_in_serialization() {
        // skip_serializing_if = Vec::is_empty must omit the field for unit specs.
        let spec = CheckSpec::new("U-RVF-01", CheckKind::Unit, "RVF create");
        let json = serde_json::to_string(&spec).expect("serialize unit");
        assert!(!json.contains("dependencies"), "empty dependencies must be skipped: {json}");
    }
}
