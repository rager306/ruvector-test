//! Integration test: preflight run creates `logs/<run_id>/env.json` with all
//! required fields, and the `checks/` subdir exists.

use ruvector_test::application::preflight::{run_preflight, EnvProbePayload, PreflightConfig};
use ruvector_test::adapters::env_probe_adapter::EnvProbeAdapter;
use ruvector_test::adapters::system_probe::SystemProbe;
use ruvector_test::adapters::vendor_release::VendorReleaseProbe;
use std::fs;
use std::path::PathBuf;

fn tempdir(label: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "ruvector-test-preflight-{}-{}-{}",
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
fn preflight_writes_env_json_with_required_fields() {
    let root = tempdir("fields");
    let cfg = PreflightConfig::default()
        .with_run_id("rid_fields")
        .with_root(&root);
    let out = run_preflight(cfg).expect("preflight must succeed");

    // env.json exists at the expected path.
    let expected_env = root.join("logs").join("rid_fields").join("env.json");
    assert!(
        expected_env.exists(),
        "env.json missing at {}",
        expected_env.display()
    );
    assert_eq!(out.env_json_path, expected_env);

    // Parse and assert required fields.
    let raw = fs::read_to_string(&expected_env).expect("read env.json");
    let payload: EnvProbePayload = serde_json::from_str(&raw).expect("env.json must parse");

    assert_eq!(payload.run_id, "rid_fields");
    assert!(!payload.probed_at.is_empty(), "probed_at must be set");
    assert!(!payload.llm_endpoint.is_empty(), "llm_endpoint must be set");
    assert!(!payload.os.is_empty(), "os must be set");
    assert!(!payload.arch.is_empty(), "arch must be set");
    assert!(!payload.vendor_path.is_empty(), "vendor_path must be set");
    // ruvector_git_sha is Option<String> — field must be present in the parsed
    // struct even when None.
    let _ = &payload.ruvector_git_sha;
}

#[test]
fn preflight_creates_checks_subdir_and_testdata() {
    let root = tempdir("dirs");
    let out = run_preflight(
        PreflightConfig::default()
            .with_run_id("rid_dirs")
            .with_root(&root),
    )
    .expect("preflight");

    let checks_dir = out.run_dir.join("checks");
    assert!(checks_dir.is_dir(), "checks dir missing: {}", checks_dir.display());
    let testdata = root.join("testdata");
    assert!(testdata.is_dir(), "testdata dir missing: {}", testdata.display());
}

#[test]
fn preflight_run_id_dir_matches_payload_run_id() {
    let root = tempdir("ridmatch");
    let out = run_preflight(
        PreflightConfig::default()
            .with_run_id("rid_match_99")
            .with_root(&root),
    )
    .expect("preflight");

    // The directory name under logs/ must equal payload.run_id.
    let logs_root = root.join("logs");
    let entries: Vec<String> = fs::read_dir(&logs_root)
        .expect("read logs dir")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        entries.contains(&"rid_match_99".to_string()),
        "logs/ must contain rid_match_99, got {:?}",
        entries
    );
    assert_eq!(out.run_id, "rid_match_99");
}

#[test]
fn preflight_with_real_vendor_path_populates_sha_or_none() {
    // Point at the real vendor path used in CI. When git is present and the
    // path is a repo, the sha should be Some; otherwise None. Either is
    // acceptable — preflight must not crash.
    let root = tempdir("realvendor");
    let vendor = VendorReleaseProbe::from_env();
    let system = SystemProbe::new();
    let probe = EnvProbeAdapter::new(system, vendor);
    let out = run_preflight(
        PreflightConfig::default()
            .with_run_id("rid_realvendor")
            .with_root(&root)
            .with_probe(probe),
    )
    .expect("preflight");

    // No assertion on sha presence — both outcomes are valid. Just confirm
    // the payload exists and the field type is correct.
    let _ = &out.payload.ruvector_git_sha;
}
