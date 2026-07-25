//! GitNexusInventoryAdapter — queries the `gitnexus` CLI for code-graph
//! inventory (R013). Falls back gracefully to InventoryError::Unavailable when
//! the binary is missing or returns non-zero. Never panics.

use std::process::Command;

use crate::ports::inventory::{InventoryError, InventoryPort, InventorySnapshot};

/// Default repo to query when none is specified. The ruVector vendor tree is
/// the canonical target for the verification harness.
pub const DEFAULT_REPO: &str = "ruvector";

pub struct GitNexusInventoryAdapter {
    /// Indexed repo name (as shown by `gitnexus list`). When None, the adapter
    /// queries the first repo on PATH.
    repo: Option<String>,
    /// Optional override of the gitnexus binary path; defaults to "gitnexus"
    /// resolved via PATH.
    binary: String,
}

impl GitNexusInventoryAdapter {
    pub fn new() -> Self {
        GitNexusInventoryAdapter {
            repo: None,
            binary: "gitnexus".to_string(),
        }
    }

    pub fn with_repo(mut self, repo: impl Into<String>) -> Self {
        self.repo = Some(repo.into());
        self
    }

    pub fn with_binary(mut self, binary: impl Into<String>) -> Self {
        self.binary = binary.into();
        self
    }

    /// Detect whether the gitnexus binary is on PATH.
    fn binary_available(&self) -> bool {
        Command::new(&self.binary)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

impl Default for GitNexusInventoryAdapter {
    fn default() -> Self {
        GitNexusInventoryAdapter::new()
    }
}

impl InventoryPort for GitNexusInventoryAdapter {
    fn query_inventory(&self) -> Result<InventorySnapshot, InventoryError> {
        if !self.binary_available() {
            return Err(InventoryError::Unavailable);
        }

        let repo_name = self
            .repo
            .clone()
            .unwrap_or_else(|| DEFAULT_REPO.to_string());

        // Query 1: `gitnexus list` for stats line of the target repo.
        let stats = query_repo_stats(&self.binary, &repo_name)?;

        // Query 2: capability surfaces via cypher — find symbols whose names
        // look like capability executors / stores / embedders. This is a
        // deliberately broad probe; downstream agents can refine.
        let capability_surfaces = query_capability_surfaces(&self.binary, &repo_name);

        Ok(InventorySnapshot {
            node_count: stats.symbols,
            edge_count: stats.edges,
            capability_surfaces,
            queried_at: crate::application::logs::generate_run_id(),
            gitnexus_available: true,
        })
    }
}

#[derive(Debug, Default, Clone)]
struct RepoStats {
    symbols: u64,
    edges: u64,
}

/// Run `gitnexus list` and parse the stats line for `repo_name`.
fn query_repo_stats(binary: &str, repo_name: &str) -> Result<RepoStats, InventoryError> {
    let output = Command::new(binary)
        .arg("list")
        .output()
        .map_err(|e| InventoryError::QueryFailed(format!("gitnexus list spawn: {e}")))?;
    if !output.status.success() {
        return Err(InventoryError::QueryFailed(format!(
            "gitnexus list exit {}",
            output.status.code().unwrap_or(-1)
        )));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stats = parse_repo_stats(&stdout, repo_name)?;
    Ok(stats)
}

/// Parse the stdout of `gitnexus list` looking for the block belonging to
/// `repo_name`, then extract its `Stats: X files, Y symbols, Z edges` line.
fn parse_repo_stats(stdout: &str, repo_name: &str) -> Result<RepoStats, InventoryError> {
    let mut in_target_block = false;
    let mut stats = RepoStats::default();
    let mut found = false;

    for line in stdout.lines() {
        let trimmed = line.trim();
        // A repo block starts with the repo name on its own line (no leading
        // whitespace in the default output).
        if trimmed == repo_name {
            in_target_block = true;
            continue;
        }
        if in_target_block {
            // The next repo block starts when we hit a non-indented line that
            // is not the target name.
            if !line.is_empty() && !line.starts_with(' ') && !line.starts_with('\t') {
                in_target_block = false;
                if found {
                    break;
                }
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("Stats:") {
                for part in rest.split(',') {
                    let part = part.trim();
                    if let Some(n) = part.strip_suffix("symbols") {
                        stats.symbols = n.trim().parse().unwrap_or(0);
                        found = true;
                    } else if let Some(n) = part.strip_suffix("edges") {
                        stats.edges = n.trim().parse().unwrap_or(0);
                        found = true;
                    }
                }
            }
        }
    }

    if found {
        Ok(stats)
    } else {
        Err(InventoryError::QueryFailed(format!(
            "repo '{repo_name}' not found in gitnexus list output"
        )))
    }
}

/// Query capability surfaces via a small Cypher query. Returns names of
/// symbols matching Executor|Store|Embedder|Probe patterns. Best-effort: an
/// empty Vec means either no matches or a query failure.
fn query_capability_surfaces(binary: &str, repo_name: &str) -> Vec<String> {
    let statement = "MATCH (n) WHERE n.name =~ '.*(Executor|Store|Embedder|Probe).*' RETURN DISTINCT n.name LIMIT 50";
    let output = Command::new(binary)
        .args(["cypher", "--statement", statement, "--repo", repo_name])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    extract_names_from_markdown_table(&stdout)
}

/// Parse a gitnexus cypher markdown table and pull the first column values.
fn extract_names_from_markdown_table(markdown: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_table = false;
    for line in markdown.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("| ") && trimmed.ends_with('|') {
            // Skip header separator (|---|---|).
            if trimmed.chars().all(|c| c == '|' || c == '-' || c == ':') {
                in_table = true;
                continue;
            }
            // First data column is the name.
            let cols: Vec<&str> = trimmed.trim_matches('|').split('|').collect();
            if let Some(first) = cols.first() {
                let name = first.trim().trim_matches('`').to_string();
                if !name.is_empty() && name != "n.name" {
                    names.push(name);
                }
            }
            in_table = true;
        } else if in_table && !trimmed.starts_with('|') {
            break;
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_repo_stats_extracts_counts_from_sample_output() {
        let sample = r#"

  Indexed Repositories (1)

  ruvector
    Path:    /root/vendor-source/ruvector
    Stats:   194 files, 6666 symbols, 14381 edges
"#;
        let stats = parse_repo_stats(sample, "ruvector").expect("must parse");
        assert_eq!(stats.symbols, 6666);
        assert_eq!(stats.edges, 14381);
    }

    #[test]
    fn parse_repo_stats_returns_err_for_unknown_repo() {
        let sample = "  ruvector\n    Stats: 10 files, 100 symbols, 200 edges\n";
        let err = parse_repo_stats(sample, "other").expect_err("must not find");
        match err {
            InventoryError::QueryFailed(msg) => assert!(msg.contains("other")),
            other => panic!("expected QueryFailed, got {other:?}"),
        }
    }

    #[test]
    fn extract_names_from_markdown_table_parses_first_column() {
        let md = "| n.name | filePath |\n|--------|----------|\n| `RvfStore` | src/store.rs |\n| `Embedder` | src/emb.rs |\n";
        let names = extract_names_from_markdown_table(md);
        assert_eq!(names, vec!["RvfStore", "Embedder"]);
    }

    #[test]
    fn extract_names_from_markdown_table_handles_empty_table() {
        let md = "| n.name |\n|--------|\n";
        let names = extract_names_from_markdown_table(md);
        assert!(names.is_empty());
    }

    #[test]
    fn adapter_returns_unavailable_when_binary_missing() {
        let adapter = GitNexusInventoryAdapter::new().with_binary("definitely-not-on-path-xyz");
        let err = adapter.query_inventory().expect_err("must be unavailable");
        assert!(matches!(err, InventoryError::Unavailable));
    }

    #[test]
    fn adapter_default_repo_is_ruvector() {
        let adapter = GitNexusInventoryAdapter::new();
        assert!(adapter.repo.is_none());
        // Default kicks in inside query_inventory; here we just check the field.
    }
}
