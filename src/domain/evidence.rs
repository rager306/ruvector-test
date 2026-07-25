//! Evidence — structured payload attached to every verdict.
//!
//! `summary` is a one-line human-readable string suitable for Markdown tables.
//! `details` is an optional JSON value for nested structured data (counts,
//! scores, sample rows, error chains). Keeping `details` as `serde_json::Value`
//! lets executors attach rich evidence without changing the domain schema.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// One-line human-readable summary of what was observed.
    pub summary: String,
    /// Optional structured details (counts, scores, sample payloads, errors).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub details: Option<serde_json::Value>,
}

impl Evidence {
    pub fn new(summary: impl Into<String>) -> Self {
        Evidence {
            summary: summary.into(),
            details: None,
        }
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }
}

impl From<String> for Evidence {
    fn from(summary: String) -> Self {
        Evidence::new(summary)
    }
}

impl From<&str> for Evidence {
    fn from(summary: &str) -> Self {
        Evidence::new(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domain_evidence_serde_roundtrip_summary_only() {
        let e = Evidence::new("RVF created with dim=1024");
        let json = serde_json::to_string(&e).expect("serialize evidence");
        assert!(json.contains("RVF created"));
        // `details` must be skipped when None.
        assert!(!json.contains("details"));
        let back: Evidence = serde_json::from_str(&json).expect("deserialize evidence");
        assert_eq!(back, e);
    }

    #[test]
    fn domain_evidence_with_details_roundtrip() {
        let details = serde_json::json!({ "dimension": 1024, "metric": "cosine" });
        let e = Evidence::new("rvf store").with_details(details.clone());
        let json = serde_json::to_string(&e).expect("serialize evidence");
        let back: Evidence = serde_json::from_str(&json).expect("deserialize evidence");
        assert_eq!(back, e);
        assert_eq!(back.details, Some(details));
    }
}
