//! Query corpora shared by several test crates. Include it with
//! `#[path = "common/corpus.rs"] mod corpus;`.

// Each test crate uses only some of these functions.
#![allow(dead_code)]

/// The queries of a `tests/suite-*.cypher` file. Each query follows a
/// `// title` line.
pub fn suite_queries(source: &str) -> Vec<String> {
    format!("\n{source}")
        .split("\n// ")
        .skip(1)
        .filter_map(|block| {
            let query = block.get(block.find('\n')?..)?.trim();
            (!query.is_empty()).then(|| query.to_string())
        })
        .collect()
}

/// The string literals of `tests/roundtrip.rs` that parse: the schema
/// commands, `SHOW` and `CALL` forms that the suites lack. A literal with an
/// escape is skipped, as its source text differs from its value.
pub fn roundtrip_queries() -> Vec<String> {
    string_literal_queries(include_str!("../roundtrip.rs"))
}

/// The string literals that parse in the tests of `analyze` and
/// `sema::analyze`, the queries these tests accept or reject, so that the
/// oracle checks each verdict they assert against Neo4j.
pub fn analyzer_test_queries() -> Vec<String> {
    [
        include_str!("../hir_lower.rs"),
        include_str!("../sema_aggregation.rs"),
        include_str!("../sema_redeclare.rs"),
        include_str!("../sema_scope.rs"),
        include_str!("../sema_with_scope.rs"),
    ]
    .into_iter()
    .flat_map(string_literal_queries)
    .collect()
}

/// The string literals of the Rust `source` that parse, skipping those with
/// an escape, as their source text differs from their value. Comments and
/// character literals (`'"'`) are skipped, so their quotes do not shift
/// which text counts as a literal.
fn string_literal_queries(source: &str) -> Vec<String> {
    rust_string_literals(source)
        .into_iter()
        .filter(|s| !s.contains('\\') && decypher::parse(*s).is_ok())
        .map(str::to_string)
        .collect()
}

/// The raw text of every string literal of the Rust `source`, `r#"…"#` ones
/// included. A shortcut that is enough for test files: no block comments,
/// byte strings or nested raw-string hashes beyond what is written.
fn rust_string_literals(source: &str) -> Vec<&str> {
    let bytes = source.as_bytes();
    let mut literals = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i = source[i..].find('\n').map_or(bytes.len(), |n| i + n);
            }
            // A character literal (`'"'`, `'\''`); a lifetime has no closing
            // quote within three bytes.
            b'\'' => {
                let len = if bytes.get(i + 1) == Some(&b'\\') {
                    4
                } else {
                    3
                };
                i += if bytes.get(i + len - 1) == Some(&b'\'') {
                    len
                } else {
                    1
                };
            }
            b'r' if matches!(bytes.get(i + 1), Some(b'"' | b'#'))
                && !bytes[..i]
                    .last()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') =>
            {
                let hashes = bytes[i + 1..].iter().take_while(|&&b| b == b'#').count();
                let open = i + 1 + hashes;
                if bytes.get(open) != Some(&b'"') {
                    i += 1;
                    continue;
                }
                let close = format!("\"{}", "#".repeat(hashes));
                let body = open + 1;
                let len = source[body..].find(&close).unwrap_or(source.len() - body);
                literals.push(&source[body..body + len]);
                i = body + len + close.len();
            }
            b'"' => {
                let body = i + 1;
                let mut j = body;
                while j < bytes.len() && bytes[j] != b'"' {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                literals.push(&source[body..j.min(bytes.len())]);
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    literals
}

/// The source text of every query in the openCypher TCK projection
/// `tests/tck/TCK_SYNTAX.jsonl`, both the `accept` and the `reject` ones.
pub fn tck_queries() -> Vec<String> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/tck/TCK_SYNTAX.jsonl");
    std::fs::read_to_string(path)
        .expect("tests/tck/TCK_SYNTAX.jsonl is missing")
        .lines()
        .filter_map(|line| {
            let record: serde_json::Value = serde_json::from_str(line).ok()?;
            (record["record"] == "query").then(|| record["source"].as_str().map(str::to_owned))?
        })
        .collect()
}
