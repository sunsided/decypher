//! Integration tests for parser error reporting.
//!
//! These tests verify that the parser returns appropriate [`CypherError`]s
//! (correct [`ErrorKind`], non-empty spans, and rendered diagnostic text) for
//! various categories of invalid input.

use assert2::check;
use decypher::CypherError;
use decypher::ErrorKind;
use decypher::ast::ToCypher;
use decypher::parse;

/// An empty string produces an `EmptyInput` error.
///
/// Unit: `parse()`
/// Precondition: Input is an empty string.
/// Expectation: Returns `Err(CypherError { kind: ErrorKind::EmptyInput, .. })`.
#[test]
fn test_empty_string() {
    let result = parse("");
    check!(result.is_err());
    match result.unwrap_err() {
        CypherError {
            kind: ErrorKind::EmptyInput,
            ..
        } => {}
        _ => panic!("expected EmptyInput error"),
    }
}

/// An unknown top-level keyword produces a parse error.
///
/// Unit: `parse()`
/// Precondition: Input starts with an unrecognised identifier `FOOBAR`.
/// Expectation: Returns `Err`.
#[test]
fn test_invalid_keyword() {
    let result = parse("FOOBAR;");
    check!(result.is_err());
}

/// An unterminated single-quoted string produces a parse error whose
/// rendered text mentions "unterminated" or "string".
///
/// Unit: `parse()` / `CypherError::render()`
/// Precondition: String literal opened with `'` is never closed.
/// Expectation: Returns `Err` and rendered message mentions the issue.
#[test]
fn test_unterminated_string() {
    let result = parse("MATCH (n) WHERE n.name = 'hello RETURN n;");
    check!(result.is_err());
    let err = result.unwrap_err();
    let rendered = err.render("MATCH (n) WHERE n.name = 'hello RETURN n;");
    check!(
        rendered.contains("unterminated") || rendered.contains("string"),
        "expected unterminated string diagnostic, got: {}",
        rendered
    );
}

/// A missing closing parenthesis in a node pattern produces a parse error.
///
/// Unit: `parse()`
/// Precondition: Node pattern `(n` is never closed with `)`.
/// Expectation: Returns `Err`.
#[test]
fn test_missing_closing_paren() {
    let result = parse("MATCH (n RETURN n;");
    check!(result.is_err());
}

/// A `MATCH` keyword without a subsequent pattern produces a parse error.
///
/// Unit: `parse()`
/// Precondition: `MATCH` is immediately followed by `RETURN` with no pattern.
/// Expectation: Returns `Err`.
#[test]
fn test_invalid_pattern() {
    let result = parse("MATCH RETURN n;");
    check!(result.is_err());
}

/// `RETURN;` (no projection) produces a `MissingClause` error.
///
/// Unit: `parse()`
/// Precondition: `RETURN` is followed immediately by `;`.
/// Expectation: Returns `Err` with `ErrorKind::MissingClause { clause: "projection", .. }`.
#[test]
fn test_incomplete_return() {
    let result = parse("RETURN;");
    check!(result.is_err());
    let err = result.unwrap_err();
    check!(matches!(
        err.kind(),
        ErrorKind::MissingClause {
            clause: "projection",
            ..
        }
    ));
}

/// A string of punctuation that forms no valid grammar produces a parse error.
///
/// Unit: `parse()`
/// Precondition: Input is `"!!!@@@###"`.
/// Expectation: Returns `Err`.
#[test]
fn test_garbage_input() {
    let result = parse("!!!@@@###");
    check!(result.is_err());
}

/// A parse error produces a non-empty `Display` string.
///
/// Unit: `CypherError::fmt()`
/// Precondition: A query with a syntax error (missing `)` before WHERE).
/// Expectation: The formatted error string is non-empty.
#[test]
fn test_error_contains_position_info() {
    let result = parse("MATCH (n WHERE n.name = 'hello' RETURN n;");
    check!(result.is_err());
    let err = result.unwrap_err();
    let err_string = format!("{}", err);
    check!(!err_string.is_empty());
}

/// The `ErrorKind` on a parse error can be pattern-matched.
///
/// Unit: `CypherError::kind()`
/// Precondition: Two parses — one succeeds (`RETURN 1`), one fails (`RETURN`).
/// Expectation: The failing parse returns `MissingClause { clause: "projection", after: "RETURN" }`.
#[test]
fn test_error_kind_is_matchable() {
    let result = parse("RETURN 1");
    check!(result.is_ok());

    let result = parse("RETURN");
    check!(result.is_err());
    let err = result.unwrap_err();
    match err.kind() {
        ErrorKind::MissingClause { clause, after } => {
            check!(*clause == "projection");
            check!(*after == "RETURN");
        }
        _ => panic!("expected MissingClause, got {:?}", err.kind()),
    }
}

/// The span on a `RETURN;` error has at least one non-zero boundary.
///
/// Unit: `CypherError::span()`
/// Precondition: `RETURN;` produces a `MissingClause` error.
/// Expectation: `span.start > 0 || span.end > 0`.
#[test]
fn test_error_span_is_valid() {
    let result = parse("RETURN;");
    check!(result.is_err());
    let err = result.unwrap_err();
    let span = err.span();
    check!(span.start > 0 || span.end > 0);
}

/// Comparing with `NULL` using `=` parses without error (no strict-mode rejection).
///
/// Unit: `parse()`
/// Precondition: WHERE clause with `n.x = NULL`.
/// Expectation: Returns `Ok` (the comparison is syntactically valid; semantic
///   checks may flag this separately).
#[test]
fn test_null_comparison_note_skipped() {
    let result = parse("MATCH (n) WHERE n.x = NULL RETURN n");
    check!(result.is_ok());
}

/// `CypherError::render` produces a string containing `"error:"` and the
/// phrase `"projection"`.
///
/// Unit: `CypherError::render()`
/// Precondition: `RETURN;` fails with `MissingClause`.
/// Expectation: Rendered string contains `"error:"` and `"projection"`.
#[test]
fn test_render_produces_output() {
    let result = parse("RETURN;");
    check!(result.is_err());
    let err = result.unwrap_err();
    let rendered = err.render("RETURN;");
    check!(rendered.contains("error:"));
    check!(rendered.contains("projection"));
}

/// `parse_all` returns `(None, Diagnostics)` for a completely invalid query.
///
/// Unit: `parse_all()`
/// Precondition: `RETURN;` has no valid projection.
/// Expectation: `query.is_none()`, `diags` is non-empty with exactly one error.
#[test]
fn test_diagnostics_wrapper() {
    use decypher::parse_all;
    let (query, diags) = parse_all("RETURN;");
    check!(query.is_none());
    check!(!diags.is_empty());
    check!(diags.len() == 1);
}

/// `parse_with_label` attaches the source label to the error on failure.
///
/// Unit: `parse_with_label()`
/// Precondition: Two parses — one succeeds (`RETURN 1`), one fails (`RETURN;`).
/// Expectation: Successful parse returns `Ok`; failed parse returns `Err` with
///   `source_label() == Some("test.cypher")`.
#[test]
fn test_parse_with_label() {
    use decypher::parse_with_label;
    let result = parse_with_label("RETURN 1", "test.cypher");
    check!(result.is_ok());

    let result = parse_with_label("RETURN;", "test.cypher");
    check!(result.is_err());
    let err = result.unwrap_err();
    check!(err.source_label() == Some("test.cypher"));
}

/// A malformed label expression renders a diagnostic mentioning "label" and "dynamic".
///
/// Unit: `parse()` / `CypherError::render()`
/// Precondition: `MATCH (n:(Person|)) RETURN n;` — empty label alternative.
/// Expectation: Returns `Err`; rendered output contains `"label"` and `"dynamic"`.
#[test]
fn test_malformed_label_expression_has_help() {
    let input = "MATCH (n:(Person|)) RETURN n;";
    let result = parse(input);
    check!(result.is_err());
    let err = result.unwrap_err();
    let rendered = err.render(input);
    check!(rendered.contains("label"));
    check!(rendered.contains("dynamic"));
}

/// An invalid `{,}` quantifier renders a diagnostic mentioning "quantifier"
/// and the valid format `{n,m}` or `{n}`.
///
/// Unit: `parse()` / `CypherError::render()`
/// Precondition: Path quantifier `{,}` has neither minimum nor maximum.
/// Expectation: Returns `Err`; rendered output contains `"quantifier"` and a
///   format hint.
#[test]
fn test_invalid_quantifier_has_help() {
    let input = "MATCH p = ((a)-[:R]->(b)){,} RETURN p;";
    let result = parse(input);
    check!(result.is_err());
    let err = result.unwrap_err();
    let rendered = err.render(input);
    check!(rendered.contains("quantifier"));
    check!(rendered.contains("{n,m}") || rendered.contains("{n}"));
}

/// An empty `COUNT { }` subquery body renders a diagnostic mentioning
/// "subquery" and prompting to add `MATCH` or `RETURN`.
///
/// Unit: `parse()` / `CypherError::render()`
/// Precondition: `RETURN COUNT { };` — subquery body has no clauses.
/// Expectation: Returns `Err`; rendered output contains `"subquery"` and
///   either `"MATCH"` or `"RETURN"`.
#[test]
fn test_empty_subquery_body_has_help() {
    let input = "RETURN COUNT { };";
    let result = parse(input);
    check!(result.is_err());
    let err = result.unwrap_err();
    let rendered = err.render(input);
    check!(rendered.contains("subquery"));
    check!(rendered.contains("MATCH") || rendered.contains("RETURN"));
}

/// In recovery mode, a second valid statement is returned even when the first
/// has syntax errors.
///
/// Unit: `parse_with_options()` with `recover = true`
/// Precondition: Input has an invalid first statement followed by `RETURN 1;`.
/// Expectation: `query.is_some()` (the second statement succeeds) and `diags`
///   is non-empty.
#[test]
fn test_recovery_with_rich_syntax_errors() {
    use decypher::{ParseOptions, parse_with_options};
    let input = "MATCH (n:(Person|)) RETURN n; RETURN 1;";
    let mut opts = ParseOptions::default();
    opts.recover = true;
    let (query, diags) = parse_with_options(input, opts);
    check!(query.is_some());
    check!(!diags.is_empty());
}

/// A second `RETURN` in the same query part is rejected instead of silently
/// replacing the first one (#46).
///
/// Unit: `parse()`
/// Precondition: Single-part, multi-part and subquery bodies with two RETURNs.
/// Expectation: Returns `ErrorKind::DuplicateClause { clause: "RETURN" }`.
#[test]
fn test_duplicate_return_is_rejected() {
    for input in [
        "MATCH (p:Person) RETURN p.name AS name ORDER BY zzz DESC RETURN *",
        "MATCH (n) WITH n RETURN n RETURN n",
        "CALL { MATCH (n) RETURN n RETURN n } RETURN 1",
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::DuplicateClause { clause: "RETURN" }),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// A query part without `RETURN` or an updating clause reports which clause
/// the `RETURN` should follow, with that clause's span.
///
/// Unit: `parse()`
/// Precondition: Single-part and multi-part queries ending in `MATCH`.
/// Expectation: Returns `MissingClause { clause: "RETURN", after: "MATCH" }`
///              spanning the final `MATCH`.
#[test]
fn test_missing_return_points_at_last_clause() {
    for (input, start) in [("MATCH (n)", 0), ("MATCH (n) WITH n MATCH (m)", 17)] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(
                err.kind,
                ErrorKind::MissingClause {
                    clause: "RETURN",
                    after: "MATCH"
                }
            ),
            "input: {input}, got: {:?}",
            err.kind
        );
        check!(err.span.start == start);
        check!(err.span.end == input.len());
    }
}

/// `EXISTS { … }` and `COUNT { … }` bodies may end without `RETURN`, while a
/// `CALL { … }` body may not.
///
/// Unit: `parse()`
/// Precondition: Subquery bodies ending in `MATCH`.
/// Expectation: `EXISTS`/`COUNT` parse; `CALL` reports `MissingClause`.
#[test]
fn test_subquery_expression_bodies_need_no_return() {
    for input in [
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) } RETURN n",
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) WITH m MATCH (m)-->(o) } RETURN n",
        "MATCH (n) RETURN COUNT { MATCH (n)-->(m) } AS c",
    ] {
        check!(parse(input).is_ok(), "input: {input}");
    }
    let err = parse("CALL { MATCH (n) } RETURN 1").unwrap_err();
    check!(matches!(
        err.kind,
        ErrorKind::MissingClause {
            clause: "RETURN",
            ..
        }
    ));
}

/// An in-query procedure call needs an explicit argument list and named
/// `YIELD` items; implicit arguments and `YIELD *` are standalone-only (#57).
///
/// Unit: `parse()`
/// Precondition: In-query calls without parentheses and with `YIELD *`.
/// Expectation: Both are rejected with `UnexpectedToken`.
#[test]
fn test_in_query_call_restrictions() {
    for (input, found) in [
        ("CALL test.my.proc YIELD out RETURN out", "YIELD"),
        ("CALL test.my.proc('Stefan', 1) YIELD * RETURN city", "*"),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(&err.kind, ErrorKind::UnexpectedToken { found: f, .. } if f == found),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// Out-of-range and malformed number literals report `InvalidNumber` with a
/// reason instead of an internal error (#63).
///
/// Unit: `parse()`
/// Precondition: Integer and float overflow, and a hex prefix without digits.
/// Expectation: `ErrorKind::InvalidNumber` with the matching `NumberReason`.
#[test]
fn test_invalid_number_literals() {
    use decypher::error::NumberReason;
    for (input, expected) in [
        ("RETURN 9223372036854775808", NumberReason::Overflow),
        ("RETURN -9223372036854775809", NumberReason::Overflow),
        ("RETURN 1.34E999", NumberReason::Overflow),
        ("RETURN 0x", NumberReason::Empty),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(&err.kind, ErrorKind::InvalidNumber { reason, .. } if *reason == expected),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// A quantifier bound or path count must be a decimal integer, and a
/// variable-length bound must not have a leading zero, as in Neo4j (#251).
///
/// Unit: `parse()`
/// Precondition: Hexadecimal, octal and leading-zero bounds and counts.
/// Expectation: `ErrorKind::UnexpectedToken` naming the bound.
#[test]
fn test_non_decimal_bounds_rejected() {
    for (input, found) in [
        ("MATCH (a) ((x)-->(y)){0x2} (b) RETURN a", "0x2"),
        ("MATCH (a) ((x)-->(y)){1,0x3} (b) RETURN a", "0x3"),
        ("MATCH (a) ((x)-->(y)){,0o3} (b) RETURN a", "0o3"),
        ("MATCH (a) ((x)-->(y)){017} (b) RETURN a", "017"),
        ("MATCH (a)-[r]->{0_1}(b) RETURN a", "0_1"),
        ("MATCH p = ANY 0x2 (a)-->(b) RETURN p", "0x2"),
        ("MATCH p = SHORTEST 0o2 GROUPS (a)-->+(b) RETURN p", "0o2"),
        ("MATCH (a)-[*017]->(b) RETURN a", "017"),
        ("MATCH (a)-[*1..00]->(b) RETURN a", "00"),
        ("MATCH (a)-[*0x1_0]->(b) RETURN a", "0x1_0"),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(&err.kind, ErrorKind::UnexpectedToken { found: f, .. } if f == found),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// An integer literal must not have a leading zero: Neo4j rejects the
/// legacy octal form, and openCypher has none (#270).
///
/// Unit: `parse()`
/// Precondition: Leading-zero integers in expressions; `0`, `0o17` and
///               floats with a leading zero.
/// Expectation: `ErrorKind::UnexpectedToken` naming the literal for the
///              former; the latter parse.
#[test]
fn test_leading_zero_integer_rejected() {
    for (input, found) in [
        ("RETURN 017", "017"),
        ("RETURN -017", "017"),
        ("RETURN 00", "00"),
        ("RETURN 0_1", "0_1"),
        ("RETURN 019", "019"),
        ("RETURN [1, 2][01]", "01"),
        ("MATCH (n) RETURN n SKIP 01", "01"),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(&err.kind, ErrorKind::UnexpectedToken { found: f, .. } if f == found),
            "input: {input}, got: {:?}",
            err.kind
        );
    }

    for input in [
        "RETURN 0, 0o17, 0x0F, 1_0",
        "RETURN 01.5, 00.5, 0.5, 1e01, 0e0, 01e2",
        "RETURN '017' AS `017`",
    ] {
        check!(parse(input).is_ok(), "input: {input}");
    }
}

/// The legacy `|:` alternation is only valid for relationship types, not for
/// node labels.
///
/// Unit: `parse()`
/// Precondition: `MATCH (a:A|:B) RETURN a`.
/// Expectation: Returns a syntax error.
#[test]
fn test_legacy_alternation_rejected_for_labels() {
    check!(parse("MATCH (a:A|:B) RETURN a").is_err());
}

/// A parenthesised `SET` target can only set a property, so it must be
/// followed by `.key`; other forms are syntax errors, not internal errors.
///
/// Unit: `parse()`
/// Precondition: `SET (n) = 1` and `SET (n):L`.
/// Expectation: `ErrorKind::UnexpectedToken` expecting `.`.
#[test]
fn test_parenthesised_set_target_requires_property() {
    for input in ["MATCH (n) SET (n) = 1", "MATCH (n) SET (n):L"] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// A type predicate needs a type, and a normal form needs `NORMALIZED`.
///
/// Unit: `parse()`
/// Precondition: `RETURN 1 IS ::` and `RETURN 'a' IS NFC`.
/// Expectation: Both are syntax errors.
#[test]
fn test_incomplete_gql_predicates() {
    for input in ["RETURN 1 IS ::", "RETURN 'a' IS NFC"] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// `InvalidNumberOfArguments` messages agree in number with the count.
///
/// Unit: `ErrorKind` `Display`
/// Precondition: Signatures taking exactly one, at least one, and one to
///               three arguments.
/// Expectation: "argument" is singular for one and at least one, plural
///              otherwise.
#[test]
fn invalid_number_of_arguments_message_agrees_in_number() {
    use decypher::ErrorKind;
    let message = |min, max| {
        ErrorKind::InvalidNumberOfArguments {
            name: "f()".into(),
            min,
            max,
            found: 0,
        }
        .to_string()
    };
    assert_eq!(message(1, Some(1)), "`f()` takes 1 argument, but got 0");
    assert_eq!(
        message(1, None),
        "`f()` takes at least 1 argument, but got 0"
    );
    assert_eq!(
        message(1, Some(3)),
        "`f()` takes 1 to 3 arguments, but got 0"
    );
    assert_eq!(message(2, Some(2)), "`f()` takes 2 arguments, but got 0");
}

/// Tokens that cannot start a clause inside a subquery body, an unknown
/// `DROP` command and a `USE` target that is not a graph name or function
/// are syntax errors rather than being dropped.
///
/// Unit: `parse()`
/// Precondition: Stray tokens in `CALL { … }`, `EXISTS { … }` and
///               `COLLECT { … }`; `DROP FOO`; `USE 1 + 2` and `USE 'db'`.
/// Expectation: Each returns `Err`, pointing at the offending token.
#[test]
fn test_stray_tokens_are_reported() {
    for (query, token) in [
        ("CALL { foo MATCH (n) RETURN n } RETURN n", "foo"),
        ("MATCH (n) WHERE EXISTS { foo MATCH (n) } RETURN n", "foo"),
        ("RETURN COLLECT { foo bar RETURN 1 } AS c", "foo"),
        ("DROP FOO", "FOO"),
        ("USE 1 + 2 RETURN 1", "+"),
    ] {
        let err = parse(query).unwrap_err();
        check!(
            &query[err.span.start..err.span.end] == token,
            "query: {query}, got: {err}"
        );
    }
    check!(parse("USE 'db' RETURN 1").unwrap_err().kind == ErrorKind::InvalidGraphReference);
}

/// Input that does not start a statement is a syntax error at its first
/// token, not an internal error, and junk after a valid statement is no
/// longer dropped silently.
#[test]
fn test_non_statement_input() {
    for (input, found) in [
        ("THIS IS NOT VALID CYPHER !!!", "THIS"),
        ("RETURN 1; FOO BAR", "FOO"),
        ("MATCH (n) RETURN n; !!!", "!"),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(&err.kind, ErrorKind::UnexpectedToken { found: f, .. } if f == found),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
    for input in ["// only a comment", ";;"] {
        check!(
            parse(input).unwrap_err().kind == ErrorKind::EmptyInput,
            "input: {input}"
        );
    }
}

/// A `.` without a property name after it is a syntax error at the token
/// that follows, not an internal error from building the AST.
///
/// Unit: `parse()`
/// Precondition: Property lookups with no key in `RETURN`, `SET` and `REMOVE`.
/// Expectation: `UnexpectedToken` expecting a property name, found the next token.
#[test]
fn test_missing_property_key() {
    for (input, found) in [
        ("MATCH (m) RETURN m.;", ";"),
        ("MATCH (m) RETURN m.", "<end of input>"),
        ("MATCH (n) SET n. = 1", "="),
        ("MATCH (n) REMOVE n.", "<end of input>"),
    ] {
        let err = parse(input).unwrap_err();
        check!(
            matches!(
                &err.kind,
                ErrorKind::UnexpectedToken { expected, found: f }
                    if f == found && expected.iter().any(|e| e.to_string() == "property name")
            ),
            "input: {input}, got: {:?}",
            err.kind
        );
    }
}

/// `REMOVE` accepts the same property keys as every other lookup: escaped
/// names and keywords.
#[test]
fn test_remove_accepts_any_property_key() {
    for input in ["MATCH (n) REMOVE n.`x y`", "MATCH (n) REMOVE n.count"] {
        check!(parse(input).is_ok(), "input: {input}");
    }
}

/// Queries the round-trip fuzzer found accepted although they are not
/// Cypher: a query or subquery ending in `WITH` (it was rebuilt as a
/// `RETURN`), a `YIELD`
/// without `CALL`, `SET` / `REMOVE` with a `:` but no label, `REMOVE` of a
/// bare variable, and `MERGE … ON MATCH` / `ON CREATE` without `SET`.
#[test]
fn test_incomplete_clauses_are_rejected() {
    for input in [
        "WITH 1 AS x",
        "MATCH (n) WITH n",
        "MATCH (n) WITH n WHERE n.x > 1",
        // In a subquery too: rebuilding it as `RETURN` dropped the `WHERE`.
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) WITH m WHERE m.x > 1 } RETURN n",
        "RETURN f() YIELD x",
        "MATCH (n) YIELD foo RETURN n",
        "CALL { RETURN 1 AS x YIELD y } RETURN x",
        "MATCH (n) SET n:",
        "MATCH (n) REMOVE n:",
        // `REMOVE` needs a label or property; `ON` needs `MATCH`/`CREATE` and `SET`.
        "MATCH (n) REMOVE n RETURN n",
        "MATCH (n) REMOVE 1 RETURN n",
        "MERGE (a) ON MATCH RETURN a",
        "MERGE (a) ON CREATE REMOVE a.x RETURN a",
        "MERGE (a) ON SET a.x = 1 RETURN a",
    ] {
        check!(parse(input).is_err(), "input: {input}");
    }
    for input in [
        "MATCH (n) WITH n RETURN n",
        "MATCH (n) SET n:A:B RETURN n",
        "MATCH (n) REMOVE n:A RETURN n",
        "MATCH (n) REMOVE n:A, n.x RETURN n",
        "MERGE (a) ON MATCH SET a.x = 1 ON CREATE SET a.y = 2 RETURN a",
        "MATCH (n) CALL db.labels() YIELD label RETURN n, label",
        "MATCH (n) WHERE EXISTS { MATCH (n)-->(m) WITH m WHERE m.x > 1 RETURN m } RETURN n",
    ] {
        check!(parse(input).is_ok(), "input: {input}");
    }
}

/// Schema commands that would lose their meaning are reported (#164).
///
/// Unit: `parse()`
/// Precondition: `SHOW` kinds without an AST, `ON EACH` on a range index,
///               `WITH [properties]` on a non-vector index or misplaced, a
///               pattern without a variable.
/// Expectation: `Unsupported`, `InvalidClauseComposition`, and a syntax
///              error, instead of a different command.
#[test]
fn test_schema_commands_that_would_lose_meaning() {
    // `SHOW TRANSACTIONS` & co. are administration commands, kept as
    // written (#188), not `SHOW INDEXES`.
    for query in ["SHOW TRANSACTIONS", "SHOW SETTINGS", "SHOW USERS"] {
        let printed = parse(query).unwrap().to_cypher();
        check!(printed == format!("{query};"), "query: {query}");
    }
    let err = parse("CREATE INDEX i FOR (n:A) ON EACH [n.x]").unwrap_err();
    check!(matches!(
        err.kind,
        ErrorKind::InvalidClauseComposition { .. }
    ));
    for query in [
        "CREATE INDEX i FOR (n:A) ON n.x WITH [n.y]",
        "CREATE TEXT INDEX i FOR (n:A) ON n.x WITH [n.y]",
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidClauseComposition { .. }),
            "query: {query}"
        );
        check!(&query[err.span.start..err.span.end] == "WITH [n.y]");
    }
    check!(parse("CREATE VECTOR INDEX i FOR (n:A) ON n.x WITH []").is_err());
    check!(parse("CREATE VECTOR INDEX i FOR (n:A) ON n.x WITH n.y").is_err());
    check!(parse("CREATE VECTOR INDEX i FOR (n:A) ON n.x OPTIONS {} WITH [n.y]").is_err());
    check!(parse("CREATE INDEX FOR (:A) ON (n.x)").is_err());
    check!(parse("CREATE CONSTRAINT FOR (n:A) REQUIRE n.x").is_err());
}

/// A clause after `FINISH` is reported instead of being dropped (#163).
///
/// Unit: `parse()`
/// Precondition: `RETURN` or `SET` follows `FINISH`, in a single-part and a
///               multi-part query.
/// Expectation: `InvalidClauseComposition`, pointing at the clause after it.
#[test]
fn test_clause_after_finish() {
    for (query, clause) in [
        ("MATCH (n) FINISH RETURN n", "RETURN n"),
        ("MATCH (n) FINISH SET n.x = 1", "SET n.x = 1"),
        ("MATCH (n) WITH n FINISH RETURN n", "RETURN n"),
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidClauseComposition { .. }),
            "query: {query}, error: {err}"
        );
        check!(&query[err.span.start..err.span.end] == clause);
    }
}

/// The removed `{param}` syntax is a syntax error with a hint to `$param`,
/// not an internal error (#184).
///
/// Unit: `parse()`
/// Precondition: `{name}` as an expression and as a property value; a map
///               entry without `:`.
/// Expectation: `UnexpectedToken` expecting `:`; the `{name}` forms carry a
///              help note naming `$name`.
#[test]
fn test_legacy_parameter_syntax() {
    for query in ["RETURN {param}", "MATCH (n {name: {name}}) RETURN n"] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
            "query: {query}, error: {err}"
        );
        check!(
            err.notes.iter().any(|n| n.message.contains("$name")),
            "query: {query}"
        );
    }
    let err = parse("RETURN {a 1}").unwrap_err();
    check!(matches!(err.kind, ErrorKind::UnexpectedToken { .. }));
}

/// `filter(…)` and `extract(…)`, removed in Neo4j 5, are syntax errors with
/// a hint to the list comprehension; they printed as a call that had lost
/// its arguments.
///
/// Unit: `parse()`
/// Precondition: `filter(x IN [1] WHERE x)` and `extract(x IN [1] | x)`, in
///               any case; and a user function named `filter`, escaped or in
///               a namespace.
/// Expectation: `UnexpectedToken` at the name with a help note naming the
///              list comprehension; the user functions parse.
#[test]
fn test_removed_filter_and_extract() {
    for query in [
        "RETURN filter(x IN [1] WHERE x) AS l",
        "RETURN extract(x IN [1] | x) AS l",
        "RETURN FILTER(x IN [1] WHERE x) AS l",
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
            "query: {query}, error: {err}"
        );
        check!(err.span.start == 7, "query: {query}");
        check!(
            err.notes
                .iter()
                .any(|n| n.message.contains("removed in Neo4j 5")
                    && n.message.contains("list comprehension")),
            "query: {query}"
        );
    }
    for query in [
        "RETURN `filter`(1) AS l",
        "RETURN my.filter(1) AS l",
        "WITH 1 AS filter RETURN filter AS l",
    ] {
        check!(parse(query).is_ok(), "query: {query}");
    }
}

/// `CREATE` and `MERGE` reject the `WHERE` of a parenthesized path, as they
/// reject inline `WHERE` on nodes and relationships (#171).
///
/// Unit: `analyze()`
/// Precondition: `CREATE ((a)-[:R]->(b) WHERE …)` and the same with `MERGE`.
/// Expectation: An error; the same pattern in `MATCH` analyzes.
#[cfg(feature = "hir")]
#[test]
fn test_parenthesized_where_in_create() {
    for query in [
        "CREATE ((a)-[:R]->(b) WHERE a.x > 1)",
        "MERGE ((a)-[:R]->(b) WHERE a.x > 1)",
    ] {
        check!(decypher::analyze(query).is_err(), "query: {query}");
    }
    check!(decypher::analyze("MATCH ((a)-->(b) WHERE a.x > 1) RETURN a").is_ok());
}

/// Incomplete input gives a syntax error, never an internal one: a parser
/// rule that skipped a required part left the AST builder without it.
///
/// Unit: `parse()`
/// Precondition: `SET` items without target or operator, `UNWIND`,
///               `LOAD CSV` and `FOREACH` without a variable, `$` without a
///               name, `.key` in a map literal, bad map projection elements,
///               and `DROP INDEX` / `DROP CONSTRAINT` without a name.
/// Expectation: Each query fails with an error that is not
///              `ErrorKind::Internal`.
#[test]
fn test_no_internal_errors() {
    for query in [
        // An empty `CALL { }` or `COLLECT { }` body.
        "MATCH (a) CALL { } RETURN a",
        "CALL { } RETURN 1",
        "RETURN COLLECT { } AS c",
        // `SET` without a target.
        "MATCH (n) SET",
        "SET = 1",
        "SET += {}",
        "MERGE () ON CREATE SET",
        "MATCH (n) SET n.x = 1, = 2",
        "MATCH (n) SET n.x = 1 SET",
        // `SET` target without an operator.
        "MATCH (n) SET n",
        "MATCH (n) SET n.x",
        "MATCH (n) SET n.x.y",
        "MATCH (n) SET n[0]",
        "MATCH (n) SET n.x RETURN n",
        // `SET` labels without a target.
        "SET :A",
        "MATCH (n) SET n:A, :B",
        "MERGE (a) ON MATCH SET :L",
        // A variable is missing.
        "UNWIND [1] AS",
        "UNWIND [1] AS 1",
        "LOAD CSV FROM 'x' AS",
        "FOREACH",
        "FOREACH (IN [1] | CREATE ())",
        // `$` without a name.
        "RETURN $",
        "RETURN $ + 1",
        "MATCH (n $)",
        "MATCH (n:A {x: $})",
        "RETURN [1][$]",
        "CALL db.labels($)",
        "USE graph.byName($)",
        "MATCH ANY $ ()",
        "MATCH SHORTEST $ ()",
        "CREATE INDEX i FOR (n:A) ON (n.x) OPTIONS $",
        // `.key` and `.*` outside a map projection.
        "RETURN {.name}",
        "RETURN {.}",
        "RETURN {a: 1, .name}",
        "MATCH (n {.name})",
        "CREATE ({.x})",
        "RETURN {.*}",
        "MATCH (n {.*})",
        // Map projection elements that are none of the four forms.
        "MATCH (p) RETURN p {id(p)}",
        "MATCH (p) RETURN p {1}",
        "MATCH (p) RETURN p {a.b}",
        "MATCH (p) RETURN p {.a, 1}",
        "MATCH (p) RETURN p {.}",
        // `DROP` without a name.
        "DROP INDEX",
        "DROP INDEX IF EXISTS",
        "DROP CONSTRAINT",
        "DROP CONSTRAINT IF EXISTS x",
        "DROP INDEX 'x'",
        "DROP INDEX ON :A()",
        "DROP INDEX ON :A(x)",
        "DROP CONSTRAINT ON (n:A) ASSERT n.x IS UNIQUE",
    ] {
        let result = parse(query);
        check!(result.is_err(), "query: {query}");
        if let Err(err) = result {
            check!(
                !matches!(err.kind, ErrorKind::Internal { .. }),
                "query: {query}\nerror: {err}"
            );
        }
    }
}

/// Malformed local definitions (`DEFINE FUNCTION`, `DEFINE PROCEDURE`) are
/// syntax errors.
///
/// Unit: `parse()`
/// Precondition: `DEFINE` alone or before another word; a definition
///               without a name, parentheses, body, type or default; a
///               default on a procedure output field; definitions with no
///               query after them, at the top level and in `CALL { … }`;
///               `DEFINE` after a clause.
/// Expectation: Each is an `UnexpectedToken` error, never
///              `ErrorKind::Internal`.
#[test]
fn test_malformed_local_definitions() {
    for query in [
        "DEFINE",
        "DEFINE RETURN 1",
        "DEFINE TABLE f() = 1 RETURN f()",
        "DEFINE FUNCTION",
        "DEFINE FUNCTION () = 1 RETURN 1",
        "DEFINE FUNCTION f = 1 RETURN f()",
        "DEFINE FUNCTION f(x RETURN f(1)",
        "DEFINE FUNCTION f() RETURN f()",
        "DEFINE FUNCTION f()",
        "DEFINE FUNCTION f() = RETURN 1",
        "DEFINE FUNCTION f(x ::) = x RETURN 1",
        "DEFINE FUNCTION f() :: = 1 RETURN 1",
        "DEFINE FUNCTION f(x =) = x RETURN 1",
        "DEFINE FUNCTION f() { } RETURN 1",
        "{ } RETURN 1",
        "DEFINE PROCEDURE p() RETURN 1",
        "DEFINE PROCEDURE p() :: (m = 1) { RETURN 1 AS m } RETURN 1",
        "DEFINE PROCEDURE p { RETURN 1 AS m } RETURN 1",
        "DEFINE FUNCTION f() = 1",
        "CALL { DEFINE FUNCTION f() = 1 } RETURN 1",
        "RETURN 1 AS x DEFINE FUNCTION f() = 1 RETURN f()",
    ] {
        let result = parse(query);
        check!(result.is_err(), "query: {query}");
        if let Err(err) = result {
            check!(
                matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
                "query: {query}\nerror: {err}"
            );
        }
    }
}

/// A parse error converts to a `miette::Diagnostic` with its span and message.
///
/// Unit: `impl miette::Diagnostic for CypherError`
/// Precondition: `MATCH (n RETURN n` misses the `)` before `RETURN`.
/// Expectation: The primary label covers the error span and carries the
/// error message; code, severity and the report agree.
#[cfg(feature = "miette")]
#[test]
fn test_miette_diagnostic() {
    use miette::Diagnostic;

    let error = parse("MATCH (n RETURN n").unwrap_err();
    let labels: Vec<_> = error.labels().expect("labels").collect();
    let primary = &labels[0];
    check!(primary.offset() == error.span().start);
    check!(primary.len() == error.span().end - error.span().start);
    check!(primary.label() == Some(error.kind().to_string().as_str()));
    check!(primary.label().unwrap().contains("expected `)`"));
    check!(error.severity() == Some(miette::Severity::Error));
    check!(error.code().unwrap().to_string().starts_with("decypher::"));
    check!(error.to_report().to_string() == error.to_string());
}

/// A clause after `RETURN` is an error: it used to be moved before the
/// `RETURN`, changing what the query means.
///
/// Unit: `parse()` / clause composition
/// Precondition: A reading or updating clause after the final `RETURN`.
/// Expectation: `InvalidClauseComposition` pointing at that clause; two
///              `RETURN`s are still a `DuplicateClause`.
#[test]
fn test_clause_after_return() {
    for (query, at) in [
        ("RETURN 1 AS x MATCH (n)", 14),
        ("MATCH (n) RETURN n CREATE (m)", 19),
        ("MATCH (n) WITH n RETURN n SET n.x = 1", 26),
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidClauseComposition { reason } if reason.starts_with("RETURN")),
            "query: {query}\nerror: {err}"
        );
        check!(err.span.start == at, "query: {query}");
    }
    let err = parse("RETURN 1 RETURN 2").unwrap_err();
    check!(matches!(
        err.kind,
        ErrorKind::DuplicateClause { clause: "RETURN" }
    ));
}

/// `count(DISTINCT *)` is not Cypher.
///
/// Unit: `parse()`
/// Precondition: `MATCH (n) RETURN count(DISTINCT *)`.
/// Expectation: An `UnexpectedToken` error; `count( * )` still parses.
#[test]
fn test_count_distinct_star_rejected() {
    let err = parse("MATCH (n) RETURN count(DISTINCT *)").unwrap_err();
    check!(
        matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
        "error: {err}"
    );
    check!(parse("MATCH (n) RETURN count( * )").is_ok());
}

/// `+=` merges a map into a variable's entity; a property cannot take it.
///
/// Unit: `parse()`
/// Precondition: `SET n.x += …`, `SET n[$k] += …` and `SET (n).x += …`.
/// Expectation: Each is an `UnexpectedToken` error; `SET n += {…}` parses.
#[test]
fn test_property_merge_rejected() {
    for query in [
        "MATCH (n) SET n.x += {a: 1}",
        "MATCH (n) SET n[$k] += {a: 1}",
        "MATCH (n) SET (n).x += {a: 1}",
    ] {
        let result = parse(query);
        check!(
            matches!(&result, Err(e) if matches!(e.kind, ErrorKind::UnexpectedToken { .. })),
            "query: {query}"
        );
    }
    check!(parse("MATCH (n) SET n += {a: 1}").is_ok());
}

/// `SKIP` and `LIMIT` reject literals that are no integer.
///
/// Unit: `sema::analyze()`
/// Precondition: `LIMIT 'a'`, `SKIP 'a'`, `LIMIT true`, `SKIP null`.
/// Expectation: Each is a "must be an integer" error.
#[test]
fn test_skip_limit_non_integer_literal() {
    for query in [
        "MATCH (n) RETURN n LIMIT 'a'",
        "MATCH (n) RETURN n SKIP 'a'",
        "MATCH (n) RETURN n LIMIT true",
        "MATCH (n) RETURN n SKIP null",
    ] {
        let result = decypher::sema::analyze(&parse(query).unwrap());
        check!(
            matches!(&result, Err(e) if e.to_string().contains("must be an integer")),
            "query: {query}"
        );
    }
}

/// A `reduce` without its accumulator name reports the missing variable.
///
/// Unit: `parse()` (`reduce` accumulator)
/// Precondition: `reduce(= 0, …)` has no name before `=`; it parsed as an
/// empty name before.
/// Expectation: Returns an error that expects a variable.
#[test]
fn test_reduce_without_accumulator_name() {
    let err = parse("RETURN reduce(= 0, x IN [1] | x)").expect_err("must not parse");
    check!(
        err.to_string().contains("expected variable"),
        "error: {err}"
    );
}

/// Every diagnostic of a multi-error `parse_all` renders, also when the
/// input holds non-ASCII text or a byte order mark.
///
/// Unit: `parse_all()`, `Diagnostics`' `Display`
/// Precondition: Inputs with several broken statements, some with `ü`, `€`
///               or `\u{feff}` before the later errors.
/// Expectation: Rendering never panics, and each later error points into the
///              full input rather than into the re-parsed rest.
#[test]
fn test_parse_all_diagnostics_render() {
    for query in [
        "RETURN ); RETURN )",
        "RETURN ); RETURN ); RETURN )",
        "\u{feff}RETURN ); \u{feff}RETURN ) ; RETURN ü)",
        "RETURN 'ü€' + ); MATCH (n:€) RETURN )",
        "RETURN );\nRETURN ü +;\nRETURN €)",
    ] {
        let (_, diags) = decypher::parse_all(query);
        check!(diags.len() >= 2, "query: {query}");
        for err in &diags {
            check!(err.span.end <= query.len(), "query: {query}");
            let _ = err.to_string();
        }
        let _ = diags.to_string();
    }
    let (_, diags) = decypher::parse_all("RETURN ); RETURN )");
    check!(diags.errors[1].span == decypher::error::Span::new(17, 18));
    check!(
        diags
            .to_string()
            .contains(" 1 | RETURN ); RETURN )\n   |                  ^")
    );
}

/// A span that does not fit its source renders without panicking.
///
/// Unit: `Span::snippet_line()`, `render_diagnostic()`
/// Precondition: Spans past the end of a short non-ASCII source and spans
///               that end inside a multi-byte character.
/// Expectation: Both return clamped text instead of panicking.
#[test]
fn test_mismatched_span_renders() {
    use decypher::error::{Span, render_diagnostic};

    let mut err = parse("RETURN;").unwrap_err();
    for span in [
        Span::new(17, 18),
        Span::new(1, 2),
        Span::new(2, 40),
        Span::new(9, 3),
    ] {
        err.span = span;
        let _ = span.snippet_line("ü€x");
        let _ = render_diagnostic(&err, "ü€x");
        let _ = render_diagnostic(&err, "");
    }
}

/// A string without its closing quote is reported at the opening quote, not
/// over the rest of the input it runs to.
///
/// Unit: `parse()`
/// Precondition: `RETURN 'abc` followed by a line break and `RETURN 1`.
/// Expectation: The error spans the `'` alone and names the quote as found.
#[test]
fn test_unterminated_string_points_at_quote() {
    let err = parse("RETURN 'abc\nRETURN 1").unwrap_err();
    check!(err.span == decypher::error::Span::new(7, 8));
    check!(
        err.to_string().contains("unexpected token `'`"),
        "got: {err}"
    );
}

/// A block comment without `*/` is an error rather than hiding the rest.
///
/// Unit: `parse()`
/// Precondition: `RETURN 1 /* MATCH (n) DELETE n`, and a lone `/*/`.
/// Expectation: `UnterminatedComment` at the `/*`; closed comments still
///              parse.
#[test]
fn test_unterminated_block_comment() {
    let err = parse("RETURN 1 /* MATCH (n) DELETE n").unwrap_err();
    check!(err.kind == ErrorKind::UnterminatedComment);
    check!(err.span == decypher::error::Span::new(9, 11));
    let err = parse("RETURN 1 /*/").unwrap_err();
    check!(err.kind == ErrorKind::UnterminatedComment);
    check!(parse("RETURN 1 /**/").is_ok());
    check!(parse("RETURN 1 /* a */ AS x").is_ok());
}

/// `\u` takes exactly 4 hex digits; `\U` and uppercase `\B \F \N \R \T` are
/// no escapes, as in Neo4j.
///
/// Unit: `parse()`
/// Precondition: String literals with `\u` escapes of several lengths, and
///               with `\U` and uppercase `\B \F \N \R \T`.
/// Expectation: `'\u000A0041'` is a newline then `0041`; too few digits are
///              an `InvalidEscape` error, never a panic; `\U0001F600`,
///              `\U0041` and `\B\F\N\R\T` stay as written.
#[test]
fn test_unicode_escape_lengths() {
    // The decoded value shows in the AST's debug output.
    let decodes_to = |query: &str, value: &str| {
        let q = parse(query).unwrap_or_else(|e| panic!("{query}: {e}"));
        format!("{q:?}").contains(&format!("value: {value:?}"))
    };
    check!(decodes_to(r"RETURN '\u000A0041' AS s", "\n0041"));
    check!(decodes_to(r"RETURN 'A' AS s", "A"));
    check!(decodes_to(r"RETURN '\U0001F600x' AS s", r"\U0001F600x"));
    check!(decodes_to(r"RETURN '\U000000410' AS s", r"\U000000410"));
    check!(decodes_to(r"RETURN '\U0041' AS s", r"\U0041"));
    check!(decodes_to(r"RETURN '\U' AS s", r"\U"));
    check!(decodes_to(r"RETURN '\B\F\N\R\T' AS s", r"\B\F\N\R\T"));
    // A surrogate pair is one character, as in Neo4j.
    check!(decodes_to(r"RETURN '\uD83D\uDE00' AS s", "\u{1F600}"));
    for query in [
        r"RETURN '\u12' AS s",
        r"RETURN '\u' AS s",
        r"RETURN '\uD800' AS s",
        r"RETURN '\uD83D' AS s",
        r"RETURN '\uD83Dx' AS s",
        r"RETURN '\uD83D\n' AS s",
        r"RETURN '\uD83D\u0041' AS s",
        r"RETURN '\uD83D\uD83D' AS s",
        r"RETURN '\uDE00' AS s",
        r"RETURN '\uDE00\uD83D' AS s",
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidEscape { .. }),
            "query: {query}"
        );
    }
}

/// Statement recovery skips `;` and clause keywords inside quoted names,
/// interpolated strings and strings, and finds keywords in any case.
///
/// Unit: `parse_all()`
/// Precondition: A broken first statement followed by a valid one, with a
///               `;` or `RETURN` inside a quoted name or string in between.
/// Expectation: One diagnostic (the first statement's) and a parsed query.
#[test]
fn test_recovery_skips_quoted_text() {
    for query in [
        "RETURN ) AS `a;b`; RETURN 2 AS y",
        "RETURN ) + s'a{';'}b'; RETURN 2 AS y",
        "RETURN ) 'RETURN 5 AS q' MATCH (n) RETURN n",
        "RETURN ) match (n) return n",
    ] {
        let (query_ast, diags) = decypher::parse_all(query);
        check!(diags.len() == 1, "query: {query}\n{diags}");
        check!(query_ast.is_some(), "query: {query}");
    }
}

/// The parser stops recording errors at a fixed number.
///
/// Unit: `parse_cst()`
/// Precondition: 30 000 repetitions of a broken statement.
/// Expectation: At most 64 errors; only the last (index 63) notes that later
///              ones are dropped.
#[test]
fn test_error_count_is_capped() {
    let parse = decypher::parse_cst("RETURN 1 ) ".repeat(30_000).as_str());
    check!(parse.errors.len() == 64);
    // Only the last recorded error carries the note.
    let noted: Vec<usize> = (parse.errors.iter().enumerate())
        .filter(|(_, e)| {
            e.notes
                .iter()
                .any(|n| n.message.contains("too many errors"))
        })
        .map(|(i, _)| i)
        .collect();
    check!(noted == vec![63]);
}

/// Queries that neither openCypher nor Neo4j (5.26 and 2026.x) accepts are
/// syntax errors, found by the Neo4j oracle (`tests/neo4j_oracle.rs`); the
/// valid query next to each still parses.
///
/// Unit: `parse()`
/// Precondition: Queries that openCypher or Neo4j 5.26 accepts; a label or
///               type predicate chained onto a predicate, a
///               `NOT` or a postfix predicate as the operand of a tighter
///               operator, `IS` mixed with `:`, a bare `CALL` or `SHOW`, an
///               index or constraint name after `IF NOT EXISTS`, `BTREE`
///               indexes, `CREATE CONSTRAINT … ON`, `NEXT`, `WHEN` or a
///               braced query in `CALL { … }`, a named path in `INSERT`, and
///               `USING EXPAND`; each with a valid neighbour.
/// Expectation: The accepted queries parse; each invalid query is an
///              `UnexpectedToken` error, with the
///              help note where one is given; each neighbour parses.
#[test]
fn test_rejects_what_neither_opencypher_nor_neo4j_accepts() {
    // Kept: openCypher or Neo4j 5.26 accepts these.
    for query in [
        "MATCH (n) RETURN n IS A + [1]",
        "MATCH (n) RETURN n:A + [1]",
        "RETURN x IN [1] IN [true]",
        "RETURN x STARTS WITH 'a' IS NULL",
        "WITH 1 AS not RETURN 1 + not AS x",
        "WITH 1 AS all RETURN all UNION RETURN 1 AS all",
        "WITH 1 AS all RETURN all NEXT RETURN 1 AS y",
        "CREATE RANGE INDEX r FOR (n:A) ON (n.x) OPTIONS {indexProvider: 'range-1.0'}",
        "MATCH (n) RETURN n SKIP -1",
        "MATCH (n) RETURN n LIMIT 1.5",
    ] {
        check!(parse(query).is_ok(), "query: {query}");
    }
    for (query, help, neighbour) in [
        ("RETURN 1 IS :: INT:a:b", None, "RETURN (1 IS :: INT):a:b"),
        ("RETURN x :: INT + 1", None, "RETURN (x :: INT) + 1"),
        (
            "MATCH (n) RETURN n:A IS B",
            None,
            "MATCH (n) RETURN n:A IS NULL",
        ),
        (
            "MATCH (n) RETURN n IS A IS B",
            None,
            "MATCH (n) RETURN n IS A IS NULL",
        ),
        ("RETURN (a + NOT b) = c", None, "RETURN NOT a = b"),
        ("RETURN a = NOT b", None, "RETURN a AND NOT b"),
        ("RETURN -NOT a", None, "RETURN NOT -a"),
        ("RETURN x IS NULL + 1", None, "RETURN (x IS NULL) + 1"),
        ("RETURN x IS NOT NULL * 2", None, "RETURN x IS NULL AND y"),
        ("RETURN x IS NULL.p", None, "RETURN x IS NULL = true"),
        (
            "MATCH (n) RETURN n IS A:B",
            Some("IS A&B"),
            "MATCH (n) RETURN n IS A&B",
        ),
        (
            "MATCH (n) RETURN CASE n WHEN IS A:B THEN 1 END",
            Some("IS A&B"),
            "MATCH (n) RETURN CASE n WHEN IS A&B THEN 1 END",
        ),
        (
            "MATCH (n) SET n IS A:B",
            Some("n:A:B"),
            "MATCH (n) SET n IS A, n:B",
        ),
        (
            "MATCH (n) REMOVE n IS A:B",
            Some("n:A:B"),
            "MATCH (n) REMOVE n:A:B",
        ),
        ("CALL", None, "CALL db.labels"),
        (
            "MATCH (n IS A:B) RETURN n",
            Some("IS A&B"),
            "MATCH (n IS A&B) RETURN n",
        ),
        ("MATCH (n:A IS B) RETURN n", None, "MATCH (n:A:B) RETURN n"),
        ("CALL db.", None, "CALL db.labels()"),
        ("SHOW", None, "SHOW INDEXES"),
        ("SHOW;", None, "SHOW USERS"),
        (
            "CREATE INDEX IF NOT EXISTS i FOR (n:A) ON (n.x)",
            None,
            "CREATE INDEX i IF NOT EXISTS FOR (n:A) ON (n.x)",
        ),
        (
            "CREATE CONSTRAINT IF NOT EXISTS c FOR (n:A) REQUIRE n.x IS UNIQUE",
            None,
            "CREATE CONSTRAINT c IF NOT EXISTS FOR (n:A) REQUIRE n.x IS UNIQUE",
        ),
        (
            "CREATE BTREE INDEX b FOR (n:A) ON (n.x)",
            Some("removed in Neo4j 5"),
            "CREATE RANGE INDEX b FOR (n:A) ON (n.x)",
        ),
        (
            "CREATE CONSTRAINT c ON (n:A) REQUIRE n.x IS UNIQUE",
            Some("removed in Neo4j 5"),
            "CREATE CONSTRAINT c FOR (n:A) REQUIRE n.x IS UNIQUE",
        ),
        (
            "CALL { RETURN 1 AS x NEXT RETURN x } RETURN x",
            Some("CALL () {"),
            "CALL () { RETURN 1 AS x NEXT RETURN x } RETURN x",
        ),
        (
            "CALL { WHEN true THEN RETURN 1 AS x } RETURN x",
            Some("CALL () {"),
            "CALL () { WHEN true THEN RETURN 1 AS x } RETURN x",
        ),
        (
            "CALL { { RETURN 1 AS x } } RETURN x",
            Some("CALL () {"),
            "CALL { CALL () { RETURN 1 AS x NEXT RETURN x } RETURN x } RETURN x",
        ),
        (
            "CALL { RETURN 1 AS x UNION { RETURN 2 AS x } } RETURN x",
            Some("CALL () {"),
            "RETURN EXISTS { RETURN 1 AS x NEXT RETURN x } AS e",
        ),
        (
            "INSERT p = (a:A)-[:R]->(b)",
            Some("INSERT"),
            "CREATE p = (a:A)-[:R]->(b)",
        ),
        ("INSERT (a), p = (b)", Some("INSERT"), "INSERT (a), (b)"),
        (
            "MATCH (a)-[r]->(b) USING EXPAND INTO VIA r RETURN a",
            Some("USING EXPAND"),
            "MATCH (a)-[r]->(b) USING JOIN ON a RETURN a",
        ),
    ] {
        match parse(query) {
            Ok(_) => panic!("query parsed: {query}"),
            Err(err) => {
                check!(
                    matches!(err.kind, ErrorKind::UnexpectedToken { .. }),
                    "query: {query}\nerror: {err}"
                );
                if let Some(help) = help {
                    check!(
                        err.notes.iter().any(|note| note.message.contains(help)),
                        "query: {query}\nerror: {err}"
                    );
                }
            }
        }
        check!(parse(neighbour).is_ok(), "neighbour: {neighbour}");
    }
}

/// Malformed and misplaced query annotations are reported.
///
/// Unit: `parse()`
/// Precondition: The manual's invalid annotations (duplicate argument names,
///               a nested map, an expression, an annotation inside a
///               pattern), `null`, several arguments not all named, and an
///               annotation at the end, before `USE` or before `SHOW`.
/// Expectation: Each is an error; the value rules give
///              `InvalidClauseComposition` starting at the offending value.
#[test]
fn test_invalid_query_annotations() {
    for (query, at) in [
        (
            "@Config(timeout: 100, timeout: 200)\nMATCH (n:Label)\nRETURN n",
            "200",
        ),
        (
            "@Meta(details: {owner: \"DevOps\", nested: {level: 2}})\nMATCH (n:Label)\nRETURN n",
            "{level: 2}",
        ),
        ("MATCH (u:User)\n@Log(u.name)\nRETURN u", "u.name"),
        ("@Note(null) RETURN 1", "null"),
        ("@Note([1, null]) RETURN 1", "null"),
        ("@Note(1, x: 2) RETURN 1", "1"),
    ] {
        let err = parse(query).unwrap_err();
        check!(
            matches!(err.kind, ErrorKind::InvalidClauseComposition { .. }),
            "query: {query}, error: {err}"
        );
        check!(query[err.span.start..].starts_with(at), "query: {query}");
    }
    for query in [
        "MATCH (@Node(label: \"TEST\", properties: {}) n:Label)\nRETURN n",
        "MATCH (n) RETURN n @Late()",
        "@Early() USE neo4j MATCH (n) RETURN n",
        "@Early() SHOW INDEXES",
        "@Early()",
    ] {
        check!(parse(query).is_err(), "query: {query}");
    }
}
