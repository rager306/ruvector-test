//! Process-proof Definition of Done (R010).
//!
//! Validates that a run directory satisfies the M001 process-proof contract:
//! every required artifact exists, parses, and is internally consistent.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::adapters::report_sink::read_summary_json;
use crate::adapters::suite_sink::count_jsonl_lines;
use crate::domain::summary::VerdictCounts;
use crate::domain::verdict::Verdict;
use crate::domain::RunResult;

/// Outcome of a single DoD check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DodCheck {
    pub id: String,
    pub description: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl DodCheck {
    fn pass(id: &str, description: &str) -> Self {
        DodCheck {
            id: id.to_string(),
            description: description.to_string(),
            passed: true,
            reason: None,
        }
    }

    fn fail(id: &str, description: &str, reason: String) -> Self {
        DodCheck {
            id: id.to_string(),
            description: description.to_string(),
            passed: false,
            reason: Some(reason),
        }
    }
}

/// Aggregate DoD report for a run directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DodReport {
    pub run_dir: PathBuf,
    pub checks: Vec<DodCheck>,
}

impl DodReport {
    pub fn all_passed(&self) -> bool {
        self.checks.iter().all(|c| c.passed)
    }

    pub fn failed(&self) -> Vec<&DodCheck> {
        self.checks.iter().filter(|c| !c.passed).collect()
    }
}

/// Evaluate the DoD against `logs/<run_id>/`.
pub fn evaluate_dod(run_dir: impl AsRef<Path>) -> DodReport {
    let run_dir = run_dir.as_ref().to_path_buf();
    let mut checks = Vec::new();

    // DOD-ENV: env.json exists and parses.
    checks.push(check_env_json(&run_dir));

    // DOD-SUITE: suite.jsonl exists and line count > 0.
    checks.push(check_suite_jsonl_nonempty(&run_dir));

    // DOD-SUMMARY-JSON: summary.json exists and parses.
    checks.push(check_summary_json(&run_dir));

    // DOD-SUMMARY-MD: summary.md exists and is non-empty.
    checks.push(check_summary_md(&run_dir));

    // DOD-CONSISTENCY: summary.json verdict counts match suite.jsonl records.
    checks.push(check_counts_match(&run_dir));

    // DOD-CHECKS: checks/ subdir contains a log per stable id from suite.jsonl.
    checks.push(check_check_logs_match_suite(&run_dir));

    // DOD-NO-MIX: no testdata/ inside logs/.
    checks.push(check_no_testdata_inside_logs(&run_dir));

    // DOD-INVENTORY: inventory.json exists and parses as InventoryProbePayload.
    checks.push(check_inventory_json(&run_dir));

    DodReport { run_dir, checks }
}

fn check_env_json(run_dir: &Path) -> DodCheck {
    let id = "DOD-ENV";
    let desc = "env.json exists and parses as JSON";
    let path = run_dir.join("env.json");
    if !path.exists() {
        return DodCheck::fail(id, desc, format!("missing: {}", path.display()));
    }
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => return DodCheck::fail(id, desc, format!("read error: {e}")),
    };
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(v) if v.get("run_id").is_some() && v.get("simd_available").is_some() => {
            DodCheck::pass(id, desc)
        }
        Ok(_) => DodCheck::fail(id, desc, "missing required fields".to_string()),
        Err(e) => DodCheck::fail(id, desc, format!("parse error: {e}")),
    }
}

fn check_suite_jsonl_nonempty(run_dir: &Path) -> DodCheck {
    let id = "DOD-SUITE";
    let desc = "suite.jsonl exists and contains at least one record";
    let path = run_dir.join("suite.jsonl");
    if !path.exists() {
        return DodCheck::fail(id, desc, format!("missing: {}", path.display()));
    }
    match count_jsonl_lines(&path) {
        Ok(n) if n > 0 => DodCheck::pass(id, desc),
        Ok(n) => DodCheck::fail(id, desc, format!("expected >0 records, got {n}")),
        Err(e) => DodCheck::fail(id, desc, format!("count error: {e}")),
    }
}

fn check_summary_json(run_dir: &Path) -> DodCheck {
    let id = "DOD-SUMMARY-JSON";
    let desc = "summary.json exists and parses as SummaryRecord";
    let path = run_dir.join("summary.json");
    if !path.exists() {
        return DodCheck::fail(id, desc, format!("missing: {}", path.display()));
    }
    match read_summary_json(&path) {
        Ok(_) => DodCheck::pass(id, desc),
        Err(e) => DodCheck::fail(id, desc, format!("parse error: {e}")),
    }
}

fn check_summary_md(run_dir: &Path) -> DodCheck {
    let id = "DOD-SUMMARY-MD";
    let desc = "summary.md exists and is non-empty";
    let path = run_dir.join("summary.md");
    if !path.exists() {
        return DodCheck::fail(id, desc, format!("missing: {}", path.display()));
    }
    match std::fs::metadata(&path).map(|m| m.len()) {
        Ok(n) if n > 0 => DodCheck::pass(id, desc),
        Ok(_) => DodCheck::fail(id, desc, "file is empty".to_string()),
        Err(e) => DodCheck::fail(id, desc, format!("stat error: {e}")),
    }
}

fn check_counts_match(run_dir: &Path) -> DodCheck {
    let id = "DOD-CONSISTENCY";
    let desc = "summary.json verdict counts match suite.jsonl records";
    let summary_path = run_dir.join("summary.json");
    let suite_path = run_dir.join("suite.jsonl");

    let summary = match read_summary_json(&summary_path) {
        Ok(s) => s,
        Err(e) => return DodCheck::fail(id, desc, format!("summary.json: {e}")),
    };

    let suite_results = match read_suite_jsonl(&suite_path) {
        Ok(r) => r,
        Err(e) => return DodCheck::fail(id, desc, format!("suite.jsonl: {e}")),
    };

    let suite_counts = VerdictCounts::from_results(&suite_results);
    if suite_counts != summary.counts {
        return DodCheck::fail(
            id,
            desc,
            format!(
                "counts differ: summary={:?} suite={:?}",
                summary.counts, suite_counts
            ),
        );
    }
    if summary.total_checks as usize != suite_results.len() {
        return DodCheck::fail(
            id,
            desc,
            format!(
                "total_checks differs: summary={} suite={}",
                summary.total_checks,
                suite_results.len()
            ),
        );
    }
    DodCheck::pass(id, desc)
}

fn check_check_logs_match_suite(run_dir: &Path) -> DodCheck {
    let id = "DOD-CHECKS";
    let desc = "checks/ subdir contains a log per check id in suite.jsonl";
    let suite_path = run_dir.join("suite.jsonl");
    let checks_dir = run_dir.join("checks");

    let suite_results = match read_suite_jsonl(&suite_path) {
        Ok(r) => r,
        Err(e) => return DodCheck::fail(id, desc, format!("suite.jsonl: {e}")),
    };
    if !checks_dir.is_dir() {
        return DodCheck::fail(id, desc, "checks/ dir missing".to_string());
    }
    let mut missing = Vec::new();
    for r in &suite_results {
        let log = checks_dir.join(format!("{}.log", r.check_id));
        if !log.exists() {
            missing.push(r.check_id.clone());
        }
    }
    if missing.is_empty() {
        DodCheck::pass(id, desc)
    } else {
        DodCheck::fail(
            id,
            desc,
            format!("missing logs for: {}", missing.join(", ")),
        )
    }
}

fn check_no_testdata_inside_logs(run_dir: &Path) -> DodCheck {
    let id = "DOD-NO-MIX";
    let desc = "no testdata/ directory inside logs/";
    // run_dir is logs/<run_id>/ — check parent (logs/) for a testdata sibling.
    let logs_parent = run_dir.parent().unwrap_or_else(|| Path::new(""));
    let testdata_candidate = logs_parent.join("testdata");
    if testdata_candidate.exists() {
        // testdata/ at logs/ level is forbidden (mixing inputs and outputs).
        return DodCheck::fail(
            id,
            desc,
            format!(
                "testdata/ found inside logs/ tree at {}",
                testdata_candidate.display()
            ),
        );
    }
    DodCheck::pass(id, desc)
}

/// DOD-INVENTORY: inventory.json must exist and parse. We accept both the
/// available and unavailable payloads — the invariant is that the file exists
/// and is well-formed, so the inventory step actually ran.
fn check_inventory_json(run_dir: &Path) -> DodCheck {
    let id = "DOD-INVENTORY";
    let desc = "inventory.json exists, parses, and carries gitnexus_available";
    let path = run_dir.join("inventory.json");
    if !path.exists() {
        return DodCheck::fail(id, desc, format!("missing: {}", path.display()));
    }
    let raw = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => return DodCheck::fail(id, desc, format!("read error: {e}")),
    };
    let value: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(e) => return DodCheck::fail(id, desc, format!("parse error: {e}")),
    };
    if value.get("gitnexus_available").is_none() {
        return DodCheck::fail(
            id,
            desc,
            "missing gitnexus_available field".to_string(),
        );
    }
    DodCheck::pass(id, desc)
}

/// Read suite.jsonl as Vec<RunResult>.
fn read_suite_jsonl(path: &Path) -> std::io::Result<Vec<RunResult>> {
    use std::io::BufRead;
    let file = std::fs::File::open(path)?;
    let reader = std::io::BufReader::new(file);
    let mut results = Vec::new();
    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let record: RunResult = serde_json::from_str(&line).map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("parse: {e}"))
        })?;
        results.push(record);
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::suite_sink::JsonSuiteSink;
    use crate::adapters::suite_sink::SuiteSink;
    use crate::application::logs::LogsLayout;
    use crate::domain::summary::SummaryRecord;
    use crate::domain::evidence::Evidence;
    use crate::domain::verdict::Verdict;
    use crate::domain::RunResult;
    use crate::adapters::report_sink::{JsonReportSink, MdReportSink, ReportSink};

    fn tempdir(label: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-dod-{}-{}-{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    fn write_full_run(root: &Path, run_id: &str, results: &[RunResult]) -> PathBuf {
        let layout = LogsLayout::new_for_run(run_id).with_root(root);
        layout.ensure_dirs().expect("ensure");

        // env.json
        let env_payload = serde_json::json!({
            "run_id": run_id,
            "probed_at": "20260725T2146Z",
            "simd_available": true,
            "llm_available": false,
        });
        std::fs::write(layout.env_json_path(), env_payload.to_string()).expect("write env.json");

        // suite.jsonl + per-check logs
        JsonSuiteSink.write_results(&layout, results).expect("write suite");

        // summary.json + summary.md
        let summary = SummaryRecord::from_results(run_id, "20260725T2146Z", None, results);
        JsonReportSink.write_summary(&layout, &summary).expect("write summary.json");
        MdReportSink.write_summary(&layout, &summary).expect("write summary.md");

        layout.run_dir()
    }

    fn sample_results() -> Vec<RunResult> {
        vec![
            RunResult::works("U-A", "ok a"),
            RunResult::new("U-B", Verdict::SkipEnv, Evidence::new("simd")),
            RunResult::new("U-C", Verdict::Broken, Evidence::new("boom")),
        ]
    }

    #[test]
    fn dod_all_pass_for_well_formed_run() {
        let root = tempdir("pass");
        let run_dir = write_full_run(&root, "rid_pass", &sample_results());

        // write_full_run does not write inventory.json; add it here so the run
        // satisfies DOD-INVENTORY.
        write_stub_inventory(&run_dir, true);

        let report = evaluate_dod(&run_dir);
        assert!(report.all_passed(), "expected all pass: {:?}", report.failed());
    }

    #[test]
    fn dod_fails_when_inventory_missing() {
        let root = tempdir("no_inv");
        let run_dir = write_full_run(&root, "rid_no_inv", &sample_results());
        // No inventory.json written.

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(
            failed.iter().any(|c| c.id == "DOD-INVENTORY"),
            "expected DOD-INVENTORY failure"
        );
    }

    #[test]
    fn dod_passes_when_inventory_unavailable_payload() {
        // gitnexus_available=false is still a pass — the file exists and is
        // well-formed.
        let root = tempdir("inv_unavail");
        let run_dir = write_full_run(&root, "rid_inv_unavail", &sample_results());
        write_stub_inventory(&run_dir, false);

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(
            !failed.iter().any(|c| c.id == "DOD-INVENTORY"),
            "DOD-INVENTORY must pass for unavailable payload"
        );
    }

    fn write_stub_inventory(run_dir: &Path, available: bool) {
        let payload = serde_json::json!({
            "queried_at": "20260725T2146Z",
            "gitnexus_available": available,
            "node_count": if available { 100 } else { 0 },
            "edge_count": if available { 200 } else { 0 },
            "capability_surfaces": if available {
                serde_json::Value::Array(vec![serde_json::Value::String("RvfStore".to_string())])
            } else {
                serde_json::Value::Array(vec![])
            },
        });
        std::fs::write(run_dir.join("inventory.json"), payload.to_string())
            .expect("write inventory.json");
    }

    #[test]
    fn dod_fails_when_env_json_missing() {
        let root = tempdir("noenv");
        let run_dir = write_full_run(&root, "rid_noenv", &sample_results());
        std::fs::remove_file(run_dir.join("env.json")).expect("remove env.json");

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(failed.iter().any(|c| c.id == "DOD-ENV"), "expected DOD-ENV failure");
    }

    #[test]
    fn dod_fails_when_summary_counts_mismatch() {
        let root = tempdir("mismatch");
        let run_dir = write_full_run(&root, "rid_mismatch", &sample_results());

        // Overwrite summary.json with a different count.
        let mut summary =
            SummaryRecord::from_results("rid_mismatch", "now", None, &sample_results());
        summary.counts.works = 99;
        let json = serde_json::to_string_pretty(&summary).expect("serialize");
        std::fs::write(run_dir.join("summary.json"), json).expect("overwrite summary.json");

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(
            failed.iter().any(|c| c.id == "DOD-CONSISTENCY"),
            "expected DOD-CONSISTENCY failure"
        );
    }

    #[test]
    fn dod_fails_when_check_log_missing() {
        let root = tempdir("nolog");
        let run_dir = write_full_run(&root, "rid_nolog", &sample_results());
        std::fs::remove_file(run_dir.join("checks").join("U-B.log")).expect("remove log");

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(
            failed.iter().any(|c| c.id == "DOD-CHECKS"),
            "expected DOD-CHECKS failure"
        );
    }

    #[test]
    fn dod_fails_when_testdata_inside_logs() {
        let root = tempdir("mix");
        let run_dir = write_full_run(&root, "rid_mix", &sample_results());
        // Create a testdata/ sibling of <run_id> under logs/.
        let logs_root = run_dir.parent().expect("logs parent");
        std::fs::create_dir_all(logs_root.join("testdata")).expect("mkdir bad testdata");

        let report = evaluate_dod(&run_dir);
        let failed: Vec<_> = report.failed();
        assert!(
            failed.iter().any(|c| c.id == "DOD-NO-MIX"),
            "expected DOD-NO-MIX failure"
        );
    }

    #[test]
    fn dod_report_serializes_for_audit() {
        let root = tempdir("audit");
        let run_dir = write_full_run(&root, "rid_audit", &sample_results());
        let report = evaluate_dod(&run_dir);
        let json = serde_json::to_string_pretty(&report).expect("serialize");
        assert!(json.contains("DOD-ENV"));
        assert!(json.contains("DOD-CONSISTENCY"));
    }
}
