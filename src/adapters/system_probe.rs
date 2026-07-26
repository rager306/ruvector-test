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

    /// Probe the LLM endpoint by issuing an actual `GET /v1/models` HTTP/1.0
    /// request over a raw TCP connection. Returns Some(model_ids) when the
    /// endpoint responds with a 200 and a parseable JSON body containing a
    /// top-level `data` array; None on any failure (connection refused,
    /// timeout, non-200, parse error). Stronger signal than probe_llm() because
    /// it verifies the API is actually serving, not just listening.
    ///
    /// We deliberately avoid pulling in an HTTP client crate: the request is a
    /// fixed tiny string. Connect has a 500ms cap (treat slow TCP as down);
    /// read gets a separate 5s budget because real /v1/models responses can be
    /// ~100KB (9Router returns 327 models = ~107KB).
    pub fn probe_llm_api(&self) -> Option<Vec<String>> {
        let addr: SocketAddr = self.llm_endpoint.parse().ok()?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500)).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(5000)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

        let request = b"GET /v1/models HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        use std::io::Write;
        if stream.write_all(request).is_err() {
            return None;
        }

        // Read header+body; tolerate partial read by continuing until EOF or timeout.
        let mut buf = Vec::with_capacity(131072);
        use std::io::Read;
        let mut tmp = [0u8; 16384];
        loop {
            match stream.read(&mut tmp) {
                Ok(0) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    // Bodies >256KB are unexpected for /v1/models; bail out.
                    if buf.len() > 1_048_576 {
                        break;
                    }
                }
                Err(_) => break, // timeout or connection reset; best-effort
            }
        }
        let raw = String::from_utf8_lossy(&buf);

        // Status line must start with HTTP/1. 200.
        let status_ok = raw
            .lines()
            .next()
            .map(|line| line.contains(" 200 ") || line.contains(" 200\r") || line.ends_with(" 200"))
            .unwrap_or(false);
        if !status_ok {
            return None;
        }

        // Body is the part after the blank line separating headers from body.
        let json_body = raw
            .split("\r\n\r\n")
            .nth(1)
            .or_else(|| raw.split("\n\n").nth(1))
            .unwrap_or(raw.as_ref());

        extract_models_from_response(json_body)
    }

    /// Build an EnvSnapshot from system signals. Does NOT include vendor sha —
    /// that is filled by the EnvProbeAdapter composing this probe with
    /// VendorReleaseProbe.
    pub fn snapshot_partial(&self) -> EnvSnapshot {
        let llm_models = self.probe_llm_api().unwrap_or_default();
        let llm_api_available = !llm_models.is_empty();
        EnvSnapshot {
            simd_available: self.detect_simd(),
            llm_available: self.probe_llm(),
            llm_api_available,
            llm_models,
            llm_endpoint: Some(format!("http://{}/v1", self.llm_endpoint)),
            ruvector_git_sha: None,
        }
    }
}

/// Parse the OpenAI-compatible `{ "data": [{ "id": "..." }, ...] }` shape
/// from a /v1/models JSON body. Returns Some(ids) when at least one id was
/// extracted; None otherwise.
///
/// Uses serde_json to handle nested brackets, escaped quotes, and 100KB+
/// bodies robustly. The previous ad-hoc `find('[')`/`rfind(']')` approach
/// broke on bodies whose model objects contain `"[]"` inside capability
/// fields (9Router does this), corrupting the slice and yielding zero ids.
fn extract_models_from_response(body: &str) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let arr = value.get("data")?.as_array()?;
    let mut ids = Vec::with_capacity(arr.len());
    for entry in arr {
        if let Some(id) = entry.get("id").and_then(|v| v.as_str()) {
            ids.push(id.to_string());
        }
    }
    if ids.is_empty() {
        None
    } else {
        Some(ids)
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

    #[test]
    fn extract_models_parses_openai_compatible_data_array() {
        let body = r#"{"object":"list","data":[{"id":"minimax/MiniMax-M3","object":"model"},{"id":"agnes-ai-free/agnes-2.5-flash","object":"model"}]}"#;
        let models = extract_models_from_response(body).expect("must parse");
        assert_eq!(
            models,
            vec!["minimax/MiniMax-M3", "agnes-ai-free/agnes-2.5-flash"]
        );
    }

    #[test]
    fn extract_models_returns_none_for_missing_data_key() {
        let body = r#"{"object":"list"}"#;
        assert!(extract_models_from_response(body).is_none());
    }

    #[test]
    fn extract_models_returns_none_for_empty_data_array() {
        let body = r#"{"data":[]}"#;
        assert!(extract_models_from_response(body).is_none());
    }

    #[test]
    fn probe_llm_api_returns_models_from_mock_endpoint() {
        // Mock an OpenAI-compatible /v1/models endpoint on a random localhost
        // port. Returns the bound address (as host:port) so the probe can
        // target it.
        let mock_addr = spawn_mock_models_server();

        let probe = SystemProbe::new().with_llm_endpoint(mock_addr.to_string());
        let models = probe.probe_llm_api().expect("mock endpoint must respond");
        assert_eq!(models, vec!["mock-model-a", "mock-model-b"]);
    }

    #[test]
    fn probe_llm_api_returns_none_for_unreachable_port() {
        let probe = SystemProbe::new().with_llm_endpoint("127.0.0.1:9");
        assert!(probe.probe_llm_api().is_none());
    }

    /// Spawn a tiny mock TCP server that responds to any request with a canned
    /// OpenAI-compatible /v1/models body. Returns the bound address as
    /// host:port so the test can target it.
    fn spawn_mock_models_server() -> std::net::SocketAddr {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            // Serve a handful of requests then exit.
            for _ in 0..4 {
                let (mut stream, _) = match listener.accept() {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let body = r#"{"data":[{"id":"mock-model-a"},{"id":"mock-model-b"}]}"#;
                let response = format!(
                    "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            }
        });
        addr
    }
}
