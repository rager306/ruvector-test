//! RuVector capability verification harness — orchestrator-driven entrypoint.
//!
//! Loads the JSON registry, runs the env probe, gates each spec against the
//! snapshot, dispatches matching executors through the SuiteOrchestrator
//! (which isolates panics), and finally writes suite.jsonl + per-check logs
//! via the SuiteSink.
//!
//! Exit codes:
//! - 0: every non-skipped check is Works
//! - 1: at least one non-SkipEnv verdict is not Works
//! - 2: preflight or registry loading failed

use std::path::PathBuf;
use std::process::ExitCode;

use ruvector_test::adapters::executors::all_executors;
use ruvector_test::adapters::executors::composite_llm;
use ruvector_test::adapters::gitnexus_inventory::GitNexusInventoryAdapter;
use ruvector_test::adapters::inventory_probe_adapter::write_inventory_snapshot;
use ruvector_test::adapters::registry_json::JsonFileRegistry;
use ruvector_test::adapters::report_sink::{JsonReportSink, MdReportSink, ReportSink};
use ruvector_test::adapters::sqlite_history;
use ruvector_test::adapters::suite_sink::JsonSuiteSink;
use ruvector_test::adapters::suite_sink::SuiteSink;
use ruvector_test::application::env_gate::{decide, GateDecision};
use ruvector_test::application::logs::LogsLayout;
use ruvector_test::application::orchestrator::SuiteOrchestrator;
use ruvector_test::application::preflight::{run_preflight, PreflightConfig};
use ruvector_test::domain::summary::SummaryRecord;
use ruvector_test::domain::verdict::Verdict;
use ruvector_test::domain::{CheckSpec, RunResult};
use ruvector_test::ports::{CapabilityExecutor, FeatureRegistry};

fn main() -> ExitCode {
    // Resolve crate root. Prefer RUVECTOR_TEST_ROOT (lets tests point at a
    // tempdir so they don't clobber the real logs/ tree); fall back to the
    // crate manifest dir.
    let crate_root = std::env::var("RUVECTOR_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")));

    // (1) Preflight: creates logs/<run_id>/ + env.json.
    let preflight = match run_preflight(PreflightConfig::default().with_root(&crate_root)) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("preflight failed: {e}");
            return ExitCode::from(2);
        }
    };
    let run_id = preflight.run_id.clone();
    let snapshot = EnvSnapshot_from_payload(&preflight.payload);

    // (1b) Inventory snapshot — always writes inventory.json even on unavailable.
    let inventory_adapter = GitNexusInventoryAdapter::new();
    let inventory_payload = match write_inventory_snapshot(
        &LogsLayout::new_for_run(&run_id).with_root(&crate_root),
        &inventory_adapter,
    ) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("inventory snapshot write failed: {e}");
            return ExitCode::from(2);
        }
    };

    // (1c) Set the LLM snapshot for CLlmSmokeCompositeExecutor.
    composite_llm::set_llm_snapshot(
        preflight.payload.llm_models.clone(),
        preflight.payload.llm_endpoint.clone(),
    );

    // (2) Load registry.
    let registry = JsonFileRegistry::sample(&crate_root);
    let specs: Vec<CheckSpec> = match registry.load_claims() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("registry load failed: {e}");
            return ExitCode::from(2);
        }
    };

    // (3) Gate each spec; produce skip results for env-blocked checks.
    //    Gate before registering executors so SkipEnv specs (e.g. C-LLM-01
    //    when the LLM API is down) never reach the orchestrator — otherwise
    //    the orchestrator records Broken("no matching CheckSpec") for them.
    let mut gated: Vec<RunResult> = Vec::new();
    let mut runnable_specs: Vec<CheckSpec> = Vec::new();
    for spec in &specs {
        match decide(spec, &snapshot) {
            GateDecision::Run => runnable_specs.push(spec.clone()),
            GateDecision::Skip(result) => {
                println!("  ⏭  SKIP(env)  {}  —  {}", spec.id, result.evidence.summary);
                gated.push(result);
            }
        }
    }

    // (4) Build orchestrator + register only executors whose id is in the
    //    runnable set (post-gate). This keeps the suite isolation path clean:
    //    every registered executor has a matching CheckSpec.
    let layout = LogsLayout::new_for_run(&run_id).with_root(&crate_root);
    let mut orch = SuiteOrchestrator::new(&run_id, layout.clone());
    let runnable_ids: std::collections::HashSet<&str> =
        runnable_specs.iter().map(|s| s.id.as_str()).collect();
    for exec in all_executors() {
        if runnable_ids.contains(exec.id()) {
            orch.register(exec);
        }
    }

    // (5) Run executors (orchestrator isolates panics).
    let suite_run = orch.run(&runnable_specs);
    let mut results = suite_run.results.clone();
    results.extend(gated.clone());

    // (6) Write suite.jsonl + per-check logs.
    if let Err(e) = JsonSuiteSink.write_results(&layout, &results) {
        eprintln!("suite sink write failed: {e}");
        return ExitCode::from(2);
    }

    // (6b) Build SummaryRecord from the same Vec<RunResult> and write
    // summary.json + summary.md. Both derive from `results` so the summary
    // never drifts from suite.jsonl (R009).
    let summary = SummaryRecord::from_results(
        &run_id,
        &preflight.payload.probed_at,
        preflight.payload.ruvector_git_sha.clone(),
        &results,
    );
    if let Err(e) = JsonReportSink.write_summary(&layout, &summary) {
        eprintln!("summary.json write failed: {e}");
        return ExitCode::from(2);
    }
    if let Err(e) = MdReportSink.write_summary(&layout, &summary) {
        eprintln!("summary.md write failed: {e}");
        return ExitCode::from(2);
    }

    // (6c) Append run + results to SQLite history (R016). Best-effort: a
    // history write failure is logged but does not fail the run — the JSONL
    // and summary files are the primary evidence, SQLite is the queryable
    // secondary index.
    match sqlite_history::open(sqlite_history::DEFAULT_DB_PATH) {
        Ok(conn) => {
            if let Err(e) = sqlite_history::write_run(&conn, &summary, &snapshot) {
                eprintln!("sqlite history write failed: {e}");
            }
        }
        Err(e) => {
            eprintln!("sqlite history open failed: {e}");
        }
    }

    // (7) Human-readable summary.
    let mut works = 0usize;
    let mut broken = 0usize;
    let mut stub = 0usize;
    let mut bugs = 0usize;
    let mut skip_env = 0usize;
    let mut partial = 0usize;
    let mut quality_regression = 0usize;
    for r in &results {
        println!(
            "  {}  {}  —  {}",
            verdict_glyph(r.verdict),
            r.check_id,
            r.evidence.summary
        );
        match r.verdict {
            Verdict::Works => works += 1,
            Verdict::Broken => broken += 1,
            Verdict::Stub => stub += 1,
            Verdict::Bugs => bugs += 1,
            Verdict::SkipEnv => skip_env += 1,
            Verdict::Partial => partial += 1,
            Verdict::QualityRegression => quality_regression += 1,
        }
    }

    println!();
    println!(
        "  SUMMARY: {} works, {} broken, {} stub, {} bugs, {} skip(env), {} partial, {} quality_regression (run_id={})",
        works, broken, stub, bugs, skip_env, partial, quality_regression, run_id
    );
    println!("  Logs:    {}", layout.run_dir().display());
    println!("  Suite:   {}", layout.suite_jsonl_path().display());
    println!("  Summary: {}", layout.summary_json_path().display());
    println!("           {}", layout.summary_md_path().display());
    println!("  Inventory: gitnexus_available={}, nodes={}, surfaces={}",
             inventory_payload.gitnexus_available,
             inventory_payload.node_count,
             inventory_payload.capability_surfaces.len());
    println!("  LLM: available={}, models={}",
             preflight.payload.llm_api_available,
             preflight.payload.llm_models.len());

    // (8) Exit code: failure if any non-SkipEnv verdict is not Works.
    let failure = results.iter().any(|r| {
        !matches!(r.verdict, Verdict::Works | Verdict::SkipEnv)
    });
    if failure {
        ExitCode::from(1)
    } else {
        ExitCode::from(0)
    }
}

/// Render an emoji-ish glyph for a verdict on the human summary line.
fn verdict_glyph(v: Verdict) -> &'static str {
    match v {
        Verdict::Works => "✅ PASS ",
        Verdict::Broken => "❌ BROKEN",
        Verdict::Stub => "🚧 STUB ",
        Verdict::Bugs => "🐞 BUGS ",
        Verdict::SkipEnv => "⏭  SKIP ",
        Verdict::Partial => "◐  PARTIAL",
        Verdict::QualityRegression => "📉 REGRESS",
    }
}

/// Adapter that rebuilds an EnvSnapshot-equivalent value from the preflight
/// payload for the env gate. The gate only reads simd/llm fields; the sha is
/// already on disk in env.json.
#[allow(non_snake_case)]
fn EnvSnapshot_from_payload(
    payload: &ruvector_test::application::preflight::EnvProbePayload,
) -> ruvector_test::ports::env_probe::EnvSnapshot {
    ruvector_test::ports::env_probe::EnvSnapshot {
        simd_available: payload.simd_available,
        llm_available: payload.llm_available,
        llm_api_available: !payload.llm_models.is_empty(),
        llm_models: payload.llm_models.clone(),
        llm_endpoint: Some(payload.llm_endpoint.clone()),
        ruvector_git_sha: payload.ruvector_git_sha.clone(),
    }
}

// Silence unused-import warning for CapabilityExecutor (re-exported but the
// trait method dispatch uses the type).
#[allow(dead_code)]
fn _executor_marker() -> Option<Box<dyn CapabilityExecutor>> {
    None
}
