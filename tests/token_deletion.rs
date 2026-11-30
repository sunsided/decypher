//! Mutation test: delete each token of every valid query in the suites, and
//! check that the parser reports a result or a proper error.
//!
//! A parser rule that finishes a node without a required child, and reports
//! nothing, makes the AST builder fail with [`ErrorKind::Internal`]. This
//! test finds such rules over a large corpus.

use assert2::check;
use decypher::ErrorKind;
use decypher::cst::AstNode;
use decypher::syntax::SyntaxKind;

/// The queries of a `tests/suite-*.cypher` file. Each query follows a
/// `// title` line.
fn suite_queries(source: &str) -> Vec<String> {
    format!("\n{source}")
        .split("\n// ")
        .skip(1)
        .filter_map(|block| {
            let query = block.get(block.find('\n')?..)?.trim();
            (!query.is_empty()).then(|| query.to_string())
        })
        .collect()
}

/// Every variant of `query` with one non-trivia token removed.
fn token_deletions(query: &str) -> Vec<String> {
    decypher::parse_cst(query)
        .tree()
        .syntax()
        .descendants_with_tokens()
        .filter_map(rowan::NodeOrToken::into_token)
        .filter(|t| !matches!(t.kind(), SyntaxKind::WHITESPACE | SyntaxKind::COMMENT))
        .map(|t| {
            let range = t.text_range();
            let (start, end) = (usize::from(range.start()), usize::from(range.end()));
            format!("{}{}", &query[..start], &query[end..])
        })
        .collect()
}

/// The string literals of `tests/roundtrip.rs` that parse: the schema
/// commands, `SHOW` and `CALL` forms that the suites lack. A literal with an
/// escape is skipped, as its source text differs from its value.
fn roundtrip_queries() -> Vec<String> {
    include_str!("roundtrip.rs")
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|s| !s.contains('\\') && decypher::parse(*s).is_ok())
        .map(str::to_string)
        .collect()
}

/// Deleting any one token of a valid query gives a parse result or a syntax
/// error, never an internal error.
///
/// Unit: `parse()`
/// Precondition: Each query of the valid suites 1 to 4 and each valid
///               query literal of `tests/roundtrip.rs`, with one non-trivia
///               token deleted.
/// Expectation: `parse()` does not panic and does not return
///              `ErrorKind::Internal`.
#[test]
fn test_token_deletion_gives_no_internal_error() {
    let suites = [
        include_str!("suite-1.cypher"),
        include_str!("suite-2.cypher"),
        include_str!("suite-3.cypher"),
        include_str!("suite-4.cypher"),
    ];
    let internal: Vec<String> = suites
        .iter()
        .flat_map(|s| suite_queries(s))
        .chain(roundtrip_queries())
        .flat_map(|query| token_deletions(&query))
        .filter_map(|mutated| match decypher::parse(mutated.as_str()) {
            Err(err) if matches!(err.kind, ErrorKind::Internal { .. }) => {
                Some(format!("query: {mutated}\nerror: {err}"))
            }
            _ => None,
        })
        .collect();
    check!(internal.is_empty(), "{}", internal.join("\n\n"));
}
