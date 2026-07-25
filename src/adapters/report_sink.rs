//! Report sinks — write SummaryRecord to summary.json and summary.md.
//!
//! Both outputs derive from the same SummaryRecord so the human report cannot
//! drift from the machine evidence (R009, D002).

use std::path::Path;

use crate::application::logs::LogsLayout;
use crate::domain::summary::SummaryRecord;
use crate::domain::verdict::Verdict;

/// Trait — kept so future sinks (HTML, PDF) can plug in without changing
/// callers.
pub trait ReportSink {
    fn write_summary(&self, layout: &LogsLayout, summary: &SummaryRecord) -> std::io::Result<()>;
}

/// Writes `logs/<run_id>/summary.json` as pretty JSON.
pub struct JsonReportSink;

impl ReportSink for JsonReportSink {
    fn write_summary(&self, layout: &LogsLayout, summary: &SummaryRecord) -> std::io::Result<()> {
        let path = layout.summary_json_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(summary).map_err(|e| {
            std::io::Error::new(std::io::ErrorKind::InvalidData, format!("serialize: {e}"))
        })?;
        std::fs::write(&path, json)?;
        Ok(())
    }
}

/// Writes `logs/<run_id>/summary.md` with a header section (run_id, sha,
/// probed_at, counts) and a per-check results table.
pub struct MdReportSink;

impl ReportSink for MdReportSink {
    fn write_summary(&self, layout: &LogsLayout, summary: &SummaryRecord) -> std::io::Result<()> {
        let path = layout.summary_md_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, render_markdown(summary))?;
        Ok(())
    }
}

/// Render the Markdown body for a SummaryRecord. Exposed for unit tests.
pub fn render_markdown(summary: &SummaryRecord) -> String {
    let mut out = String::new();
    out.push_str("# RuVector capability verification — summary\n\n");
    out.push_str("| field | value |\n");
    out.push_str("|-------|-------|\n");
    out.push_str(&format!("| run_id | {} |\n", summary.run_id));
    out.push_str(&format!("| probed_at | {} |\n", summary.probed_at));
    match &summary.ruvector_git_sha {
        Some(sha) => out.push_str(&format!("| ruvector_git_sha | `{sha}` |\n")),
        None => out.push_str("| ruvector_git_sha | _null_ |\n"),
    }
    out.push_str(&format!("| total_checks | {} |\n", summary.total_checks));
    out.push_str("\n## Verdict counts\n\n");
    out.push_str("| verdict | count |\n");
    out.push_str("|---------|-------|\n");
    let c = &summary.counts;
    out.push_str(&format!("| works | {} |\n", c.works));
    out.push_str(&format!("| broken | {} |\n", c.broken));
    out.push_str(&format!("| stub | {} |\n", c.stub));
    out.push_str(&format!("| bugs | {} |\n", c.bugs));
    out.push_str(&format!("| skip_env | {} |\n", c.skip_env));
    out.push_str(&format!("| partial | {} |\n", c.partial));

    out.push_str("\n## Per-check results\n\n");
    out.push_str("| check_id | verdict | summary |\n");
    out.push_str("|----------|---------|---------|\n");
    for r in &summary.results {
        out.push_str(&format!(
            "| {} | {} | {} |\n",
            r.check_id,
            r.verdict,
            escape_md(&r.evidence.summary)
        ));
    }
    out
}

fn escape_md(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// Read a SummaryRecord back from a summary.json path. Used by DoD checks.
pub fn read_summary_json(path: &Path) -> std::io::Result<SummaryRecord> {
    let raw = std::fs::read_to_string(path)?;
    serde_json::from_str(&raw)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("parse: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence::Evidence;
    use crate::domain::result::RunResult;
    use crate::domain::verdict::Verdict;
    use std::fs;
    use std::path::PathBuf;

    fn tempdir(label: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-report-{}-{}-{}",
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

    fn sample_summary() -> SummaryRecord {
        let results = vec![
            RunResult::works("U-A", "ok a"),
            RunResult::new(
                "U-B",
                Verdict::SkipEnv,
                Evidence::new("simd unavailable"),
            ),
            RunResult::new("U-C", Verdict::Broken, Evidence::new("boom|with|pipe")),
        ];
        SummaryRecord::from_results(
            "rid_summary",
            "20260725T2146Z",
            Some("abc123def456".to_string()),
            &results,
        )
    }

    #[test]
    fn json_sink_writes_summary_json_that_round_trips() {
        let root = tempdir("json");
        let layout = LogsLayout::new_for_run("rid_json").with_root(&root);
        layout.ensure_dirs().expect("ensure");
        let summary = sample_summary();

        JsonReportSink
            .write_summary(&layout, &summary)
            .expect("write json");

        let path = layout.summary_json_path();
        assert!(path.exists(), "summary.json missing");

        let back = read_summary_json(&path).expect("read back");
        assert_eq!(back, summary);
    }

    #[test]
    fn md_sink_writes_summary_md_with_required_sections() {
        let root = tempdir("md");
        let layout = LogsLayout::new_for_run("rid_md").with_root(&root);
        layout.ensure_dirs().expect("ensure");
        let summary = sample_summary();

        MdReportSink
            .write_summary(&layout, &summary)
            .expect("write md");

        let path = layout.summary_md_path();
        assert!(path.exists(), "summary.md missing");
        let body = fs::read_to_string(&path).expect("read md");

        assert!(body.contains(&summary.run_id), "md must contain run_id");
        assert!(body.contains("abc123def456"), "md must contain sha");
        assert!(body.contains("## Verdict counts"), "md must have counts section");
        assert!(body.contains("## Per-check results"), "md must have per-check section");
        for r in &summary.results {
            assert!(
                body.contains(&r.check_id),
                "md must reference check id {}",
                r.check_id
            );
            assert!(
                body.contains(&format!("{}", r.verdict)),
                "md must reference verdict {} for {}",
                r.verdict,
                r.check_id
            );
        }
    }

    #[test]
    fn md_sink_escapes_pipes_in_evidence() {
        let root = tempdir("esc");
        let layout = LogsLayout::new_for_run("rid_esc").with_root(&root);
        layout.ensure_dirs().expect("ensure");
        let summary = SummaryRecord::from_results(
            "rid_esc",
            "now",
            None,
            &[RunResult::new(
                "U-P",
                Verdict::Broken,
                Evidence::new("boom|with|pipe"),
            )],
        );

        MdReportSink
            .write_summary(&layout, &summary)
            .expect("write");
        let body = fs::read_to_string(layout.summary_md_path()).expect("read");
        // Pipe in evidence must be escaped so the table row does not break.
        assert!(
            body.contains("boom\\|with\\|pipe"),
            "pipe must be escaped in markdown: {body}"
        );
    }

    #[test]
    fn md_sink_renders_null_sha() {
        let summary =
            SummaryRecord::from_results("rid_null", "now", None, &[RunResult::works("U-X", "ok")]);
        let body = render_markdown(&summary);
        assert!(body.contains("_null_"), "null sha must render as _null_");
    }
}
