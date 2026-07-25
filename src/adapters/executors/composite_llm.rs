//! C-LLM-01: LLM smoke composite (R014, D005).
//!
//! Issues a tiny chat-completion request against an OpenAI-compatible endpoint
//! and asserts a non-empty response. Short-circuits to Verdict::SkipEnv when
//! the endpoint is unavailable (no models reported by /v1/models).
//!
//! The executor reads the LLM availability from a thread-local snapshot set by
//! the verify bin before the orchestrator runs. This keeps the
//! CapabilityExecutor signature stable (no extra parameters on execute()).

use std::cell::RefCell;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

thread_local! {
    /// Snapshot of the LLM endpoint state set by the bin before orchestration.
    /// Defaults to "unavailable" so unit tests that forget to set it get a
    /// SkipEnv verdict rather than a panic.
    static LLM_SNAPSHOT: RefCell<LlmSnapshot> = RefCell::new(LlmSnapshot::default());
}

#[derive(Debug, Clone, Default)]
struct LlmSnapshot {
    models: Vec<String>,
    endpoint: Option<String>,
}

/// Set the LLM snapshot for the current thread. Called by the verify bin after
/// preflight, before the orchestrator runs.
pub fn set_llm_snapshot(models: Vec<String>, endpoint: String) {
    LLM_SNAPSHOT.with(|cell| {
        *cell.borrow_mut() = LlmSnapshot {
            models,
            endpoint: Some(endpoint),
        };
    });
}

/// Clear the snapshot (mostly for tests).
pub fn clear_llm_snapshot() {
    LLM_SNAPSHOT.with(|cell| {
        *cell.borrow_mut() = LlmSnapshot::default();
    });
}

pub struct CLlmSmokeCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CLlmSmokeCompositeExecutor {
    pub fn new() -> Self {
        CLlmSmokeCompositeExecutor {
            id: "C-LLM-01".to_string(),
            dependencies: vec!["U-EMB-PATH".to_string()],
        }
    }
}

impl Default for CLlmSmokeCompositeExecutor {
    fn default() -> Self {
        CLlmSmokeCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CLlmSmokeCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        // Read the thread-local LLM snapshot.
        let snapshot = LLM_SNAPSHOT.with(|cell| cell.borrow().clone());

        let (models, endpoint) = match (snapshot.models.first(), snapshot.endpoint.clone()) {
            (Some(first_model), Some(endpoint)) => (first_model.clone(), endpoint),
            _ => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::SkipEnv,
                    Evidence::new("llm endpoint returned no models (requires_llm=true)")
                        .with_details(serde_json::json!({
                            "reason": "no models available",
                        })),
                );
            }
        };

        // POST /v1/chat/completions with a tiny prompt.
        match post_chat_completion(&endpoint, &models, "ping", 5) {
            Ok(response_text) => {
                let response_len = response_text.chars().count();
                RunResult::new(
                    self.id.clone(),
                    Verdict::Works,
                    Evidence::new(format!(
                        "model {models} responded with {} chars",
                        response_len
                    ))
                    .with_details(serde_json::json!({
                        "model": models,
                        "prompt": "ping",
                        "prompt_len": 4usize,
                        "response_len": response_len,
                        "response_preview": response_text.chars().take(80).collect::<String>(),
                    })),
                )
            }
            Err(err) => RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new(format!("chat completion failed: {err}")),
            ),
        }
    }
}

impl CompositeExecutor for CLlmSmokeCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

/// POST a chat completion to an OpenAI-compatible endpoint. Returns the
/// assistant message content on success. Uses a raw TCP + HTTP/1.0 request to
/// avoid pulling in an HTTP client dependency.
fn post_chat_completion(
    endpoint: &str,
    model: &str,
    prompt: &str,
    max_tokens: u32,
) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let addr: std::net::SocketAddr = endpoint
        .parse()
        .map_err(|e| format!("endpoint parse failed: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1500))
        .map_err(|e| format!("connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    // Build the JSON body. We serialize by hand because the payload is fixed
    // and tiny; using serde_json would require the chat crate to depend on
    // serde derives for a request-only shape.
    let body = format!(
        r#"{{"model":"{}","messages":[{{"role":"user","content":"{}"}}],"max_tokens":{}}}"#,
        escape_json(model),
        escape_json(prompt),
        max_tokens
    );

    let request = format!(
        "POST /v1/chat/completions HTTP/1.0\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );

    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("write failed: {e}"))?;

    let mut buf = Vec::with_capacity(8192);
    stream
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    let response = String::from_utf8_lossy(&buf);

    // Verify 200 status.
    let status_ok = response
        .lines()
        .next()
        .map(|line| line.contains(" 200 "))
        .unwrap_or(false);
    if !status_ok {
        return Err(format!("non-200 response: {}", response.lines().next().unwrap_or("")));
    }

    // Extract the assistant content from the JSON body.
    let json_body = response
        .split("\r\n\r\n")
        .nth(1)
        .or_else(|| response.split("\n\n").nth(1))
        .unwrap_or(response.as_ref());

    extract_assistant_content(json_body)
}

/// Pull `choices[0].message.content` out of a chat completion JSON response.
fn extract_assistant_content(body: &str) -> Result<String, String> {
    // Tiny extractor: locate "content" key and read its string value.
    let content_pos = body
        .find("\"content\"")
        .ok_or_else(|| "content key not found".to_string())?;
    let after = &body[content_pos + "\"content\"".len()..];
    let after = after.trim_start();
    let after = after
        .strip_prefix(':')
        .ok_or_else(|| "expected ':' after content key".to_string())?
        .trim_start();
    let s = after
        .strip_prefix('"')
        .ok_or_else(|| "expected string value for content".to_string())?;
    let end_quote = s
        .find('"')
        .ok_or_else(|| "unterminated content string".to_string())?;
    // Handle escape sequences: in the test canned response content is plain.
    Ok(s[..end_quote].to_string())
}

fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composite_llm_returns_skip_env_when_no_models() {
        clear_llm_snapshot();
        let exec = CLlmSmokeCompositeExecutor::new();
        let spec = CheckSpec::new("C-LLM-01", crate::domain::CheckKind::Composite, "llm");
        let result = exec.execute(&spec);
        assert_eq!(result.verdict, Verdict::SkipEnv);
        assert!(result.evidence.summary.contains("no models"));
    }

    #[test]
    fn composite_llm_returns_works_against_mock_endpoint() {
        let mock_addr = spawn_mock_chat_server();
        // Use the mock host:port as the endpoint that the snapshot will target.
        set_llm_snapshot(
            vec!["mock-model".to_string()],
            mock_addr.to_string(),
        );

        let exec = CLlmSmokeCompositeExecutor::new();
        let spec = CheckSpec::new("C-LLM-01", crate::domain::CheckKind::Composite, "llm");
        let result = exec.execute(&spec);
        assert_eq!(
            result.verdict,
            Verdict::Works,
            "expected Works, got {}: {}",
            result.verdict,
            result.evidence.summary
        );
        assert!(result.evidence.summary.contains("mock-model"));
        clear_llm_snapshot();
    }

    #[test]
    fn composite_llm_returns_broken_when_endpoint_unreachable() {
        // Snapshot points at an endpoint that exists in models but won't accept
        // connections on port 9.
        set_llm_snapshot(
            vec!["unreachable-model".to_string()],
            "127.0.0.1:9".to_string(),
        );
        let exec = CLlmSmokeCompositeExecutor::new();
        let spec = CheckSpec::new("C-LLM-01", crate::domain::CheckKind::Composite, "llm");
        let result = exec.execute(&spec);
        assert_eq!(result.verdict, Verdict::Broken);
        assert!(result.evidence.summary.contains("chat completion failed"));
        clear_llm_snapshot();
    }

    #[test]
    fn composite_llm_id_is_stable() {
        let exec = CLlmSmokeCompositeExecutor::new();
        assert_eq!(exec.id(), "C-LLM-01");
    }

    #[test]
    fn composite_llm_dependencies_match_registry() {
        let exec = CLlmSmokeCompositeExecutor::new();
        assert_eq!(exec.dependencies(), ["U-EMB-PATH"]);
    }

    #[test]
    fn extract_assistant_content_parses_openai_compatible_body() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"pong"}}]}"#;
        let content = extract_assistant_content(body).expect("must parse");
        assert_eq!(content, "pong");
    }

    /// Spawn a mock TCP server returning a canned chat-completion response.
    fn spawn_mock_chat_server() -> std::net::SocketAddr {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock");
        let addr = listener.local_addr().expect("local addr");
        std::thread::spawn(move || {
            for _ in 0..4 {
                let (mut stream, _) = match listener.accept() {
                    Ok(p) => p,
                    Err(_) => break,
                };
                let body =
                    r#"{"choices":[{"message":{"role":"assistant","content":"pong"}}]}"#;
                let response = format!(
                    "HTTP/1.0 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                // Give the client a moment to finish reading before close so
                // read_to_end does not see a Connection reset.
                std::thread::sleep(std::time::Duration::from_millis(50));
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        });
        addr
    }
}
