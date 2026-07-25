//! SuiteOrchestrator — runs each executor under `catch_unwind` so a panic in
//! one check is isolated and recorded as `Verdict::Broken` without masking
//! the remaining checks (R008).

use std::panic::{self, AssertUnwindSafe};

use crate::application::logs::LogsLayout;
use crate::domain::{CheckSpec, RunResult, Verdict};
use crate::ports::CapabilityExecutor;

/// Aggregate result of a suite run.
#[derive(Debug, Clone)]
pub struct SuiteRun {
    pub run_id: String,
    pub results: Vec<RunResult>,
}

impl SuiteRun {
    pub fn count_by_verdict(&self, verdict: Verdict) -> usize {
        self.results.iter().filter(|r| r.verdict == verdict).count()
    }

    /// True when every result is either Works or SkipEnv (no failures).
    pub fn is_clean(&self) -> bool {
        self.results
            .iter()
            .all(|r| r.verdict == Verdict::Works || r.verdict == Verdict::SkipEnv)
    }
}

/// Orchestrator that owns executors and runs them in order, isolating panics.
pub struct SuiteOrchestrator {
    run_id: String,
    layout: LogsLayout,
    executors: Vec<Box<dyn CapabilityExecutor>>,
}

impl SuiteOrchestrator {
    pub fn new(run_id: impl Into<String>, layout: LogsLayout) -> Self {
        SuiteOrchestrator {
            run_id: run_id.into(),
            layout,
            executors: Vec::new(),
        }
    }

    pub fn register(&mut self, executor: Box<dyn CapabilityExecutor>) -> &mut Self {
        self.executors.push(executor);
        self
    }

    /// Number of registered executors.
    pub fn executor_count(&self) -> usize {
        self.executors.len()
    }

    /// Run every registered executor against the matching spec. Specs are
    /// matched by `CheckSpec.id == executor.id()`. Missing specs are recorded
    /// as Broken. Panics inside executors are caught and recorded as Broken
    /// with the panic payload in evidence.
    pub fn run(&self, specs: &[CheckSpec]) -> SuiteRun {
        let mut results = Vec::with_capacity(self.executors.len());

        for executor in &self.executors {
            let id = executor.id().to_string();
            let spec_match = specs.iter().find(|s| s.id == id);

            let result = match spec_match {
                None => RunResult::new(
                    id.clone(),
                    Verdict::Broken,
                    crate::domain::Evidence::new(format!(
                        "no matching CheckSpec for executor id {id}"
                    )),
                ),
                Some(spec) => run_one_isolated(executor.as_ref(), spec, &self.layout),
            };
            results.push(result);
        }

        SuiteRun {
            run_id: self.run_id.clone(),
            results,
        }
    }
}

/// Run a single executor under catch_unwind. On panic, returns Broken with the
/// panic payload stringified into evidence. On Ok, returns the executor's
/// RunResult. The check log path is included in evidence.details when a layout
/// is available so callers can trace where per-check output landed.
fn run_one_isolated(
    executor: &dyn CapabilityExecutor,
    spec: &CheckSpec,
    layout: &LogsLayout,
) -> RunResult {
    let id = executor.id().to_string();
    let check_log = layout.check_log_path(&id);

    let outcome: Result<RunResult, String> =
        panic::catch_unwind(AssertUnwindSafe(|| executor.execute(spec)))
            .map_err(|p| panic_payload_to_string(&p));

    match outcome {
        Ok(mut result) => {
            // Annotate evidence with the check log path so the reader of
            // suite.jsonl knows where detailed output lives.
            if result.evidence.details.is_none() {
                result.evidence.details = Some(serde_json::json!({
                    "check_log": check_log.to_string_lossy(),
                }));
            }
            result
        }
        Err(panic_msg) => RunResult::new(
            id,
            Verdict::Broken,
            crate::domain::Evidence::new(format!("executor panicked: {panic_msg}")).with_details(
                serde_json::json!({
                    "panic": panic_msg,
                    "check_log": check_log.to_string_lossy(),
                }),
            ),
        ),
    }
}

/// Best-effort stringification of a panic payload (usually &str or String).
fn panic_payload_to_string(payload: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{CheckSpec, CheckKind, Evidence, RunResult, Verdict};
    use std::path::PathBuf;

    fn layout() -> LogsLayout {
        LogsLayout::new_for_run("rid_test").with_root(PathBuf::from("/tmp/ruvector-orch-test"))
    }

    fn spec(id: &str) -> CheckSpec {
        CheckSpec::new(id, CheckKind::Unit, format!("spec {id}"))
    }

    struct WorksExecutor {
        id: String,
    }
    impl CapabilityExecutor for WorksExecutor {
        fn id(&self) -> &str {
            &self.id
        }
        fn execute(&self, _spec: &CheckSpec) -> RunResult {
            RunResult::works(&self.id, "ok")
        }
    }

    struct PanicExecutor {
        id: String,
    }
    impl CapabilityExecutor for PanicExecutor {
        fn id(&self) -> &str {
            &self.id
        }
        fn execute(&self, _spec: &CheckSpec) -> RunResult {
            panic!("intentional panic from {}", self.id)
        }
    }

    struct BrokenExecutor {
        id: String,
    }
    impl CapabilityExecutor for BrokenExecutor {
        fn id(&self) -> &str {
            &self.id
        }
        fn execute(&self, _spec: &CheckSpec) -> RunResult {
            RunResult::broken(&self.id, "injected broken result")
        }
    }

    #[test]
    fn orchestrator_runs_all_executors_when_one_panics() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(WorksExecutor { id: "U-WORKS".to_string() }));
        orch.register(Box::new(PanicExecutor { id: "U-PANIC".to_string() }));
        orch.register(Box::new(WorksExecutor { id: "U-AFTER".to_string() }));

        let specs = vec![spec("U-WORKS"), spec("U-PANIC"), spec("U-AFTER")];
        let run = orch.run(&specs);

        assert_eq!(run.results.len(), 3, "all three must run");
        assert_eq!(run.results[0].verdict, Verdict::Works);
        assert_eq!(run.results[1].verdict, Verdict::Broken);
        assert_eq!(run.results[2].verdict, Verdict::Works);
        assert!(
            run.results[1].evidence.summary.contains("intentional panic"),
            "panic message must land in evidence: {}",
            run.results[1].evidence.summary
        );
        assert!(!run.is_clean(), "a panic means the run is not clean");
    }

    #[test]
    fn orchestrator_missing_spec_is_broken() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(WorksExecutor { id: "U-ORPHAN".to_string() }));

        let run = orch.run(&[]);
        assert_eq!(run.results.len(), 1);
        assert_eq!(run.results[0].verdict, Verdict::Broken);
        assert!(run.results[0].evidence.summary.contains("no matching CheckSpec"));
    }

    #[test]
    fn orchestrator_clean_when_all_works() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(WorksExecutor { id: "U-A".to_string() }));
        orch.register(Box::new(WorksExecutor { id: "U-B".to_string() }));

        let specs = vec![spec("U-A"), spec("U-B")];
        let run = orch.run(&specs);
        assert!(run.is_clean());
        assert_eq!(run.count_by_verdict(Verdict::Works), 2);
    }

    #[test]
    fn orchestrator_broken_executor_recorded_as_broken() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(BrokenExecutor { id: "U-BRK".to_string() }));

        let run = orch.run(&[spec("U-BRK")]);
        assert_eq!(run.results[0].verdict, Verdict::Broken);
        assert!(!run.is_clean());
    }

    #[test]
    fn orchestrator_attaches_check_log_path_in_details() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(WorksExecutor { id: "U-LOG".to_string() }));
        let run = orch.run(&[spec("U-LOG")]);
        let details = run.results[0].evidence.details.as_ref().expect("details set");
        let obj = details.as_object().expect("details object");
        assert!(obj.get("check_log").is_some(), "check_log path must be present");
    }

    #[test]
    fn orchestrator_panic_with_string_payload() {
        let mut orch = SuiteOrchestrator::new("rid", layout());
        orch.register(Box::new(PanicExecutor { id: "U-STR".to_string() }));
        let run = orch.run(&[spec("U-STR")]);
        assert!(run.results[0].evidence.summary.contains("intentional panic from U-STR"));
    }

    #[test]
    fn panic_payload_to_string_handles_str_and_string() {
        let s: &'static str = "boom";
        let b: Box<dyn std::any::Any + Send> = Box::new(s);
        assert_eq!(panic_payload_to_string(&b), "boom");

        let owned = "owned".to_string();
        let b2: Box<dyn std::any::Any + Send> = Box::new(owned);
        assert_eq!(panic_payload_to_string(&b2), "owned");
    }
}
