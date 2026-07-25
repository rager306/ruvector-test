//! SuiteSink — writes RunResult records to disk under the logs layout.
//!
//! Two outputs per run (R004 full disclosure):
//! - `logs/<run_id>/suite.jsonl` — one compact JSON line per RunResult
//! - `logs/<run_id>/checks/<check_id>.log` — human-readable per-check log

use std::path::Path;

use crate::application::logs::LogsLayout;
use crate::domain::result::RunResult;

/// Sink trait — currently one concrete impl, but kept as a port so the MD/JSON
/// generators in S04 can swap behind it.
pub trait SuiteSink {
    fn write_results(&self, layout: &LogsLayout, results: &[RunResult]) -> std::io::Result<()>;
}

/// Default sink writing JSONL + per-check logs to disk.
pub struct JsonSuiteSink;

impl SuiteSink for JsonSuiteSink {
    fn write_results(&self, layout: &LogsLayout, results: &[RunResult]) -> std::io::Result<()> {
        write_suite_jsonl(layout, results)?;
        write_per_check_logs(layout, results)?;
        Ok(())
    }
}

/// Write `logs/<run_id>/suite.jsonl` with one compact JSON record per result.
pub fn write_suite_jsonl(layout: &LogsLayout, results: &[RunResult]) -> std::io::Result<()> {
    use std::io::Write;
    let path = layout.suite_jsonl_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(&path)?;
    for result in results {
        let line = serde_json::to_string(result).unwrap_or_else(|_| {
            // Fallback: minimal valid JSON if serialization fails.
            format!(
                "{{\"check_id\":\"{}\",\"verdict\":\"broken\",\"evidence\":{{\"summary\":\"serialization failed\"}}}}",
                result.check_id
            )
        });
        writeln!(file, "{line}")?;
    }
    Ok(())
}

/// Write `logs/<run_id>/checks/<check_id>.log` per result with human-readable
/// detail: timestamp, check_id, verdict, evidence summary, details if any.
pub fn write_per_check_logs(layout: &LogsLayout, results: &[RunResult]) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(layout.checks_dir())?;
    let now = crate::application::logs::generate_run_id();
    for result in results {
        let path = layout.check_log_path(&result.check_id);
        let mut file = std::fs::File::create(&path)?;
        writeln!(file, "check_id: {}", result.check_id)?;
        writeln!(file, "verdict: {}", result.verdict)?;
        writeln!(file, "recorded_at: {now}")?;
        writeln!(file)?;
        writeln!(file, "summary: {}", result.evidence.summary)?;
        if let Some(details) = &result.evidence.details {
            let pretty = serde_json::to_string_pretty(details).unwrap_or_default();
            writeln!(file, "details: {pretty}")?;
        }
    }
    Ok(())
}

/// Count the number of JSONL lines in a file. Used by tests; not part of the
/// public surface for S04.
pub fn count_jsonl_lines(path: &Path) -> std::io::Result<usize> {
    use std::io::BufRead;
    let file = std::fs::File::open(path)?;
    let reader = std::io::BufReader::new(file);
    let mut count = 0;
    for line in reader.lines() {
        let line = line?;
        if !line.trim().is_empty() {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::verdict::Verdict;
    use crate::domain::{Evidence, RunResult};
    use std::fs;
    use std::path::PathBuf;

    fn tempdir(label: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-sink-{}-{}-{}",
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

    fn sample_results() -> Vec<RunResult> {
        vec![
            RunResult::works("U-A", "ok a"),
            RunResult::new(
                "U-B",
                Verdict::SkipEnv,
                Evidence::new("simd unavailable").with_details(serde_json::json!({"reason":"simd"})),
            ),
            RunResult::broken("U-C", "injected failure"),
        ]
    }

    #[test]
    fn suite_sink_writes_jsonl_with_one_line_per_result() {
        let root = tempdir("jsonl");
        let layout = LogsLayout::new_for_run("rid_jsonl").with_root(&root);
        layout.ensure_dirs().expect("ensure");

        JsonSuiteSink
            .write_results(&layout, &sample_results())
            .expect("write");

        let jsonl = layout.suite_jsonl_path();
        assert!(jsonl.exists(), "suite.jsonl must exist");
        assert_eq!(
            count_jsonl_lines(&jsonl).expect("count"),
            3,
            "one line per result"
        );
    }

    #[test]
    fn suite_sink_writes_per_check_logs() {
        let root = tempdir("percheck");
        let layout = LogsLayout::new_for_run("rid_pc").with_root(&root);
        layout.ensure_dirs().expect("ensure");

        JsonSuiteSink
            .write_results(&layout, &sample_results())
            .expect("write");

        for result in &sample_results() {
            let log = layout.check_log_path(&result.check_id);
            assert!(log.exists(), "check log missing for {}", result.check_id);
            let body = fs::read_to_string(&log).expect("read log");
            assert!(body.contains(&result.check_id), "log must contain check_id");
            assert!(
                body.contains(&format!("verdict: {}", result.verdict)),
                "log must contain verdict"
            );
        }
    }

    #[test]
    fn suite_sink_jsonl_records_are_valid_json() {
        let root = tempdir("valid");
        let layout = LogsLayout::new_for_run("rid_valid").with_root(&root);
        layout.ensure_dirs().expect("ensure");

        let results = sample_results();
        JsonSuiteSink.write_results(&layout, &results).expect("write");

        let raw = fs::read_to_string(layout.suite_jsonl_path()).expect("read jsonl");
        for (i, line) in raw.lines().enumerate() {
            let parsed: serde_json::Value =
                serde_json::from_str(line).unwrap_or_else(|e| panic!("line {i} not valid JSON: {e}"));
            assert!(parsed.get("check_id").is_some(), "check_id missing on line {i}");
            assert!(parsed.get("verdict").is_some(), "verdict missing on line {i}");
        }
    }

    #[test]
    fn suite_sink_creates_checks_dir_if_missing() {
        let root = tempdir("mkdir");
        let layout = LogsLayout::new_for_run("rid_mkdir").with_root(&root);
        // ensure_dirs creates checks/
        layout.ensure_dirs().expect("ensure");

        JsonSuiteSink
            .write_results(&layout, &sample_results())
            .expect("write");
        assert!(layout.checks_dir().is_dir(), "checks dir must exist");
    }
}
