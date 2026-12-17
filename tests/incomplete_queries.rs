//! Queries that stop after `AS`, `YIELD` or `DISTINCT` are syntax errors.

use assert2::check;
use decypher::parse;

/// Unit: `parse()`
/// Precondition: the alias after `AS`, the field after `YIELD`, or the argument
/// after `DISTINCT` is missing.
/// Expectation: parser returns `Err` that names what is missing.
#[test]
fn test_missing_alias_field_or_argument_is_an_error() {
    for query in [
        "RETURN 1 AS",
        "MATCH (n) RETURN n AS",
        "WITH 1 AS RETURN 1",
        "CALL foo() YIELD",
        "CALL foo() YIELD a AS",
        "CALL foo() YIELD a,",
        "RETURN foo(DISTINCT)",
        "RETURN count(DISTINCT)",
    ] {
        check!(parse(query).is_err(), "{query} was accepted");
    }
}

/// Unit: `parse()`
/// Precondition: complete forms of the same clauses.
/// Expectation: parser returns `Ok`.
#[test]
fn test_complete_forms_still_parse() {
    for query in [
        "RETURN 1 AS a",
        "CALL foo() YIELD a AS b, c",
        "CALL foo() YIELD *",
        "RETURN count(DISTINCT n)",
        "RETURN count(ALL n), count(all)",
        "WITH 1 AS a RETURN a",
    ] {
        check!(parse(query).is_ok(), "{query}: {:?}", parse(query).err());
    }
}
