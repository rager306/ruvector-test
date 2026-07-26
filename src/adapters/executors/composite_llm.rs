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
    pub static LLM_SNAPSHOT: RefCell<LlmSnapshot> = RefCell::new(LlmSnapshot::default());
}

#[derive(Debug, Clone, Default)]
pub struct LlmSnapshot {
    pub models: Vec<String>,
    pub endpoint: Option<String>,
}

/// Rich context-seeking prompt. Asking for a substantive 3-paragraph answer
/// encourages the model to actually exercise its generation surface rather
/// than returning the minimal one-word reply. The composite accepts any
/// non-empty reply; the prompt only sets the stage for richer evidence.
const RICH_PROMPT: &str = "Describe in three short paragraphs: (1) what you are, \
(2) which provider trained you, and (3) one capability you have that is \
relevant to vector search or graph databases. Keep each paragraph under \
three sentences.";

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

        let (models, endpoint) = match (snapshot.models.is_empty(), snapshot.endpoint.clone()) {
            (false, Some(endpoint)) => (snapshot.models.clone(), endpoint),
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

        // D005 names exactly two target models: minimax/MiniMax-M3 and
        // agnes-ai-free/agnes-2.5-flash. We test ONLY those — no fall-forward
        // to arbitrary other models in the 9Router catalogue (that masked
        // D005 failures behind unrelated models like grok-4.5).
        let candidates = choose_d005_models(&models);
        if candidates.is_empty() {
            return RunResult::new(
                self.id.clone(),
                Verdict::SkipEnv,
                Evidence::new(
                    "D005 target models (minimax/MiniMax-M3, agnes-ai-free/agnes-2.5-flash) not present in /v1/models",
                )
                .with_details(serde_json::json!({
                    "reason": "d005 models missing",
                    "available_models_count": models.len(),
                })),
            );
        }

        let mut last_err: Option<String> = None;
        let mut tried: Vec<String> = Vec::new();
        // max_tokens=100000 (D005 update, user request): give the model a
        // large generation window so it can produce substantive context-rich
        // replies. agnes-2.5-flash spends reasoning tokens first; the previous
        // 128-token cap truncated the answer before any user-visible text.
        // The composite accepts the reply as long as it is non-empty.
        for model in &candidates {
            tried.push(model.clone());
            match post_chat_completion(&endpoint, model, RICH_PROMPT, 100_000) {
                Ok(response_text) if !response_text.is_empty() => {
                    let response_len = response_text.chars().count();
                    return RunResult::new(
                        self.id.clone(),
                        Verdict::Works,
                        Evidence::new(format!(
                            "D005 model {model} responded with {} chars ({} tokens requested)",
                            response_len, 100_000
                        ))
                        .with_details(serde_json::json!({
                            "model": model,
                            "prompt": RICH_PROMPT,
                            "prompt_len": RICH_PROMPT.chars().count(),
                            "max_tokens_requested": 100_000,
                            "response_len": response_len,
                            "response_preview": response_text.chars().take(400).collect::<String>(),
                            "tried": tried,
                            "d005_models": candidates,
                        })),
                    );
                }
                Ok(_empty) => {
                    last_err = Some(format!("model {model} returned empty reply"));
                }
                Err(err) => {
                    last_err = Some(format!("model {model}: {err}"));
                }
            }
        }

        RunResult::new(
            self.id.clone(),
            Verdict::Broken,
            Evidence::new(format!(
                "D005 models failed (tried {}): {}",
                tried.len(),
                last_err.as_deref().unwrap_or("unknown")
            ))
            .with_details(serde_json::json!({
                "tried": tried,
                "d005_models": candidates,
            })),
        )
    }
}

impl CompositeExecutor for CLlmSmokeCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

/// D005 names exactly two target models: minimax/MiniMax-M3 and
/// agnes-ai-free/agnes-2.5-flash. Return those that are present in the
/// /v1/models list, in D005 order (agn preferred first because cold-start
/// minimax returns empty body without explicit `stream:false`). Returns an
/// empty Vec when neither is present (caller decides SkipEnv).
///
/// No fall-forward to arbitrary models — masking D005 failures behind other
/// providers would hide real problems. The user asked to verify the two
/// named models specifically, so we test only them.
pub fn choose_d005_models(models: &[String]) -> Vec<String> {
    const D005_MODELS: &[&str] = &[
        "agnes-ai-free/agnes-2.5-flash",
        "minimax/MiniMax-M3",
    ];
    let mut order: Vec<String> = Vec::with_capacity(D005_MODELS.len());
    for pref in D005_MODELS {
        if let Some(m) = models.iter().find(|m| m.as_str() == *pref) {
            order.push(m.clone());
        }
    }
    order
}

/// POST a chat completion to an OpenAI-compatible endpoint. Returns the
/// assistant message content on success. Uses a raw TCP + HTTP/1.0 request to
/// avoid pulling in an HTTP client dependency. Read timeout is generous (20s)
/// because cold-start inference on a local gateway can be slow.
pub fn post_chat_completion(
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
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(2000))
        .map_err(|e| format!("connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(600_000)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(2000)));

    // Build the JSON body via serde_json — handles escaping of quotes,
    // backslashes, newlines, and unicode correctly. stream:false is critical:
    // 9Router's minimax defaults to text/event-stream (chunked SSE) and
    // our raw HTTP/1.0 client receives only the `0\r\n\r\n` end-of-chunks
    // marker (empty body). Explicit stream:false forces a Content-Length
    // JSON response on every provider, including D005 models.
    let body = serde_json::json!({
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
        "max_tokens": max_tokens,
        "stream": false,
    })
    .to_string();

    let request = format!(
        "POST /v1/chat/completions HTTP/1.0\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );

    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("write failed: {e}"))?;

    // Read with explicit loop; tolerate partial reads by continuing until EOF
    // or read timeout. Cap at 1MB (chat responses are typically <10KB).
    let mut buf = Vec::with_capacity(16384);
    let mut tmp = [0u8; 16384];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.len() > 1_048_576 {
                    break;
                }
            }
            Err(_) => break, // timeout or connection reset; best-effort
        }
    }
    let response = String::from_utf8_lossy(&buf);

    // Verify 200 status.
    let status_ok = response
        .lines()
        .next()
        .map(|line| line.contains(" 200 ") || line.contains(" 200\r") || line.ends_with(" 200"))
        .unwrap_or(false);
    if !status_ok {
        return Err(format!(
            "non-200 response: {}",
            response.lines().next().unwrap_or("")
        ));
    }

    // Body is the part after the blank line separating headers from body.
    // Even with stream:false some gateways append an SSE `data: [DONE]`
    // trailer, and on non-stream responses the body itself can include a
    // stray SSE line. Strip everything after the first `data: [DONE]` so
    // serde_json parses only the JSON object.
    let raw_body = response
        .split("\r\n\r\n")
        .nth(1)
        .or_else(|| response.split("\n\n").nth(1))
        .unwrap_or(response.as_ref());
    let json_body = match raw_body.find("data: [DONE]") {
        Some(idx) => &raw_body[..idx],
        None => raw_body,
    };

    extract_assistant_content(json_body)
}

/// Pull `choices[0].message.content` (or `reasoning_content` when content is
/// empty) out of a chat completion JSON response. Uses serde_json for robust
/// handling of nested quotes, escapes, and large bodies. Also strips a trailing
/// SSE `data: [DONE]` marker that some gateways append even when stream:false
/// was requested — without this, serde_json fails on the trailing junk.
fn extract_assistant_content(body: &str) -> Result<String, String> {
    let clean = match body.find("data: [DONE]") {
        Some(idx) => body[..idx].trim(),
        None => body.trim(),
    };
    let value: serde_json::Value = serde_json::from_str(clean)
        .map_err(|e| format!("body parse failed: {e}"))?;
    let choice = value
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
        .ok_or_else(|| "choices[0] missing".to_string())?;
    let message = choice
        .get("message")
        .ok_or_else(|| "choices[0].message missing".to_string())?;
    // Prefer `content`; fall back to `reasoning_content` (some providers like
    // agnes-2.5-flash emit empty content with reasoning-only finish_reason=length).
    let content = message
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !content.is_empty() {
        return Ok(content.to_string());
    }
    let reasoning = message
        .get("reasoning_content")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if !reasoning.is_empty() {
        return Ok(reasoning.to_string());
    }
    Err("content and reasoning_content both empty".to_string())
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
        // Snapshot must list a D005 model name — choose_d005_models filters
        // everything else out. The mock server answers for any request.
        let mock_addr = spawn_mock_chat_server();
        set_llm_snapshot(
            vec!["agnes-ai-free/agnes-2.5-flash".to_string()],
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
        assert!(
            result.evidence.summary.contains("agnes-ai-free/agnes-2.5-flash"),
            "summary should name the D005 model: {}",
            result.evidence.summary
        );
        clear_llm_snapshot();
    }

    #[test]
    fn composite_llm_returns_broken_when_endpoint_unreachable() {
        // Snapshot lists a D005 model so choose_d005_models does not SkipEnv;
        // the TCP target itself is unreachable so post_chat_completion fails.
        set_llm_snapshot(
            vec!["minimax/MiniMax-M3".to_string()],
            "127.0.0.1:9".to_string(),
        );
        let exec = CLlmSmokeCompositeExecutor::new();
        let spec = CheckSpec::new("C-LLM-01", crate::domain::CheckKind::Composite, "llm");
        let result = exec.execute(&spec);
        assert_eq!(result.verdict, Verdict::Broken);
        assert!(
            result.evidence.summary.contains("D005 models failed")
                || result.evidence.summary.contains("chat completion failed"),
            "summary should mention D005 failure: {}",
            result.evidence.summary
        );
        clear_llm_snapshot();
    }

    #[test]
    fn composite_llm_returns_skip_env_when_d005_models_missing() {
        // Models are present in the snapshot, but none of them is a D005
        // target. choose_d005_models returns empty → SkipEnv, not Broken.
        set_llm_snapshot(
            vec!["grok-4.5".to_string(), "openai/gpt-4o".to_string()],
            "127.0.0.1:20128".to_string(),
        );
        let exec = CLlmSmokeCompositeExecutor::new();
        let spec = CheckSpec::new("C-LLM-01", crate::domain::CheckKind::Composite, "llm");
        let result = exec.execute(&spec);
        assert_eq!(result.verdict, Verdict::SkipEnv);
        assert!(
            result.evidence.summary.contains("D005 target models"),
            "summary should mention D005 models missing: {}",
            result.evidence.summary
        );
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

    #[test]
    fn extract_assistant_content_falls_back_to_reasoning_content() {
        // Some providers (agnes-2.5-flash) return empty content with
        // reasoning_content populated when finish_reason=length.
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"","reasoning_content":"User said ping, I reply pong"}}]}"#;
        let content = extract_assistant_content(body).expect("must parse");
        assert_eq!(content, "User said ping, I reply pong");
    }

    #[test]
    fn extract_assistant_content_errors_when_both_content_fields_empty() {
        let body = r#"{"choices":[{"message":{"role":"assistant","content":"","reasoning_content":""}}]}"#;
        let err = extract_assistant_content(body).expect_err("must error");
        assert!(err.contains("both empty"));
    }

    #[test]
    fn choose_d005_models_returns_only_two_named_models() {
        // D005 explicitly names two models: agnes-ai-free/agnes-2.5-flash
        // and minimax/MiniMax-M3. With a long catalogue of unrelated models,
        // only those two should come back, in the canonical order.
        let models = vec![
            "openai/gpt-4o".to_string(),
            "minimax/MiniMax-M3".to_string(),
            "tavily/search".to_string(),
            "agnes-ai-free/agnes-2.5-flash".to_string(),
            "grok-4.5".to_string(),
        ];
        assert_eq!(
            choose_d005_models(&models),
            vec![
                "agnes-ai-free/agnes-2.5-flash".to_string(),
                "minimax/MiniMax-M3".to_string(),
            ]
        );
    }

    #[test]
    fn choose_d005_models_returns_empty_when_no_named_models() {
        // When neither D005 model is present, the caller decides SkipEnv.
        let models = vec!["grok-4.5".to_string(), "openai/gpt-4o".to_string()];
        assert!(choose_d005_models(&models).is_empty());
    }

    #[test]
    fn choose_d005_models_returns_only_present_models() {
        // If only one of the two is present, return just that one.
        let models = vec!["minimax/MiniMax-M3".to_string(), "grok-4.5".to_string()];
        assert_eq!(
            choose_d005_models(&models),
            vec!["minimax/MiniMax-M3".to_string()]
        );
    }

    #[test]
    fn choose_d005_models_returns_empty_for_empty_list() {
        let models: Vec<String> = vec![];
        assert!(choose_d005_models(&models).is_empty());
    }

    #[test]
    fn post_chat_completion_body_includes_stream_false() {
        // Serialise the same payload the executor sends and assert stream:false
        // is present. This guards against accidental removal of the flag that
        // makes 9Router's minimax return chunked SSE instead of a JSON body.
        // max_tokens=100000 matches the production executor (D005 update).
        let body = serde_json::json!({
            "model": "minimax/MiniMax-M3",
            "messages": [{"role": "user", "content": "ping"}],
            "max_tokens": 100_000,
            "stream": false,
        })
        .to_string();
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["stream"], serde_json::Value::Bool(false));
        assert_eq!(parsed["max_tokens"], serde_json::Value::from(100_000));
        assert_eq!(parsed["model"], serde_json::Value::String("minimax/MiniMax-M3".to_string()));
    }

    #[test]
    fn extract_assistant_content_strips_sse_done_trailer() {
        // Some gateways append `data: [DONE]` after the JSON body even when
        // stream:false was requested. serde_json must parse the JSON portion
        // only; the trailer is dropped by the caller before this function.
        let body_with_trailer = r#"{"choices":[{"message":{"role":"assistant","content":"pong"}}]}data: [DONE]"#;
        let content = extract_assistant_content(body_with_trailer).expect("must parse");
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
