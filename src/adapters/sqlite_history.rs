//! SQLite-backed queryable run history (R016).
//!
//! Each verify run appends its results to `ruvector.db` (runs + results
//! tables), enabling release-to-release regression tracking without parsing
//! JSONL. The schema is intentionally flat and denormalized for easy querying.

use rusqlite::Connection;

use crate::domain::summary::SummaryRecord;
use crate::ports::env_probe::EnvSnapshot;

/// Database path used by the verify bin and the query CLI.
/// Named verify_history.db (not ruvector.db) to avoid colliding with redb
/// fixtures that dual-storage tests may leave behind in the workspace root.
pub const DEFAULT_DB_PATH: &str = "verify_history.db";

/// Create the runs + results tables if they do not already exist. Idempotent.
pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS runs (
            run_id              TEXT PRIMARY KEY,
            probed_at           TEXT NOT NULL,
            ruvector_git_sha    TEXT,
            simd_available      INTEGER NOT NULL DEFAULT 0,
            llm_available       INTEGER NOT NULL DEFAULT 0,
            total_checks        INTEGER NOT NULL DEFAULT 0,
            works               INTEGER NOT NULL DEFAULT 0,
            broken              INTEGER NOT NULL DEFAULT 0,
            stub                INTEGER NOT NULL DEFAULT 0,
            bugs                INTEGER NOT NULL DEFAULT 0,
            skip_env            INTEGER NOT NULL DEFAULT 0,
            partial             INTEGER NOT NULL DEFAULT 0
        );

        CREATE TABLE IF NOT EXISTS results (
            run_id          TEXT NOT NULL,
            check_id        TEXT NOT NULL,
            verdict         TEXT NOT NULL,
            evidence_summary TEXT NOT NULL,
            evidence_details TEXT,
            PRIMARY KEY (run_id, check_id),
            FOREIGN KEY (run_id) REFERENCES runs(run_id)
        );

        CREATE INDEX IF NOT EXISTS idx_results_verdict ON results(verdict);
        CREATE INDEX IF NOT EXISTS idx_results_check_id ON results(check_id);
        CREATE INDEX IF NOT EXISTS idx_runs_sha ON runs(ruvector_git_sha);
        "#,
    )?;
    Ok(())
}

/// Insert a full run (one runs row + N results rows) into the database.
/// Uses a transaction so the run is atomic — either all rows land or none.
pub fn write_run(
    conn: &Connection,
    summary: &SummaryRecord,
    snapshot: &EnvSnapshot,
) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let c = &summary.counts;
    tx.execute(
        r#"INSERT OR REPLACE INTO runs
           (run_id, probed_at, ruvector_git_sha, simd_available, llm_available,
            total_checks, works, broken, stub, bugs, skip_env, partial)
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"#,
        rusqlite::params![
            summary.run_id,
            summary.probed_at,
            snapshot.ruvector_git_sha,
            snapshot.simd_available as i64,
            snapshot.llm_available as i64,
            summary.total_checks as i64,
            c.works as i64,
            c.broken as i64,
            c.stub as i64,
            c.bugs as i64,
            c.skip_env as i64,
            c.partial as i64,
        ],
    )?;
    for r in &summary.results {
        let details = r.evidence.details.as_ref().map(|v| v.to_string());
        tx.execute(
            r#"INSERT OR REPLACE INTO results
               (run_id, check_id, verdict, evidence_summary, evidence_details)
               VALUES (?1, ?2, ?3, ?4, ?5)"#,
            rusqlite::params![
                summary.run_id,
                r.check_id,
                r.verdict.as_human_label(),
                r.evidence.summary,
                details,
            ],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Open or create the database at `path`, run migrations, return the connection.
pub fn open(path: &str) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    migrate(&conn)?;
    Ok(conn)
}

/// Count rows in a table. Used by tests and the query CLI.
pub fn count_rows(conn: &Connection, table: &str) -> rusqlite::Result<i64> {
    // table is a compile-time constant in our code, not user input — safe.
    let sql = format!("SELECT COUNT(*) FROM {table}");
    conn.query_row(&sql, [], |row| row.get(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::evidence::Evidence;
    use crate::domain::result::RunResult;
    use crate::domain::verdict::Verdict;

    fn in_memory() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        migrate(&conn).expect("migrate");
        conn
    }

    #[test]
    fn sqlite_schema_migrate_creates_both_tables() {
        let conn = in_memory();
        // runs table exists.
        let runs_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM runs", [], |row| row.get(0))
                .expect("query runs");
        assert_eq!(runs_count, 0);
        // results table exists.
        let results_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM results", [], |row| row.get(0))
                .expect("query results");
        assert_eq!(results_count, 0);
    }

    #[test]
    fn sqlite_schema_migrate_is_idempotent() {
        let conn = Connection::open_in_memory().expect("open");
        migrate(&conn).expect("first migrate");
        migrate(&conn).expect("second migrate must not error");
    }

    #[test]
    fn sqlite_write_run_inserts_run_and_results() {
        let conn = in_memory();
        let results = vec![
            RunResult::works("U-A", "ok a"),
            RunResult::new("U-B", Verdict::SkipEnv, Evidence::new("simd")),
            RunResult::new("U-C", Verdict::Broken, Evidence::new("boom")),
        ];
        let summary = SummaryRecord::from_results(
            "rid_test",
            "20260726T0000Z",
            Some("abc123".to_string()),
            &results,
        );
        let snapshot = EnvSnapshot {
            simd_available: true,
            llm_available: false,
            llm_api_available: false,
            llm_models: vec![],
            llm_endpoint: None,
            ruvector_git_sha: Some("abc123".to_string()),
        };

        write_run(&conn, &summary, &snapshot).expect("write_run");

        assert_eq!(count_rows(&conn, "runs").unwrap(), 1);
        assert_eq!(count_rows(&conn, "results").unwrap(), 3);

        // Verify the run row carries the counts.
        let (total, works, broken, skip): (i64, i64, i64, i64) = conn
            .query_row(
                "SELECT total_checks, works, broken, skip_env FROM runs WHERE run_id = 'rid_test'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("query run");
        assert_eq!((total, works, broken, skip), (3, 1, 1, 1));

        // Verify a result row carries the verdict label.
        let verdict: String = conn
            .query_row(
                "SELECT verdict FROM results WHERE run_id = 'rid_test' AND check_id = 'U-B'",
                [],
                |row| row.get(0),
            )
            .expect("query result");
        assert_eq!(verdict, "skip(env)");
    }

    #[test]
    fn sqlite_write_run_replaces_on_rerun() {
        // Same run_id written twice should replace, not duplicate.
        let conn = in_memory();
        let results = vec![RunResult::works("U-A", "ok")];
        let summary = SummaryRecord::from_results("rid", "now", None, &results);
        let snapshot = EnvSnapshot::default();

        write_run(&conn, &summary, &snapshot).expect("first write");
        write_run(&conn, &summary, &snapshot).expect("second write");

        assert_eq!(count_rows(&conn, "runs").unwrap(), 1);
        assert_eq!(count_rows(&conn, "results").unwrap(), 1);
    }

    #[test]
    fn sqlite_indexes_exist() {
        let conn = in_memory();
        // The idx_results_verdict index should exist.
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_results_verdict'",
                [],
                |row| row.get(0),
            )
            .expect("query index");
        assert_eq!(count, 1);
    }
}
