//! EnvProbeAdapter — composes [`SystemProbe`] with [`VendorReleaseProbe`]
//! behind the [`EnvProbe`] port (R003, R005).
//!
//! This is the single place where environment signals and the vendor pin
//! merge into one snapshot. Sinks (S04) read this snapshot to key runs to a
//! ruVector release.

use crate::adapters::system_probe::SystemProbe;
use crate::adapters::vendor_release::VendorReleaseProbe;
use crate::ports::env_probe::{EnvSnapshot, EnvProbe, ProbeError};

/// Composite probe: pulls system signals from SystemProbe and the vendor git
/// sha from VendorReleaseProbe.
#[derive(Debug, Clone)]
pub struct EnvProbeAdapter {
    system: SystemProbe,
    vendor: VendorReleaseProbe,
}

impl EnvProbeAdapter {
    /// Construct with explicit sub-probes.
    pub fn new(system: SystemProbe, vendor: VendorReleaseProbe) -> Self {
        EnvProbeAdapter { system, vendor }
    }

    /// Construct from env defaults: SystemProbe::new() and
    /// VendorReleaseProbe::from_env(). Vendor path hint is propagated so
    /// diagnostics can show which path was queried.
    pub fn from_env() -> Self {
        let vendor = VendorReleaseProbe::from_env();
        let system = SystemProbe::new().with_vendor_path_hint(vendor.vendor_path().to_path_buf());
        EnvProbeAdapter::new(system, vendor)
    }

    /// Read-only access to the underlying system probe.
    pub fn system(&self) -> &SystemProbe {
        &self.system
    }

    /// Read-only access to the underlying vendor probe.
    pub fn vendor(&self) -> &VendorReleaseProbe {
        &self.vendor
    }
}

impl EnvProbe for EnvProbeAdapter {
    fn probe(&self) -> Result<EnvSnapshot, ProbeError> {
        let mut snap = self.system.snapshot_partial();
        match self.vendor.probe_revision() {
            Ok(sha) => snap.ruvector_git_sha = Some(sha),
            // Vendor path missing in dev/test environments must not break the
            // whole probe — record None and let downstream decide whether to
            // emit a warning in env.json.
            Err(_) => snap.ruvector_git_sha = None,
        }
        Ok(snap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn env_probe_adapter_probe_returns_snapshot_without_panic() {
        // Point vendor at a non-repo path so sha resolution fails gracefully.
        let vendor = VendorReleaseProbe::new("/tmp/definitely-not-a-git-repo-ruvector");
        let system = SystemProbe::new();
        let adapter = EnvProbeAdapter::new(system, vendor);
        let snap = adapter.probe().expect("adapter must not error");
        // sha must be None because the path is not a git repo.
        assert_eq!(snap.ruvector_git_sha, None);
        // simd/llm are always populated (as false/true depending on host).
        let _ = snap.simd_available;
        let _ = snap.llm_available;
    }

    #[test]
    fn env_probe_adapter_carries_vendor_path_hint() {
        let vendor = VendorReleaseProbe::new("/some/path");
        let system = SystemProbe::new().with_vendor_path_hint(PathBuf::from("/some/path"));
        let adapter = EnvProbeAdapter::new(system, vendor);
        assert_eq!(adapter.vendor().vendor_path(), PathBuf::from("/some/path"));
    }

    #[test]
    fn env_probe_adapter_probe_with_real_git_repo_yields_sha() {
        // Only run when git is available; otherwise the test is a no-op.
        let has_git = std::process::Command::new("sh")
            .args(["-c", "command -v git >/dev/null 2>&1"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if !has_git {
            eprintln!("skipping env_probe_adapter real-repo test: git missing");
            return;
        }

        let tmp = make_temp_git_repo();
        let vendor = VendorReleaseProbe::new(&tmp);
        let system = SystemProbe::new();
        let adapter = EnvProbeAdapter::new(system, vendor);
        let snap = adapter.probe().expect("adapter must not error");
        assert!(snap.ruvector_git_sha.is_some(), "sha must be Some for a git repo");
        let sha = snap.ruvector_git_sha.unwrap();
        assert!(!sha.is_empty(), "sha must not be empty");
    }

    fn make_temp_git_repo() -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "ruvector-test-envadapter-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&p).expect("mkdir temp git repo");
        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&p)
                .args(args)
                .status()
                .expect("git command")
                .success()
        };
        assert!(run(&["init", "--quiet"]), "git init");
        assert!(run(&["config", "user.email", "test@local"]), "git config email");
        assert!(run(&["config", "user.name", "test"]), "git config name");
        assert!(
            run(&["commit", "--quiet", "--allow-empty", "-m", "init"]),
            "git commit"
        );
        p
    }
}
