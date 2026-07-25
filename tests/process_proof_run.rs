//! Process-proof integration test (R010).
//!
//! Builds the verify bin, runs it end-to-end against a target/ subdir with a
//! registry/ copy, then evaluates the DoD against the produced logs/<run_id>/.
//! Asserts every DoD check passes and summary artifacts are internally
//! consistent.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ruvector_test::application::dod::evaluate_dod;
use ruvector_test::adapters::report_sink::read_summary_json;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn verify_bin_path() -> PathBuf {
    workspace_root()
        .join("target")
        .join("debug")
        .join("verify")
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

#[test]
fn process_proof_full_run_satisfies_dod() {
    let build = Command::new("cargo")
        .args(["build", "--bin", "verify"])
        .status()
        .expect("cargo build");
    assert!(build.success(), "cargo build --bin verify must succeed");

    let bin = verify_bin_path();
    assert!(bin.exists(), "verify binary missing");

    let workspace = workspace_root();
    let root = workspace.join("target").join("ruvector-process-proof-run");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("mkdir test root");

    // Copy registry/ so JsonFileRegistry::sample finds claims.
    copy_recursive(&workspace.join("registry"), &root.join("registry"));

    let output = Command::new(&bin)
        .current_dir(&root)
        .env("RUVECTOR_TEST_ROOT", &root)
        .env("RUVECTOR_VENDOR_PATH", "/root/vendor-source/ruvector")
        .output()
        .expect("spawn verify");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let code = output.status.code().unwrap_or(-1);
    assert!(
        code == 0 || code == 1,
        "verify exited {code}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    // Locate the run_id dir under logs/.
    let logs_root = root.join("logs");
    assert!(logs_root.is_dir(), "logs/ missing");

    let run_dir: PathBuf = fs::read_dir(&logs_root)
        .expect("read logs dir")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .max_by_key(|p| {
            fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0)
        })
        .expect("at least one run dir");

    // Evaluate DoD against the run directory.
    let report = evaluate_dod(&run_dir);
    if !report.all_passed() {
        let failures: Vec<String> = report
            .failed()
            .iter()
            .map(|c| format!("{}: {}", c.id, c.reason.as_deref().unwrap_or("?")))
            .collect();
        panic!(
            "DoD failed: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
            failures.join("; ")
        );
    }
    assert!(
        report.all_passed(),
        "DoD must pass for the full run: {:?}",
        report.failed()
    );

    // Verify summary artifacts exist and are internally consistent.
    let summary_path = run_dir.join("summary.json");
    let summary_md_path = run_dir.join("summary.md");
    assert!(summary_path.exists(), "summary.json missing");
    assert!(summary_md_path.exists(), "summary.md missing");

    let summary = read_summary_json(&summary_path).expect("read summary.json");
    assert!(summary.total_checks >= 13, "expected >=13 total_checks");
    assert_eq!(
        summary.total_checks as usize,
        summary.results.len(),
        "total_checks must equal results.len()"
    );

    // summary.md must contain the run_id and at least one check id.
    let md = fs::read_to_string(&summary_md_path).expect("read summary.md");
    assert!(md.contains(&summary.run_id), "summary.md must contain run_id");
    assert!(
        md.contains(&summary.results[0].check_id),
        "summary.md must contain first check_id"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn process_proof_summary_counts_match_suite_records() {
    // Independent re-check of DOD-CONSISTENCY using only the artifacts on disk.
    let build = Command::new("cargo")
        .args(["build", "--bin", "verify"])
        .status()
        .expect("cargo build");
    assert!(build.success());

    let workspace = workspace_root();
    let root = workspace.join("target").join("ruvector-process-proof-counts");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).expect("mkdir");
    copy_recursive(&workspace.join("registry"), &root.join("registry"));

    let bin = verify_bin_path();
    let status = Command::new(&bin)
        .current_dir(&root)
        .env("RUVECTOR_TEST_ROOT", &root)
        .env("RUVECTOR_VENDOR_PATH", "/root/vendor-source/ruvector")
        .status()
        .expect("spawn verify");
    assert!(
        status.code() == Some(0) || status.code() == Some(1),
        "verify exit unexpected"
    );

    let logs_root = root.join("logs");
    let run_dir: PathBuf = fs::read_dir(&logs_root)
        .expect("read logs")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .max_by_key(|p| {
            fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0)
        })
        .expect("run dir");

    // DoD already covers this, but we re-assert directly here for clarity.
    let report = evaluate_dod(&run_dir);
    assert!(
        report.checks.iter().any(|c| c.id == "DOD-CONSISTENCY" && c.passed),
        "DOD-CONSISTENCY must pass"
    );

    let _ = fs::remove_dir_all(&root);
}
