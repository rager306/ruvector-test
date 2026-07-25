//! Composite executors — chain multiple unit capabilities end-to-end (R012).
//!
//! A composite executor implements [`crate::ports::CapabilityExecutor`] so the
//! orchestrator can dispatch it uniformly, and additionally exposes
//! [`CompositeExecutor::dependencies`] returning the stable unit ids that must
//! pass (Works or SkipEnv) before the composite body runs. The dispatcher in
//! [`crate::application::orchestrator`] consults a prior SuiteRun to decide
//! whether to invoke the body or short-circuit with Verdict::SkipEnv.

use crate::ports::CapabilityExecutor;

/// Extension trait for executors that participate in composite dependency
/// gating. Any executor may implement this; composites must.
pub trait CompositeExecutor: CapabilityExecutor {
    /// Stable unit check ids that must be Works or SkipEnv before this
    /// composite runs.
    fn dependencies(&self) -> &[String];
}

/// Decide whether `composite` may run given a map of completed unit results.
/// Returns Ok(()) if every dependency is Works or SkipEnv; otherwise Err with
/// a reason string listing the first failing dependency.
pub fn gate_composite<C: CompositeExecutor>(
    composite: &C,
    unit_results: &std::collections::HashMap<String, crate::domain::Verdict>,
) -> Result<(), String> {
    for dep in composite.dependencies() {
        let verdict = unit_results.get(dep);
        match verdict {
            None => {
                return Err(format!(
                    "dependency {} not yet executed (id missing from unit_results)",
                    dep
                ));
            }
            Some(v)
                if matches!(
                    v,
                    crate::domain::Verdict::Works | crate::domain::Verdict::SkipEnv
                ) => {}
            Some(v) => {
                return Err(format!(
                    "dependency {} is {} (must be Works or SkipEnv)",
                    dep, v
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::verdict::Verdict;
    use crate::domain::{CheckSpec, RunResult};
    use std::collections::HashMap;

    struct FakeComposite {
        id: String,
        deps: Vec<String>,
    }

    impl CapabilityExecutor for FakeComposite {
        fn id(&self) -> &str {
            &self.id
        }
        fn execute(&self, _spec: &CheckSpec) -> RunResult {
            RunResult::works(&self.id, "composite body ran")
        }
    }

    impl CompositeExecutor for FakeComposite {
        fn dependencies(&self) -> &[String] {
            &self.deps
        }
    }

    #[test]
    fn gate_allows_run_when_dependencies_pass() {
        let composite = FakeComposite {
            id: "C-X".to_string(),
            deps: vec!["U-A".to_string(), "U-B".to_string()],
        };
        let mut units = HashMap::new();
        units.insert("U-A".to_string(), Verdict::Works);
        units.insert("U-B".to_string(), Verdict::SkipEnv);
        assert!(gate_composite(&composite, &units).is_ok());
    }

    #[test]
    fn gate_blocks_when_dependency_broken() {
        let composite = FakeComposite {
            id: "C-X".to_string(),
            deps: vec!["U-A".to_string()],
        };
        let mut units = HashMap::new();
        units.insert("U-A".to_string(), Verdict::Broken);
        let err = gate_composite(&composite, &units).expect_err("must block");
        assert!(err.contains("U-A"), "reason must list failing dep: {err}");
        assert!(err.contains("broken"), "reason must mention verdict: {err}");
    }

    #[test]
    fn gate_blocks_when_dependency_missing() {
        let composite = FakeComposite {
            id: "C-X".to_string(),
            deps: vec!["U-A".to_string()],
        };
        let units = HashMap::<String, Verdict>::new();
        let err = gate_composite(&composite, &units).expect_err("must block");
        assert!(err.contains("U-A"));
        assert!(err.contains("missing") || err.contains("not yet"));
    }

    #[test]
    fn gate_allows_empty_dependencies() {
        let composite = FakeComposite {
            id: "C-X".to_string(),
            deps: vec![],
        };
        let units = HashMap::<String, Verdict>::new();
        assert!(gate_composite(&composite, &units).is_ok());
    }

    #[test]
    fn crag_composite_executor_gated_by_unit_results() {
        // End-to-end gate check: CRagCompositeExecutor depends on U-EMB-PATH
        // and U-HYB-10. When both pass, gate returns Ok. When U-EMB-PATH is
        // Broken, gate returns Err mentioning it.
        use crate::adapters::executors::composite_rag::CRagCompositeExecutor;
        let composite = CRagCompositeExecutor::new();

        let mut ok_units = HashMap::new();
        ok_units.insert("U-EMB-PATH".to_string(), Verdict::Works);
        ok_units.insert("U-HYB-10".to_string(), Verdict::Works);
        assert!(gate_composite(&composite, &ok_units).is_ok());

        let mut broken_units = HashMap::new();
        broken_units.insert("U-EMB-PATH".to_string(), Verdict::Broken);
        broken_units.insert("U-HYB-10".to_string(), Verdict::Works);
        let err = gate_composite(&composite, &broken_units).expect_err("must block");
        assert!(err.contains("U-EMB-PATH"), "reason must name failing dep: {err}");
        assert!(err.contains("broken"), "reason must mention verdict: {err}");
    }
}
