//! Adapter ring — concrete implementations behind ports.

pub mod env_probe_adapter;
pub mod executors;
pub mod gitnexus_inventory;
pub mod inventory_probe_adapter;
pub mod registry_json;
pub mod report_sink;
pub mod sqlite_history;
pub mod suite_sink;
pub mod system_probe;
pub mod vendor_release;

pub use registry_json::JsonFileRegistry;
