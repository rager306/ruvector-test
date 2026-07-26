//! C-LLM-RAG-01: functional RAG composite (R014, R012).
//!
//! Closed-loop retrieval-augmented generation. The LLM answer must depend on
//! what the BM25 hybrid retrieval surfaces — if retrieval is broken or the
//! context is missing, the LLM cannot answer. Two LLM turns prove the loop:
//!
//! 1. Baseline turn (no context): the LLM is asked a question about a
//!    fictional version string. It cannot know the answer from training, so
//!    the response must NOT contain the unique fact.
//! 2. RAG turn (with retrieved context): the same question plus the retrieved
//!    document as context. The response MUST contain the unique fact.
//!
//! The contrast proves retrieval and LLM synthesis compose correctly.

use ruvector_core::embeddings::HashEmbedding;
use ruvector_core::EmbeddingProvider;
use ruvector_hybrid::{Bm25Index, Document, HybridSearch, RrfHybridIndex, SparseSearch};
#[allow(unused_imports)]
use ruvector_hybrid::SparseSearch as _;

use crate::adapters::executors::composite::CompositeExecutor;
use crate::adapters::executors::composite_llm::{
    choose_d005_models, post_chat_completion, LLM_SNAPSHOT,
};
use crate::domain::result::RunResult;
use crate::domain::verdict::Verdict;
use crate::domain::{CheckSpec, Evidence};
use crate::ports::CapabilityExecutor;

/// Unique factual marker embedded in the knowledge base. The LLM cannot know
/// this string from training (it is synthetic), so the only path to producing
/// it in the answer is via the retrieved context.
const UNIQUE_FACT: &str = "7.2.1-manticore";

/// Knowledge base. Three documents, each with a distinct fact. Only doc 0
/// contains the unique fact we test for. BM25 retrieval on the question
/// "what is the harness version?" must surface doc 0.
const KB_DOCS: &[&str] = &[
    // doc 0 — contains the unique fact.
    "The ruVector verification harness version string is 7.2.1-manticore.",
    // doc 1 — distractor on a different parameter.
    "The VectorDB ef_search parameter defaults to 64 candidates per query.",
    // doc 2 — distractor on Cypher.
    "The Cypher parser supports MATCH, WHERE, RETURN and LIMIT clauses.",
];

const BASELINE_QUESTION: &str = "What is the ruVector verification harness version?";

pub struct CLlmRagCompositeExecutor {
    id: String,
    dependencies: Vec<String>,
}

impl CLlmRagCompositeExecutor {
    pub fn new() -> Self {
        CLlmRagCompositeExecutor {
            id: "C-LLM-RAG-01".to_string(),
            dependencies: vec![
                "U-EMB-PATH".to_string(),
                "U-HYB-10".to_string(),
                "C-LLM-01".to_string(),
            ],
        }
    }
}

impl Default for CLlmRagCompositeExecutor {
    fn default() -> Self {
        CLlmRagCompositeExecutor::new()
    }
}

impl CapabilityExecutor for CLlmRagCompositeExecutor {
    fn id(&self) -> &str {
        &self.id
    }

    fn execute(&self, _spec: &CheckSpec) -> RunResult {
        let snapshot = LLM_SNAPSHOT.with(|cell| cell.borrow().clone());
        let candidates = choose_d005_models(&snapshot.models);
        let endpoint = match (candidates.is_empty(), snapshot.endpoint.clone()) {
            (false, Some(ep)) => ep,
            _ => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::SkipEnv,
                    Evidence::new(
                        "D005 target models not present; closed-loop RAG cannot run",
                    )
                    .with_details(serde_json::json!({
                        "reason": "d005 models missing",
                        "available_models_count": snapshot.models.len(),
                    })),
                );
            }
        }
        .clone();

        // (1) Build knowledge base + retrieval index. HashEmbedding is a
        // placeholder (not semantic), but BM25 token overlap alone is enough
        // to surface doc 0 for the version question because the question
        // contains the distinctive tokens "ruVector", "verification",
        // "harness", "version".
        let embedder = HashEmbedding::new(16);
        let docs: Vec<Document> = KB_DOCS
            .iter()
            .enumerate()
            .map(|(i, text)| Document {
                id: i,
                tokens: tokenize(text),
                vector: embedder.embed(text).unwrap_or_default(),
            })
            .collect();
        let _bm25 = Bm25Index::build(&docs);
        let rrf = RrfHybridIndex::build(&docs);

        let q_tokens: Vec<String> = tokenize(BASELINE_QUESTION);
        let q_tokens_ref: Vec<&str> = q_tokens.iter().map(|s| s.as_str()).collect();
        let q_vec = embedder.embed(BASELINE_QUESTION).unwrap_or_default();
        let hybrid = rrf.search(&q_tokens_ref, &q_vec, 3);
        if hybrid.is_empty() {
            return RunResult::new(
                self.id.clone(),
                Verdict::Broken,
                Evidence::new("hybrid retrieval returned zero documents"),
            );
        }
        let top_doc_id = hybrid[0].id;
        let retrieved_text = KB_DOCS[top_doc_id];
        let retrieved_correct_doc = retrieved_text.contains(UNIQUE_FACT);

        // (2) Baseline LLM turn: question only, no context. The model cannot
        // know the synthetic version — assert the response does NOT contain
        // the unique fact. This rules out hallucination / training-data leaks.
        let baseline_prompt = format!(
            "Answer the question in one short sentence. If you do not know, say 'unknown'.\n\n\
             Question: {BASELINE_QUESTION}"
        );
        let baseline_answer = match first_successful_reply(
            &endpoint,
            &candidates,
            &baseline_prompt,
        ) {
            Some(s) => s,
            None => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::SkipEnv,
                    Evidence::new("baseline LLM turn failed; endpoint unreachable"),
                );
            }
        };
        let baseline_has_fact = baseline_answer.to_lowercase().contains(UNIQUE_FACT);

        // (3) RAG LLM turn: question + retrieved context. The model SHOULD
        // produce the unique fact, but only if retrieval returned the right
        // document.
        let rag_prompt = format!(
            "Use ONLY the context below to answer the question in one short sentence.\n\n\
             Context:\n{retrieved_text}\n\n\
             Question: {BASELINE_QUESTION}"
        );
        let rag_answer = match first_successful_reply(&endpoint, &candidates, &rag_prompt) {
            Some(s) => s,
            None => {
                return RunResult::new(
                    self.id.clone(),
                    Verdict::Broken,
                    Evidence::new("RAG LLM turn failed after baseline succeeded"),
                );
            }
        };
        let rag_has_fact = rag_answer.to_lowercase().contains(UNIQUE_FACT);

        // (4) Verdict matrix.
        //   baseline_has_fact=false, rag_has_fact=true, retrieved_correct_doc=true -> Works
        //   baseline_has_fact=true                                                  -> Bugs (training leak — invalid test)
        //   rag_has_fact=false                                                      -> Bugs (LLM did not extract from context)
        //   retrieved_correct_doc=false                                             -> Bugs (retrieval missed the doc)
        let verdict = match (retrieved_correct_doc, baseline_has_fact, rag_has_fact) {
            (true, false, true) => Verdict::Works,
            (_, true, _) => Verdict::Bugs, // invalid test: fact leaked in baseline
            (_, _, false) => Verdict::Bugs,
            (false, _, _) => Verdict::Broken,
        };

        RunResult::new(
            self.id.clone(),
            verdict,
            Evidence::new(format!(
                "closed-loop RAG: retrieved_doc={top_doc_id} correct={retrieved_correct_doc}; \
                 baseline_has_fact={baseline_has_fact} (must be false); \
                 rag_has_fact={rag_has_fact} (must be true)"
            ))
            .with_details(serde_json::json!({
                "kb_size": KB_DOCS.len(),
                "top_doc_id": top_doc_id,
                "retrieved_correct_doc": retrieved_correct_doc,
                "unique_fact": UNIQUE_FACT,
                "baseline_prompt": baseline_prompt,
                "baseline_answer": baseline_answer,
                "baseline_has_fact": baseline_has_fact,
                "rag_prompt": rag_prompt,
                "rag_answer": rag_answer,
                "rag_has_fact": rag_has_fact,
                "candidates_tried": candidates,
            })),
        )
    }
}

impl CompositeExecutor for CLlmRagCompositeExecutor {
    fn dependencies(&self) -> &[String] {
        &self.dependencies
    }
}

/// Try each candidate model in order; return the first non-empty reply.
fn first_successful_reply(endpoint: &str, candidates: &[String], prompt: &str) -> Option<String> {
    for model in candidates {
        if let Ok(s) = post_chat_completion(endpoint, model, prompt, 400) {
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

/// Tiny whitespace tokenizer that lowercases — matches the convention used by
/// the legacy hybrid tests in `src/adapters/executors/hybrid.rs`.
fn tokenize(s: &str) -> Vec<String> {
    s.split_whitespace().map(|w| w.to_lowercase()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rag_kb_doc_zero_carries_unique_fact() {
        // Sanity: doc 0 in the KB must contain the unique fact — this is the
        // contract the LLM must satisfy in the RAG turn.
        assert!(KB_DOCS[0].contains(UNIQUE_FACT));
        // Sanity: no other doc carries it.
        for (i, d) in KB_DOCS.iter().enumerate() {
            if i != 0 {
                assert!(!d.contains(UNIQUE_FACT), "doc {i} unexpectedly has the fact");
            }
        }
    }

    #[test]
    fn rag_retrieval_surfaces_doc_zero_for_version_question() {
        // BM25 alone must surface doc 0 (only doc mentioning 'version' and
        // 'harness'). This is the retrieval half of the RAG loop and the
        // reason the LLM can answer correctly in the RAG turn.
        let embedder = HashEmbedding::new(16);
        let docs: Vec<Document> = KB_DOCS
            .iter()
            .enumerate()
            .map(|(i, text)| Document {
                id: i,
                tokens: tokenize(text),
                vector: embedder.embed(text).unwrap_or_default(),
            })
            .collect();
        let bm25 = Bm25Index::build(&docs);
        let q_tokens: Vec<String> = tokenize(BASELINE_QUESTION);
        let q_tokens_ref: Vec<&str> = q_tokens.iter().map(|s| s.as_str()).collect();
        let hits = <Bm25Index as SparseSearch>::search(&bm25, &q_tokens_ref, 1);
        assert!(
            hits.first().map(|h| h.id) == Some(0),
            "expected doc 0 at top, got {:?}",
            hits.first().map(|h| h.id)
        );
    }

    #[test]
    fn rag_dependencies_match_composite_chain() {
        let exec = CLlmRagCompositeExecutor::new();
        assert_eq!(exec.id(), "C-LLM-RAG-01");
        assert_eq!(
            exec.dependencies(),
            ["U-EMB-PATH", "U-HYB-10", "C-LLM-01"]
        );
    }
}
