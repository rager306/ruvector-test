//! Port traits — boundaries between application and adapters.
//!
//! Each port is a small trait (1–3 methods) so adapters stay swappable (D001).

pub mod capability_executor;
pub mod env_probe;
pub mod feature_registry;

pub use capability_executor::CapabilityExecutor;
pub use env_probe::{EnvProbe, EnvSnapshot, ProbeError};
pub use feature_registry::{FeatureRegistry, RegistryError};
