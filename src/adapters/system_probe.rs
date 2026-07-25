//! System probe — environment signals (R003).
//!
//! Detects SIMD availability, OS/arch, and optional LLM endpoint reachability.
//! All probes are best-effort: any failure returns `false` rather than
//! propagating an error, because missing SIMD or unreachable LLM must surface
//! as `skip(env)` verdicts, not as crashes (D005).

use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use crate::ports::env_probe::{EnvSnapshot, ProbeError};

/// Default LLM probe target. From decision D005.
pub const DEFAULT_LLM_ENDPOINT: &str = "127.0.0.1:20128";

/// Best-effort system probe. Never panics: any failure maps to `false`.
#[derive(Debug, Clone)]
pub struct SystemProbe {
    llm_endpoint: String,
    /// Optional vendor path; kept for adapter composition but not used here.
    vendor_path_hint: Option<PathBuf>,
}

impl SystemProbe {
    /// Construct with default LLM endpoint.
    pub fn new() -> Self {
        SystemProbe {
            llm_endpoint: DEFAULT_LLM_ENDPOINT.to_string(),
            vendor_path_hint: None,
        }
    }

    /// Override the LLM endpoint (host:port) used by the reachability probe.
    pub fn with_llm_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.llm_endpoint = endpoint.into();
        self
    }

    /// Record a vendor path hint for diagnostics (does not affect probe results).
    pub fn with_vendor_path_hint(mut self, path: impl Into<PathBuf>) -> Self {
        self.vendor_path_hint = Some(path.into());
        self
    }

    /// LLM endpoint configured on this probe.
    pub fn llm_endpoint(&self) -> &str {
        &self.llm_endpoint
    }

    /// Detect SIMD availability. On x86_64, returns true if at least one of
    /// AVX2, SSE4.2, or AVX-512F is reported by the CPU. On aarch64 returns
    /// true (NEON is mandatory). On other architectures returns false.
    pub fn detect_simd(&self) -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            // SAFETY: is_x86_feature_detected! macro is the supported, safe
            // runtime detection path provided by std::arch::is_x86_feature_detected.
            std::arch::is_x86_feature_detected!("avx2")
                || std::arch::is_x86_feature_detected!("sse4.2")
                || std::arch::is_x86_feature_detected!("avx512f")
        }
        #[cfg(target_arch = "aarch64")]
        {
            // NEON is mandatory on aarch64; assume present.
            true
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            false
        }
    }

    /// OS string from std::env::consts::OS (e.g. "linux", "macos").
    pub fn os(&self) -> &'static str {
        std::env::consts::OS
    }

    /// Arch string from std::env::consts::ARCH (e.g. "x86_64", "aarch64").
    pub fn arch(&self) -> &'static str {
        std::env::consts::ARCH
    }

    /// Probe the LLM endpoint with a short TCP connect. True if the port
    /// accepts a connection within 200ms; false on any failure. No data is
    /// sent or received — pure liveness check.
    pub fn probe_llm(&self) -> bool {
        let parsed: SocketAddr = match self.llm_endpoint.parse() {
            Ok(addr) => addr,
            Err(_) => return false,
        };
        TcpStream::connect_timeout(&parsed, Duration::from_millis(200)).is_ok()
    }

    /// Build an EnvSnapshot from system signals. Does NOT include vendor sha —
    /// that is filled by the EnvProbeAdapter composing this probe with
    /// VendorReleaseProbe.
    pub fn snapshot_partial(&self) -> EnvSnapshot {
        EnvSnapshot {
            simd_available: self.detect_simd(),
            llm_available: self.probe_llm(),
            ruvector_git_sha: None,
        }
    }
}

impl Default for SystemProbe {
    fn default() -> Self {
        SystemProbe::new()
    }
}

/// Surface for callers that want to treat SystemProbe as an EnvProbe directly.
/// Note: implementing EnvProbe here would leave ruvector_git_sha permanently
/// None. Composition via EnvProbeAdapter is the supported path; this impl is
/// kept for diagnostic and testing use only.
impl crate::ports::EnvProbe for SystemProbe {
    fn probe(&self) -> Result<EnvSnapshot, ProbeError> {
        Ok(self.snapshot_partial())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_probe_detect_simd_returns_boolean_without_panic() {
        let probe = SystemProbe::new();
        let simd = probe.detect_simd();
        // No assertion on the value — host-dependent — but it must not panic.
        let _ = simd;
    }

    #[test]
    fn system_probe_llm_unreachable_port_returns_false() {
        // Use a port in the ephemeral range that is extremely unlikely to be
        // open: 9 is discard; 65535 rarely bound. 51999 chosen arbitrarily.
        let probe = SystemProbe::new().with_llm_endpoint("127.0.0.1:51999");
        let live = probe.probe_llm();
        assert!(!live, "expected LLM probe to return false for unreachable port");
    }

    #[test]
    fn system_probe_llm_invalid_endpoint_returns_false() {
        let probe = SystemProbe::new().with_llm_endpoint("not-a-valid-endpoint");
        assert!(!probe.probe_llm(), "invalid endpoint must return false, not panic");
    }

    #[test]
    fn system_probe_snapshot_partial_has_no_vendor_sha() {
        let probe = SystemProbe::new();
        let snap = probe.snapshot_partial();
        assert_eq!(snap.ruvector_git_sha, None);
        // simd and llm fields are bools; just confirm they are present.
        let _ = snap.simd_available;
        let _ = snap.llm_available;
    }

    #[test]
    fn system_probe_os_and_arch_are_nonempty() {
        let probe = SystemProbe::new();
        assert!(!probe.os().is_empty(), "OS string must not be empty");
        assert!(!probe.arch().is_empty(), "ARCH string must not be empty");
    }

    #[test]
    fn system_probe_env_probe_impl_returns_ok_snapshot() {
        let probe = SystemProbe::new();
        let snap = crate::ports::EnvProbe::probe(&probe).expect("probe must not error");
        assert_eq!(snap.ruvector_git_sha, None);
    }
}
