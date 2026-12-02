//! Oracle test: checks decypher against real Neo4j servers.
//!
//! For every query of the corpus (the openCypher TCK queries, the
//! `tests/suite-*.cypher` queries and the query literals of
//! `tests/roundtrip.rs` and of the `analyze` / `sema::analyze` tests) and
//! every configured server, this test asks Neo4j
//! whether it accepts the query with `EXPLAIN`, which parses, checks and plans
//! it without running it. Then it compares:
//!
//! - `over-accept`: `decypher::parse` and `decypher::analyze` accept what
//!   Neo4j rejects;
//! - `over-accept-parse`: `decypher::parse` accepts what Neo4j rejects, but
//!   `decypher::analyze` rejects it too (mostly semantic errors, which
//!   `parse` does not check);
//! - `missing`: `decypher::parse` rejects what Neo4j accepts;
//! - `printer`: Neo4j accepts the query but rejects its `to_cypher()` form;
//! - `analyze`: `decypher::analyze` rejects what Neo4j accepts, other than
//!   with `Unsupported` (counted as `analyze-unsupported`).
//!
//! Errors that say nothing about the query's validity (unknown procedures or
//! functions, Enterprise-only commands, a missing database) count as
//! `unknown` and are reported, not compared.
//!
//! The test is opt-in. It runs only when `NEO4J5_URL` (Neo4j 5.26, Cypher 5)
//! or `NEO4J25_URL` (Neo4j 2026.x, Cypher 25 by default) is set, and returns
//! early otherwise, so a plain `cargo test` passes without servers. The
//! servers come from `docker-compose.yml`:
//!
//! ```text
//! docker compose up -d --wait
//! NEO4J5_URL=http://localhost:17474 NEO4J25_URL=http://localhost:27474 \
//!     cargo test --test neo4j_oracle -- --nocapture
//! docker compose down -v
//! ```
//!
//! `NEO4J_USER` and `NEO4J_PASSWORD` default to the compose credentials.
//!
//! Known disagreements are listed in `tests/neo4j_oracle_baseline.txt`. The
//! test fails on any disagreement not in the list and on any listed entry that
//! no longer occurs. Regenerate it with `NEO4J_ORACLE_BLESS=1` and both
//! servers. The test needs the `hir` feature (a default feature).

#[path = "common/corpus.rs"]
mod corpus;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use decypher::ast::ToCypher;

/// Number of concurrent requests per server.
const THREADS: usize = 8;

/// Disagreements that the baseline records; other kinds are only counted.
const BASELINE_KINDS: &[&str] = &[
    "over-accept",
    "over-accept-parse",
    "missing",
    "printer",
    "analyze",
];

/// A Neo4j server to check against.
struct Server {
    /// Short name used in the baseline, `neo4j5` or `neo4j25`.
    name: &'static str,
    /// `host:port` of the HTTP connector.
    addr: String,
    /// Base64 of `user:password` for basic auth.
    auth: String,
}

/// What Neo4j says about a query.
enum Verdict {
    /// `EXPLAIN` succeeds.
    Accept,
    /// A `Neo.ClientError.Statement.*` error: the query is invalid.
    Reject(String),
    /// An error unrelated to the query's validity.
    Unknown(String),
}

/// The servers configured through the environment.
fn servers() -> Vec<Server> {
    let user = std::env::var("NEO4J_USER").unwrap_or_else(|_| "neo4j".into());
    let password = std::env::var("NEO4J_PASSWORD").unwrap_or_else(|_| "decypher-oracle".into());
    let auth = base64(format!("{user}:{password}").as_bytes());
    [("neo4j5", "NEO4J5_URL"), ("neo4j25", "NEO4J25_URL")]
        .into_iter()
        .filter_map(|(name, var)| {
            let url = std::env::var(var).ok()?;
            // shortcut: plain HTTP only, add a TLS client if a remote server is ever needed.
            let addr = url
                .strip_prefix("http://")
                .unwrap_or_else(|| panic!("{var} must be an http:// URL, got {url}"))
                .trim_end_matches('/')
                .to_owned();
            Some(Server {
                name,
                addr,
                auth: auth.clone(),
            })
        })
        .collect()
}

/// Standard base64 with padding, for the basic auth header.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The hand-written base64 matches RFC 4648, padding included.
///
/// Unit: `base64`
/// Precondition: Inputs of length 0 to 4 and the compose login.
/// Expectation: The standard encodings (`Zg==`, `Zm8=`, `Zm9v`, `Zm9vYg==`).
#[test]
fn base64_matches_rfc_4648() {
    for (input, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("user:pass", "dXNlcjpwYXNz"),
        ("neo4j:decypher-oracle", "bmVvNGo6ZGVjeXBoZXItb3JhY2xl"),
    ] {
        assert2::check!(base64(input.as_bytes()) == encoded, "input: {input}");
    }
}

/// `query` as an `EXPLAIN` statement, so that Neo4j never runs it. A leading
/// `PROFILE` becomes `EXPLAIN`, as Neo4j rejects both together.
fn explain(query: &str) -> String {
    let query = query.trim_start();
    let first = query.split(|c: char| !c.is_alphanumeric()).next();
    match first.map(str::to_ascii_lowercase).as_deref() {
        Some("explain") => query.to_owned(),
        Some("profile") => format!("EXPLAIN{}", &query["PROFILE".len()..]),
        _ => format!("EXPLAIN {query}"),
    }
}

/// Posts `statement` to the server's Query API and returns the HTTP status
/// and the response body.
fn post(server: &Server, statement: &str) -> Result<(u16, String), String> {
    let body = serde_json::json!({ "statement": statement }).to_string();
    let mut stream = TcpStream::connect(&server.addr).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .map_err(|e| e.to_string())?;
    // HTTP/1.0: the server closes the connection and sends no chunked body.
    write!(
        stream,
        "POST /db/neo4j/query/v2 HTTP/1.0\r\nHost: {}\r\nAuthorization: Basic {}\r\n\
         Content-Type: application/json\r\nAccept: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        server.addr,
        server.auth,
        body.len()
    )
    .map_err(|e| e.to_string())?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| e.to_string())?;
    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("malformed response: {response}"))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("malformed status line: {head}"))?;
    Ok((status, body.to_owned()))
}

/// Classifies a Query API response, or returns `None` for a response that
/// says nothing about the query (a server or transport failure).
fn classify(status: u16, body: &str) -> Option<Verdict> {
    let json: serde_json::Value = serde_json::from_str(body).ok()?;
    let Some(error) = json["errors"].get(0) else {
        return json.get("data").map(|_| Verdict::Accept);
    };
    let code = error["code"].as_str().unwrap_or_default();
    // The first line of the message, after a bare GQL status code (`42001`);
    // the rest repeats the query with a caret.
    let message = error["message"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .find(|line| line.len() != 5)
        .unwrap_or_default();
    let detail = format!("{}: {message}", code.rsplit('.').next().unwrap_or(code));
    let unknown = code.ends_with("ProcedureNotFound")
        || code.ends_with("UnsupportedAdministrationCommand")
        || code.ends_with("ParameterMissing")
        || message.contains("Enterprise Edition")
        || message.contains("only available on composite databases")
        || message.starts_with("Unknown function")
        || message.starts_with("Expected exactly one statement per query")
        || message.contains("conflicting values for execution mode")
        // A Neo4j bug the query triggers every time, such as the planner's
        // "Expected a sorted plan" for an `ORDER BY` after an aggregation.
        || code == "Neo.DatabaseError.General.UnknownError";
    if status == 401
        || code.starts_with("Neo.TransientError")
        || (code.starts_with("Neo.DatabaseError") && !unknown)
        || code.starts_with("Neo.ClientError.Security")
    {
        None
    } else if unknown || !code.starts_with("Neo.ClientError.Statement.") {
        Some(Verdict::Unknown(detail))
    } else {
        Some(Verdict::Reject(detail))
    }
}

/// Asks the server whether it accepts `query`, retrying server failures.
fn ask(server: &Server, query: &str) -> Verdict {
    let statement = explain(query);
    let mut last = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(1));
        }
        match post(server, &statement) {
            Ok((status, body)) => match classify(status, &body) {
                Some(verdict) => return verdict,
                None => last = format!("HTTP {status}: {body}"),
            },
            Err(e) => last = e,
        }
    }
    panic!(
        "{} failed on {statement:?}: {}",
        server.name,
        one_line(&last, 300)
    );
}

/// Checks one query against one server, returning `(kind, message)` per
/// finding. Every query gets at least one finding, so that the counts add up.
fn check(server: &Server, query: &str) -> Vec<(&'static str, String)> {
    let mut findings = Vec::new();
    match (ask(server, query), decypher::parse(query)) {
        (Verdict::Unknown(m), _) => findings.push(("unknown", m)),
        (Verdict::Reject(m), Err(_)) => findings.push(("agree-reject", m)),
        (Verdict::Reject(m), Ok(_)) if decypher::analyze(query).is_err() => {
            findings.push(("over-accept-parse", m));
        }
        (Verdict::Reject(m), Ok(_)) => findings.push(("over-accept", m)),
        (Verdict::Accept, Err(e)) => findings.push(("missing", e.kind.to_string())),
        (Verdict::Accept, Ok(ast)) => {
            findings.push(("agree-accept", String::new()));
            let printed = ast.to_cypher();
            if printed != query {
                match ask(server, &printed) {
                    Verdict::Accept => {}
                    Verdict::Reject(m) => findings.push(("printer", format!("{m} | {printed}"))),
                    Verdict::Unknown(m) => findings.push(("printer-unknown", m)),
                }
            }
            match decypher::analyze(query) {
                Ok(_) => {}
                Err(e) if matches!(e.kind, decypher::ErrorKind::Unsupported { .. }) => {
                    findings.push(("analyze-unsupported", e.kind.to_string()));
                }
                Err(e) => findings.push(("analyze", e.kind.to_string())),
            }
        }
    }
    findings
}

/// A stable id for a query: the FNV-1a hash of its text.
fn query_id(query: &str) -> String {
    let hash = query.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The corpus, keyed by query id.
fn corpus() -> BTreeMap<String, String> {
    let suites = [
        include_str!("suite-1.cypher"),
        include_str!("suite-2.cypher"),
        include_str!("suite-3.cypher"),
        include_str!("suite-4.cypher"),
        include_str!("suite-5.cypher"),
    ];
    corpus::tck_queries()
        .into_iter()
        .chain(suites.iter().flat_map(|s| corpus::suite_queries(s)))
        .chain(corpus::roundtrip_queries())
        .chain(corpus::analyzer_test_queries())
        .map(|q| (query_id(&q), q))
        .collect()
}

/// Runs every query against `server` on [`THREADS`] threads, returning
/// `(kind, id, message)` per finding.
fn run(server: &Server, queries: &[(&String, &String)]) -> Vec<(&'static str, String, String)> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(|| {
                    let mut out = Vec::new();
                    while let Some((id, query)) = queries.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        for (kind, message) in check(server, query) {
                            out.push((kind, (*id).clone(), message));
                        }
                    }
                    out
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().expect("worker panicked"))
            .collect()
    })
}

/// Flattens `s` to one line of at most `max` characters.
fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &flat[..i]),
        None => flat,
    }
}

/// Path of the baseline file.
fn baseline_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/neo4j_oracle_baseline.txt")
}

/// Parses the baseline into `(server, kind, id)` triples.
fn load_baseline() -> BTreeSet<(String, String, String)> {
    let text = std::fs::read_to_string(baseline_path()).unwrap_or_default();
    text.lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut parts = line.split_whitespace().map(str::to_owned);
            let mut next = || parts.next().unwrap_or_default();
            (next(), next(), next())
        })
        .collect()
}

/// decypher agrees with real Neo4j servers on which queries are valid.
///
/// Unit: `parse()`, `analyze()` and `ToCypher::to_cypher()`
/// Precondition: `NEO4J5_URL` and/or `NEO4J25_URL` point at running servers;
///               otherwise the test returns at once.
/// Expectation: Every disagreement with Neo4j's `EXPLAIN` verdict is listed in
///              `tests/neo4j_oracle_baseline.txt`, and every listed one occurs.
#[test]
fn neo4j_oracle() {
    let servers = servers();
    if servers.is_empty() {
        println!("NEO4J5_URL and NEO4J25_URL are unset; skipping the Neo4j oracle.");
        return;
    }
    let corpus = corpus();
    assert!(corpus.len() > 4000, "corpus looks truncated");
    let queries: Vec<_> = corpus.iter().collect();

    // (server, kind, id) → message, for the baseline kinds.
    let mut found = BTreeMap::new();
    // kind → count per server.
    let mut counts: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut unknown = String::new();
    for (i, server) in servers.iter().enumerate() {
        let start = Instant::now();
        let findings = run(server, &queries);
        println!(
            "{}: {} queries in {:.1?}",
            server.name,
            queries.len(),
            start.elapsed()
        );
        for (kind, id, message) in findings {
            counts.entry(kind).or_insert_with(|| vec![0; servers.len()])[i] += 1;
            if kind == "unknown" {
                let _ = writeln!(
                    unknown,
                    "{} {id}: {message} | {}",
                    server.name,
                    one_line(&corpus[&id], 100)
                );
            }
            if BASELINE_KINDS.contains(&kind) {
                found.insert((server.name.to_owned(), kind.to_owned(), id), message);
            }
        }
    }

    let mut summary = format!("{:<30}", "kind");
    for server in &servers {
        let _ = write!(summary, "{:>10}", server.name);
    }
    for (kind, per_server) in &counts {
        let _ = write!(summary, "\n{kind:<30}");
        for n in per_server {
            let _ = write!(summary, "{n:>10}");
        }
    }
    println!("{summary}\n\nunknown (server cannot judge):\n{unknown}");

    if std::env::var_os("NEO4J_ORACLE_BLESS").is_some() {
        assert!(servers.len() == 2, "NEO4J_ORACLE_BLESS needs both servers");
        let mut out = String::from(
            "# Known disagreements between decypher and Neo4j; see tests/neo4j_oracle.rs.\n\
             # Format: <server> <kind> <query id>  # <message> | <query>\n\
             # Regenerate with: NEO4J_ORACLE_BLESS=1 NEO4J5_URL=… NEO4J25_URL=… \
             cargo test --test neo4j_oracle\n",
        );
        for ((server, kind, id), message) in &found {
            let _ = writeln!(
                out,
                "{server} {kind} {id}  # {} | {}",
                one_line(message, 120),
                one_line(&corpus[id], 120)
            );
        }
        std::fs::write(baseline_path(), out).unwrap();
        return;
    }

    // Only entries this run could have produced can be stale.
    let known: BTreeSet<_> = load_baseline()
        .into_iter()
        .filter(|(server, _, _)| servers.iter().any(|s| s.name == server))
        .collect();
    let mut report = String::new();
    let mut new = 0;
    for ((server, kind, id), message) in &found {
        if !known.contains(&(server.clone(), kind.clone(), id.clone())) {
            new += 1;
            let _ = writeln!(
                report,
                "new {server} {kind} {id}: {message}\n    {}",
                one_line(&corpus[id], 160)
            );
        }
    }
    let stale: Vec<_> = known
        .iter()
        .filter(|key| !found.contains_key(*key))
        .collect();
    for (server, kind, id) in &stale {
        let _ = writeln!(
            report,
            "no longer occurs, remove from baseline: {server} {kind} {id}"
        );
    }
    assert!(
        new == 0 && stale.is_empty(),
        "{new} new disagreement(s), {} stale baseline entr(ies) \
         (run with NEO4J_ORACLE_BLESS=1 to accept the current state):\n{report}",
        stale.len()
    );
}
