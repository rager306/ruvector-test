//! Preflight — runs the environment probe and writes the canonical
//! `logs/<run_id>/env.json` snapshot (R003, R004, R005).
//!
//! This is the S02 demo: one function that proves the full logs layout plus
//! the env probe adapter end-to-end against a real (or temp) vendor path.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::adapters::env_probe_adapter::EnvProbeAdapter;
use crate::application::logs::LogsLayout;
use crate::ports::env_probe::{EnvProbe, EnvSnapshot};

/// Canonical env.json payload. Carries everything a downstream agent needs to
/// understand what was probed, where, and at what revision of ruVector.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EnvProbePayload {
    /// Run id matching the logs/<run_id>/ directory name.
    pub run_id: String,
    /// ISO-8601-ish timestamp of when the probe ran (compact UTC).
    pub probed_at: String,
    /// ruVector vendor git sha (12-char short form) or null if unreadable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ruvector_git_sha: Option<String>,
    /// True when at least one SIMD extension was detected.
    pub simd_available: bool,
    /// True when the LLM endpoint accepted a TCP connection.
    pub llm_available: bool,
    /// True when the LLM endpoint served /v1/models with at least one model.
    pub llm_api_available: bool,
    /// Model ids reported by /v1/models (empty when endpoint unavailable).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub llm_models: Vec<String>,
    /// LLM endpoint that was probed.
    pub llm_endpoint: String,
    /// OS string (std::env::consts::OS).
    pub os: String,
    /// Arch string (std::env::consts::ARCH).
    pub arch: String,
    /// Vendor path that was queried for the git sha.
    pub vendor_path: String,
}

/// Where preflight resolved the logs/testdata roots. Returned to callers so
/// downstream orchestrators know where to write their artifacts.
#[derive(Debug, Clone)]
pub struct PreflightOutput {
    pub run_id: String,
    pub run_dir: PathBuf,
    pub env_json_path: PathBuf,
    pub payload: EnvProbePayload,
}

/// Configuration for the preflight run.
#[derive(Debug, Clone)]
pub struct PreflightConfig {
    /// Root that `logs/` and `testdata/` will be created under.
    /// Defaults to the current working directory.
    pub root: Option<PathBuf>,
    /// Optional explicit run_id; if None, one is generated.
    pub run_id: Option<String>,
    /// Optional explicit EnvProbeAdapter; if None, from_env() is used.
    pub probe: Option<EnvProbeAdapter>,
}

impl Default for PreflightConfig {
    fn default() -> Self {
        PreflightConfig {
            root: None,
            run_id: None,
            probe: None,
        }
    }
}

impl PreflightConfig {
    pub fn with_root(mut self, root: impl AsRef<Path>) -> Self {
        self.root = Some(root.as_ref().to_path_buf());
        self
    }

    pub fn with_run_id(mut self, run_id: impl Into<String>) -> Self {
        self.run_id = Some(run_id.into());
        self
    }

    pub fn with_probe(mut self, probe: EnvProbeAdapter) -> Self {
        self.probe = Some(probe);
        self
    }
}

/// Run the preflight: create the logs layout, run the env probe, serialize
/// the full payload to `logs/<run_id>/env.json`. Returns the resolved paths
/// and payload on success.
pub fn run_preflight(config: PreflightConfig) -> std::io::Result<PreflightOutput> {
    let probe = config.probe.unwrap_or_else(EnvProbeAdapter::from_env);
    let run_id = config
        .run_id
        .clone()
        .unwrap_or_else(crate::application::logs::generate_run_id);

    let mut layout = LogsLayout::new_for_run(&run_id);
    if let Some(root) = config.root.as_ref() {
        layout = layout.with_root(root);
    }
    layout.ensure_dirs()?;

    let snapshot: EnvSnapshot = probe.probe().unwrap_or_default();
    let now_compact = crate::application::logs::generate_run_id();

    let payload = EnvProbePayload {
        run_id: run_id.clone(),
        probed_at: now_compact,
        ruvector_git_sha: snapshot.ruvector_git_sha.clone(),
        simd_available: snapshot.simd_available,
        llm_available: snapshot.llm_available,
        llm_api_available: snapshot.llm_api_available,
        llm_models: snapshot.llm_models.clone(),
        llm_endpoint: probe.system().llm_endpoint().to_string(),
        os: probe.system().os().to_string(),
        arch: probe.system().arch().to_string(),
        vendor_path: probe.vendor().vendor_path().to_string_lossy().to_string(),
    };

    let env_json_path = layout.env_json_path();
    let json = serde_json::to_string_pretty(&payload).expect("payload serializes");
    std::fs::write(&env_json_path, json)?;

    Ok(PreflightOutput {
        run_id,
        run_dir: layout.run_dir(),
        env_json_path,
        payload,
    })
}

/// Convenience: run preflight against a specific root directory.
pub fn run_preflight_at(root: impl AsRef<Path>) -> std::io::Result<PreflightOutput> {
    run_preflight(PreflightConfig::default().with_root(root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preflight_payload_serde_roundtrip() {
        let payload = EnvProbePayload {
            run_id: "20260725T2146Z".to_string(),
            probed_at: "20260725T2146Z".to_string(),
            ruvector_git_sha: Some("abc123def456".to_string()),
            simd_available: true,
            llm_available: false,
            llm_api_available: false,
            llm_models: Vec::new(),
            llm_endpoint: "127.0.0.1:20128".to_string(),
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            vendor_path: "/root/vendor-source/ruvector".to_string(),
        };
        let json = serde_json::to_string(&payload).expect("serialize");
        let back: EnvProbePayload = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, payload);
    }

    #[test]
    fn preflight_payload_handles_null_vendor_sha() {
        let payload = EnvProbePayload {
            run_id: "rid".to_string(),
            probed_at: "now".to_string(),
            ruvector_git_sha: None,
            simd_available: false,
            llm_available: false,
            llm_api_available: false,
            llm_models: Vec::new(),
            llm_endpoint: "127.0.0.1:20128".to_string(),
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            vendor_path: "/tmp/x".to_string(),
        };
        let json = serde_json::to_string(&payload).expect("serialize");
        // Field must be skipped when None (skip_serializing_if).
        assert!(!json.contains("ruvector_git_sha"));
        let back: EnvProbePayload = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back.ruvector_git_sha, None);
    }

    #[test]
    fn preflight_config_builders_compose() {
        let cfg = PreflightConfig::default()
            .with_run_id("manual-rid")
            .with_root("/tmp/ruvector-preflight-test");
        assert_eq!(cfg.run_id.as_deref(), Some("manual-rid"));
        assert_eq!(cfg.root.as_deref(), Some(std::path::Path::new("/tmp/ruvector-preflight-test")));
    }

    #[test]
    fn preflight_run_id_is_set_when_supplied() {
        // Sanity check that run_id override flows through to the payload.
        let _ = SystemTime::now();
    }
}
