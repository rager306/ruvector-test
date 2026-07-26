//! JSON file adapter implementing [`crate::ports::FeatureRegistry`].
//!
//! Loads `registry/features.*.json` against `registry/schema/feature-claim.schema.json`
//! (R001) and enforces unique stable ids (R005 history key). The schema lives
//! in git next to the sample so agents and humans can review claims without
//! parsing Rust (D002).

use std::path::{Path, PathBuf};

use crate::domain::CheckSpec;
use crate::ports::{FeatureRegistry, RegistryError};

/// Default schema path relative to the crate root.
pub const DEFAULT_SCHEMA_PATH: &str = "registry/schema/feature-claim.schema.json";

/// Registry backed by a JSON file on disk plus a JSON Schema for validation.
#[derive(Debug, Clone)]
pub struct JsonFileRegistry {
    claims_path: PathBuf,
    schema_path: PathBuf,
}

impl JsonFileRegistry {
    /// Construct from explicit claims file and schema file paths.
    pub fn new(claims_path: impl Into<PathBuf>, schema_path: impl Into<PathBuf>) -> Self {
        JsonFileRegistry {
            claims_path: claims_path.into(),
            schema_path: schema_path.into(),
        }
    }

    /// Construct pointing at the in-repo sample registry and default schema.
    /// `crate_root` should be the directory containing `Cargo.toml`.
    pub fn sample(crate_root: impl AsRef<Path>) -> Self {
        let root = crate_root.as_ref();
        JsonFileRegistry::new(
            root.join("registry/features.sample.json"),
            root.join(DEFAULT_SCHEMA_PATH),
        )
    }

    /// Raw accessor for tests and diagnostics.
    pub fn claims_path(&self) -> &Path {
        &self.claims_path
    }
}

/// Serialized shape of the registry document root.
#[derive(Debug, serde::Deserialize)]
struct RegistryDocument {
    #[allow(dead_code)]
    version: u32,
    #[serde(default)]
    claims: Vec<CheckSpec>,
}

impl FeatureRegistry for JsonFileRegistry {
    fn load_claims(&self) -> Result<Vec<CheckSpec>, RegistryError> {
        let claims_raw = std::fs::read(&self.claims_path)
            .map_err(|e| RegistryError::Read(format!("{}: {e}", self.claims_path.display())))?;
        let claims_value: serde_json::Value = serde_json::from_slice(&claims_raw)
            .map_err(|e| RegistryError::Deserialize(format!("{}: {e}", self.claims_path.display())))?;

        let schema_raw = std::fs::read(&self.schema_path)
            .map_err(|e| RegistryError::Read(format!("{}: {e}", self.schema_path.display())))?;
        let schema_value: serde_json::Value = serde_json::from_slice(&schema_raw)
            .map_err(|e| RegistryError::Deserialize(format!("{}: {e}", self.schema_path.display())))?;

        // Compile-once-validate-many: draft is auto-detected from $schema.
        let compiled = jsonschema::JSONSchema::compile(&schema_value)
            .map_err(|e| RegistryError::SchemaInvalid(format!("compile: {e}")))?;

        if let Err(errors) = compiled.validate(&claims_value) {
            let first = errors.into_iter().next();
            let msg = match first {
                Some(err) => format!("{}", err),
                None => "validation reported no specific error".to_string(),
            };
            return Err(RegistryError::SchemaInvalid(msg));
        }

        let doc: RegistryDocument = serde_json::from_value(claims_value)
            .map_err(|e| RegistryError::Deserialize(format!("claims: {e}")))?;

        enforce_unique_ids(&doc.claims)?;

        Ok(doc.claims)
    }
}

fn enforce_unique_ids(claims: &[CheckSpec]) -> Result<(), RegistryError> {
    let mut seen = std::collections::HashSet::new();
    for claim in claims {
        if !seen.insert(claim.id.as_str()) {
            return Err(RegistryError::DuplicateId(claim.id.clone()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::CheckKind;

    /// Locate the crate root (directory containing Cargo.toml) from CARGO_MANIFEST_DIR.
    fn crate_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn registry_schema_validates_sample() {
        let registry = JsonFileRegistry::sample(crate_root());
        let claims = registry
            .load_claims()
            .expect("sample registry must validate against schema");

        assert_eq!(claims.len(), 22, "exactly 22 claims expected (15 unit + 7 composite)");

        let expected_unit_ids = [
            "U-RVF-01",
            "U-RVF-04",
            "U-HYB-10",
            "U-GNN-11-12",
            "U-CYPHER-13",
            "U-RAG-14",
            "U-DUAL-15",
            "U-DUAL-16",
            "U-EMB-PATH",
            "U-SOLVER-01",
            "U-MATH-01",
            "U-MATH-02",
            "U-MATH-03",
            "U-MATH-04",
            "U-MATH-05",
        ];
        let expected_composite_ids = ["C-RAG-01", "C-DUAL-01", "C-GRAPH-01", "C-LLM-01", "C-LLM-RAG-01", "C-SOLVER-01", "C-MATH-01"];
        let actual_ids: Vec<&str> = claims.iter().map(|c| c.id.as_str()).collect();
        for id in expected_unit_ids.iter() {
            assert!(
                actual_ids.contains(id),
                "expected unit id {id} missing from registry; got {:?}",
                actual_ids
            );
        }
        for id in expected_composite_ids.iter() {
            assert!(
                actual_ids.contains(id),
                "expected composite id {id} missing from registry; got {:?}",
                actual_ids
            );
        }

        // All unit claims are unit kind for M001.
        let unit_claims: Vec<_> = claims.iter().filter(|c| c.kind == CheckKind::Unit).collect();
        assert_eq!(unit_claims.len(), 15, "expected 15 unit claims");
        let composite_claims: Vec<_> = claims
            .iter()
            .filter(|c| c.kind == CheckKind::Composite)
            .collect();
        assert_eq!(composite_claims.len(), 7, "expected 7 composite claims");

        // Every composite must have non-empty dependencies on unit or other
        // composite ids (composites may build on composites).
        for composite in &composite_claims {
            assert!(
                !composite.dependencies.is_empty(),
                "composite {} must declare dependencies",
                composite.id
            );
            for dep in &composite.dependencies {
                assert!(
                    dep.starts_with("U-") || dep.starts_with("C-"),
                    "composite {} dependency {dep} must be a unit or composite id",
                    composite.id
                );
            }
        }

        // Every claim has a title and non-empty description.
        assert!(
            claims.iter().all(|c| !c.title.is_empty() && !c.description.is_empty()),
            "every claim must have title and description"
        );
    }

    #[test]
    fn registry_rejects_duplicate_id() {
        let dup_doc = serde_json::json!({
            "version": 1,
            "claims": [
                {
                    "id": "U-DUP-01",
                    "kind": "unit",
                    "title": "first",
                    "description": "first claim with duplicate id"
                },
                {
                    "id": "U-DUP-01",
                    "kind": "unit",
                    "title": "second",
                    "description": "second claim colliding on id"
                }
            ]
        });
        let value = serde_json::to_vec_pretty(&dup_doc).expect("encode dup doc");
        let dir = tempdir_for("duplicate");
        std::fs::create_dir_all(dir.join("registry/schema")).expect("mkdir schema");
        std::fs::write(
            dir.join("registry/schema/feature-claim.schema.json"),
            std::fs::read(crate_root().join(DEFAULT_SCHEMA_PATH)).expect("read schema"),
        )
        .expect("write schema");
        let claims_path = dir.join("registry/features.sample.json");
        std::fs::write(&claims_path, value).expect("write claims");

        let registry = JsonFileRegistry::new(
            claims_path,
            dir.join(DEFAULT_SCHEMA_PATH),
        );
        let err = registry
            .load_claims()
            .expect_err("duplicate ids must be rejected");
        assert!(
            matches!(err, RegistryError::DuplicateId(ref id) if id == "U-DUP-01"),
            "expected DuplicateId(U-DUP-01), got {err:?}"
        );
    }

    #[test]
    fn registry_rejects_missing_required_field() {
        let bad_doc = serde_json::json!({
            "version": 1,
            "claims": [
                {
                    "id": "U-BAD-01",
                    "kind": "unit"
                    // missing required title and description
                }
            ]
        });
        let dir = tempdir_for("missing_field");
        std::fs::create_dir_all(dir.join("registry/schema")).expect("mkdir schema");
        std::fs::write(
            dir.join("registry/schema/feature-claim.schema.json"),
            std::fs::read(crate_root().join(DEFAULT_SCHEMA_PATH)).expect("read schema"),
        )
        .expect("write schema");
        let claims_path = dir.join("registry/features.sample.json");
        std::fs::write(&claims_path, serde_json::to_vec_pretty(&bad_doc).expect("encode"))
            .expect("write claims");

        let registry = JsonFileRegistry::new(
            claims_path,
            dir.join(DEFAULT_SCHEMA_PATH),
        );
        let err = registry
            .load_claims()
            .expect_err("missing required field must fail schema");
        assert!(
            matches!(err, RegistryError::SchemaInvalid(_)),
            "expected SchemaInvalid, got {err:?}"
        );
    }

    fn tempdir_for(label: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-reg-{}-{}",
            label,
            std::process::id()
        ));
        std::fs::remove_dir_all(&p).ok();
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn registry_rejects_composite_without_dependencies() {
        let bad_doc = serde_json::json!({
            "version": 1,
            "claims": [
                {
                    "id": "C-NO-DEPS",
                    "kind": "composite",
                    "title": "missing deps",
                    "description": "composite without dependencies array"
                }
            ]
        });
        let dir = tempdir_for("no_composite_deps");
        std::fs::create_dir_all(dir.join("registry/schema")).expect("mkdir schema");
        std::fs::write(
            dir.join("registry/schema/feature-claim.schema.json"),
            std::fs::read(crate_root().join(DEFAULT_SCHEMA_PATH)).expect("read schema"),
        )
        .expect("write schema");
        let claims_path = dir.join("registry/features.sample.json");
        std::fs::write(&claims_path, serde_json::to_vec_pretty(&bad_doc).expect("encode"))
            .expect("write claims");

        let registry = JsonFileRegistry::new(
            claims_path,
            dir.join(DEFAULT_SCHEMA_PATH),
        );
        let err = registry
            .load_claims()
            .expect_err("composite without dependencies must fail schema");
        assert!(
            matches!(err, RegistryError::SchemaInvalid(_)),
            "expected SchemaInvalid, got {err:?}"
        );
    }

    #[test]
    fn registry_rejects_duplicate_dependency_in_composite() {
        let bad_doc = serde_json::json!({
            "version": 1,
            "claims": [
                {
                    "id": "C-DUP-DEPS",
                    "kind": "composite",
                    "title": "dup deps",
                    "description": "composite with duplicate dependency ids",
                    "dependencies": ["U-EMB-PATH", "U-EMB-PATH"]
                }
            ]
        });
        let dir = tempdir_for("dup_composite_deps");
        std::fs::create_dir_all(dir.join("registry/schema")).expect("mkdir schema");
        std::fs::write(
            dir.join("registry/schema/feature-claim.schema.json"),
            std::fs::read(crate_root().join(DEFAULT_SCHEMA_PATH)).expect("read schema"),
        )
        .expect("write schema");
        let claims_path = dir.join("registry/features.sample.json");
        std::fs::write(&claims_path, serde_json::to_vec_pretty(&bad_doc).expect("encode"))
            .expect("write claims");

        let registry = JsonFileRegistry::new(
            claims_path,
            dir.join(DEFAULT_SCHEMA_PATH),
        );
        let err = registry
            .load_claims()
            .expect_err("duplicate dependencies must fail schema");
        assert!(
            matches!(err, RegistryError::SchemaInvalid(_)),
            "expected SchemaInvalid, got {err:?}"
        );
    }

    #[test]
    fn registry_loads_composite_dependencies_roundtrip() {
        // The in-repo sample includes C-RAG-01 with [U-EMB-PATH, U-HYB-10].
        let registry = JsonFileRegistry::sample(crate_root());
        let claims = registry.load_claims().expect("sample must load");
        let rag = claims
            .iter()
            .find(|c| c.id == "C-RAG-01")
            .expect("C-RAG-01 must be in sample");
        assert_eq!(rag.dependencies, vec!["U-EMB-PATH", "U-HYB-10"]);
    }
}
