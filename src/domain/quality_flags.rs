//! QualityFlags — separates technical liveness from semantic quality.
//!
//! A single `Verdict::Works` can mean different things: "API did not crash",
//! "result is semantically correct", "quality threshold met". QualityFlags
//! makes these distinctions explicit in evidence.details so a reader can tell
//! whether a PASS is a real quality signal or just "it ran".

use serde::{Deserialize, Serialize};

/// Per-check quality dimensions. All default to `false`; executors set the
/// flags they can evidence. A check with `api_works=true` but
/// `quality_threshold_met=false` is a real signal: the component runs but does
/// not meet the quality bar for production use.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityFlags {
    /// The API call succeeded (no panic, no error, returned a result).
    pub api_works: bool,
    /// The result is semantically correct (right answer, right structure).
    pub behavior_correct: bool,
    /// A quality metric (NDCG, recall, MRR) met the configured threshold.
    pub quality_threshold_met: bool,
    /// Data survived a close/reopen or restart cycle.
    pub persistence_correct: bool,
    /// The component recovered correctly after a fault (crash, partial write).
    pub recovery_correct: bool,
    /// The check uses a production-grade fixture (real embeddings, real corpus),
    /// not a synthetic placeholder.
    pub production_claim: bool,
}

impl QualityFlags {
    /// Convenience: all flags true (full production-quality proof).
    pub fn full() -> Self {
        QualityFlags {
            api_works: true,
            behavior_correct: true,
            quality_threshold_met: true,
            persistence_correct: true,
            recovery_correct: true,
            production_claim: true,
        }
    }

    /// Convenience: API works + behavior correct, but quality threshold not met
    /// and not production-grade. This is the typical "synthetic smoke" profile.
    pub fn synthetic_smoke() -> Self {
        QualityFlags {
            api_works: true,
            behavior_correct: true,
            quality_threshold_met: false,
            persistence_correct: false,
            recovery_correct: false,
            production_claim: false,
        }
    }

    /// Serialize to a serde_json::Value for embedding in evidence.details.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_flags_default_all_false() {
        let f = QualityFlags::default();
        assert!(!f.api_works);
        assert!(!f.behavior_correct);
        assert!(!f.quality_threshold_met);
        assert!(!f.persistence_correct);
        assert!(!f.recovery_correct);
        assert!(!f.production_claim);
    }

    #[test]
    fn quality_flags_full_all_true() {
        let f = QualityFlags::full();
        assert!(f.api_works);
        assert!(f.behavior_correct);
        assert!(f.quality_threshold_met);
        assert!(f.persistence_correct);
        assert!(f.recovery_correct);
        assert!(f.production_claim);
    }

    #[test]
    fn quality_flags_synthetic_smoke_profile() {
        let f = QualityFlags::synthetic_smoke();
        assert!(f.api_works);
        assert!(f.behavior_correct);
        assert!(!f.quality_threshold_met);
        assert!(!f.production_claim);
    }

    #[test]
    fn quality_flags_serde_roundtrip() {
        let f = QualityFlags {
            api_works: true,
            behavior_correct: true,
            quality_threshold_met: false,
            persistence_correct: true,
            recovery_correct: false,
            production_claim: false,
        };
        let json = serde_json::to_string(&f).expect("serialize");
        let back: QualityFlags = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, f);
    }

    #[test]
    fn quality_flags_to_json_has_all_fields() {
        let f = QualityFlags::full();
        let v = f.to_json();
        let obj = v.as_object().expect("object");
        assert!(obj.contains_key("api_works"));
        assert!(obj.contains_key("behavior_correct"));
        assert!(obj.contains_key("quality_threshold_met"));
        assert!(obj.contains_key("persistence_correct"));
        assert!(obj.contains_key("recovery_correct"));
        assert!(obj.contains_key("production_claim"));
    }
}
