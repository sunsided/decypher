//! The `serde` feature serialises the typed AST (used by the wasm bindings).

use serde_json::json;

#[test]
fn ast_serialises_to_json_with_spans() {
    let query = decypher::parse("MATCH (n:Person) RETURN n").unwrap();
    let value = serde_json::to_value(&query).unwrap();

    assert_eq!(value["span"], json!({ "start": 0, "end": 25 }));
    let single = &value["statements"][0]["body"]["SingleQuery"]["kind"]["SinglePart"];
    let pattern = &single["clauses"][0]["Reading"]["Match"]["pattern"]["parts"][0];
    let node = &pattern["anonymous"]["element"]["Path"]["start"];
    assert_eq!(node["variable"]["name"]["name"], "n");
    assert_eq!(node["labels"][0]["Static"]["name"], "Person");
}

#[test]
fn every_suite_query_serialises() {
    // Suite 5 holds queries that must fail to parse.
    for suite in 1..=4 {
        let path = format!("{}/tests/suite-{suite}.cypher", env!("CARGO_MANIFEST_DIR"));
        let source = std::fs::read_to_string(&path).unwrap();
        let query = decypher::parse(source.as_str()).unwrap_or_else(|e| panic!("{path}: {e}"));
        serde_json::to_string(&query).unwrap_or_else(|e| panic!("{path}: {e}"));
    }
}

/// Unit: serde serialisation of AST integers without `js-safe-integers`.
/// Precondition: an integer literal beyond ±(2^53 − 1).
/// Expectation: it stays a JSON number.
#[cfg(not(feature = "js-safe-integers"))]
#[test]
fn large_integers_serialise_as_numbers() {
    let query = decypher::parse("RETURN 9223372036854775807 AS a").unwrap();
    let json = serde_json::to_string(&query).unwrap();
    assert2::check!(json.contains(r#"{"Integer":9223372036854775807}"#));
}

/// Unit: `js-safe-integers` serialisation of AST integers.
/// Precondition: integer literals, a selector count, a range and a quantifier
/// bound beyond ±(2^53 − 1), next to small ones.
/// Expectation: the large values serialise as decimal strings, the rest as numbers.
#[cfg(feature = "js-safe-integers")]
#[test]
fn integers_outside_the_javascript_safe_range_serialise_as_strings() {
    use assert2::check;

    let json = |source: &str| serde_json::to_string(&decypher::parse(source).unwrap()).unwrap();

    let literals =
        json("RETURN 9223372036854775807 AS a, -9223372036854775808 AS b, 9007199254740991 AS c");
    check!(literals.contains(r#"{"Integer":"9223372036854775807"}"#));
    check!(literals.contains(r#"{"Integer":"-9223372036854775808"}"#));
    check!(literals.contains(r#"{"Integer":9007199254740991}"#));

    let shortest = json("MATCH p = SHORTEST 9007199254740992 (a)-->(b) RETURN p");
    check!(shortest.contains(r#"{"Literal":"9007199254740992"}"#));

    let range = json("MATCH (a)-[*2..9007199254740992]->(b) RETURN a");
    check!(range.contains(r#""start":2,"end":"9007199254740992""#));

    let quantifier = json("MATCH (a) ((x)-->(y)){9007199254740992,} (b) RETURN a");
    check!(quantifier.contains(r#""start":"9007199254740992","end":null"#));
}
