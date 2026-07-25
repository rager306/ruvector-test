//! Logs layout helper.
//!
//! Full-disclosure run artifacts live under `logs/<run_id>/` (R004). Fixtures
//! live under `testdata/` (R011). The two trees must never mix — inputs go in
//! `testdata/`, outputs go in `logs/`.
//!
//! Layout:
//! ```text
//! logs/
//!   <run_id>/
//!     env.json          # S02: environment snapshot + vendor pin
//!     suite.jsonl       # S03: one record per check result
//!     checks/
//!       <check_id>.log  # S03: per-check detailed log
//!     summary.json      # S04: machine summary
//!     summary.md        # S04: human summary
//! testdata/
//!   ...                 # Fixtures only
//! ```

use std::path::{Path, PathBuf};

/// Default logs root when no override is supplied. Resolved relative to the
/// current working directory at runtime, not compile time, so tests can point
/// it at a tempdir.
pub const DEFAULT_LOGS_ROOT: &str = "logs";
pub const DEFAULT_TESTDATA_ROOT: &str = "testdata";

/// Resolution root for logs and testdata. Override the default `logs`/`testdata`
/// roots by constructing via [`LogsLayout::with_root`] or setting
/// `RUVECTOR_TEST_ROOT` env var (consumed by callers, not here).
#[derive(Debug, Clone)]
pub struct LogsLayout {
    logs_root: PathBuf,
    testdata_root: PathBuf,
    run_id: String,
}

impl LogsLayout {
    /// Construct for a specific run_id with default roots.
    pub fn new_for_run(run_id: impl Into<String>) -> Self {
        LogsLayout {
            logs_root: PathBuf::from(DEFAULT_LOGS_ROOT),
            testdata_root: PathBuf::from(DEFAULT_TESTDATA_ROOT),
            run_id: run_id.into(),
        }
    }

    /// Override both roots (e.g. for tests pointing at a tempdir).
    pub fn with_root(mut self, root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        self.logs_root = root.join(DEFAULT_LOGS_ROOT);
        self.testdata_root = root.join(DEFAULT_TESTDATA_ROOT);
        self
    }

    /// Explicitly set the logs root (e.g. absolute path).
    pub fn with_logs_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.logs_root = root.into();
        self
    }

    /// Explicitly set the testdata root.
    pub fn with_testdata_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.testdata_root = root.into();
        self
    }

    /// The run_id this layout was constructed for.
    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// `logs/<run_id>/` — directory that holds all outputs for this run.
    pub fn run_dir(&self) -> PathBuf {
        self.logs_root.join(&self.run_id)
    }

    /// `logs/<run_id>/checks/` — per-check detailed logs.
    pub fn checks_dir(&self) -> PathBuf {
        self.run_dir().join("checks")
    }

    /// `logs/<run_id>/env.json` — environment snapshot.
    pub fn env_json_path(&self) -> PathBuf {
        self.run_dir().join("env.json")
    }

    /// `logs/<run_id>/suite.jsonl` — per-check JSONL records (S03).
    pub fn suite_jsonl_path(&self) -> PathBuf {
        self.run_dir().join("suite.jsonl")
    }

    /// `logs/<run_id>/summary.json` — machine summary (S04).
    pub fn summary_json_path(&self) -> PathBuf {
        self.run_dir().join("summary.json")
    }

    /// `logs/<run_id>/summary.md` — human summary (S04).
    pub fn summary_md_path(&self) -> PathBuf {
        self.run_dir().join("summary.md")
    }

    /// `logs/<run_id>/checks/<check_id>.log`.
    pub fn check_log_path(&self, check_id: &str) -> PathBuf {
        self.checks_dir().join(format!("{check_id}.log"))
    }

    /// `testdata/` root.
    pub fn testdata_root(&self) -> &Path {
        &self.testdata_root
    }

    /// Create the run directory tree idempotently: `logs/<run_id>/checks/` and
    /// `testdata/`. Returns the run_dir path. Does not error if dirs exist.
    pub fn ensure_dirs(&self) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(self.checks_dir())?;
        std::fs::create_dir_all(&self.testdata_root)?;
        Ok(self.run_dir())
    }
}

/// Generate a compact ISO-8601 UTC run_id suitable for directory names.
/// Example: `20260725T2146Z`. Uses chrono-free implementation via
/// std::time::SystemTime to avoid adding a dependency for this single use.
pub fn generate_run_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs();
    // Convert epoch seconds to UTC y/m/d h:m:s without pulling in chrono.
    let (year, month, day, hour, minute) = epoch_to_utc(secs);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}Z",
        year, month, day, hour, minute
    )
}

/// Compact civil-time breakdown from Unix seconds.
/// Algorithm: Howard Hinnant's days_from_civil reversed, public domain.
fn epoch_to_utc(epoch_secs: u64) -> (i32, u32, u32, u32, u32) {
    let days = (epoch_secs / 86_400) as i64;
    let secs_of_day = epoch_secs % 86_400;
    let hour = (secs_of_day / 3600) as u32;
    let minute = ((secs_of_day % 3600) / 60) as u32;

    // days -> civil date (Hinnant)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i32 + era as i32 * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d, hour, minute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn logs_layout_run_dir_paths() {
        let layout = LogsLayout::new_for_run("20260725T2146Z");
        assert_eq!(layout.run_dir(), PathBuf::from("logs/20260725T2146Z"));
        assert_eq!(layout.checks_dir(), PathBuf::from("logs/20260725T2146Z/checks"));
        assert_eq!(layout.env_json_path(), PathBuf::from("logs/20260725T2146Z/env.json"));
        assert_eq!(layout.suite_jsonl_path(), PathBuf::from("logs/20260725T2146Z/suite.jsonl"));
        assert_eq!(
            layout.check_log_path("U-RVF-01"),
            PathBuf::from("logs/20260725T2146Z/checks/U-RVF-01.log")
        );
    }

    #[test]
    fn logs_layout_ensure_dirs_creates_tree() {
        let tmp = tempdir();
        let layout = LogsLayout::new_for_run("rid_test").with_root(&tmp);
        let run_dir = layout.ensure_dirs().expect("ensure_dirs");
        assert!(run_dir.is_dir(), "run_dir must exist");
        assert!(layout.checks_dir().is_dir(), "checks dir must exist");
        assert!(layout.testdata_root().is_dir(), "testdata dir must exist");
    }

    #[test]
    fn logs_layout_ensure_dirs_idempotent() {
        let tmp = tempdir();
        let layout = LogsLayout::new_for_run("rid_idem").with_root(&tmp);
        layout.ensure_dirs().expect("first ensure");
        layout.ensure_dirs().expect("second ensure must not error");
    }

    #[test]
    fn logs_layout_with_root_overrides_default() {
        let tmp = tempdir();
        let layout = LogsLayout::new_for_run("rid_root").with_root(&tmp);
        assert_eq!(layout.run_dir(), tmp.join("logs").join("rid_root"));
        assert_eq!(layout.testdata_root(), tmp.join("testdata"));
    }

    #[test]
    fn generate_run_id_is_compact_iso_utc() {
        let id = generate_run_id();
        // Format: YYYYMMDDTHHMMZ = 14 chars.
        assert_eq!(id.len(), 14, "run_id format wrong: {id}");
        assert!(id.ends_with('Z'), "run_id must end with Z: {id}");
        assert_eq!(id.as_bytes()[8], b'T', "run_id must contain T: {id}");
    }

    #[test]
    fn epoch_to_utc_known_value() {
        // 2026-01-01T00:00:00Z = 1767225600
        let (y, m, d, h, mi) = epoch_to_utc(1_767_225_600);
        assert_eq!((y, m, d, h, mi), (2026, 1, 1, 0, 0));
    }

    fn tempdir() -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("ruvector-test-logs-{}", std::process::id()));
        p.push(format!(
            "{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }
}
