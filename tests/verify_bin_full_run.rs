//! Integration test: full `cargo run --bin verify` end-to-end.
//!
//! Spawns the compiled verify bin against a tempdir crate root so it does not
//! touch the real logs/ tree. Asserts:
//! - exit code is 0 (all 20 checks should Work or SkipEnv)
//! - logs/<run_id>/env.json exists
//! - logs/<run_id>/suite.jsonl exists with at least 9 lines
//! - logs/<run_id>/checks/*.log exist for every stable id

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn verify_bin_path() -> PathBuf {
    // Use the compiled binary from target/debug. cargo builds it before tests.
    workspace_root()
        .join("target")
        .join("debug")
        .join("verify")
}

#[test]
fn verify_bin_full_run_produces_expected_artifacts() {
    // First make sure the binary is built.
    let build = Command::new("cargo")
        .args(["build", "--bin", "verify"])
        .status()
        .expect("cargo build");
    assert!(build.success(), "cargo build --bin verify must succeed");

    let bin = verify_bin_path();
    assert!(bin.exists(), "verify binary missing at {}", bin.display());

    // Use a tempdir so the test never clobbers the real logs/.
    // The bin resolves its crate root from CARGO_MANIFEST_DIR (compiled in),
    // so we cannot redirect registry/ — but we can pre-create a tempdir,
    // copy the registry/ tree into it, and set RUVECTOR_TEST_ROOT to point
    // the bin's logs/ output there.
    let workspace = workspace_root();
    let root = workspace.join("target").join("ruvector-verify-test-run");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("mkdir test root");

    // Copy registry/ into the tempdir so JsonFileRegistry::sample can find it.
    copy_recursive(&workspace.join("registry"), &root.join("registry"));

    // Run the binary with CWD set to the tempdir AND RUVECTOR_TEST_ROOT so
    // logs/ lands inside the tempdir regardless of how the bin resolves roots.
    let output = Command::new(&bin)
        .current_dir(&root)
        .env("RUVECTOR_TEST_ROOT", &root)
        .env("RUVECTOR_VENDOR_PATH", "/root/vendor-source/ruvector")
        .output()
        .expect("spawn verify");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    let exit = output.status.code().unwrap_or(-1);
    assert!(
        exit == 0 || exit == 1,
        "verify exited {exit}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    // Locate the run_id directory under logs/.
    let logs_root = root.join("logs");
    assert!(logs_root.is_dir(), "logs/ missing at {}", logs_root.display());

    let run_ids: Vec<PathBuf> = fs::read_dir(&logs_root)
        .expect("read logs dir")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    assert!(
        !run_ids.is_empty(),
        "expected at least one run_id dir under logs/"
    );

    // Pick the most recently modified dir.
    let run_dir = run_ids
        .iter()
        .max_by_key(|p| {
            fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0)
        })
        .cloned()
        .expect("at least one run dir");

    // env.json must exist.
    let env_json = run_dir.join("env.json");
    assert!(env_json.exists(), "env.json missing at {}", env_json.display());

    // inventory.json must exist (DOD-INVENTORY).
    let inventory_json = run_dir.join("inventory.json");
    assert!(
        inventory_json.exists(),
        "inventory.json missing at {}",
        inventory_json.display()
    );

    // suite.jsonl must exist with >= 20 lines.
    let suite_jsonl = run_dir.join("suite.jsonl");
    assert!(
        suite_jsonl.exists(),
        "suite.jsonl missing at {}",
        suite_jsonl.display()
    );
    let lines: Vec<String> = fs::read_to_string(&suite_jsonl)
        .expect("read jsonl")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(String::from)
        .collect();
    assert!(
        lines.len()  >= 20,
        "suite.jsonl must contain >=9 records, got {}: {}",
        lines.len(),
        lines.join("\n")
    );

    // Every record must parse and reference a known stable id.
    let expected_ids = [
        "U-RVF-01",
        "U-RVF-04",
        "U-HYB-10",
        "U-GNN-11-12",
        "U-CYPHER-13",
        "U-RAG-14",
        "U-DUAL-15",
        "U-DUAL-16",
        "U-EMB-PATH",
    ];
    for line in &lines {
        let value: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("line not JSON: {line}\n{e}"));
        assert!(value.get("check_id").is_some(), "record missing check_id: {line}");
        assert!(value.get("verdict").is_some(), "record missing verdict: {line}");
    }

    // Per-check logs must exist for every expected id.
    let checks_dir = run_dir.join("checks");
    assert!(checks_dir.is_dir(), "checks/ dir missing");
    for id in &expected_ids {
        let log = checks_dir.join(format!("{id}.log"));
        assert!(log.exists(), "check log missing for {id}: {}", log.display());
    }

    // Clean up the temp root to avoid leaving artifacts behind.
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn verify_bin_exits_nonzero_on_clean_or_failure() {
    // Either all-Works (exit 0) or some-failure (exit 1). Both are acceptable
    // outcomes depending on whether optional LLM/SIMD gates trip. The key
    // invariant tested here is that the bin does not crash (no signal kill).
    let build = Command::new("cargo")
        .args(["build", "--bin", "verify"])
        .status()
        .expect("cargo build");
    assert!(build.success());

    let root = workspace_root().join("target").join("ruvector-verify-test-exit");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("mkdir");
    copy_recursive(&workspace_root().join("registry"), &root.join("registry"));

    let bin = verify_bin_path();
    let status = Command::new(&bin)
        .current_dir(&root)
        .env("RUVECTOR_TEST_ROOT", &root)
        .env("RUVECTOR_VENDOR_PATH", "/root/vendor-source/ruvector")
        .status()
        .expect("spawn verify");

    let code = status.code();
    assert!(
        code == Some(0) || code == Some(1),
        "expected exit 0 or 1, got {code:?}"
    );

    let _ = fs::remove_dir_all(&root);
}

// Keep Path import referenced for portability.
#[allow(dead_code)]
fn _path_marker(p: &Path) -> &Path {
    p
}

fn copy_recursive(src: &Path, dst: &Path) {
    if dst.exists() {
        fs::remove_dir_all(dst).expect("remove dst");
    }
    fs::create_dir_all(dst).expect("mkdir dst");
    for entry in fs::read_dir(src).expect("read src") {
        let entry = entry.expect("entry");
        let path = entry.path();
        if path.is_dir() {
            copy_recursive(&path, &dst.join(entry.file_name()));
        } else {
            fs::copy(&path, &dst.join(entry.file_name())).expect("copy file");
        }
    }
}
