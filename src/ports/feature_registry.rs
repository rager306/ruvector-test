//! FeatureRegistry port — loads capability claims from a source (R001).
//!
//! Adapters implement this against JSON files, GitNexus snapshots, or any other
//! store. The application layer depends only on this trait.

use std::fmt;

use crate::domain::CheckSpec;

/// Errors a registry implementation may surface while loading claims.
#[derive(Debug)]
pub enum RegistryError {
    /// Claim store could not be read (file missing, IO error, etc.).
    Read(String),
    /// Claim content failed JSON Schema validation.
    SchemaInvalid(String),
    /// Two claims share the same stable id.
    DuplicateId(String),
    /// Claim JSON parsed but did not match the expected structure.
    Deserialize(String),
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RegistryError::Read(msg) => write!(f, "registry read failed: {msg}"),
            RegistryError::SchemaInvalid(msg) => write!(f, "schema validation failed: {msg}"),
            RegistryError::DuplicateId(id) => write!(f, "duplicate check id: {id}"),
            RegistryError::Deserialize(msg) => write!(f, "deserialize failed: {msg}"),
        }
    }
}

impl std::error::Error for RegistryError {}

/// Port: load the full list of capability claims from a registry source.
pub trait FeatureRegistry {
    fn load_claims(&self) -> Result<Vec<CheckSpec>, RegistryError>;
}
