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
/// commands, `SHOW` and `CALL` forms that the suites lack.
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

/// The values of the string literals of the Rust `source` that parse.
/// Comments and character literals (`'"'`) are skipped, so their quotes do
/// not shift which text counts as a literal.
fn string_literal_queries(source: &str) -> Vec<String> {
    rust_string_literals(source)
        .into_iter()
        .filter(|s| decypher::parse(s).is_ok())
        .collect()
}

/// The value of every string literal of the Rust `source`: the text of a
/// `r#"…"#` one, the [unescaped](unescape) text of a `"…"` one. A shortcut
/// that is enough for test files: no block comments, byte strings or nested
/// raw-string hashes beyond what is written.
fn rust_string_literals(source: &str) -> Vec<String> {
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
                literals.push(source[body..body + len].to_string());
                i = body + len + close.len();
            }
            b'"' => {
                let body = i + 1;
                let mut j = body;
                while j < bytes.len() && bytes[j] != b'"' {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                literals.push(unescape(&source[body..j.min(bytes.len())]));
                i = j + 1;
            }
            _ => i += 1,
        }
    }
    literals
}

/// The value of a `"…"` literal with the source text `body`, decoded the
/// way rustc does: a `\` line continuation drops the newline and the
/// leading whitespace of the next line. The test files compile, so every
/// escape is valid.
fn unescape(body: &str) -> String {
    let mut value = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }

        match chars.next() {
            Some('\n') => {
                chars = chars
                    .as_str()
                    .trim_start_matches([' ', '\t', '\n', '\r'])
                    .chars()
            }
            Some('n') => value.push('\n'),
            Some('r') => value.push('\r'),
            Some('t') => value.push('\t'),
            Some('0') => value.push('\0'),
            Some('x') => value.push(hex_escape(&mut chars, 2)),
            Some('u') => {
                let digits = chars.as_str().find('}').expect("`\\u{…}` is closed");
                chars.next();
                value.push(hex_escape(&mut chars, digits - 1));
                chars.next();
            }
            // `\\`, `\"` and `\'` stand for the character itself.
            Some(other) => value.push(other),
            None => {}
        }
    }

    value
}

/// Consumes the next `len` characters of `chars`, hexadecimal digits and
/// `_` separators, and returns the character with that code.
fn hex_escape(chars: &mut std::str::Chars<'_>, len: usize) -> char {
    let digits: String = chars.take(len).filter(|&c| c != '_').collect();
    u32::from_str_radix(&digits, 16)
        .ok()
        .and_then(char::from_u32)
        .expect("the escape is a valid character code")
}

/// [`unescape`] decodes continuations and escapes as rustc does.
#[test]
fn unescape_decodes_like_rustc() {
    let source = "MATCH (n) \\\n         RETURN \\\"a\\\\b\\'\\n\\t\\u{41}\\x42\\\"";
    let value = "MATCH (n) RETURN \"a\\b'\n\tAB\"";
    assert_eq!(unescape(source), value);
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
