//! Vendor release probe — pins ruVector to a git revision (R005).
//!
//! Runs `git -C <vendor_path> rev-parse --short HEAD` to capture the 12-char
//! sha of the vendored ruVector source tree. The pin lets run history compare
//! verdicts across releases without ambiguity.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ports::{ProbeError};

/// Default vendor path if neither constructor arg nor env var supplies one.
pub const DEFAULT_VENDOR_PATH: &str = "/root/vendor-source/ruvector";
/// Env var checked when no explicit path is provided.
pub const VENDOR_PATH_ENV: &str = "RUVECTOR_VENDOR_PATH";

/// Probe that reads the vendor git revision by shelling out to `git`.
#[derive(Debug, Clone)]
pub struct VendorReleaseProbe {
    vendor_path: PathBuf,
}

impl VendorReleaseProbe {
    /// Construct from explicit vendor path.
    pub fn new(vendor_path: impl Into<PathBuf>) -> Self {
        VendorReleaseProbe {
            vendor_path: vendor_path.into(),
        }
    }

    /// Construct using env var `RUVECTOR_VENDOR_PATH` or the default path.
    pub fn from_env() -> Self {
        let path = std::env::var(VENDOR_PATH_ENV)
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(DEFAULT_VENDOR_PATH));
        VendorReleaseProbe::new(path)
    }

    /// Vendor path this probe will query.
    pub fn vendor_path(&self) -> &Path {
        &self.vendor_path
    }

    /// Run `git rev-parse --short HEAD` against the vendor path and return
    /// the trimmed sha. Returns `ProbeError::Command` if git is missing, the
    /// path is not a git repo, or git exits non-zero.
    pub fn probe_revision(&self) -> Result<String, ProbeError> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.vendor_path)
            .arg("rev-parse")
            .arg("--short=12")
            .arg("HEAD")
            .output()
            .map_err(|e| ProbeError::Command(format!("git spawn failed: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProbeError::Command(format!(
                "git rev-parse failed ({}): {}",
                output.status.code().unwrap_or(-1),
                stderr.trim()
            )));
        }

        let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if sha.is_empty() {
            return Err(ProbeError::Command(
                "git rev-parse returned empty output".to_string(),
            ));
        }
        Ok(sha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Initialize a tempdir as a git repo with one empty commit and verify the
    /// probe returns a non-empty sha. Skip the test if git binary is unavailable.
    #[test]
    fn vendor_release_probe_reads_sha_from_git_repo() {
        let git = which("git");
        if git.is_none() {
            eprintln!("skipping vendor_release_probe_reads_sha_from_git_repo: git not on PATH");
            return;
        }

        let tmp = tempdir();
        let status = Command::new("git")
            .arg("-C")
            .arg(&tmp)
            .args(["init", "--quiet"])
            .status()
            .expect("git init");
        assert!(status.success(), "git init must succeed");

        // Local git identity so commit does not fail.
        Command::new("git")
            .arg("-C")
            .arg(&tmp)
            .args(["config", "user.email", "test@ruvector-test.local"])
            .status()
            .expect("git config email");
        Command::new("git")
            .arg("-C")
            .arg(&tmp)
            .args(["config", "user.name", "ruvector-test"])
            .status()
            .expect("git config name");

        let committed = Command::new("git")
            .arg("-C")
            .arg(&tmp)
            .args(["commit", "--quiet", "--allow-empty", "-m", "init"])
            .status()
            .expect("git commit");
        assert!(committed.success(), "git commit must succeed");

        let probe = VendorReleaseProbe::new(&tmp);
        let sha = probe.probe_revision().expect("sha must be readable");
        assert!(!sha.is_empty(), "sha must not be empty");
        // Short form is 7+ chars; we requested --short=12.
        assert!(sha.len() >= 7, "sha too short: {sha}");
    }

    /// A non-git directory must produce Command error, not panic.
    #[test]
    fn vendor_release_probe_errors_for_non_git_dir() {
        let tmp = tempdir();
        let probe = VendorReleaseProbe::new(&tmp);
        let err = probe
            .probe_revision()
            .expect_err("non-git dir must error");
        match err {
            ProbeError::Command(_) => {}
            other => panic!("expected Command error, got {other:?}"),
        }
    }

    /// A missing directory must produce an error, not panic.
    #[test]
    fn vendor_release_probe_errors_for_missing_dir() {
        let probe = VendorReleaseProbe::new("/nonexistent/path/ruvector-fake");
        let err = probe.probe_revision().expect_err("missing dir must error");
        assert!(matches!(err, ProbeError::Command(_)));
    }

    #[test]
    fn vendor_release_probe_from_env_fallback_default() {
        // Remove env var if present; constructor must fall back to default.
        std::env::remove_var(VENDOR_PATH_ENV);
        let probe = VendorReleaseProbe::from_env();
        assert_eq!(probe.vendor_path(), Path::new(DEFAULT_VENDOR_PATH));
    }

    fn which(cmd: &str) -> Option<PathBuf> {
        let output = Command::new("sh")
            .args(["-c", &format!("command -v -- {cmd} 2>/dev/null")])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path.is_empty() {
            None
        } else {
            Some(PathBuf::from(path))
        }
    }

    fn tempdir() -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-vendor-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }
}
