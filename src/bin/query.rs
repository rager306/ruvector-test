//! Query CLI for SQLite-backed run history (R016).
//!
//! Usage:
//!   cargo run --bin query -- [filters]
//!
//! Filters:
//!   --verdict <label>     Filter by verdict (works, broken, skip(env), etc.)
//!   --check-id <id>       Filter by check id (e.g. U-RVF-01)
//!   --sha <sha>           Filter by ruVector git sha
//!   --run-id <id>         Filter by run id
//!   --limit <n>           Max rows (default 50)
//!   --runs                Show run summaries instead of individual results

use std::process::ExitCode;

use ruvector_test::adapters::sqlite_history;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_args(&args);

    let conn = match sqlite_history::open(sqlite_history::DEFAULT_DB_PATH) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "error: cannot open {}: {e}",
                sqlite_history::DEFAULT_DB_PATH
            );
            return ExitCode::from(1);
        }
    };

    match opts.mode {
        Mode::Runs => print_runs(&conn, &opts),
        Mode::Results => print_results(&conn, &opts),
    }
}

struct Options {
    mode: Mode,
    verdict: Option<String>,
    check_id: Option<String>,
    sha: Option<String>,
    run_id: Option<String>,
    limit: u32,
}

enum Mode {
    Runs,
    Results,
}

fn parse_args(args: &[String]) -> Options {
    let mut opts = Options {
        mode: Mode::Results,
        verdict: None,
        check_id: None,
        sha: None,
        run_id: None,
        limit: 50,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" => opts.mode = Mode::Runs,
            "--verdict" => {
                i += 1;
                if i < args.len() {
                    opts.verdict = Some(args[i].clone());
                }
            }
            "--check-id" => {
                i += 1;
                if i < args.len() {
                    opts.check_id = Some(args[i].clone());
                }
            }
            "--sha" => {
                i += 1;
                if i < args.len() {
                    opts.sha = Some(args[i].clone());
                }
            }
            "--run-id" => {
                i += 1;
                if i < args.len() {
                    opts.run_id = Some(args[i].clone());
                }
            }
            "--limit" => {
                i += 1;
                if i < args.len() {
                    opts.limit = args[i].parse().unwrap_or(50);
                }
            }
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_help();
                std::process::exit(1);
            }
        }
        i += 1;
    }
    opts
}

fn print_help() {
    eprintln!(
        "Usage: query [filters]\n\
         \n\
         Filters:\n  \
         --verdict <label>   works | broken | skip(env) | stub | bugs | partial\n  \
         --check-id <id>     e.g. U-RVF-01\n  \
         --sha <sha>         ruVector git sha\n  \
         --run-id <id>       run id\n  \
         --limit <n>         max rows (default 50)\n  \
         --runs              show run summaries instead of results"
    );
}

fn print_results(conn: &rusqlite::Connection, opts: &Options) -> ExitCode {
    let mut sql = String::from(
        "SELECT r.run_id, r.check_id, r.verdict, r.evidence_summary \
         FROM results r",
    );
    let mut joins = String::new();
    let mut conditions: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();

    if opts.sha.is_some() {
        joins.push_str(" JOIN runs s ON r.run_id = s.run_id");
        conditions.push("s.ruvector_git_sha = ?".to_string());
        params.push(opts.sha.clone().unwrap());
    }
    if let Some(ref v) = opts.verdict {
        conditions.push("r.verdict = ?".to_string());
        params.push(v.clone());
    }
    if let Some(ref id) = opts.check_id {
        conditions.push("r.check_id = ?".to_string());
        params.push(id.clone());
    }
    if let Some(ref rid) = opts.run_id {
        conditions.push("r.run_id = ?".to_string());
        params.push(rid.clone());
    }

    sql.push_str(&joins);
    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    sql.push_str(" ORDER BY r.run_id DESC, r.check_id ASC LIMIT ?");
    params.push(opts.limit.to_string());

    let mut stmt = match conn.prepare(&sql) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("query error: {e}");
            return ExitCode::from(1);
        }
    };
    let param_refs: Vec<&dyn rusqlite::ToSql> =
        params.iter().map(|p| p as &dyn rusqlite::ToSql).collect();
    let rows = match stmt.query_map(&param_refs[..], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    }) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("query error: {e}");
            return ExitCode::from(1);
        }
    };

    println!(
        "{:<16} {:<14} {:<10} {}",
        "run_id", "check_id", "verdict", "summary"
    );
    println!("{}", "-".repeat(70));
    let mut count = 0;
    for row in rows {
        match row {
            Ok((run_id, check_id, verdict, summary)) => {
                println!("{run_id:<16} {check_id:<14} {verdict:<10} {summary}");
                count += 1;
            }
            Err(e) => eprintln!("row error: {e}"),
        }
    }
    eprintln!("\n{count} row(s)");
    ExitCode::from(0)
}

fn print_runs(conn: &rusqlite::Connection, opts: &Options) -> ExitCode {
    let mut sql = String::from(
        "SELECT run_id, probed_at, ruvector_git_sha, total_checks, works, broken, skip_env \
         FROM runs",
    );
    let mut conditions: Vec<String> = Vec::new();
    let mut params: Vec<String> = Vec::new();

    if let Some(ref sha) = opts.sha {
        conditions.push("ruvector_git_sha = ?".to_string());
        params.push(sha.clone());
    }
    if let Some(ref rid) = opts.run_id {
        conditions.push("run_id = ?".to_string());
        params.push(rid.clone());
    }
    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    sql.push_str(" ORDER BY probed_at DESC LIMIT ?");
    params.push(opts.limit.to_string());

    let mut stmt = match conn.prepare(&sql) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("query error: {e}");
            return ExitCode::from(1);
        }
    };
    let param_refs: Vec<&dyn rusqlite::ToSql> =
        params.iter().map(|p| p as &dyn rusqlite::ToSql).collect();
    let rows = match stmt.query_map(&param_refs[..], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2).unwrap_or_else(|_| "null".to_string()),
            row.get::<_, i64>(3).unwrap_or(0),
            row.get::<_, i64>(4).unwrap_or(0),
            row.get::<_, i64>(5).unwrap_or(0),
            row.get::<_, i64>(6).unwrap_or(0),
        ))
    }) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("query error: {e}");
            return ExitCode::from(1);
        }
    };

    println!(
        "{:<16} {:<14} {:<12} {:>5} {:>5} {:>6} {:>7}",
        "run_id", "probed_at", "sha", "total", "works", "broken", "skip"
    );
    println!("{}", "-".repeat(70));
    let mut count = 0;
    for row in rows {
        match row {
            Ok((run_id, probed_at, sha, total, works, broken, skip)) => {
                let sha_short = if sha.len() > 12 { &sha[..12] } else { &sha };
                println!(
                    "{run_id:<16} {probed_at:<14} {sha_short:<12} {total:>5} {works:>5} {broken:>6} {skip:>7}"
                );
                count += 1;
            }
            Err(e) => eprintln!("row error: {e}"),
        }
    }
    eprintln!("\n{count} run(s)");
    ExitCode::from(0)
}
